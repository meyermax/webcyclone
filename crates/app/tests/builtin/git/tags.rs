//! Tags (G46, docs/decisions/0195) on real repositories: New Tag… with its three fields, a tag that moves, the push, the
//! deletion here and on a server with the way back, and the tags that go with a branch.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{branch_actions, tags};
use webcyclone_core::{api::commands::Argument, testing::eventually};

use super::{
    branching::start_in,
    commit::{commit, start_on},
    network::{clone, reference, server},
    support::{Fixture, Running, Start, write},
};

fn given(pairs: &[(&str, &str)]) -> Vec<Argument> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| Argument::new(*name, *value))
        .collect()
}

fn run(running: &Running, command: &str, pairs: &[(&str, &str)]) {
    running.command(command, given(pairs)).unwrap();
}

/// What the plugin asked or showed since the last time.
fn asked(running: &Running) -> String {
    running.host.take_log().join("\n")
}

fn kind(fixture: &Fixture, root: &Path, tag: &str) -> String {
    fixture.git(root, &["cat-file", "-t", &format!("refs/tags/{tag}")])
}

/// `work` with the remote `origin` and a tag `v1` with a message, which only `work` has.
fn tagged(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let (origin, work) = server(fixture);
    fixture.git(&work, &["tag", "-a", "-m", "The first", "v1"]);
    (origin, work)
}

/// G46, GT-119: New Tag… asks for the name, the commit and the message; what git would not take is asked again; without a
/// message the tag is only a name.
#[test]
fn g46_gt119_a_new_tag_with_a_message() {
    let fixture = Fixture::new();
    let root = fixture.repository("tags");
    let first = fixture.git(&root, &["rev-parse", "HEAD"]);
    fixture.commit(&root, "b.txt", "b\n", "second");
    let running = start_in(&fixture, &root, Start::default());
    let field = |command: &str, pairs: &[(&str, &str)]| {
        run(&running, command, pairs);
        asked(&running)
    };
    assert_eq!(field(tags::NEW, &[]), "ask-text git.tag-name \"\"");
    let named = [("text", "release 1"), ("commit", "HEAD")];
    assert_eq!(
        field(tags::NAMED, &named),
        "ask-text git.tag-name \"release-1\" error tags.cleaned"
    );
    let named = [("text", " v1 "), ("commit", "HEAD")];
    assert_eq!(
        field(tags::NAMED, &named),
        "ask-text git.tag-commit \"HEAD\""
    );
    assert_eq!(
        field(tags::AT, &[("text", "nowhere"), ("tag", "v1")]),
        "ask-text git.tag-commit \"nowhere\" error tags.no-commit"
    );
    assert_eq!(
        field(tags::AT, &[("text", "HEAD~1"), ("tag", "v1")]),
        "ask-text git.tag-message \"\""
    );

    let message = "# The first of them";
    let v1 = [("text", message), ("tag", "v1"), ("commit", first.as_str())];
    run(&running, tags::MAKE, &v1);
    let told = format!("git.tagged: Made the tag v1 at the commit {}", &first[..8]);
    assert_eq!(running.the_told(), told);
    assert_eq!(kind(&fixture, &root, "v1"), "tag");
    assert_eq!(fixture.git(&root, &["rev-parse", "v1^{commit}"]), first);
    let kept = fixture.git(&root, &["tag", "-l", "--format=%(contents)", "v1"]);
    assert_eq!(kept.trim(), message);
    run(&running, tags::MAKE, &[("text", " "), ("tag", "light")]);
    running.told();
    assert_eq!(kind(&fixture, &root, "light"), "commit");
    assert_eq!(
        reference(&fixture, &root, "refs/tags/light"),
        reference(&fixture, &root, "HEAD")
    );
}

