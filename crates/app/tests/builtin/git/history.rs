//! What is done with a commit of the log (G8, docs/decisions/0197) on real repositories: Checkout Revision, a branch and a
//! tag at a commit, Push All up to Here in the window Push Commits, Rebase onto Selected Commit with its question and the way
//! back. The commit comes as the parameter `element`, as the log and its menu give it.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    history::{self, COMMIT_ACTIONS},
    push::{self, Destination, Order, Plan, rejected::UPDATE},
    tags::WITH_A_BRANCH,
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

pub fn element(name: &str) -> Vec<Argument> {
    vec![Argument::new("element", name)]
}

pub fn id(fixture: &Fixture, root: &Path, name: &str) -> String {
    fixture.git(root, &["rev-parse", name])
}

/// A repository of `main` with the commits "first", "second" and "third".
pub fn three(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("three");
    fixture.commit(&root, "b.txt", "b\n", "second");
    fixture.commit(&root, "c.txt", "c\n", "third");
    root
}

/// A clone of a bare repository with "first", and "second" and "third" that are not pushed.
pub fn ahead(fixture: &Fixture) -> (PathBuf, PathBuf) {
    let seed = fixture.repository("seed");
    let (origin, work) = (fixture.path("origin.git"), fixture.path("work"));
    let clone = |options: &[&str], from: &Path, to: &Path| {
        let paths = [from.to_str().unwrap(), to.to_str().unwrap()];
        fixture.git(
            &fixture.top,
            &[&["clone", "-q"][..], options, &paths].concat(),
        );
    };
    clone(&["--bare"], &seed, &origin);
    clone(&[], &origin, &work);
    fixture.commit(&work, "b.txt", "b\n", "second");
    fixture.commit(&work, "c.txt", "c\n", "third");
    (origin, work)
}

/// The questions and the fields the plugin asked for since the last call.
pub fn asked(running: &Running) -> Vec<String> {
    running.host.take_log()
}

/// G8, GT-89: the revision is checked out: HEAD on the commit and on no branch, the files as they were; a change that
/// would be lost stops it; without a commit the action says so, and so does a name that is no commit.
#[test]
fn g8_gt89_a_revision_is_checked_out() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let second = id(&fixture, &root, "HEAD~1");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(history::CHECKOUT, element(&second))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.checked-out-revision: HEAD is on the commit {} and on no branch. New Branch… keeps what you commit \
             from here",
            &second[..8]
        )
    );
    assert_eq!(fixture.head(&root), "HEAD");
    assert_eq!(id(&fixture, &root, "HEAD"), second);
    assert!(!root.join("c.txt").exists());

    let first = id(&fixture, &root, "main~2");
    write(&root.join("b.txt"), "mine\n");
    running.settled();
    running.command(history::CHECKOUT, element(&first)).unwrap();
    let told = running.the_told();
    // Smart Checkout takes the change along (G2).
    assert!(told.starts_with("git.checkout-refused: "), "{told}");
    assert_eq!(id(&fixture, &root, "HEAD"), second, "HEAD stays");

    for command in COMMIT_ACTIONS {
        for nothing in [Vec::new(), element("group:local")] {
            running.command(command, nothing).unwrap();
            assert_eq!(
                running.the_told(),
                "git.no-commit-selected: Select a commit in the log of the window Git first",
                "{command}"
            );
        }
    }
    assert!(asked(&running).is_empty());
}

/// G8, GT-90: New Branch asks for the name and makes the branch at the commit.
#[test]
fn g8_gt90_a_branch_from_a_commit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    let first = id(&fixture, &root, "HEAD~2");
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(history::NEW_BRANCH, element(&first))
        .unwrap();
    assert_eq!(asked(&running), ["ask-text git.new-branch-name \"\""]);
    let named = vec![
        Argument::new("text", "old"),
        Argument::new("from", first.as_str()),
    ];
    running.command("git.create-branch", named).unwrap();
    assert!(running.told().is_empty());
    assert_eq!(fixture.head(&root), "old");
    assert_eq!(id(&fixture, &root, "HEAD"), first);
}

