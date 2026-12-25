//! Manage Remotes…, Create Git Repository and Get the Whole History (G50, docs/decisions/0199) on real repositories; the
//! remotes are directories.

use std::path::Path;

use webcyclone_builtin_git::remotes::{
    ACTIONS, ADD_ADDRESS, ADD_NAME, CONFIRM_REMOVE, CREATE_REPOSITORY, EDIT, MANAGE, REMOTES,
    REMOVE, RENAME, RENAME_TO, SET_ADDRESS, UNSHALLOW,
};
use webcyclone_core::{
    api::{commands::Argument, texts::Label},
    testing::wait,
};

use super::{
    branching::start_in,
    network::{reference, server},
    support::{Fixture, Running, Start, write},
};

fn typed(text: &str, remote: &str) -> Vec<Argument> {
    vec![Argument::new("text", text), Argument::new("remote", remote)]
}

fn row(remote: &str) -> Vec<Argument> {
    vec![Argument::new("element", format!("remote:{remote}"))]
}

/// The rows of the list of the remotes: `name — address -> command`.
fn rows(running: &Running) -> Vec<String> {
    let items = running.host.calls.pick_list_items(REMOTES, None).unwrap();
    let items = wait(items).unwrap().into_iter();
    let rows = items.filter_map(|item| match item.label {
        Label::Data(name) => {
            assert_eq!(item.command.command, ACTIONS);
            Some(format!("{name} — {}", item.detail.unwrap_or_default()))
        }
        Label::Message(_) => None,
    });
    rows.collect()
}

fn remotes(fixture: &Fixture, work: &Path) -> String {
    fixture.git(work, &["remote", "-v"])
}

/// GT-169: a remote is added by its name and its address; what git does not take is asked for again with the reason.
#[test]
fn g50_gt169_a_remote_is_added() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    let origin = origin.to_str().unwrap();
    let running = start_in(&fixture, &work, Start::default());
    assert_eq!(rows(&running), [format!("origin — {origin}")]);
    let asked = |command: &str, args: Vec<Argument>| {
        running.host.take_log();
        running.command(command, args).unwrap();
        running.host.take_log()
    };
    assert_eq!(
        asked(MANAGE, vec![]),
        ["show-list git.remotes - center".to_owned()]
    );
    let name = |text: &str| asked(ADD_NAME, vec![Argument::new("text", text)]);
    assert_eq!(
        name("origin"),
        ["ask-text git.remote-name \"origin\" error remotes.errors.taken"]
    );
    assert_eq!(name(" fork "), ["ask-text git.remote-address \"\""]);
    assert_eq!(
        asked(ADD_ADDRESS, typed("  ", "fork")),
        ["ask-text git.remote-address \"\" error remotes.errors.no-address"]
    );
    assert_eq!(asked(ADD_ADDRESS, typed(origin, "fork")), [""; 0]);
    assert_eq!(
        running.the_told(),
        "git.remote-added: Added the remote fork. Its branches come with Fetch"
    );
    assert_eq!(
        rows(&running),
        [format!("fork — {origin}"), format!("origin — {origin}")]
    );
    // It came meanwhile: the name is asked for again and nothing is overwritten.
    assert_eq!(
        asked(ADD_ADDRESS, typed("/elsewhere", "fork")),
        ["ask-text git.remote-name \"fork\" error remotes.errors.taken"]
    );
    running.command("git.fetch", vec![]).unwrap();
    assert!(reference(&fixture, &work, "refs/remotes/fork/main").is_some());
}

