//! What the panel of a commit has beside its files (G13, docs/decisions/0197), on real repositories: the hashes in the
//! message, the branches and the tags that have the commit, its signature, the links of the numbers of tasks.

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

use webcyclone_builtin_git::log::{
    self, ObjectId,
    about::{Containing, Signature, Verdict},
    issues,
};
use webcyclone_core::testing::wait;

use super::{
    branching::start_in,
    history::{ahead, id, three},
    support::{Fixture, Running, Start, executable, write},
};

fn object(id: &str) -> ObjectId {
    ObjectId::from_hex(id.as_bytes()).unwrap()
}

fn untrusted() -> Start {
    Start {
        trusted: false,
        ..Start::default()
    }
}

/// G13, GT-109: a word of a message that is the hash of a commit, or its start, is known; one that no commit has, the hash
/// of a file and the name of a branch are not.
#[test]
fn g13_gt109_the_hashes_in_a_message() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let first = id(&fixture, &root, "HEAD~2");
    let file = id(&fixture, &root, "HEAD:a.txt");
    fixture.git(&root, &["branch", "beefbeef"]);
    let message = format!(
        "Возврат {first}\n\nof {}, not {}, {} (deadbee), beefbeef or {file}",
        &first[..7],
        &first[..6],
        &first[1..12],
    );
    fixture.commit(&root, "d.txt", "d\n", &message);
    let last = id(&fixture, &root, "HEAD");
    let running = start_in(&fixture, &root, Start::default());
    let details = wait(log::source(&running.git).details(object(&last))).unwrap();
    assert!(!details.is_signed);
    let known: Vec<(&str, ObjectId)> = details
        .hashes
        .iter()
        .map(|(range, id)| (&details.message[range.clone()], *id))
        .collect();
    let id = object(&first);
    assert_eq!(known, [(first.as_str(), id), (&first[..7], id)]);
}

/// G13, GT-109: the branches, the ones of the remotes after them, and the tags that have a commit in their history; the
/// name of a remote that only points at another is left out. It is a read: a project that is not trusted has it too.
#[test]
fn g13_gt109_the_branches_and_the_tags_that_have_a_commit() {
    let fixture = Fixture::new();
    let (_, root) = ahead(&fixture);
    fixture.git(&root, &["branch", "old", "HEAD~2"]);
    fixture.git(&root, &["tag", "v1", "HEAD~1"]);
    fixture.git(&root, &["tag", "-a", "-m", "second", "v2", "HEAD"]);
    let running = start_in(&fixture, &root, untrusted());
    let source = log::source(&running.git);
    let containing = |name: &str| {
        let id = object(&id(&fixture, &root, name));
        let Containing { branches, tags } = wait(source.containing(id)).unwrap();
        (branches.join(" "), tags.join(" "))
    };
    let expected = |branches: &str, tags: &str| (branches.to_owned(), tags.to_owned());
    assert_eq!(
        containing("HEAD~2"),
        expected("main old origin/main", "v1 v2")
    );
    assert_eq!(containing("HEAD~1"), expected("main", "v1 v2"));
    assert_eq!(containing("HEAD"), expected("main", "v2"));
    let nothing = wait(source.containing(object(&"1".repeat(40))));
    assert_eq!(nothing, None);
}

/// A repository whose commits are signed with a key of SSH, which the configuration trusts for the tester.
fn signed(fixture: &Fixture) -> PathBuf {
    let key = fixture.path("home/key");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "tester", "-f"])
        .arg(&key)
        .stdin(Stdio::null())
        .status();
    assert!(made.expect("ssh-keygen is installed").success());
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let signers = fixture.path("home/signers");
    write(&signers, &format!("tester@example.org {public}"));
    let root = fixture.repository("signed");
    for (name, value) in [
        ("gpg.format", "ssh"),
        ("user.signingKey", key.to_str().unwrap()),
        ("gpg.ssh.allowedSignersFile", signers.to_str().unwrap()),
    ] {
        fixture.git(&root, &["config", name, value]);
    }
    fixture.git(
        &root,
        &["commit", "-q", "-S", "--allow-empty", "-m", "signed"],
    );
    root
}

