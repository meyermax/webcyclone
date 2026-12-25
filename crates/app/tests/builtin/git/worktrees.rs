//! The working trees (G26, docs/decisions/0195) on real repositories: New Worktree… with the files that git does not track
//! and the script, the deletion, and a branch that another tree has.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{branch_actions, worktrees};
use webcyclone_core::{api::commands::Argument, testing::eventually};

use super::{
    branching::start_in,
    network::{clone, reference, server},
    support::{Fixture, Running, Start, write},
};

fn given(pairs: &[(&str, &str)]) -> Vec<Argument> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| Argument::new(*name, *value))
        .collect()
}

fn run(running: &Running, command: &str, pairs: &[(&str, &str)]) -> Vec<String> {
    running.command(command, given(pairs)).unwrap();
    running.host.take_log()
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// Waits for the project that opens, which another task does.
fn opened(running: &Running, directory: &Path) {
    let wanted = format!("open-directory {}", text(directory));
    let seen = std::cell::RefCell::new(Vec::new());
    eventually(|| {
        seen.borrow_mut().extend(running.host.take_log());
        seen.borrow().contains(&wanted)
    });
}

/// G26, GT-176, GT-177: the field of the branch, then the one of the directory beside the project; the new tree has the
/// `.env` files that git does not track, but none of a package, it opens, and the script runs in it.
#[test]
fn g26_gt177_a_new_tree_has_what_the_project_needs() {
    let fixture = Fixture::new();
    let root = fixture.repository("shop");
    write(&root.join(".gitignore"), ".env*\nnode_modules\n*.log\n");
    fixture.commit(&root, "a.txt", "a\n", "one");
    fixture.git(&root, &["add", ".gitignore"]);
    fixture.commit(&root, "a.txt", "b\n", "two");
    write(&root.join(".env"), "KEY=1\n");
    write(&root.join("packages/web/.env.local"), "KEY=2\n");
    write(&root.join("node_modules/x/.env"), "no\n");
    write(&root.join("own.log"), "log\n");
    let running = start_in(&fixture, &root, Start::default());
    let asked = run(&running, worktrees::NEW, &[]);
    assert_eq!(asked, ["ask-text git.worktree-branch \"\""]);
    let asked = run(&running, worktrees::NAMED, &[("text", "main")]);
    let taken = "ask-text git.worktree-branch \"main\" error worktrees.is-taken";
    assert_eq!(asked, [taken]);
    let asked = run(&running, worktrees::NAMED, &[("text", "feature/x")]);
    let directory = fixture.path("shop.worktrees/feature-x");
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].starts_with("ask-text git.worktree-directory")
            && asked[0].contains("shop.worktrees/feature-x"),
        "{asked:?}"
    );

    running
        .host
        .settings
        .set(worktrees::SETUP, "cat .env > done.txt");
    let place = text(&directory);
    let make = [
        ("text", place.as_str()),
        ("branch", "feature/x"),
        ("from", "HEAD"),
    ];
    running.command(worktrees::MAKE, given(&make)).unwrap();
    opened(&running, &directory);
    assert_eq!(fixture.head(&directory), "feature/x");
    let read = |name: &str| std::fs::read_to_string(directory.join(name)).ok();
    assert_eq!(read(".env").as_deref(), Some("KEY=1\n"));
    assert_eq!(read("packages/web/.env.local").as_deref(), Some("KEY=2\n"));
    assert_eq!(read("node_modules/x/.env"), None);
    assert_eq!(read("own.log"), None);
    eventually(|| read("done.txt").as_deref() == Some("KEY=1\n"));
    let made = "git.worktree-made: Made the worktree";
    let ready = "git.worktree-ready: The worktree";
    let told = std::cell::RefCell::new(Vec::new());
    eventually(|| {
        told.borrow_mut().extend(running.told());
        told.borrow()
            .iter()
            .any(|told: &String| told.starts_with(ready))
    });
    let told = told.into_inner();
    let made = told.iter().find(|told| told.starts_with(made)).unwrap();
    assert!(made.ends_with("does not track: 2"), "{made}");

    // `.worktreeinclude` says which files instead.
    write(&root.join(".worktreeinclude"), "*.log\n");
    running.host.settings.set(worktrees::SETUP, "");
    let second = fixture.path("second");
    let place = text(&second);
    let make = [
        ("text", place.as_str()),
        ("branch", "second"),
        ("from", "HEAD"),
    ];
    running.command(worktrees::MAKE, given(&make)).unwrap();
    opened(&running, &second);
    assert!(second.join("own.log").exists() && !second.join(".env").exists());
    running.told();

    // A directory that is there is asked about again.
    write(&fixture.path("full/x"), "x");
    let full = text(&fixture.path("full"));
    let make = [
        ("text", full.as_str()),
        ("branch", "third"),
        ("from", "HEAD"),
    ];
    let asked = run(&running, worktrees::MAKE, &make);
    assert!(asked[0].ends_with("error worktrees.is-there"), "{asked:?}");
    let make = [("text", "third"), ("branch", "third"), ("from", "HEAD")];
    let asked = run(&running, worktrees::MAKE, &make);
    assert!(
        asked[0].ends_with("error worktrees.not-absolute"),
        "{asked:?}"
    );
}