/// G8, GT-91: New Tag asks for the name, asks again for one git does not take or that is taken, and makes the tag at the
/// commit, also where the configuration signs the tags; a tag without a commit is at HEAD.
#[test]
fn g8_gt91_a_tag_on_a_commit() {
    let fixture = Fixture::new();
    let root = three(&fixture);
    fixture.git(&root, &["config", "tag.gpgSign", "true"]);
    fixture.git(&root, &["tag", "--no-sign", "v1"]);
    let second = id(&fixture, &root, "HEAD~1");
    let running = start_in(&fixture, &root, Start::default());
    running.command(history::NEW_TAG, element(&second)).unwrap();
    assert_eq!(asked(&running), ["ask-text git.new-tag-name \"\""]);
    let named = |name: &str| {
        vec![
            Argument::new("text", name),
            Argument::new("commit", second.as_str()),
        ]
    };
    for (name, problem) in [
        (" ", "empty"),
        ("a b", "invalid"),
        ("-x", "invalid"),
        ("v1", "taken"),
    ] {
        running.command(history::CREATE_TAG, named(name)).unwrap();
        assert_eq!(
            asked(&running),
            [format!(
                "ask-text git.new-tag-name {name:?} error history.tag.{problem}"
            )]
        );
        assert!(running.told().is_empty());
    }
    running.command(history::CREATE_TAG, named(" v0 ")).unwrap();
    assert_eq!(
        running.the_told(),
        format!("git.tagged: Made the tag v0 at the commit {}", &second[..8])
    );
    assert_eq!(id(&fixture, &root, "refs/tags/v0"), second);
    let here = vec![Argument::new("text", "here")];
    running.command(history::CREATE_TAG, here).unwrap();
    assert!(running.the_told().starts_with("git.tagged: "));
    assert_eq!(
        id(&fixture, &root, "refs/tags/here"),
        id(&fixture, &root, "HEAD")
    );
}

fn up_to(branch: &str, commit: &str) -> Vec<Argument> {
    vec![
        Argument::new("branch", branch),
        Argument::new("commit", commit),
    ]
}

/// Push All up to Here: the key of the window that it opens.
fn window_of_the_push(running: &Running, commit: &str) -> Option<String> {
    asked(running);
    running
        .command(history::PUSH_UP_TO, element(commit))
        .unwrap();
    asked(running).into_iter().find_map(|line| {
        let key = line.strip_prefix("open-view git.push-window ")?;
        Some(key.strip_suffix(" with focus")?.to_owned())
    })
}

fn plan(running: &Running, key: &str) -> Result<Plan, String> {
    wait(push::source(&running.git).plan(key, None))
}

/// Push of the window.
fn send(running: &Running, plan: Plan) -> String {
    push::source(&running.git).push(Order {
        up_to: plan.up_to(),
        repository: plan.repository,
        branch: plan.branch,
        target: plan.goes.expect("a remote").target,
    });
    running.operated();
    running.told().join("\n")
}

