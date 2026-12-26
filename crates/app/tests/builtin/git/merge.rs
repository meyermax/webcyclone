//! The conflicts and the ways out of them (G20, G21, docs/decisions/0198) on real repositories: which files have them, a
//! side for a whole file, the three texts of a merge and its result, a commit that is left out of a rebase.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{
    conflicts::{ABORT, CONTINUE, SKIP},
    diff::Problem,
    merge::{self, Conflicts, Side, Versions, commands::RESOLVE},
    repository::Operation,
};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

/// The documents read the disk and write it, as in the application.
fn on_the_disk(fixture: &Fixture, root: &Path) -> Running {
    let how = Start {
        disk_documents: true,
        ..Start::default()
    };
    start_in(fixture, root, how)
}

fn conflicts(running: &Running) -> Conflicts {
    wait(merge::source(&running.git).conflicts()).unwrap()
}

/// The files with conflicts, `path yours theirs`.
fn files(running: &Running) -> Vec<String> {
    let files = conflicts(running).files.into_iter();
    files
        .map(|file| format!("{} {:?} {:?}", file.path, file.yours, file.theirs))
        .collect()
}

fn versions(running: &Running, path: &str) -> Result<Versions, Problem> {
    wait(merge::source(&running.git).versions(path))
}

fn accept(running: &Running, path: &str, side: Side) {
    let source = merge::source(&running.git);
    source.accept(vec![path.into()], side).unwrap();
    running.operated();
}