/// GT-169, GT-72: another address, another name and Remove, which is asked about, from the list and from the row of the
/// tree; a password in the address is not shown and stays.
#[test]
fn g50_gt72_a_remote_is_changed_and_removed() {
    let fixture = Fixture::new();
    let (_, work) = server(&fixture);
    let secret = "https://me:token@git.invalid/a/b.git";
    fixture.git(&work, &["remote", "add", "other", secret]);
    let running = start_in(&fixture, &work, Start::default());
    let asked = |command: &str, args: Vec<Argument>| {
        running.host.take_log();
        running.command(command, args).unwrap();
        running.host.take_log()
    };
    let shown = "https://***@git.invalid/a/b.git";
    assert_eq!(rows(&running)[1], format!("other — {shown}"));
    assert_eq!(
        asked(EDIT, row("other")),
        [format!("ask-text git.remote-new-address {shown:?}")]
    );
    let address = || fixture.git(&work, &["config", "remote.other.url"]);
    asked(SET_ADDRESS, typed(shown, "other"));
    assert_eq!(address(), secret);
    assert_eq!(running.told(), [""; 0], "nothing is changed");
    asked(
        SET_ADDRESS,
        typed("https://***@git.invalid/a/c.git", "other"),
    );
    assert_eq!(address(), "https://me:token@git.invalid/a/c.git");
    assert_eq!(
        running.the_told(),
        "git.remote-changed: The address of other is https://***@git.invalid/a/c.git now"
    );

    assert_eq!(
        asked(RENAME, row("origin")),
        ["ask-text git.remote-new-name \"origin\""]
    );
    assert_eq!(
        asked(RENAME_TO, typed("other", "origin")),
        ["ask-text git.remote-new-name \"other\" error remotes.errors.taken"]
    );
    asked(RENAME_TO, typed("up", "origin"));
    assert_eq!(
        running.the_told(),
        "git.remote-renamed: The remote origin is up now"
    );
    assert!(reference(&fixture, &work, "refs/remotes/up/main").is_some());
    assert_eq!(
        fixture.git(&work, &["config", "branch.main.remote"]),
        "up",
        "the upstream follows"
    );

    let before = remotes(&fixture, &work);
    let question = asked(REMOVE, row("up"));
    assert!(
        question[0].ends_with("-> git.remote-remove-confirmed remote=up"),
        "{question:?}"
    );
    assert_eq!(remotes(&fixture, &work), before, "asked first");
    running
        .confirmed(CONFIRM_REMOVE, vec![Argument::new("remote", "up")])
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.remote-removed: Removed the remote up"
    );
    assert_eq!(rows(&running).len(), 1);
    asked(EDIT, row("up"));
    assert_eq!(
        running.the_told(),
        "git.remote-gone: There is no remote up any more"
    );
}

/// GT-172: a project without a repository gets one, which the plugin sees at once; a project in a repository does not.
#[test]
fn g50_gt172_a_repository_is_created() {
    let fixture = Fixture::new();
    let root = fixture.path("new");
    write(&root.join("a.txt"), "a\n");
    let running = start_in(&fixture, &root, Start::default());
    assert_eq!(running.branch_item(), None);
    running.command(MANAGE, vec![]).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.no-repository-remotes: "), "{told}");
    running.command(CREATE_REPOSITORY, vec![]).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.repository-created: "), "{told}");
    assert!(root.join(".git/HEAD").is_file());
    assert!(running.git.location().is_some());
    running.statuses_become(&["a.txt untracked"]);
    let head = fixture.git(&root, &["symbolic-ref", "HEAD"]);
    running.command(CREATE_REPOSITORY, vec![]).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.already-a-repository: "), "{told}");
    assert_eq!(fixture.git(&root, &["symbolic-ref", "HEAD"]), head);
}

/// SEC-2: a project that is not trusted gets no repository and no remote.
#[test]
fn g50_sec2_nothing_is_written_without_trust() {
    let fixture = Fixture::new();
    let root = fixture.path("new");
    write(&root.join("a.txt"), "a\n");
    let start = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, start);
    running.command(CREATE_REPOSITORY, vec![]).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.failed.untrusted: "), "{told}");
    assert!(!root.join(".git").exists());

    let (_, work) = server(&fixture);
    let start = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &work, start);
    let before = remotes(&fixture, &work);
    running.command(ADD_ADDRESS, typed("/a", "fork")).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.failed.untrusted: "), "{told}");
    assert_eq!(remotes(&fixture, &work), before);
}

/// GT-171: a clone with a part of the history is told about when it opens, and the rest comes with one command.
#[test]
fn g50_gt171_the_whole_history_comes() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.commit(&work, "a.txt", "2\n", "two");
    fixture.commit(&work, "a.txt", "3\n", "three");
    fixture.git(&work, &["push", "-q", "origin", "main"]);
    let short = fixture.path("short");
    // By the protocol of files: a clone of a path takes everything.
    let address = format!("file://{}", origin.display());
    let to = short.to_str().unwrap();
    fixture.git(&fixture.top, &["clone", "-q", "--depth", "1", &address, to]);
    let commits = || fixture.git(&short, &["rev-list", "--count", "HEAD"]);
    assert_eq!(commits(), "1");
    let running = start_in(&fixture, &short, Start::default());
    let told = running.the_told();
    assert!(told.starts_with("git.shallow: "), "{told}");
    running.command(UNSHALLOW, vec![]).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.unshallowed: "), "{told}");
    assert_eq!(
        commits(),
        fixture.git(&work, &["rev-list", "--count", "HEAD"])
    );
    running.command(UNSHALLOW, vec![]).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.not-shallow: "), "{told}");
}
