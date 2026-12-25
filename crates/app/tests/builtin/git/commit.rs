//! The commit of the window Commit (GIT-2, step 6 of stage 3, docs/decisions/0058) on real repositories in
//! temporary directories, with the `git` of the test: exactly the chosen groups go into the commit, and what
//! the user put into the index in a terminal stays there and out of the commit; every kind of file; the first
//! commit and a detached HEAD; a merge that waits for its conflicts; every refusal, said in the window; Commit
//! and Push against a bare repository; a hook that takes seconds and the commands that do not wait for it
//! (AR-4). The documents of the core read the disk (`Start::disk_documents`); saving the documents of the
//! editor before a commit is tested in the application (`crates/app/tests/application/commit.rs`).

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_builtin_git::{
    commit::{Check, GroupKey, Said, group_keys},
    diff::{self, DiffKey, Difference},
    failure::Reason,
};
use webcyclone_core::testing::wait;

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, executable, write},
};

/// The plugin with the documents of the core on the disk.
pub(super) fn start_on(fixture: &Fixture, root: &Path) -> Running {
    start_with(fixture, root, Start::default())
}

pub(super) fn start_with(fixture: &Fixture, root: &Path, how: Start) -> Running {
    start_in(
        fixture,
        root,
        Start {
            disk_documents: true,
            ..how
        },
    )
}

/// The changes the window shows, `path kind`, as the statuses tell them.
fn changes(running: &Running) -> Vec<String> {
    let state = running.git.commit().lock();
    let Some(tree) = &state.tree else {
        return Vec::new();
    };
    tree.changes()
        .iter()
        .map(|change| format!("{} {:?}", change.in_project, change.kind))
        .collect()
}