/// G46, GT-119: a name that is there moves after a question that says where the tag is, and Restore puts it back, with its
/// message; an answer about a tag that is another one by now does nothing.
#[test]
fn g46_gt119_a_tag_moves_after_a_question() {
    let fixture = Fixture::new();
    let root = fixture.repository("move");
    fixture.git(&root, &["tag", "-a", "-m", "The first", "v1"]);
    let was = reference(&fixture, &root, "refs/tags/v1").unwrap();
    fixture.commit(&root, "b.txt", "b\n", "second");
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let running = start_in(&fixture, &root, Start::default());
    run(&running, tags::MAKE, &[("text", ""), ("tag", "v1")]);
    let log = asked(&running);
    let to = format!("to={} second", &head[..8]);
    assert!(
        log.contains(tags::CONFIRM_MOVE) && log.contains(&to),
        "{log}"
    );
    assert_eq!(
        reference(&fixture, &root, "refs/tags/v1").as_ref(),
        Some(&was)
    );
    let agree = |seen: &str| {
        let answer = [
            ("tag", "v1"),
            ("commit", head.as_str()),
            ("message", ""),
            ("seen", seen),
        ];
        running
            .confirmed(tags::CONFIRM_MOVE, given(&answer))
            .unwrap();
    };
    agree(&head);
    assert!(running.the_told().starts_with("git.tag-changed:"));
    assert_eq!(
        reference(&fixture, &root, "refs/tags/v1").as_ref(),
        Some(&was)
    );
    agree(&was);
    assert!(
        running
            .the_told()
            .starts_with("git.tag-moved: Moved the tag v1 to")
    );
    assert_eq!(reference(&fixture, &root, "refs/tags/v1"), Some(head));

    run(&running, tags::RESTORE, &[]);
    assert_eq!(running.the_told(), "git.tag-restored: Restored the tag v1");
    assert_eq!(reference(&fixture, &root, "refs/tags/v1"), Some(was));
    run(&running, tags::RESTORE, &[]);
    assert!(running.the_told().starts_with("git.no-deleted-tag:"));
}

/// G46, GT-117, GT-118: a tag goes to the server from its menu; another one of that name there stays; it is deleted here at
/// once and on the server after a question, and comes back to both.
#[test]
fn g46_gt117_gt118_a_tag_of_the_server() {
    let fixture = Fixture::new();
    let (origin, work) = tagged(&fixture);
    let v1 = "refs/tags/v1";
    let running = start_in(&fixture, &work, Start::default());
    let was = reference(&fixture, &work, v1);
    let in_the_tree = |command: &str| run(&running, command, &[("element", v1)]);
    in_the_tree(branch_actions::PUSH_TAG);
    assert_eq!(
        running.the_told(),
        "git.tag-pushed: Pushed the tag v1 to origin"
    );
    assert_eq!(reference(&fixture, &origin, v1), was);
    in_the_tree(branch_actions::PUSH_TAG);
    assert!(running.the_told().starts_with("git.tag-is-there:"));

    in_the_tree(branch_actions::DELETE);
    assert_eq!(
        running.the_told(),
        "git.tag-deleted-here: Deleted the tag v1"
    );
    assert_eq!(reference(&fixture, &work, v1), None);
    run(&running, tags::RESTORE, &[]);
    running.told();
    assert_eq!(reference(&fixture, &work, v1), was);
    run(&running, "git.delete-branch", &[("branch", v1)]);
    running.told();
    assert!(asked(&running).is_empty());

    run(&running, tags::DELETE_THERE_LAST, &[]);
    let log = asked(&running);
    let question = "tag=v1 remote=origin";
    assert!(
        log.contains(tags::CONFIRM_THERE) && log.contains(question),
        "{log}"
    );
    assert_eq!(
        reference(&fixture, &origin, v1),
        was,
        "not before the answer"
    );
    let yes = || {
        let answer = given(&[("tag", "v1"), ("remote", "origin")]);
        running.confirmed(tags::CONFIRM_THERE, answer).unwrap();
    };
    yes();
    assert_eq!(
        running.the_told(),
        "git.tag-deleted-there: Deleted the tag v1 on origin"
    );
    assert_eq!(reference(&fixture, &origin, v1), None);
    run(&running, tags::RESTORE_THERE, &[]);
    assert_eq!(running.the_told(), "git.tag-restored: Restored the tag v1");
    assert_eq!(reference(&fixture, &origin, v1), was);
    yes();
    running.told();
    yes();
    assert!(running.the_told().starts_with("git.tag-not-there:"));

    // Somebody else has another tag of the name there.
    let other = clone(&fixture, &origin, "other");
    fixture.commit(&other, "o.txt", "o\n", "of others");
    fixture.git(&other, &["tag", "v1"]);
    fixture.git(&other, &["push", "-q", "origin", "v1"]);
    let theirs = reference(&fixture, &origin, v1);
    run(&running, tags::RESTORE, &[]);
    running.told();
    in_the_tree(branch_actions::PUSH_TAG);
    let told = running.the_told();
    assert!(
        told.starts_with("git.tag-differs: origin has another tag v1"),
        "{told}"
    );
    assert_eq!(reference(&fixture, &origin, v1), theirs);
    // Its object is only on the server; it comes back all the same.
    yes();
    running.told();
    assert_eq!(reference(&fixture, &origin, v1), None);
    run(&running, tags::RESTORE_THERE, &[]);
    running.told();
    assert_eq!(reference(&fixture, &origin, v1), theirs);
}

