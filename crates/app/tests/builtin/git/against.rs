//! A file and a folder against a branch, a tag and an earlier version, a file taken from a branch, the files that differ
//! between two branches (G34, docs/decisions/0195), on a real repository.

use std::path::PathBuf;

use webcyclone_builtin_git::{against, history::compare::COMPARED_FILES};
use webcyclone_core::api::commands::Argument;

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

const SIDE: &str = "refs/heads/side";

/// `side` has another `src/b.txt` than `main`, and a file of its own.
fn two_branches(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("against");
    fixture.commit(&root, "src/b.txt", "1\n", "b is new");
    fixture.commit(&root, "src/b.txt", "2\n", "b is other");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "src/b.txt", "side\n", "b of side");
    fixture.commit(&root, "src/c.txt", "c\n", "c of side");
    fixture.git(&root, &["switch", "-q", "main"]);
    root
}

fn run(running: &Running, command: &str, arguments: &[(&str, &str)]) -> Vec<String> {
    let arguments = arguments
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    running.command(command, arguments.collect()).unwrap();
    running.host.take_log()
}

/// G34, GT-124, GT-125: the versions of a file are the commits that changed it; a version, a branch or a tag opens the
/// difference with the working file, and a folder the list of its files that differ.
#[test]
fn g34_gt125_a_file_and_a_folder_against_a_branch() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    fixture.git(&root, &["tag", "v1"]);
    let running = start_in(&fixture, &root, Start::default());
    let file = [("path", "src/b.txt")];
    assert_eq!(
        run(&running, against::WITH_REVISION, &file),
        ["show-list git.revisions-of-file src/b.txt center"]
    );
    assert_eq!(
        running.list(against::REVISIONS, Some("src/b.txt")),
        [
            "b is other -> git.compare-file-against",
            "b is new -> git.compare-file-against",
        ]
    );
    assert_eq!(
        run(&running, against::WITH_BRANCH, &file),
        ["show-list git.branches-for-file git.compare-file-against src/b.txt center"]
    );
    let refs = running.list(against::REFS, Some("git.compare-file-against src/b.txt"));
    let expected = ["[Local] main", "[Local] side", "[Tags] v1"];
    assert_eq!(
        refs,
        expected.map(|name| format!("{name} -> git.compare-file-against"))
    );

    let side = fixture.git(&root, &["rev-parse", "side"]);
    let against_side = |path| [("path", path), ("revision", SIDE)];
    let opened = run(&running, against::AGAINST, &against_side("src/b.txt"));
    assert_eq!(opened.len(), 1, "{opened:?}");
    assert!(
        opened[0].starts_with("open-view git.diff") && opened[0].contains(&side),
        "{opened:?}"
    );
    assert_eq!(
        run(&running, against::AGAINST, &against_side("src")),
        [format!(
            "show-list git.folder-differences {side} src center"
        )]
    );
    write(&root.join("a.txt"), "not in the folder\n");
    assert_eq!(
        running.list(against::FOLDER, Some(&format!("{side} src"))),
        [
            "[Modified] src/b.txt -> git.branch-file-diff",
            "[Deleted] src/c.txt -> git.branch-file-diff",
        ]
    );
    let opened = run(&running, against::CURRENT, &file);
    assert!(opened[0].starts_with("open-view git.diff"), "{opened:?}");
}

/// G34, GT-16: a file is taken from a branch, after a question when the working file has something of its own; one that
/// the branch has not is told.
#[test]
fn g34_gt16_a_file_is_taken_from_a_branch() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let running = start_in(&fixture, &root, Start::default());
    let read = || std::fs::read_to_string(root.join("src/b.txt")).unwrap();
    let from_side = |path| [("path", path), ("revision", SIDE)];
    assert_eq!(
        run(&running, against::GET_FROM, &[("path", "src/b.txt")]),
        ["show-list git.branches-for-file git.take-file-from src/b.txt center"]
    );
    assert!(run(&running, against::TAKE, &from_side("src/b.txt")).is_empty());
    assert!(running.the_told().starts_with("git.got-file:"));
    assert_eq!(read(), "side\n");
    write(&root.join("src/b.txt"), "mine\n");
    let asked = run(&running, against::TAKE, &from_side("src/b.txt"));
    assert!(
        asked[0].starts_with("confirm git.confirm-get-file"),
        "{asked:?}"
    );
    assert_eq!(read(), "mine\n");
    run(&running, against::TAKE, &from_side("src/none.txt"));
    assert_eq!(
        running.the_told(),
        "git.file-is-not-there: side has no file src/none.txt"
    );
}

/// G34, GT-15: the files that differ between the last commits of two branches, whatever the working tree has.
#[test]
fn g34_gt15_the_files_that_differ_between_two_branches() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    write(&root.join("a.txt"), "not committed\n");
    let running = start_in(&fixture, &root, Start::default());
    let [main, side] = ["main", "side"].map(|name| fixture.git(&root, &["rev-parse", name]));
    assert_eq!(
        run(&running, against::FILES_DIFF, &[("element", SIDE)]),
        [format!("show-list git.compared-files {main} {side} center")]
    );
    assert_eq!(
        running.list(COMPARED_FILES, Some(&format!("{main} {side}"))),
        [
            "[Modified] src/b.txt -> git.versions-diff",
            "[Added] src/c.txt -> git.versions-diff",
        ]
    );
}