/// G8, GT-96: Push All up to Here shows the window Push Commits with the part of the branch, and the commits after it stay
/// here, also when the tags go with a branch; pushed once more it has nothing to push.
#[test]
fn g8_gt96_the_branch_is_pushed_up_to_a_commit() {
    let fixture = Fixture::new();
    let (origin, work) = ahead(&fixture);
    let third = id(&fixture, &work, "HEAD");
    fixture.git(&work, &["tag", "-a", "-m", "One", "v1", "HEAD"]);
    fixture.commit(&work, "d.txt", "d\n", "fourth");
    fixture.git(&work, &["tag", "-a", "-m", "Two", "v2", "HEAD"]);
    let short = &third[..8];
    let running = start_in(&fixture, &work, Start::default());
    running.host.settings.set(WITH_A_BRANCH, "current");
    let key = window_of_the_push(&running, &third);
    assert_eq!(key, Some(format!("main..{third}")));
    // By any name that git knows.
    assert_eq!(window_of_the_push(&running, "HEAD~1"), key);
    let key = key.unwrap();
    let part = plan(&running, &key).unwrap();
    let subjects = part.commits.iter().map(|commit| commit.subject.as_str());
    assert_eq!(subjects.collect::<Vec<_>>(), ["third", "second"]);
    assert_eq!((part.stays, part.tip.to_string()), (Some(1), third.clone()));
    assert!(part.can_push());
    let told = send(&running, part);
    let pushed =
        format!("git.pushed-up-to: Pushed main up to {short} to origin/main. Commits pushed: 2");
    assert!(told.contains(&pushed), "{told}");
    assert_eq!(id(&fixture, &origin, "main"), third);
    assert_eq!(fixture.git(&origin, &["tag", "--list"]), "v1");

    let there = plan(&running, &key).unwrap();
    assert!(!there.can_push() && there.commits.is_empty());
    // An earlier one, which the server has with the ones after it: nothing is wrong with that.
    let first = id(&fixture, &work, "HEAD~3");
    let earlier = plan(&running, &format!("main..{first}")).unwrap();
    assert_eq!(earlier.goes.as_ref().unwrap().behind, 0);
    assert!(!earlier.can_push());
    assert_eq!(earlier.stays, Some(3));
}