/// Two branches that changed `a.txt` each in its own way, `side` that deleted `gone.txt` which `main` changed, and `main`
/// that deleted `left.txt` which `side` changed; both added `new.txt`. On `main`.
fn diverged(fixture: &Fixture, name: &str) -> PathBuf {
    let root = fixture.repository(name);
    write(&root.join("gone.txt"), "old\n");
    write(&root.join("left.txt"), "old\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "files"]);
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    write(&root.join("left.txt"), "of the side\n");
    write(&root.join("new.txt"), "of the side\n");
    write(&root.join("a.txt"), "one\nside\nthree\n");
    fixture.git(&root, &["add", "-A"]);
    fixture.git(&root, &["commit", "-q", "-m", "side"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("gone.txt"), "of main\n");
    std::fs::remove_file(root.join("left.txt")).unwrap();
    write(&root.join("new.txt"), "of main\n");
    write(&root.join("a.txt"), "one\nmain\nthree\n");
    fixture.git(&root, &["add", "-A"]);
    fixture.git(&root, &["commit", "-q", "-m", "main"]);
    root
}

fn merge_the_side(running: &Running) {
    let branch = vec![Argument::new("branch", "refs/heads/side")];
    running.command("git.merge", branch).unwrap();
    let told = running.the_told();
    assert!(told.starts_with("git.failed.conflict-merge"), "{told}");
}

fn read(root: &Path, name: &str) -> String {
    std::fs::read_to_string(root.join(name)).unwrap_or_else(|_| "absent".into())
}

/// GT-150: what each side did to the files; a side for a whole file writes the file of that side, or deletes the one that
/// the side deleted, and the file is resolved. After the last one the person is told that they can go on.
#[test]
fn g20_gt150_a_side_for_whole_files() {
    let fixture = Fixture::new();
    let root = diverged(&fixture, "whole-files");
    let running = on_the_disk(&fixture, &root);
    assert_eq!(conflicts(&running), Conflicts::default());
    running.command(RESOLVE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.no-conflicts:"));

    merge_the_side(&running);
    assert_eq!(conflicts(&running).waits, Some(Operation::Merge));
    assert_eq!(
        files(&running),
        [
            "a.txt Modified Modified",
            "gone.txt Modified Deleted",
            "left.txt Deleted Modified",
            "new.txt Added Added",
        ]
    );
    accept(&running, "a.txt", Side::Theirs);
    accept(&running, "gone.txt", Side::Theirs);
    assert!(running.told().is_empty(), "two are left");
    assert_eq!(files(&running).len(), 2);
    accept(&running, "left.txt", Side::Theirs);
    accept(&running, "new.txt", Side::Yours);
    assert!(running.the_told().starts_with("git.all-resolved:"));
    let now = ["a.txt", "gone.txt", "left.txt", "new.txt"].map(|name| read(&root, name));
    assert_eq!(
        now,
        ["one\nside\nthree\n", "absent", "of the side\n", "of main\n"]
    );
    assert!(files(&running).is_empty());
    running.command(CONTINUE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.continued:"));
    assert_eq!(fixture.git(&root, &["status", "--porcelain"]), "");
}

/// GT-151: the three texts of a file, and the result goes into the file, which is resolved; a file without a conflict has
/// nothing to merge, a binary one says that it is no text.
#[test]
fn g21_gt151_the_result_of_a_merge_goes_into_the_file() {
    let fixture = Fixture::new();
    let root = diverged(&fixture, "merge-of-a-file");
    let running = on_the_disk(&fixture, &root);
    merge_the_side(&running);
    let of = versions(&running, "a.txt").unwrap();
    assert_eq!(
        [&of.base, &of.yours, &of.theirs],
        [
            "one\ntwo\nthree\n",
            "one\nmain\nthree\n",
            "one\nside\nthree\n"
        ]
    );
    assert_eq!(of.in_project.as_deref(), Some("a.txt"));
    let added = versions(&running, "new.txt").unwrap();
    assert_eq!([&added.base, &added.theirs], ["", "of the side\n"]);
    let source = merge::source(&running.git);
    source
        .apply("a.txt", "one\nmain and side\nthree\n".into())
        .unwrap();
    running.operated();
    assert_eq!(read(&root, "a.txt"), "one\nmain and side\nthree\n");
    assert!(!files(&running).iter().any(|file| file.starts_with("a.txt")));
    assert_eq!(
        versions(&running, "a.txt").unwrap_err(),
        Problem::UnknownRevision
    );
    assert_eq!(
        fixture.git(
            &root,
            &["diff", "--cached", "--name-only", "HEAD", "--", "a.txt"]
        ),
        "a.txt"
    );
}

/// GT-150: a name with brackets is a name, no pattern: a side for `[id].txt` leaves `i.txt`, which the person changes, as it is.
#[test]
fn g20_gt150_a_name_with_brackets_is_no_pattern() {
    let fixture = Fixture::new();
    let root = fixture.repository("brackets");
    fixture.commit(&root, "[id].txt", "one\n", "a page");
    fixture.commit(&root, "i.txt", "one\n", "another file");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "[id].txt", "side\n", "side");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "[id].txt", "main\n", "main");
    let running = on_the_disk(&fixture, &root);
    merge_the_side(&running);
    write(&root.join("i.txt"), "of the person\n");
    accept(&running, "[id].txt", Side::Theirs);
    assert_eq!(read(&root, "[id].txt"), "side\n");
    assert_eq!(read(&root, "i.txt"), "of the person\n");
    let status = fixture.git(&root, &["status", "--porcelain"]);
    assert!(status.contains(" M i.txt"), "{status}");
}

/// GT-150, GT-151: in a rebase, and when a stash comes back, git calls the person's own work "theirs"; here it is Yours.
#[test]
fn g20_gt150_yours_is_the_own_work_in_a_rebase_and_of_a_stash() {
    let fixture = Fixture::new();
    let root = fixture.repository("reversed");
    fixture.commit(&root, "gone.txt", "old\n", "a file");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    write(&root.join("a.txt"), "one\ntopic\nthree\n");
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    fixture.git(&root, &["add", "-A"]);
    fixture.git(&root, &["commit", "-q", "-m", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("gone.txt"), "of main\n");
    fixture.commit(&root, "a.txt", "one\nmain\nthree\n", "main");
    fixture.git(&root, &["add", "-A"]);
    fixture.git(&root, &["commit", "-q", "--amend", "--no-edit"]);
    fixture.git(&root, &["switch", "-q", "topic"]);
    let running = on_the_disk(&fixture, &root);
    let onto = vec![Argument::new("branch", "refs/heads/main")];
    running.command("git.rebase", onto).unwrap();
    running.told();
    assert_eq!(conflicts(&running).waits, Some(Operation::Rebase));
    assert_eq!(
        files(&running),
        ["a.txt Modified Modified", "gone.txt Deleted Modified"]
    );
    accept(&running, "gone.txt", Side::Yours);
    assert_eq!(read(&root, "gone.txt"), "absent");
    let of = versions(&running, "a.txt").unwrap();
    assert_eq!(
        [&of.yours, &of.theirs],
        ["one\ntopic\nthree\n", "one\nmain\nthree\n"]
    );
    accept(&running, "a.txt", Side::Yours);
    assert_eq!(read(&root, "a.txt"), "one\ntopic\nthree\n");
    running.told();
    running.command(CONTINUE, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.continued:"));

    write(&root.join("a.txt"), "one\nstashed\nthree\n");
    fixture.git(&root, &["stash", "-q"]);
    fixture.commit(&root, "a.txt", "one\nafter\nthree\n", "after");
    let _ = fixture.git_output(&root, &["stash", "apply"]);
    running.settled();
    assert_eq!(conflicts(&running).waits, None);
    accept(&running, "a.txt", Side::Yours);
    assert_eq!(read(&root, "a.txt"), "one\nstashed\nthree\n");
    assert!(running.the_told().starts_with("git.resolved:"));
}

/// GT-153: Show Details of a merge has the commits of each side that changed the file since the sides went apart; in a
/// rebase the own side is the commit that is put onto the others; a press shows a commit in the log.
#[test]
fn g21_gt153_the_commits_of_the_sides_of_a_file() {
    let fixture = Fixture::new();
    let root = diverged(&fixture, "details");
    fixture.commit(&root, "b.txt", "b\n", "Another file");
    fixture.commit(&root, "a.txt", "one\nmain\n3\n", "Again\n\nWhy it is so.");
    let running = on_the_disk(&fixture, &root);
    let source = merge::source(&running.git);
    let messages = |path: &str| {
        let sides = wait(source.commits(&versions(&running, path).unwrap()));
        sides.map(|side| {
            let messages = side.into_iter().map(|commit| commit.message);
            messages.collect::<Vec<String>>()
        })
    };
    merge_the_side(&running);
    assert_eq!(
        messages("a.txt"),
        [vec!["Again\n\nWhy it is so.", "main"], vec!["side"]]
    );
    assert_eq!(messages("new.txt"), [["main"], ["side"]]);
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    let of = versions(&running, "a.txt").unwrap();
    let [yours, _] = wait(source.commits(&of));
    assert_eq!(yours[0].revision, head);
    running.host.take_log();
    source.show(&head).unwrap();
    assert_eq!(running.host.take_log(), ["show git.log with focus"]);
    fixture.git(&root, &["merge", "--abort"]);

    fixture.git(&root, &["switch", "-q", "side"]);
    let _ = fixture.git_output(&root, &["rebase", "main"]);
    running.settled();
    assert_eq!(conflicts(&running).waits, Some(Operation::Rebase));
    assert_eq!(
        messages("a.txt"),
        [vec!["side"], vec!["Again\n\nWhy it is so.", "main"]]
    );
}

/// GT-156: Skip Commit says which commit goes, and only its button leaves it out; the next one goes on. In a merge there is
/// no commit to skip.
#[test]
fn g20_gt156_a_commit_is_left_out_of_a_rebase() {
    let fixture = Fixture::new();
    let root = fixture.repository("skip");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    fixture.commit(&root, "a.txt", "one\ntopic\nthree\n", "Both changed it");
    fixture.commit(&root, "b.txt", "b\n", "Another file");
    fixture.git(&root, &["switch", "-q", "main"]);
    fixture.commit(&root, "a.txt", "one\nmain\nthree\n", "main");
    fixture.git(&root, &["switch", "-q", "topic"]);
    let running = on_the_disk(&fixture, &root);
    running.command(SKIP, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-skip:"));
    let onto = vec![Argument::new("branch", "refs/heads/main")];
    running.command("git.rebase", onto).unwrap();
    running.told();
    running.host.take_log();
    running.command(SKIP, Vec::new()).unwrap();
    let asked = running.host.take_log();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        asked[0].starts_with("confirm git.confirm-skip") && asked[0].contains("Both changed it"),
        "{asked:?}"
    );
    assert_eq!(
        conflicts(&running).waits,
        Some(Operation::Rebase),
        "it waits"
    );
    let answer = vec![Argument::new("operation", "rebase")];
    running.confirmed("git.confirm-skip", answer).unwrap();
    assert!(running.the_told().starts_with("git.skipped:"));
    assert_eq!(
        fixture.git(&root, &["log", "--format=%s", "-3"]),
        "Another file\nmain\nfirst"
    );
    assert_eq!(conflicts(&running), Conflicts::default());

    let root = diverged(&fixture, "skip-a-merge");
    let running = on_the_disk(&fixture, &root);
    merge_the_side(&running);
    assert!(!running.picks(None).iter().any(|item| item.contains("Skip")));
    running.command(SKIP, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-skip:"));
    running.command(ABORT, Vec::new()).unwrap();
}

/// SEC-2: in a project that is not trusted no side is taken and nothing is written.
#[test]
fn g20_sec2_an_untrusted_project_keeps_its_conflicts() {
    let fixture = Fixture::new();
    let root = diverged(&fixture, "untrusted-conflicts");
    let _ = fixture.git_output(&root, &["merge", "side"]);
    let how = Start {
        trusted: false,
        disk_documents: true,
        ..Start::default()
    };
    let running = start_in(&fixture, &root, how);
    assert_eq!(files(&running).len(), 4);
    let before = read(&root, "a.txt");
    accept(&running, "a.txt", Side::Theirs);
    assert!(running.the_told().starts_with("git.failed.untrusted:"));
    let source = merge::source(&running.git);
    source.apply("a.txt", "written\n".into()).unwrap();
    running.operated();
    assert!(running.the_told().starts_with("git.failed.untrusted:"));
    assert_eq!((read(&root, "a.txt"), files(&running).len()), (before, 4));
}