/// G46: with two remotes a list asks which one.
#[test]
fn g46_a_list_asks_which_server() {
    let fixture = Fixture::new();
    let (origin, work) = tagged(&fixture);
    let second = fixture.path("second.git");
    let (from, to) = (origin.to_str().unwrap(), second.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", "--bare", from, to]);
    fixture.git(&work, &["remote", "add", "second", to]);
    let running = start_in(&fixture, &work, Start::default());
    run(
        &running,
        branch_actions::PUSH_TAG,
        &[("element", "refs/tags/v1")],
    );
    let log = asked(&running);
    let context = "git.push-tag v1";
    assert!(
        log.contains(tags::REMOTES) && log.contains(context),
        "{log}"
    );
    assert_eq!(
        running.list(tags::REMOTES, Some(context)),
        ["origin -> git.push-tag", "second -> git.push-tag"]
    );
    run(&running, tags::PUSH, &[("tag", "v1"), ("remote", "second")]);
    running.told();
    assert!(reference(&fixture, &second, "refs/tags/v1").is_some());
    assert_eq!(reference(&fixture, &origin, "refs/tags/v1"), None);
}

/// GT-117: the tags that go with a branch, as the setting says; what goes wrong with them is told apart from the push.
#[test]
fn g46_gt117_the_tags_that_go_with_a_branch() {
    let fixture = Fixture::new();
    let (origin, work) = tagged(&fixture);
    fixture.git(&work, &["tag", "light"]);
    let running = start_in(&fixture, &work, Start::default());
    let there = || fixture.git(&origin, &["tag"]).replace('\n', " ");
    let push = |way: &str, text: &str| {
        running.host.settings.set(tags::WITH_A_BRANCH, way);
        fixture.commit(&work, "w.txt", text, "more");
        running.settled();
        run(&running, "git.push-now", &[]);
        let mut told = running.told();
        told.sort();
        told
    };
    let pushed = "git.pushed: Pushed main to origin/main. Commits pushed: 1";
    assert_eq!(push("none", "1\n"), [pushed]);
    assert_eq!(there(), "");
    let one = "git.tags-pushed: Pushed tags to origin: 1";
    assert_eq!(push("current", "2\n"), [pushed, one]);
    assert_eq!(there(), "v1");
    assert_eq!(push("all", "3\n"), [pushed, one]);
    assert_eq!(there(), "light v1");
    assert_eq!(push("all", "4\n"), [pushed], "nothing new");

    fixture.git(&work, &["tag", "-f", "light"]);
    let told = push("all", "5\n");
    assert_eq!(told[0], pushed);
    assert!(
        told[1].starts_with("git.tags-not-pushed: The branch is on origin"),
        "{told:?}"
    );
}

/// GT-117, G51: a push of several repositories sends the tags of each.
#[test]
fn g46_gt117_the_tags_of_every_pushed_repository() {
    let fixture = Fixture::new();
    let (origin, work) = tagged(&fixture);
    let second = fixture.path("library.git");
    let (from, to) = (origin.to_str().unwrap(), second.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", "--bare", from, to]);
    let library = clone(&fixture, &second, "work/library");
    fixture.git(&library, &["tag", "-a", "-m", "Of the library", "v2"]);
    let running = start_on(&fixture, &work);
    running.settled();
    running.host.settings.set(tags::WITH_A_BRANCH, "current");
    for root in [&work, &library] {
        write(&root.join("a.txt"), "changed\n");
    }
    eventually(|| running.git.commit().lock().elsewhere().len() == 1);
    running.settled();
    run(&running, "git.include-all-in-commit", &[]);
    commit(&running, "Everywhere", "git.commit-and-push");
    running.operated();
    assert!(reference(&fixture, &origin, "refs/tags/v1").is_some());
    assert!(reference(&fixture, &second, "refs/tags/v2").is_some());
}