/// Waits until the window shows these changes.
pub(super) fn changes_become(running: &Running, expected: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while changes(running) != expected {
        assert!(
            Instant::now() < deadline,
            "the changes are {:?}, expected {expected:?}",
            changes(running)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The groups of the difference of a file for a commit, as its tab reads them.
fn keys(running: &Running, path: &str) -> Vec<GroupKey> {
    let sides = wait(diff::source(&running.git).read(&DiffKey::for_commit(path))).unwrap();
    group_keys(&Difference::new(sides.old, sides.new))
}

/// Leaves out groups of a file, by their positions.
fn leave_out(running: &Running, path: &str, groups: &[usize]) {
    let keys = keys(running, path);
    for group in groups {
        running
            .git
            .commit()
            .set_group(path, &keys, keys[*group], false);
    }
}

/// Types the message and runs the command; what the window says then.
pub(super) fn commit(running: &Running, message: &str, command: &str) -> Option<Said> {
    running.git.commit().set_message(message.into());
    running.command(command, Vec::new()).unwrap();
    running.git.commit().lock().said.clone()
}

pub(super) fn refused(said: Option<Said>) -> webcyclone_builtin_git::failure::Failure {
    match said {
        Some(Said::Refused(failure)) => failure,
        other => panic!("refused, not {other:?}"),
    }
}

fn head(fixture: &Fixture, root: &Path) -> String {
    fixture.git(root, &["rev-parse", "HEAD"])
}

/// `git status --porcelain`, one line a file.
pub(super) fn status(fixture: &Fixture, root: &Path) -> Vec<String> {
    let status = fixture.git_raw(
        root,
        &[
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain",
            "-uall",
        ],
    );
    status.lines().map(str::to_owned).collect()
}

impl Fixture {
    /// The output of `git`, without trimming it.
    fn git_raw(&self, directory: &Path, arguments: &[&str]) -> String {
        let output = self.git_output(directory, arguments);
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// The bytes of a file in a revision.
    fn show(&self, directory: &Path, revision_and_path: &str) -> Vec<u8> {
        let output = self.git_output(directory, &["show", revision_and_path]);
        assert!(
            output.status.success(),
            "git show {revision_and_path}: {output:?}"
        );
        output.stdout
    }
}

const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

/// GIT-2, the criterion of the stage: one group of three goes into the commit and nothing else; the file on the
/// disk keeps its changes; what the user staged in a terminal of another file stays staged and out of the
/// commit; `git status` shows no change backwards.
#[test]
fn git2_exactly_the_chosen_group_is_committed_and_the_index_of_the_user_stays() {
    let fixture = Fixture::new();
    let root = fixture.repository("fragment");
    write(&root.join("a.txt"), TEN);
    write(&root.join("b.txt"), "b\n");
    fixture.git(&root, &["add", "a.txt", "b.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "ten"]);
    let changed = "ONE\n2\n3\n4\nFIVE\n6\n7\n8\nNINE\n10\n";
    write(&root.join("a.txt"), changed);
    write(&root.join("b.txt"), "B, staged by the user\n");
    fixture.git(&root, &["add", "b.txt"]);
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    running.git.commit().toggle("file:b.txt");
    leave_out(&running, "a.txt", &[0, 2]);
    {
        let mut state = running.git.commit().lock();
        let rows = state.rows();
        assert_eq!((rows.chosen, rows.total), (1, 2));
        let tree = state.tree.clone().unwrap();
        let a = tree.change("a.txt").unwrap();
        assert_eq!(state.choice.check(a, false), Check::Partial);
    }
    let before = head(&fixture, &root);

    let said = commit(&running, "The middle only", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD^"]), before);
    assert_eq!(
        fixture.git(&root, &["show", "--format=%s", "--name-only", "HEAD"]),
        "The middle only\n\na.txt"
    );
    assert_eq!(
        String::from_utf8(fixture.show(&root, "HEAD:a.txt")).unwrap(),
        "1\n2\n3\n4\nFIVE\n6\n7\n8\n9\n10\n",
        "exactly the chosen group"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        changed
    );
    // a.txt: the rest of its changes on the disk, nothing staged; b.txt: staged by the user, as before.
    assert_eq!(status(&fixture, &root), [" M a.txt", "M  b.txt"]);
    assert_eq!(
        fixture.git(&root, &["diff", "--cached", "--name-only"]),
        "b.txt"
    );
    assert_eq!(
        running.told(),
        [format!(
            "git.committed: Committed {}, files: 1. The middle only",
            fixture.git(&root, &["rev-parse", "--short", "HEAD"])
        )]
    );
    // The message is cleared; what is left of a.txt is what was left out.
    running.settled();
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    let mut state = running.git.commit().lock();
    assert_eq!(state.message, "");
    let tree = state.tree.clone().unwrap();
    let a = tree.change("a.txt").unwrap();
    assert_eq!(state.choice.check(a, false), Check::Unchecked);
    let rows = state.rows();
    assert_eq!(rows.chosen, 0, "b.txt was left out, and stays so");
}

/// The bytes of a file with these lines and CRLF.
fn crlf(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\r\n")).collect()
}

/// A repository with one file of every kind committed.
fn every_kind(fixture: &Fixture, name: &str) -> PathBuf {
    let root = fixture.repository(name);
    write(&root.join("old.txt"), TEN);
    write(&root.join("gone.txt"), "gone\n");
    std::fs::write(root.join("bin.dat"), [0u8, 1, 2, 3, 0, 5]).unwrap();
    write(
        &root.join("crlf.txt"),
        &crlf(&["a", "b", "c", "d", "e", "f", "g"]),
    );
    write(&root.join("nonl.txt"), "a\nb\nc\nd\ne\nf\nlast");
    write(
        &root.join("run.sh"),
        "echo 1\necho 2\necho 3\necho 4\necho 5\necho 6\n",
    );
    write(
        &root.join("кириллица/файл.txt"),
        "один\nдва\nтри\nчетыре\nпять\nшесть\n",
    );
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "every kind"]);
    root
}

fn make_executable(path: &Path) {
    let text = std::fs::read_to_string(path).unwrap();
    executable(path, &text);
}

/// GIT-2: a commit of whole files of every kind: a rename with a change, a deletion, a binary file, a file with
/// CRLF, one without a line break at its end, one that became a program, a Cyrillic path, a new file and a
/// directory of new files; the bytes and the modes are git's, and nothing is left behind.
#[test]
fn git2_every_kind_of_file_is_committed_whole() {
    let fixture = Fixture::new();
    let root = every_kind(&fixture, "kinds");
    fixture.git(&root, &["mv", "old.txt", "new.txt"]);
    write(&root.join("new.txt"), &TEN.replace("5\n", "five\n"));
    std::fs::remove_file(root.join("gone.txt")).unwrap();
    std::fs::write(root.join("bin.dat"), [0u8, 9, 9, 9]).unwrap();
    write(
        &root.join("crlf.txt"),
        &crlf(&["a", "B", "c", "d", "e", "f", "g"]),
    );
    write(&root.join("nonl.txt"), "a\nb\nc\nd\ne\nf\nLAST");
    make_executable(&root.join("run.sh"));
    write(
        &root.join("кириллица/файл.txt"),
        "один\nДВА\nтри\nчетыре\nпять\nшесть\n",
    );
    write(&root.join("fresh.txt"), "fresh\n");
    write(&root.join("newdir/x.txt"), "x\n");
    write(&root.join("newdir/y.txt"), "y\n");
    let running = start_on(&fixture, &root);
    changes_become(
        &running,
        &[
            "bin.dat Modified",
            "crlf.txt Modified",
            "fresh.txt Untracked",
            "gone.txt Deleted",
            "new.txt Renamed { from: \"old.txt\" }",
            "newdir/x.txt Untracked",
            "newdir/y.txt Untracked",
            "nonl.txt Modified",
            "run.sh Modified",
            "кириллица/файл.txt Modified",
        ],
    );
    running.git.commit().toggle("section:untracked");

    let said = commit(&running, "Every kind", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let shown = fixture.git(
        &root,
        &[
            "-c",
            "core.quotepath=false",
            "show",
            "--format=",
            "--name-status",
            "-M",
            "HEAD",
        ],
    );
    let mut shown: Vec<&str> = shown.lines().collect();
    shown.sort_unstable();
    assert_eq!(
        shown,
        [
            "A\tfresh.txt",
            "A\tnewdir/x.txt",
            "A\tnewdir/y.txt",
            "D\tgone.txt",
            "M\tbin.dat",
            "M\tcrlf.txt",
            "M\tnonl.txt",
            "M\trun.sh",
            "M\tкириллица/файл.txt",
            "R079\told.txt\tnew.txt",
        ]
    );
    assert_eq!(
        status(&fixture, &root),
        Vec::<String>::new(),
        "nothing is left"
    );
    assert_eq!(fixture.show(&root, "HEAD:bin.dat"), [0u8, 9, 9, 9]);
    assert_eq!(
        String::from_utf8(fixture.show(&root, "HEAD:crlf.txt")).unwrap(),
        crlf(&["a", "B", "c", "d", "e", "f", "g"])
    );
    assert_eq!(
        String::from_utf8(fixture.show(&root, "HEAD:nonl.txt")).unwrap(),
        "a\nb\nc\nd\ne\nf\nLAST"
    );
    assert!(
        fixture
            .git(&root, &["ls-tree", "HEAD", "run.sh"])
            .starts_with("100755 "),
        "the bit of a program"
    );
}

/// GIT-2: chosen groups of files that are hard for a patch: CRLF, no line break at the end, a Cyrillic path, a
/// program, a rename. HEAD gets the chosen groups in the form of git, the disk keeps all of them.
#[test]
fn git2_chosen_groups_of_crlf_no_line_break_cyrillic_program_and_rename() {
    let fixture = Fixture::new();
    let root = every_kind(&fixture, "groups");
    fixture.git(&root, &["mv", "old.txt", "new.txt"]);
    write(&root.join("new.txt"), "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n");
    write(
        &root.join("crlf.txt"),
        &crlf(&["A", "b", "c", "d", "e", "f", "G"]),
    );
    write(&root.join("nonl.txt"), "A\nb\nc\nd\ne\nf\nLAST");
    write(
        &root.join("run.sh"),
        "echo ONE\necho 2\necho 3\necho 4\necho 5\necho SIX\n",
    );
    make_executable(&root.join("run.sh"));
    write(
        &root.join("кириллица/файл.txt"),
        "ОДИН\nдва\nтри\nчетыре\nпять\nШЕСТЬ\n",
    );
    let running = start_on(&fixture, &root);
    changes_become(
        &running,
        &[
            "crlf.txt Modified",
            "new.txt Renamed { from: \"old.txt\" }",
            "nonl.txt Modified",
            "run.sh Modified",
            "кириллица/файл.txt Modified",
        ],
    );
    // The first group of each but the file without a line break at its end: its last one.
    for path in ["crlf.txt", "new.txt", "run.sh", "кириллица/файл.txt"] {
        leave_out(&running, path, &[1]);
    }
    leave_out(&running, "nonl.txt", &[0]);

    let said = commit(&running, "Some groups", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let text =
        |path: &str| String::from_utf8(fixture.show(&root, &format!("HEAD:{path}"))).unwrap();
    assert_eq!(text("crlf.txt"), crlf(&["A", "b", "c", "d", "e", "f", "g"]));
    assert_eq!(
        text("nonl.txt"),
        "a\nb\nc\nd\ne\nf\nLAST",
        "no line break at the end"
    );
    assert_eq!(text("new.txt"), "ONE\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    assert_eq!(
        text("run.sh"),
        "echo ONE\necho 2\necho 3\necho 4\necho 5\necho 6\n"
    );
    assert_eq!(
        text("кириллица/файл.txt"),
        "ОДИН\nдва\nтри\nчетыре\nпять\nшесть\n"
    );
    assert!(
        fixture
            .git(&root, &["ls-tree", "HEAD", "run.sh"])
            .starts_with("100755 ")
    );
    let names = fixture.git(&root, &["show", "--format=", "--name-status", "-M", "HEAD"]);
    assert!(names.contains("R"), "{names}");
    assert!(
        !names.contains("old.txt\n") || names.contains("new.txt"),
        "{names}"
    );
    assert_eq!(
        status(&fixture, &root),
        [
            " M crlf.txt",
            " M new.txt",
            " M nonl.txt",
            " M run.sh",
            " M кириллица/файл.txt",
        ]
    );
}

/// GIT-2: chosen groups of a file whose lines git sees otherwise than the editor — a line whose break alone
/// changed, which the document does not show — are not committed alone: the commit is refused for the file,
/// and nothing is committed.
#[test]
fn git2_groups_that_git_sees_otherwise_are_not_committed_alone() {
    let fixture = Fixture::new();
    let root = fixture.repository("otherwise");
    write(
        &root.join("mixed.txt"),
        &crlf(&["a", "b", "c", "d", "e", "f", "g"]),
    );
    fixture.git(&root, &["add", "mixed.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "mixed"]);
    // Two changes the tab shows, and the line break of `d` alone, which it does not.
    write(&root.join("mixed.txt"), "A\r\nb\r\nc\r\nd\ne\r\nf\r\nG\r\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["mixed.txt Modified"]);
    assert_eq!(
        keys(&running, "mixed.txt").len(),
        2,
        "the groups of the tab"
    );
    leave_out(&running, "mixed.txt", &[1]);
    let before = head(&fixture, &root);
    let failure = refused(commit(&running, "Not alone", "git.commit"));
    assert_eq!(
        failure.reason,
        Reason::PartialNotPossible {
            files: vec!["mixed.txt".into()]
        }
    );
    assert_eq!(head(&fixture, &root), before);
    assert_eq!(status(&fixture, &root), [" M mixed.txt"]);
}

/// GIT-2: the first commit of an empty repository takes the chosen files only and leaves the index of the user
/// with them; a commit on a detached HEAD moves it.
#[test]
fn git2_the_first_commit_of_an_empty_repository_and_one_on_a_detached_head() {
    let fixture = Fixture::new();
    let root = fixture.path("empty");
    std::fs::create_dir_all(&root).unwrap();
    fixture.git(&root, &["init", "-q", "-b", "main"]);
    write(&root.join("a.txt"), "a\n");
    write(&root.join("b.txt"), "b\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Untracked", "b.txt Untracked"]);
    running.git.commit().toggle("file:a.txt");
    let said = commit(&running, "First", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["ls-tree", "--name-only", "HEAD"]),
        "a.txt"
    );
    assert_eq!(status(&fixture, &root), ["?? b.txt"]);

    fixture.git(&root, &["switch", "-q", "--detach", "HEAD"]);
    let before = head(&fixture, &root);
    write(&root.join("a.txt"), "a, detached\n");
    running.settled();
    changes_become(&running, &["a.txt Modified", "b.txt Untracked"]);
    // On no branch the commit is made after a word of the person (G40).
    let failure = refused(commit(&running, "Detached", "git.commit"));
    assert!(matches!(failure.reason, Reason::Checks { .. }));
    let said = commit(&running, "Detached", "git.commit-anyway");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD^"]), before);
    assert_eq!(
        fixture
            .git_output(&root, &["symbolic-ref", "-q", "HEAD"])
            .status
            .code(),
        Some(1),
        "HEAD is still on no branch"
    );
    assert_eq!(status(&fixture, &root), ["?? b.txt"]);
}

/// GIT-2, GIT-7: while a merge waits, every change of the repository is committed and none is left out; a file
/// with the markers of a conflict keeps the commit from being made; once it is resolved, the commit of the real
/// index ends the merge. An untracked file that is not chosen stays out.
#[test]
fn git7_a_merge_waits_for_its_conflicts_and_a_commit_ends_it() {
    let fixture = Fixture::new();
    let root = fixture.repository("merge");
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    write(&root.join("a.txt"), "one\nTOPIC\nthree\n");
    fixture.git(&root, &["commit", "-q", "-am", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    write(&root.join("a.txt"), "one\nMAIN\nthree\n");
    write(&root.join("m.txt"), "merged\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "main"]);
    let merging = fixture.git_output(&root, &["merge", "topic"]);
    assert!(!merging.status.success());
    write(&root.join("u.txt"), "untracked\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Conflicted", "u.txt Untracked"]);
    let commit_state = running.git.commit();
    assert!(
        !commit_state.groups_can_be_chosen(),
        "no groups during a merge"
    );
    commit_state.toggle("file:a.txt");
    commit_state.set_all(false);
    {
        let mut state = commit_state.lock();
        let rows = state.rows();
        assert_eq!(
            (rows.chosen, rows.total),
            (1, 2),
            "the conflict is in anyway"
        );
    }

    let failure = refused(commit(&running, "Merge topic", "git.commit"));
    assert_eq!(
        failure.reason,
        Reason::Unresolved {
            files: vec!["a.txt".into()]
        }
    );
    assert!(
        fixture
            .git_output(&root, &["rev-parse", "-q", "--verify", "MERGE_HEAD"])
            .status
            .success()
    );

    write(&root.join("a.txt"), "one\nMAIN and TOPIC\nthree\n");
    let said = commit(&running, "Merge topic", "git.commit");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert!(
        !fixture
            .git_output(&root, &["rev-parse", "-q", "--verify", "MERGE_HEAD"])
            .status
            .success(),
        "the merge is over"
    );
    let parents = fixture.git(&root, &["log", "-1", "--format=%P", "HEAD"]);
    assert_eq!(parents.split(' ').count(), 2, "a merge commit: {parents}");
    assert_eq!(status(&fixture, &root), ["?? u.txt"]);
}

/// GIT-2: every refusal of a commit is said in the window with its reason, the words of git or of the hook in
/// full; the message and the choice stay, and nothing is committed: an empty message, nothing chosen, no
/// author, a hook that says no, the index of another `git`, no `git`, an old one.
#[test]
fn git2_the_refusals_of_a_commit_are_said_and_keep_the_message() {
    let fixture = Fixture::new();
    let root = fixture.repository("refusals");
    write(&root.join("a.txt"), "changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    let before = head(&fixture, &root);
    let unchanged = |what: &str| {
        assert_eq!(head(&fixture, &root), before, "{what}: no commit");
        assert_eq!(
            status(&fixture, &root),
            [" M a.txt"],
            "{what}: the index is the same"
        );
    };

    let failure = refused(commit(&running, "  \n", "git.commit"));
    assert_eq!(failure.reason, Reason::EmptyMessage);
    unchanged("empty message");

    running.git.commit().set_all(false);
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert_eq!(failure.reason, Reason::NothingChosen);
    running.git.commit().set_all(true);

    // No author: a configuration of git without `user`.
    let mut without = fixture.environment();
    let config = fixture.path("home/without-user");
    write(&config, "[init]\n\tdefaultBranch = main\n");
    for (name, value) in &mut without {
        if name == "GIT_CONFIG_GLOBAL" {
            *value = config.to_str().unwrap().to_owned();
        }
    }
    running.git.queue().set_environment(without);
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert_eq!(failure.reason, Reason::NoIdentity);
    let text = running
        .host
        .registry
        .message("git", &failure.message(), "en");
    assert!(text.contains("git config --global user.name"), "{text}");
    assert_eq!(
        running.git.commit().lock().message,
        "Fix",
        "the message stays"
    );
    unchanged("no author");
    running.git.queue().set_environment(fixture.environment());

    // A hook that says no, with its words, all of them.
    fixture.hook(
        &root,
        "pre-commit",
        "echo 'lint: 2 errors in a.txt' >&2\necho '  a.txt:1 no semicolon' >&2\nexit 1",
    );
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert_eq!(failure.reason, Reason::HookRejected);
    assert_eq!(
        failure.text,
        "lint: 2 errors in a.txt\n  a.txt:1 no semicolon"
    );
    assert_eq!(running.git.commit().lock().message, "Fix");
    unchanged("the hook");
    std::fs::remove_file(root.join(".git/hooks/pre-commit")).unwrap();

    // The index of another git.
    write(&root.join(".git/index.lock"), "");
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert!(
        matches!(&failure.reason, Reason::Locked { lock } if lock.ends_with(".git/index.lock")),
        "{failure:?}"
    );
    unchanged("index.lock");
    std::fs::remove_file(root.join(".git/index.lock")).unwrap();

    // No git, an old one.
    running
        .host
        .settings
        .set("git.path", fixture.path("nowhere/git").to_str().unwrap());
    running.settled();
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert_eq!(failure.reason, Reason::NoGit);
    let old = fixture.path("old/git");
    executable(
        &old,
        "#!/bin/sh\necho 'git version 2.39.5 (Apple Git-154)'\n",
    );
    running.host.settings.set("git.path", old.to_str().unwrap());
    running.settled();
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert_eq!(
        failure.reason,
        Reason::TooOld {
            version: "2.39.5".into()
        }
    );
    unchanged("no git");
    let _ = running.told();
}

/// SEC-2: a project that is not trusted runs no hook of its repository: the commit is refused before git runs,
/// and the window says how to trust the project.
#[test]
fn sec2_an_untrusted_project_commits_nothing_and_runs_no_hook() {
    let fixture = Fixture::new();
    let root = fixture.repository("untrusted");
    let trace = fixture.path("hook-ran");
    fixture.hook(
        &root,
        "pre-commit",
        &format!("touch '{}'", trace.to_str().unwrap()),
    );
    write(&root.join("a.txt"), "changed\n");
    let running = start_with(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    changes_become(&running, &["a.txt Modified"]);
    let before = head(&fixture, &root);
    let failure = refused(commit(&running, "Fix", "git.commit"));
    assert_eq!(failure.reason, Reason::Untrusted);
    let failure = refused(commit(&running, "Fix", "git.commit-and-push"));
    assert_eq!(failure.reason, Reason::Untrusted);
    assert_eq!(head(&fixture, &root), before);
    assert!(!trace.exists(), "no hook ran");
}

/// GIT-2, GIT-5: Commit and Push against a bare repository: the commit and then the push of step 7; a push that
/// the server refuses keeps the commit and says so.
#[test]
fn git2_commit_and_push_to_a_bare_repository_and_a_refused_push_keeps_the_commit() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let origin = fixture.path("origin.git");
    let clone = |name: &str| {
        let path = fixture.path(name);
        fixture.git(
            &fixture.top,
            &[
                "clone",
                "-q",
                origin.to_str().unwrap(),
                path.to_str().unwrap(),
            ],
        );
        path
    };
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            "--bare",
            seed.to_str().unwrap(),
            origin.to_str().unwrap(),
        ],
    );
    let work = clone("work");
    write(&work.join("a.txt"), "pushed\n");
    let running = start_on(&fixture, &work);
    changes_become(&running, &["a.txt Modified"]);
    let said = commit(&running, "Pushed", "git.commit-and-push");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let short = fixture.git(&work, &["rev-parse", "--short", "HEAD"]);
    assert_eq!(
        running.told(),
        [
            format!(
                "git.committed-pushing: Committed {short}: Pushed. Pushing it now; if the push fails, the commit stays"
            ),
            "git.pushed: Pushed main to origin/main. Commits pushed: 1".to_owned(),
        ]
    );
    assert_eq!(
        fixture.git(&origin, &["rev-parse", "main"]),
        head(&fixture, &work)
    );

    // Somebody else pushed first.
    let other = clone("other");
    fixture.commit(&other, "b.txt", "theirs\n", "theirs");
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    let theirs = fixture.git(&origin, &["rev-parse", "main"]);
    write(&work.join("a.txt"), "not pushed\n");
    running.settled();
    changes_become(&running, &["a.txt Modified"]);
    let said = commit(&running, "Kept", "git.commit-and-push");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let told = running.told();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].starts_with("git.committed-pushing: "), "{told:?}");
    assert!(told[1].starts_with("git.failed.fetch-first: "), "{told:?}");
    assert_eq!(
        fixture.git(&work, &["log", "-1", "--format=%s"]),
        "Kept",
        "the commit stays"
    );
    assert_eq!(fixture.git(&origin, &["rev-parse", "main"]), theirs);
}

/// AR-4: a hook that takes seconds holds neither the command nor the other commands of the plugin: the commit
/// runs in the queue of the operations, the window says that it runs, and the choice and the message change
/// meanwhile.
#[test]
fn ar4_a_slow_hook_holds_neither_the_window_nor_the_commands() {
    let fixture = Fixture::new();
    let root = fixture.repository("slow");
    fixture.hook(&root, "pre-commit", "sleep 3");
    write(&root.join("a.txt"), "changed\n");
    write(&root.join("n.txt"), "new\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "n.txt Untracked"]);
    running.git.commit().set_message("Slow".into());
    let started = Instant::now();
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    let call = running
        .host
        .calls
        .run_command("git.include-all-in-commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    running.git.commit().set_message("Typed meanwhile".into());
    let answered = started.elapsed();
    assert!(
        answered < Duration::from_secs(2),
        "the commands took {answered:?}"
    );
    assert!(
        running.git.commit().lock().busy,
        "the window says that it commits"
    );
    running.operated();
    assert!(started.elapsed() >= Duration::from_secs(3), "the hook ran");
    let state = running.git.commit().lock();
    assert!(
        matches!(state.said, Some(Said::Committed { .. })),
        "{:?}",
        state.said
    );
    assert!(!state.busy);
    // Not the message that was committed: it stays.
    assert_eq!(state.message, "Typed meanwhile");
    drop(state);
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "Slow");
    assert_eq!(
        fixture.git(&root, &["show", "--format=", "--name-only", "HEAD"]),
        "a.txt",
        "what was chosen when the user asked"
    );
}

/// Waits until the plugin knows the last commit: Amend takes its message.
fn last_commit_becomes(running: &Running, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let known = running.git.commit().lock().last_commit.clone();
        if known.as_ref().is_some_and(|last| last.id == id) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the last commit is {known:?}, not {id}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// UI-27 (decision 59): Amend replaces the last commit with the chosen files and the message, which it took from the
/// last commit; what the person staged in a terminal of another file stays out of it and staged; an amend of the
/// message alone keeps the files of the commit. Before the first commit there is nothing to amend.
#[test]
fn ui27_amend_replaces_the_last_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("amend");
    fixture.commit(&root, "b.txt", "b\n", "Second\n\nwhy");
    let second = head(&fixture, &root);
    let first = fixture.git(&root, &["rev-parse", "HEAD^"]);
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    write(&root.join("c.txt"), "staged\n");
    fixture.git(&root, &["add", "c.txt"]);
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "c.txt Added"]);
    last_commit_becomes(&running, &second);
    running.git.commit().toggle("file:c.txt");
    assert!(running.git.commit().set_amend(true));
    assert_eq!(running.git.commit().lock().message, "Second\n\nwhy");
    running.git.commit().set_message("Second, amended".into());
    running.command("git.commit", Vec::new()).unwrap();
    let said = running.git.commit().lock().said.clone();
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let short = fixture.git(&root, &["rev-parse", "--short", "HEAD"]);
    assert_eq!(
        running.told(),
        [format!(
            "git.amended: Amended the last commit: {short} Second, amended"
        )]
    );
    assert_ne!(head(&fixture, &root), second, "a new commit");
    assert_eq!(
        fixture.git(&root, &["rev-parse", "HEAD^"]),
        first,
        "on the parent of the one it replaced"
    );
    assert_eq!(
        fixture.git(&root, &["log", "-1", "--format=%B"]),
        "Second, amended"
    );
    assert_eq!(fixture.show(&root, "HEAD:a.txt"), b"one\nTWO\nthree\n");
    assert_eq!(
        fixture.show(&root, "HEAD:b.txt"),
        b"b\n",
        "the files of the commit stay"
    );
    assert!(
        fixture
            .git_output(&root, &["cat-file", "-e", "HEAD:c.txt"])
            .status
            .code()
            != Some(0),
        "c.txt was left out"
    );
    assert_eq!(status(&fixture, &root), ["A  c.txt"], "staged as it was");
    assert!(
        !running.git.commit().lock().amend,
        "the commit turned Amend off"
    );

    // The message alone.
    let amended = head(&fixture, &root);
    last_commit_becomes(&running, &amended);
    running.git.commit().set_all(false);
    running.git.commit().set_amend(true);
    running.git.commit().set_message("Second, again".into());
    running.command("git.commit", Vec::new()).unwrap();
    assert_eq!(
        fixture.git(&root, &["log", "-1", "--format=%B"]),
        "Second, again"
    );
    assert_eq!(fixture.show(&root, "HEAD:a.txt"), b"one\nTWO\nthree\n");
    assert_eq!(status(&fixture, &root), ["A  c.txt"]);
    let _ = running.told();

    // Before the first commit.
    let empty = fixture.path("empty");
    std::fs::create_dir_all(&empty).unwrap();
    fixture.git(&empty, &["init", "-q", "-b", "main"]);
    write(&empty.join("n.txt"), "new\n");
    let running = start_on(&fixture, &empty);
    changes_become(&running, &["n.txt Untracked"]);
    running.command("git.toggle-amend", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.amend-no-commit: There is no commit to amend: the branch has none yet"
    );
    assert!(!running.git.commit().lock().amend);
}

/// UI-27 (decision 59): Commit and Push with Amend pushes as any push; the remote that has the commit before the amend
/// refuses, and the person is told why and that nothing is forced; the commit stays.
#[test]
fn ui27_a_push_of_an_amended_commit_is_refused_in_words_and_not_forced() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let origin = fixture.path("origin.git");
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            "--bare",
            seed.to_str().unwrap(),
            origin.to_str().unwrap(),
        ],
    );
    let work = fixture.path("work");
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            work.to_str().unwrap(),
        ],
    );
    let pushed = head(&fixture, &work);
    write(&work.join("a.txt"), "amended\n");
    let running = start_on(&fixture, &work);
    changes_become(&running, &["a.txt Modified"]);
    last_commit_becomes(&running, &pushed);
    running.git.commit().set_amend(true);
    running.command("git.commit-and-push", Vec::new()).unwrap();
    let told = running.told();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told[0].starts_with("git.amended-pushing: Amended the last commit: "),
        "{told:?}"
    );
    assert!(
        told[1].starts_with(
            "git.failed.amended-push-rejected: The push of the amended commit was rejected: the remote branch has the \
             commit as it was before the amend. WebCyclone does not force a push"
        ),
        "{told:?}"
    );
    assert_eq!(
        fixture.git(&origin, &["rev-parse", "main"]),
        pushed,
        "nothing was forced"
    );
    assert_ne!(head(&fixture, &work), pushed, "the amended commit stays");
}