/// G8, GT-96: a branch the server does not have is made there and becomes the upstream; the server that went another way
/// refuses, and no update is offered: it would make the commit another one.
#[test]
fn g8_gt96_a_new_branch_of_the_server_and_a_refusal() {
    let fixture = Fixture::new();
    let (origin, work) = ahead(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    let second = id(&fixture, &work, "HEAD~1");
    let short = &second[..8];
    let running = start_in(&fixture, &work, Start::default());
    let key = window_of_the_push(&running, &second).unwrap();
    let part = plan(&running, &key).unwrap();
    assert!(part.goes.as_ref().unwrap().is_new);
    assert_eq!(
        send(&running, part),
        format!("git.pushed-up-to-new: Pushed topic up to {short} to the new branch origin/topic")
    );
    assert_eq!(id(&fixture, &origin, "topic"), second);
    assert_eq!(
        fixture.git(&work, &["rev-parse", "--abbrev-ref", "topic@{upstream}"]),
        "origin/topic"
    );

    // Somebody else pushed to `main`.
    let other = fixture.path("other");
    let (from, to) = (origin.to_str().unwrap(), other.to_str().unwrap());
    fixture.git(&fixture.top, &["clone", "-q", from, to]);
    fixture.commit(&other, "o.txt", "o\n", "theirs");
    fixture.git(&other, &["push", "-q"]);
    fixture.git(&work, &["switch", "-q", "main"]);
    running.settled();
    running.host.settings.set(UPDATE, "rebase");
    let key = window_of_the_push(&running, &second).unwrap();
    let part = plan(&running, &key).unwrap();
    let before = id(&fixture, &work, "main");
    let told = send(&running, part);
    assert!(told.starts_with("git.failed.fetch-first: "), "{told}");
    assert_ne!(id(&fixture, &origin, "main"), second);
    assert_eq!(id(&fixture, &work, "main"), before, "nothing is rebased");
}

/// G8, GT-96: why there is no window: a commit of another branch, HEAD on no branch. A repository without a remote, and a
/// push that the configuration sends elsewhere, have it, and it sends nothing until the person names a branch there.
#[test]
fn g8_gt96_when_there_is_nothing_to_push_up_to() {
    let fixture = Fixture::new();
    let (_, work) = ahead(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic", "HEAD~2"]);
    fixture.commit(&work, "t.txt", "t\n", "of the topic");
    let of_the_topic = id(&fixture, &work, "HEAD");
    let short = &of_the_topic[..8];
    fixture.git(&work, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &work, Start::default());
    assert_eq!(window_of_the_push(&running, &of_the_topic), None);
    assert_eq!(
        running.the_told(),
        format!(
            "git.not-on-the-branch: {short} is not a commit of the current branch main, so nothing up to it can be \
             pushed"
        )
    );
    // The branch lost the commit while the window was open.
    let gone = plan(&running, &format!("main..{of_the_topic}"));
    assert_eq!(gone.unwrap_err(), "the commit is not on the branch");

    fixture.git(&work, &["switch", "-q", "topic"]);
    fixture.git(&work, &["config", "push.default", "nothing"]);
    running.settled();
    let key = window_of_the_push(&running, &of_the_topic).unwrap();
    let configured = plan(&running, &key).unwrap();
    assert!(configured.goes.as_ref().unwrap().target.as_configured);
    assert!(!configured.can_push());
    let to = Destination {
        remote: "origin".into(),
        branch: "topic".into(),
    };
    let named = wait(push::source(&running.git).plan(&key, Some(to))).unwrap();
    assert!(named.can_push());

    fixture.git(&work, &["switch", "-q", "--detach"]);
    running.settled();
    assert_eq!(window_of_the_push(&running, &of_the_topic), None);
    assert_eq!(
        running.the_told(),
        "git.no-branch-to-push: HEAD is not on a branch, so there is nothing to push. Create a branch first"
    );
    let alone = three(&fixture);
    let without = start_in(&fixture, &alone, Start::default());
    let key = window_of_the_push(&without, "HEAD").unwrap();
    assert_eq!(plan(&without, &key).unwrap().goes, None);
}

/// Two commits of `topic` from "first", and `main` two commits ahead of it.
fn two_branches(fixture: &Fixture) -> PathBuf {
    let root = three(fixture);
    fixture.git(&root, &["switch", "-q", "-c", "topic", "HEAD~2"]);
    fixture.commit(&root, "t.txt", "t\n", "one of the topic");
    fixture.commit(&root, "u.txt", "u\n", "two of the topic");
    root
}

/// G8, GT-98: Rebase onto Selected Commit asks with the commits that are made anew, puts them on the commit, and Undo
/// takes the branch back, with the changes that are not committed; a second Undo has nothing.
#[test]
fn g8_gt98_the_branch_is_rebased_onto_a_commit_and_goes_back() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let before = id(&fixture, &root, "topic");
    let second = id(&fixture, &root, "main~1");
    let short = &second[..8];
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(history::REBASE_ONTO, element(&second))
        .unwrap();
    assert_eq!(
        asked(&running),
        [format!(
            "confirm git.confirm-rebase-onto current=topic commit={short} count=2 pushed=0 -> \
             git.rebase-onto-confirmed branch=topic commit={second}"
        )]
    );
    assert_eq!(
        id(&fixture, &root, "topic"),
        before,
        "not before the answer"
    );
    running
        .confirmed(history::CONFIRM_REBASE_ONTO, up_to("topic", &second))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!("git.rebased-onto-commit: Rebased topic onto {short}")
    );
    assert_eq!(id(&fixture, &root, "topic~2"), second);
    assert!(root.join("b.txt").exists());

    write(&root.join("t.txt"), "mine\n");
    running.command(history::GO_BACK, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.went-back: topic is on {} again, as before",
            &before[..8]
        )
    );
    assert_eq!(id(&fixture, &root, "topic"), before);
    assert!(!root.join("b.txt").exists());
    let mine = std::fs::read_to_string(root.join("t.txt")).unwrap();
    assert_eq!(mine, "mine\n");
    running.command(history::GO_BACK, Vec::new()).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.nothing-to-go-back: There is nothing to undo")
    );
}

