//! What the settings of git and its questions do (G56, docs/decisions/0199): the key that signs the commits, the marks of the
//! signatures, new and deleted files, the way of Update Project. The program gpg is a script of the test.

use std::{collections::HashMap, path::Path};

use webcyclone_builtin_git::{
    log::{self, ObjectId},
    new_files, program,
    signatures::{CONFIGURE, KEYS, Standing},
    update,
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::wait,
};

use super::{
    branching::start_in,
    network::{clone, server},
    support::{Fixture, Running, Start, executable, write},
};

const KEY: &str = "AAAAAAAA11111111";

/// A gpg with one key of Ann, which says of every signature that it is good when it has `good` in it, and that it is bad
/// when it does not.
fn gpg(fixture: &Fixture, repository: &Path) {
    let gpg = fixture.path("gpg");
    let script = format!(
        "#!/bin/sh\n\
         case \"$*\" in\n\
         *--list-secret-keys*)\n\
         echo 'sec:u:255:22:{KEY}:1700000000:::u:::scESC:::+::ed25519:::0:'\n\
         echo 'uid:u::::1700000000::HASH::Ann <ann@example.com>::::::::::0:'\n\
         exit 0;;\n\
         esac\n\
         for file; do case \"$file\" in /*) signature=\"$file\";; esac; done\n\
         if grep -q good \"$signature\"; then\n\
         echo '[GNUPG:] GOODSIG {KEY} Ann <ann@example.com>'\n\
         echo '[GNUPG:] TRUST_ULTIMATE 0 pgp'\n\
         else\n\
         echo '[GNUPG:] BADSIG {KEY} Ann <ann@example.com>'\n\
         exit 1\n\
         fi\n"
    );
    executable(&gpg, &script);
    let gpg = gpg.to_str().unwrap();
    fixture.git(repository, &["config", "gpg.program", gpg]);
}

/// A commit with a signature that says `words`, over HEAD; HEAD stays.
fn signed(fixture: &Fixture, repository: &Path, words: &str) -> ObjectId {
    let plain = fixture.git(repository, &["cat-file", "commit", "HEAD"]);
    let (head, message) = plain.split_once("\n\n").unwrap();
    let signature =
        format!("gpgsig -----BEGIN PGP SIGNATURE-----\n \n {words}\n -----END PGP SIGNATURE-----");
    let file = repository.join(".git/signed");
    write(&file, &format!("{head}\n{signature}\n\n{message}\n"));
    let file = file.to_str().unwrap();
    let id = fixture.git(repository, &["hash-object", "-t", "commit", "-w", file]);
    ObjectId::from_hex(id.as_bytes()).unwrap()
}

/// The rows of the list of the keys: `name detail`.
fn keys(running: &Running) -> Vec<String> {
    let items = running.host.calls.pick_list_items(KEYS, None).unwrap();
    let items = wait(items).unwrap().into_iter();
    let rows = items.map(|item| match item.label {
        Label::Data(name) => format!("{name} {}", item.detail.unwrap_or_default()),
        Label::Message(message) => message.key,
    });
    rows.collect()
}

/// GT-174: the key that is chosen signs the commits of this repository, and "Do not sign" ends it; the one in use is the
/// first row.
#[test]
fn g56_gt174_the_key_that_signs() {
    let fixture = Fixture::new();
    let root = fixture.repository("signing");
    gpg(&fixture, &root);
    fixture.git(&root, &["config", "gpg.format", "ssh"]);
    let running = start_in(&fixture, &root, Start::default());
    running.command(CONFIGURE, Vec::new()).unwrap();
    let shown = format!("show-list {KEYS} - center");
    assert_eq!(running.host.take_log(), [shown]);
    let ann = format!("Ann <ann@example.com> {KEY}");
    let none = "signatures.none".to_owned();
    assert_eq!(keys(&running), [none.clone(), ann.clone()]);

    let choose = |key: &str| {
        let key = vec![Argument::new("key", key)];
        running.command("git.gpg-key-chosen", key).unwrap();
        running.the_told()
    };
    let config = |key: &str| fixture.git(&root, &["config", "--local", key]);
    let told = choose(KEY);
    assert!(told.starts_with("git.gpg-signs: "), "{told}");
    assert_eq!(config("commit.gpgSign"), "true");
    assert_eq!(config("user.signingKey"), KEY);
    assert_eq!(config("gpg.format"), "openpgp");
    assert_eq!(keys(&running), [ann.clone(), none.clone()]);

    let told = choose("");
    assert!(told.starts_with("git.gpg-signs-not: "), "{told}");
    assert_eq!(config("commit.gpgSign"), "false");
    assert_eq!(config("user.signingKey"), KEY);
    assert_eq!(keys(&running), [none, ann]);
}