/// `work` and its tree `other` on the branch `topic`, which follows the one of the server.
fn two_trees(fixture: &Fixture) -> (PathBuf, PathBuf, PathBuf) {
    let (origin, work) = server(fixture);
    fixture.git(&work, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&work, "t.txt", "1\n", "of topic");
    fixture.git(&work, &["push", "-q", "-u", "origin", "topic"]);
    fixture.git(&work, &["switch", "-q", "main"]);
    let other = fixture.path("other tree");
    fixture.git(&work, &["worktree", "add", "-q", &text(&other), "topic"]);
    (origin, work, other)
}

/// G26, GT-175: the list, the lock, and the deletion, which asks and names the files with changes; the branch stays and may
/// go after it.
#[test]
fn g26_gt175_a_tree_is_deleted_after_a_question() {
    let fixture = Fixture::new();
    let (_, work, other) = two_trees(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let place = text(&other);
    let path = [("path", place.as_str())];
    let trees = running.list(worktrees::TREES, None);
    assert_eq!(trees.len(), 3, "{trees:?}");
    assert!(
        trees[2].contains("topic") && trees[2].ends_with("git.worktree-actions"),
        "{trees:?}"
    );
    let actions = || running.list(worktrees::TREE_ACTIONS, Some(&place));
    assert!(actions()[1].ends_with("git.lock-worktree"));
    run(&running, worktrees::LOCK, &path);
    running.told();
    assert!(actions()[1].ends_with("git.unlock-worktree"));
    run(&running, worktrees::UNLOCK, &path);
    running.told();

    write(&other.join("t.txt"), "changed\n");
    let asked = run(&running, worktrees::DELETE, &path);
    let question = asked.join("\n");
    assert!(
        question.contains(worktrees::CONFIRM) && question.contains("count=1 files=t.txt"),
        "{question}"
    );
    assert!(other.exists());
    let answer = [("path", place.as_str()), ("branch", "refs/heads/topic")];
    running
        .confirmed(worktrees::CONFIRM, given(&answer))
        .unwrap();
    assert!(running.the_told().starts_with("git.worktree-deleted:"));
    assert!(!other.exists());
    assert!(reference(&fixture, &work, "refs/heads/topic").is_some());
    run(&running, worktrees::DELETE_BRANCH, &[]);
    running.told();
    assert_eq!(reference(&fixture, &work, "refs/heads/topic"), None);

    // A tree whose directory is gone is forgotten.
    let lost = fixture.path("lost");
    fixture.git(
        &work,
        &["worktree", "add", "-q", "-b", "lost", &text(&lost)],
    );
    std::fs::remove_dir_all(&lost).unwrap();
    let trees = running.list(worktrees::TREES, None);
    assert!(
        trees.iter().any(|tree| tree.ends_with(worktrees::PRUNE)),
        "{trees:?}"
    );
    run(&running, worktrees::PRUNE, &[]);
    assert!(running.the_told().starts_with("git.worktrees-pruned:"));
    assert_eq!(running.list(worktrees::TREES, None).len(), 2);
}

/// G26, GT-178: a branch that another tree has: the buttons of the refusal open that tree or check the branch out all the
/// same, and Update moves the branch in its tree, with the files.
#[test]
fn g26_gt178_a_branch_that_another_tree_has() {
    let fixture = Fixture::new();
    let (origin, work, other) = two_trees(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    run(&running, worktrees::OPEN_TAKEN, &[]);
    assert!(running.the_told().starts_with("git.no-taken-branch:"));

    let theirs = clone(&fixture, &origin, "theirs");
    fixture.git(&theirs, &["switch", "-q", "topic"]);
    fixture.commit(&theirs, "t.txt", "2\n", "newer");
    fixture.git(&theirs, &["push", "-q", "origin", "topic"]);
    let topic = [("element", "refs/heads/topic")];
    run(&running, branch_actions::UPDATE, &topic);
    let told = running.the_told();
    assert!(told.starts_with("git.branch-updated:"), "{told}");
    let moved = std::fs::read_to_string(other.join("t.txt")).unwrap();
    assert_eq!(moved, "2\n");

    run(&running, branch_actions::CHECKOUT, &topic);
    let told = running.the_told();
    assert!(told.starts_with("git.failed.branch-in-worktree:"), "{told}");
    running.command(worktrees::OPEN_TAKEN, Vec::new()).unwrap();
    opened(&running, &other);
    run(&running, worktrees::CHECKOUT_ANYWAY, &[]);
    assert!(running.told().is_empty());
    assert_eq!(fixture.head(&work), "topic");
}