/// G8, GT-98: the question says how many of the commits are on the server; a branch that only moves forward is not
/// asked about, and one that has the commit has nothing to do.
#[test]
fn g8_gt98_what_the_question_of_the_rebase_says() {
    let fixture = Fixture::new();
    let (_, work) = ahead(&fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic", "HEAD~2"]);
    fixture.commit(&work, "t.txt", "t\n", "pushed");
    fixture.git(&work, &["push", "-q", "-u", "origin", "topic"]);
    fixture.commit(&work, "u.txt", "u\n", "only here");
    let (second, third) = (id(&fixture, &work, "main~1"), id(&fixture, &work, "main"));
    let running = start_in(&fixture, &work, Start::default());
    running
        .command(history::REBASE_ONTO, element(&second))
        .unwrap();
    assert_eq!(
        asked(&running),
        [format!(
            "confirm git.confirm-rebase-onto-pushed current=topic commit={} count=2 pushed=1 -> \
             git.rebase-onto-confirmed branch=topic commit={second}",
            &second[..8]
        )]
    );
    let first = id(&fixture, &work, "main~2");
    running
        .command(history::REBASE_ONTO, element(&first))
        .unwrap();
    assert_eq!(
        running.the_told(),
        format!(
            "git.rebase-onto-nothing: topic has the commit {} already: there is nothing to rebase",
            &first[..8]
        )
    );
    fixture.git(&work, &["switch", "-q", "-c", "behind", "main~1"]);
    running.settled();
    running
        .command(history::REBASE_ONTO, element(&third))
        .unwrap();
    assert!(asked(&running).is_empty(), "nothing is made anew");
    assert!(running.the_told().starts_with("git.rebased-onto-commit: "));
    assert_eq!(id(&fixture, &work, "behind"), third);

    fixture.git(&work, &["switch", "-q", "--detach"]);
    running.settled();
    running
        .command(history::REBASE_ONTO, element(&first))
        .unwrap();
    assert!(running.the_told().starts_with("git.no-current-branch: "));
}

/// G8, GT-98: an answer about another branch does nothing; a rebase that meets a conflict waits, as any does; Undo does
/// nothing to a branch that went on.
#[test]
fn g8_gt98_what_changed_meanwhile_is_left_alone() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let second = id(&fixture, &root, "main~1");
    let running = start_in(&fixture, &root, Start::default());
    let answer = |branch: &str, commit: &str| {
        running
            .confirmed(history::CONFIRM_REBASE_ONTO, up_to(branch, commit))
            .unwrap();
        running.the_told()
    };
    assert_eq!(
        answer("main", &second),
        "git.branch-moved: main has changed since, so nothing is done"
    );
    assert!(answer("topic", &second).starts_with("git.rebased-onto-commit: "));
    fixture.commit(&root, "v.txt", "v\n", "three of the topic");
    let tip = id(&fixture, &root, "topic");
    running.settled();
    running.command(history::GO_BACK, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.branch-moved: topic has changed since, so nothing is done"
    );
    assert_eq!(id(&fixture, &root, "topic"), tip);

    fixture.commit(&root, "c.txt", "mine\n", "the same file");
    running.settled();
    let third = id(&fixture, &root, "main");
    let told = answer("topic", &third);
    assert!(
        told.starts_with("git.failed.conflict-rebase: The rebase stopped with conflicts in c.txt"),
        "{told}"
    );
}

/// G8, SEC-2: in a project that is not trusted nothing of it runs git: it says so with the button to trust.
#[test]
fn g8_sec2_a_project_that_is_not_trusted() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let second = id(&fixture, &root, "main~1");
    let before = fixture.git(&root, &["for-each-ref"]);
    let start = Start {
        trusted: false,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, start);
    for command in COMMIT_ACTIONS {
        running.command(command, element(&second)).unwrap();
        let told = running.the_told();
        assert!(
            told.starts_with("git.failed.untrusted: "),
            "{command}: {told}"
        );
    }
    let tag = vec![Argument::new("text", "v1")];
    running.command(history::CREATE_TAG, tag).unwrap();
    assert!(running.the_told().starts_with("git.failed.untrusted: "));
    assert!(asked(&running).is_empty());
    assert_eq!(fixture.git(&root, &["for-each-ref"]), before);
    assert_eq!(fixture.head(&root), "topic");
}