fn signature(running: &Running, commit: &str) -> Signature {
    let source = log::source(&running.git);
    let details = wait(source.details(object(commit))).unwrap();
    assert!(details.is_signed);
    wait(source.signature(object(commit))).unwrap()
}

/// G13, GT-109: a signature is good, bad after its commit was changed, and not checked without the key.
#[test]
fn g13_gt109_the_signature_of_a_commit() {
    let fixture = Fixture::new();
    let root = signed(&fixture);
    let good = id(&fixture, &root, "HEAD");
    // The same commit with another message under the same signature.
    let text = fixture.git(&root, &["cat-file", "commit", "HEAD"]);
    let changed = fixture.path("changed");
    write(
        &changed,
        &format!("{}\n", text.replace("\nsigned", "\nother")),
    );
    let arguments = [
        "hash-object",
        "-t",
        "commit",
        "-w",
        changed.to_str().unwrap(),
    ];
    let bad = fixture.git(&root, &arguments);
    let running = start_in(&fixture, &root, Start::default());
    let of = |verdict, signer: &str| Signature {
        verdict,
        signer: signer.to_owned(),
    };
    assert_eq!(
        signature(&running, &good),
        of(Verdict::Good, "tester@example.org")
    );
    assert_eq!(signature(&running, &bad).verdict, Verdict::Bad);
    write(&fixture.path("home/signers"), "");
    assert_eq!(signature(&running, &good).verdict, Verdict::UnknownKey);
}

/// SEC-2, G13: in a project that is not trusted the program of its configuration that checks signatures does not run, and
/// the panel is told that nobody checked.
#[test]
fn g13_sec2_an_untrusted_project_checks_no_signature() {
    let fixture = Fixture::new();
    let root = signed(&fixture);
    let good = id(&fixture, &root, "HEAD");
    let (program, ran) = (fixture.path("check"), fixture.path("ran"));
    executable(
        &program,
        &format!("#!/bin/sh\ntouch '{}'\n", ran.to_str().unwrap()),
    );
    let program = program.to_str().unwrap();
    fixture.git(&root, &["config", "gpg.ssh.program", program]);
    let running = start_in(&fixture, &root, untrusted());
    let expected = Signature {
        verdict: Verdict::Untrusted,
        signer: String::new(),
    };
    assert_eq!(signature(&running, &good), expected);
    assert!(!ran.exists());
    running.trust.set(true);
    signature(&running, &good);
    assert!(ran.exists(), "a trusted project has its program");
}

/// G13, GT-201: the numbers of tasks are the ones of the setting, as soon as it changes; a pattern that cannot be used is
/// told. An address opens with the system.
#[test]
fn g13_gt201_the_setting_of_the_numbers_of_tasks() {
    let fixture = Fixture::new();
    let root = fixture.repository("tasks");
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    assert!(source.issues().links("PAY-1").is_empty());
    let seen = source.state().seen();
    let set = |written: &[&str]| {
        let written: Vec<String> = written.iter().map(|it| (*it).to_owned()).collect();
        wait(running.host.settings.set_and_tell(issues::SETTING, written)).unwrap();
    };
    set(&[r"[A-Z]+-\d+ ;; https://jira.example.com/browse/$0"]);
    assert!(source.state().seen() > seen, "the window draws again");
    let links = source.issues().links("PAY-1");
    assert_eq!(
        links,
        [(0..5, "https://jira.example.com/browse/PAY-1".into())]
    );
    assert!(running.told().is_empty());
    set(&["[A-Z"]);
    assert_eq!(
        running.the_told(),
        "git.wrong-issue-link: This is not a link to tasks: [A-Z. It is a regular expression, \";;\" and an address \
         of the web"
    );
    assert!(source.issues().links("PAY-1").is_empty());

    running.host.take_log();
    wait(source.open_url("https://jira.example.com/browse/PAY-1"));
    assert_eq!(
        running.host.take_log(),
        ["open-url https://jira.example.com/browse/PAY-1"]
    );
    wait(source.open_url("file:///etc/passwd"));
    assert!(running.host.take_log().is_empty());
    let told = running.the_told();
    assert!(told.starts_with("git.link-not-opened: "), "{told}");
}