/// UI-27: Rollback, after the person confirmed, takes the changes under the selected row back to HEAD — a modified, a
/// deleted, a renamed file; an added one goes out of git and stays on the disk, an untracked one is not touched; a
/// row of a file only that file. The question names the files; without a tracked change there is nothing to ask.
#[test]
fn ui27_rollback_takes_the_changes_back_and_deletes_no_file() {
    let fixture = Fixture::new();
    let root = fixture.repository("rollback");
    fixture.commit(&root, "d.txt", "d\n", "d");
    fixture.commit(&root, "old.txt", "old\n", "old");
    write(&root.join("a.txt"), "changed\n");
    std::fs::remove_file(root.join("d.txt")).unwrap();
    fixture.git(&root, &["mv", "old.txt", "new.txt"]);
    write(&root.join("added.txt"), "added\n");
    fixture.git(&root, &["add", "added.txt"]);
    write(&root.join("u.txt"), "untracked\n");
    let running = start_on(&fixture, &root);
    changes_become(
        &running,
        &[
            "a.txt Modified",
            "added.txt Added",
            "d.txt Deleted",
            "new.txt Renamed { from: \"old.txt\" }",
            "u.txt Untracked",
        ],
    );
    // An untracked file: nothing to roll back, nothing asked.
    running.git.commit().set_cursor(Some("file:u.txt".into()));
    running.command("git.rollback", Vec::new()).unwrap();
    assert!(running.host.take_log().is_empty());
    assert!(running.the_told().starts_with("git.nothing-to-roll-back: "));
    // A file: only it.
    running.git.commit().set_cursor(Some("file:a.txt".into()));
    running.command("git.rollback", Vec::new()).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["confirm git.confirm-rollback count=1 files=a.txt -> git.rollback-confirmed paths=a.txt"]
    );
    running
        .confirmed(
            "git.confirm-rollback",
            vec![webcyclone_core::api::commands::Argument::new(
                "paths", "a.txt",
            )],
        )
        .unwrap();
    assert_eq!(
        running.the_told(),
        "git.rolled-back: Rolled back the changes of 1 files: a.txt"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    // The section of the changes: the rest of them.
    running.settled();
    changes_become(
        &running,
        &[
            "added.txt Added",
            "d.txt Deleted",
            "new.txt Renamed { from: \"old.txt\" }",
            "u.txt Untracked",
        ],
    );
    running
        .git
        .commit()
        .set_cursor(Some("section:changes".into()));
    running.command("git.rollback", Vec::new()).unwrap();
    // Several files, two of which git leaves on the disk: the person chooses them in the window (G38).
    assert_eq!(
        running.host.take_log(),
        ["show git.commit-window with focus"]
    );
    let choosing = running.git.commit().lock().rollback.clone().unwrap();
    assert_eq!(choosing.changes().len(), 3);
    running.command("git.rollback-chosen", Vec::new()).unwrap();
    assert!(
        running
            .the_told()
            .starts_with("git.rolled-back: Rolled back the changes of 3 files")
    );
    assert_eq!(std::fs::read_to_string(root.join("d.txt")).unwrap(), "d\n");
    assert_eq!(
        std::fs::read_to_string(root.join("old.txt")).unwrap(),
        "old\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("added.txt")).unwrap(),
        "added\n",
        "stays"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("new.txt")).unwrap(),
        "old\n",
        "stays"
    );
    assert_eq!(
        status(&fixture, &root),
        ["?? added.txt", "?? new.txt", "?? u.txt"],
        "only untracked files are left"
    );
}

/// UI-27: during a merge neither Rollback nor Shelve: the merge commits every change.
#[test]
fn ui27_no_rollback_and_no_shelve_while_a_merge_waits() {
    let fixture = Fixture::new();
    let root = fixture.repository("merging");
    let running = start_on(&fixture, &root);
    running
        .git
        .commit()
        .set_operation(Some(webcyclone_builtin_git::repository::Operation::Merge));
    running.git.commit().set_cursor(Some("file:a.txt".into()));
    running.command("git.rollback", Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.not-during-operation: "));
    running.command("git.shelve", Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.not-during-operation: "));
    assert!(running.host.take_log().is_empty(), "nothing asked");
}