/// GT-174, SEC-2: a program that the configuration of a repository names does not run while the project is not trusted.
#[test]
fn g56_gt174_the_program_of_a_repository_waits_for_trust() {
    let fixture = Fixture::new();
    let root = fixture.repository("foreign");
    let ran = fixture.path("ran");
    let gpg = fixture.path("gpg");
    executable(&gpg, &format!("#!/bin/sh\ntouch '{}'\n", ran.display()));
    fixture.git(&root, &["config", "gpg.program", gpg.to_str().unwrap()]);
    let foreign = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, foreign);
    keys(&running);
    let signed = signed(&fixture, &root, "good");
    wait(log::source(&running.git).signatures(vec![signed]));
    assert!(!ran.exists());
    // The same question in a trusted project starts it.
    let running = start_in(&fixture, &root, Start::default());
    wait(log::source(&running.git).signatures(vec![signed]));
    assert!(ran.exists());
}

/// GT-174: git says what each signature is worth; a commit without one is not in the answer.
#[test]
fn g56_gt174_what_the_signatures_are_worth() {
    let fixture = Fixture::new();
    let root = fixture.repository("signed");
    gpg(&fixture, &root);
    let (good, bad) = (
        signed(&fixture, &root, "good"),
        signed(&fixture, &root, "other"),
    );
    let plain = fixture.git(&root, &["rev-parse", "HEAD"]);
    let plain = ObjectId::from_hex(plain.as_bytes()).unwrap();
    let running = start_in(&fixture, &root, Start::default());
    let source = log::source(&running.git);
    let found = wait(source.signatures(vec![good, bad, plain]));
    let standings: HashMap<ObjectId, Standing> = found
        .iter()
        .map(|(id, signature)| (*id, signature.standing))
        .collect();
    let expected = [(good, Standing::Verified), (bad, Standing::Bad)];
    assert_eq!(standings, HashMap::from(expected));
    assert_eq!(found[&good].signer, "Ann <ann@example.com>");
    assert_eq!(found[&good].key, KEY);
}

fn paths(paths: &[&str]) -> Vec<Argument> {
    let paths: Vec<String> = paths.iter().map(|path| (*path).to_owned()).collect();
    vec![Argument::new("paths", paths)]
}

fn index(fixture: &Fixture, root: &Path) -> String {
    let files = fixture.git(root, &["ls-files"]);
    files.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// GT-204: a new file is asked about, one question for all of them, and the button adds them; an ignored one is not asked
/// about, nor one that lay there before. With "Add silently" and "Do not add" nothing is asked.
#[test]
fn g56_gt204_new_files_are_added_to_git() {
    let fixture = Fixture::new();
    let root = fixture.repository("new-files");
    write(&root.join(".gitignore"), "*.log\n");
    write(&root.join("old.txt"), "old\n");
    let running = start_in(&fixture, &root, Start::default());
    let make = |names: &[&str]| {
        for name in names {
            write(&root.join(name), "new\n");
        }
        running.command(new_files::MADE, paths(names)).unwrap();
    };
    make(&["b*.txt", "made.log"]);
    let told = running.the_told();
    assert_eq!(told, "git.new-file: b*.txt is not in Git yet");
    make(&["dir/c.txt"]);
    let told = running.the_told();
    assert_eq!(
        told,
        "git.new-files-several: 2 new files are not in Git yet"
    );
    assert_eq!(index(&fixture, &root), "a.txt");
    running.command(new_files::ADD, Vec::new()).unwrap();
    assert_eq!(index(&fixture, &root), "a.txt b*.txt dir/c.txt");
    assert_eq!(running.told(), Vec::<String>::new());

    running.host.settings.set(new_files::NEW_FILES, "add");
    make(&["d.txt"]);
    assert_eq!(index(&fixture, &root), "a.txt b*.txt d.txt dir/c.txt");
    running.host.settings.set(new_files::NEW_FILES, "nothing");
    make(&["e.txt"]);
    assert_eq!(index(&fixture, &root), "a.txt b*.txt d.txt dir/c.txt");
    assert_eq!(running.told(), Vec::<String>::new());

    // The files of other programs, when the person wants them too.
    running.host.settings.set(new_files::NEW_FILES, "add");
    write(&root.join("f.txt"), "f\n");
    running.settled();
    assert!(!index(&fixture, &root).contains("f.txt"));
    running.host.settings.set(new_files::FROM_OUTSIDE, true);
    write(&root.join("g.txt"), "g\n");
    running.statuses_become(&[
        ".gitignore untracked",
        "b*.txt added",
        "d.txt added",
        "dir/c.txt added",
        "e.txt untracked",
        "f.txt untracked",
        "g.txt added",
        "made.log ignored",
        "old.txt untracked",
    ]);
}

/// GT-204: a deleted file leaves the index when the person says so; without it the index has it still.
#[test]
fn g56_gt204_deleted_files_leave_the_index() {
    let fixture = Fixture::new();
    let root = fixture.repository("deleted-files");
    for name in ["b.txt", "c.txt", "d.txt"] {
        fixture.commit(&root, name, "text\n", name);
    }
    let running = start_in(&fixture, &root, Start::default());
    let delete = |name: &str| {
        std::fs::remove_file(root.join(name)).unwrap();
        running.command(new_files::DELETED, paths(&[name])).unwrap();
    };
    delete("b.txt");
    assert_eq!(running.told(), Vec::<String>::new());
    assert_eq!(index(&fixture, &root), "a.txt b.txt c.txt d.txt");
    running
        .host
        .settings
        .set(new_files::DELETED_FILES, "remove");
    delete("c.txt");
    assert_eq!(index(&fixture, &root), "a.txt b.txt d.txt");
    running.host.settings.set(new_files::DELETED_FILES, "ask");
    delete("d.txt");
    let told = running.the_told();
    assert_eq!(
        told,
        "git.deleted-file: d.txt is deleted and still in the index of Git"
    );
    running.command(new_files::REMOVE, Vec::new()).unwrap();
    assert_eq!(index(&fixture, &root), "a.txt b.txt");
}

/// GT-204: Update Project joins branches that diverged as the setting says, whatever git is configured for, and asks each
/// time when the person wants that.
#[test]
fn g56_gt204_the_way_of_an_update() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let other = clone(&fixture, &origin, "other");
    fixture.commit(&other, "b.txt", "theirs\n", "theirs");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    fixture.commit(&work, "c.txt", "mine\n", "mine");
    running.settled();
    let mine = fixture.git(&work, &["rev-parse", "HEAD"]);
    let parents = || {
        let line = fixture.git(&work, &["rev-list", "--parents", "-1", "HEAD"]);
        line.split_whitespace().count() - 1
    };
    running.host.settings.set(update::METHOD, "merge");
    running.command("git.pull", Vec::new()).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.pulled: "), "{told}");
    assert_eq!(parents(), 2);

    fixture.git(&work, &["reset", "-q", "--hard", &mine]);
    fixture.git(&work, &["config", "pull.rebase", "false"]);
    running.settled();
    running.host.settings.set(update::METHOD, "ask");
    running.host.take_log();
    running.command("git.pull", Vec::new()).unwrap();
    let shown = format!("show-list {} - center", update::METHODS);
    assert_eq!(running.host.take_log(), [shown]);
    let items = running.host.calls.pick_list_items(update::METHODS, None);
    let ways = wait(items.unwrap()).unwrap().into_iter();
    let ways: Vec<Vec<Argument>> = ways.map(|item| item.command.arguments).collect();
    let how = |how: &str| vec![Argument::new("how", how)];
    assert_eq!(ways, [how("configured"), how("merge"), how("rebase")]);
    running.command(update::UPDATE_BY, how("rebase")).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.pulled: "), "{told}");
    assert_eq!(parents(), 1);
    let subjects = fixture.git(&work, &["log", "-2", "--format=%s"]);
    assert_eq!(subjects, "mine\ntheirs");
}

/// GT-205: the program of the setting is started without a project; one that is not git, and one that is too old, are
/// refused with the reason.
#[test]
fn g56_gt205_the_path_to_git_is_tested() {
    let fixture = Fixture::new();
    let root = fixture.repository("path");
    let running = start_in(&fixture, &root, Start::default());
    let test = |path: String| {
        let processes = std::sync::Arc::new(running.processes.clone());
        wait(program::test(processes, path))
    };
    let git = |name: &str, says: &str| {
        let path = fixture.path(name);
        executable(&path, &format!("#!/bin/sh\necho '{says}'\n"));
        path.to_str().unwrap().to_owned()
    };
    let new = git("new-git", "git version 2.99.1");
    let found = test(new.clone()).unwrap();
    assert_eq!(
        (found.version.to_string(), found.path),
        ("2.99.1".into(), new)
    );
    let old = test(git("old-git", "git version 1.8.0")).unwrap_err();
    assert_eq!(old.message().key, "failures.too-old");
    let other = test(git("other", "hello")).unwrap_err();
    assert_eq!(other.message().key, "failures.no-git");
    assert!(test(String::new()).is_ok());
}
