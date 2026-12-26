//! The fixes of the review C of stage 3 read by the author of the fixes of the review A (step 12, the acceptance:
//! `docs/plans/stage-3/report-step-12-acceptance.md`, "Слияние с исправлениями третьей проверки и взгляд на них"):
//! probes of what could break in the repair of the index (`crate::repair`) on real repositories in temporary
//! directories with the `git` of the test. Each test says what must hold.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_builtin_git::{commit::Said, repair::MARKER};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, write},
};

fn start_with(fixture: &Fixture, root: &Path, git_path: Option<&Path>) -> Running {
    start_in(
        fixture,
        root,
        Start {
            disk_documents: true,
            git_path: git_path.map(|path| path.to_str().unwrap().to_owned()),
            ..Start::default()
        },
    )
}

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

fn changes_become(running: &Running, expected: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while changes(running) != expected {
        assert!(
            Instant::now() < deadline,
            "the changes are {:?}, expected {expected:?}",
            changes(running)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for(path: &Path, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.exists() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `git status --porcelain` on one line.
fn status(fixture: &Fixture, root: &Path) -> String {
    let output = fixture.git_output(root, &["status", "--porcelain"]);
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .replace('\n', " | ")
}

fn marked(root: &Path) -> bool {
    root.join(".git").join(MARKER).exists()
}

/// A `git` of the test that runs `script` (shell, with `$*`) before it runs the real one.
fn wrapper(fixture: &Fixture, script: &str) -> PathBuf {
    let wrapper = fixture.path("programs/git");
    super::support::executable(&wrapper, &format!("#!/bin/sh\n{script}\nexec git \"$@\"\n"));
    wrapper
}

/// GIT-2, REL-1: the user stops a commit of the window after `git commit` made it and before the real index is
/// set (here while the read after the commit waits). The commit is there, the mark too, and the index has the
/// files of before the commit — in this session, not only at the next opening, the index is set, or the next
/// `git commit` in a terminal undoes the commit of the window (finding 1 of the review C by another way).
#[test]
fn git2_rel1_a_commit_stopped_before_the_index_is_set_has_it_set_in_the_same_session() {
    let fixture = Fixture::new();
    let root = fixture.repository("stopped-cut");
    write(&root.join("a.txt"), "a changed in the window\n");
    let slow = fixture.path("diff-tree-started");
    let once = fixture.path("slow-once");
    let git = wrapper(
        &fixture,
        &format!(
            "case \"$*\" in *diff-tree*HEAD) if [ ! -e '{once}' ]; then touch '{once}' '{slow}'; sleep 30; fi;; esac",
            once = once.display(),
            slow = slow.display()
        ),
    );
    let running = start_with(&fixture, &root, Some(&git));
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().set_message("window".into());
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    wait_for(&slow, "the read after the commit did not start");
    let cancel = running
        .host
        .calls
        .run_command("git.cancel", Vec::new())
        .unwrap();
    wait(cancel).unwrap();
    running
        .confirmed("git.confirm-stop", vec![Argument::new("operation", "1")])
        .unwrap();
    running.operated();
    let told = running.told();
    assert!(
        told.iter().any(|told| told.starts_with("git.stopped:")),
        "{told:?}"
    );
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "window");
    assert_eq!(
        status(&fixture, &root),
        "",
        "the real index has the file of before the stopped commit of the window; the mark is there: {}; told: {told:?}",
        marked(&root)
    );
    assert!(!marked(&root));
}

/// GIT-2: the real index could not be set after a commit of the window (another `git` held it for all three
/// tries); the mark stays for the next opening. The next commit of the window, before any opening, sets the index
/// of the first one too — it does not replace the mark and forget it.
#[test]
fn git2_a_mark_left_by_a_commit_is_not_forgotten_by_the_next_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("held");
    write(&root.join("b.txt"), "b\n");
    fixture.git(&root, &["add", "b.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "b"]);
    let held = fixture.path("index-held");
    std::fs::write(&held, "").unwrap();
    // On a busy machine the mark was gone twice (2026-12-25 and 26), nobody saw why: the runs of `git` say it.
    let calls = fixture.path("calls");
    let git = wrapper(
        &fixture,
        &format!(
            "echo \"$*\" >> '{calls}'\ncase \"$*\" in *\"reset -q --pathspec-from-file=- --pathspec-file-nul\"*) if [ -e '{held}' ]; then echo \"fatal: Unable to create '.git/index.lock': File exists.\" >&2; exit 128; fi;; esac",
            held = held.display(),
            calls = calls.display()
        ),
    );
    write(&root.join("a.txt"), "a changed in the window\n");
    write(&root.join("b.txt"), "b changed, for later\n");
    let running = start_with(&fixture, &root, Some(&git));
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    running.git.commit().toggle("file:b.txt");
    running.git.commit().set_message("first".into());
    running.command("git.commit", Vec::new()).unwrap();
    running.operated();
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "first");
    assert!(
        marked(&root),
        "the index was not set: the mark stays; told {:?}; the runs of git:\n{}",
        running.told(),
        std::fs::read_to_string(&calls).unwrap_or_default()
    );
    std::fs::remove_file(&held).unwrap();
    // The second commit: b.txt only.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !changes(&running).contains(&"b.txt Modified".to_owned()) {
        assert!(Instant::now() < deadline, "{:?}", changes(&running));
        std::thread::sleep(Duration::from_millis(10));
    }
    let listed = changes(&running);
    running.git.commit().set_all(false);
    running.git.commit().toggle("file:b.txt");
    running.git.commit().set_message("second".into());
    running.command("git.commit", Vec::new()).unwrap();
    running.operated();
    let said = running.git.commit().lock().said.clone();
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(fixture.git(&root, &["log", "-1", "--format=%s"]), "second");
    assert_eq!(
        status(&fixture, &root),
        "",
        "the index of a.txt of the first commit; the window listed {listed:?}; the mark is there: {}; told {:?}",
        marked(&root),
        running.told()
    );
    assert!(!marked(&root));
}

/// Whether the working tree at `root` has the mark, as `git` reads it (a linked working tree keeps its own).
fn has_mark(fixture: &Fixture, root: &Path) -> bool {
    let output = fixture.git_output(root, &["rev-parse", "--verify", "-q", MARKER]);
    output.status.success()
}

/// A commit of the window of `a.txt` (changed by the caller, the only change) cut between `git commit` and the
/// setting of the real index, as when the project closed without waiting: the commit "window" is there, the
/// index has `a.txt` of before it, the mark is there.
fn cut_commit(fixture: &Fixture, root: &Path, name: &str) {
    let started = fixture.path(&format!("{name}-diff-tree-started"));
    let git = fixture.path(&format!("{name}-programs/git"));
    super::support::executable(
        &git,
        &format!(
            "#!/bin/sh\ncase \"$*\" in *diff-tree*HEAD) touch '{}'; sleep 2;; esac\nexec git \"$@\"\n",
            started.display()
        ),
    );
    let running = start_with(fixture, root, Some(&git));
    changes_become(&running, &["a.txt Modified"]);
    running.git.commit().set_message("window".into());
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !started.exists() {
        assert!(
            Instant::now() < deadline,
            "the read after the commit did not start: {:?}; the changes {:?}; the last commit {}",
            running.told(),
            changes(&running),
            fixture.git(root, &["log", "-1", "--format=%s"])
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    running.host.registry.unregister("git").unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    drop(running);
    assert_eq!(fixture.git(root, &["log", "-1", "--format=%s"]), "window");
    assert!(has_mark(fixture, root), "the cut leaves the mark");
    assert_eq!(
        status(fixture, root),
        "MM a.txt",
        "the cut leaves the index of before"
    );
}

/// Whether the user was told that the index is set, of what is told now (the notifications are read once:
/// `told` hides them).
fn repaired(told: &[String]) -> bool {
    told.iter()
        .any(|told| told.starts_with("git.index-repaired:"))
}

/// GIT-2, REL-1: after a cut commit the user staged a file of the commit again, as he wants it, and another file:
/// the repair at the next opening keeps both — it sets only entries that still have what they had before the cut
/// commit.
#[test]
fn git2_the_repair_keeps_what_the_user_staged_after_the_cut() {
    let fixture = Fixture::new();
    let root = fixture.repository("staged");
    write(&root.join("a.txt"), "a changed in the window\n");
    cut_commit(&fixture, &root, "staged");
    write(&root.join("a.txt"), "a as the user staged it\n");
    write(&root.join("c.txt"), "c\n");
    fixture.git(&root, &["add", "a.txt", "c.txt"]);
    let again = start_with(&fixture, &root, None);
    again.settled();
    again.operated();
    let told = again.told();
    assert!(!repaired(&told), "{told:?}");
    assert_eq!(status(&fixture, &root), "M  a.txt | A  c.txt");
    assert!(!has_mark(&fixture, &root));
}

/// GIT-2: a cut commit in a linked working tree: its mark is its own; the main working tree, opened, sees none and
/// sets nothing; the linked one, opened, sets its index.
#[test]
fn git2_the_mark_of_a_linked_working_tree_is_its_own() {
    let fixture = Fixture::new();
    let main = fixture.repository("main-tree");
    let linked = fixture.path("linked-tree");
    fixture.git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            linked.to_str().unwrap(),
        ],
    );
    write(&linked.join("a.txt"), "a changed in the linked tree\n");
    cut_commit(&fixture, &linked, "linked");
    assert!(!has_mark(&fixture, &main), "the mark is the linked tree's");
    let on_main = start_with(&fixture, &main, None);
    on_main.settled();
    on_main.operated();
    let told = on_main.told();
    assert!(!repaired(&told), "{told:?}");
    drop(on_main);
    assert_eq!(status(&fixture, &linked), "MM a.txt");
    let on_linked = start_with(&fixture, &linked, None);
    on_linked.settled();
    on_linked.operated();
    let told = on_linked.told();
    assert!(repaired(&told), "{told:?}");
    assert_eq!(status(&fixture, &linked), "");
    assert!(!has_mark(&fixture, &linked));
}

/// GIT-2, SEC-2: a project that is not trusted runs no `git` for the repair (`git` would run the programs of its
/// configuration); trusted, it sets the index.
#[test]
fn git2_sec2_the_repair_waits_for_the_trust() {
    let fixture = Fixture::new();
    let root = fixture.repository("trust");
    write(&root.join("a.txt"), "a changed in the window\n");
    cut_commit(&fixture, &root, "trust");
    let again = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            disk_documents: true,
            ..Start::default()
        },
    );
    again.settled();
    again.operated();
    let told = again.told();
    assert!(!repaired(&told), "{told:?}");
    assert_eq!(status(&fixture, &root), "MM a.txt");
    assert!(has_mark(&fixture, &root));
    again.trust.set(true);
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut told = Vec::new();
    while !repaired(&told) {
        assert!(Instant::now() < deadline, "{told:?}");
        again.settled();
        told.extend(again.told());
        std::thread::sleep(Duration::from_millis(20));
    }
    again.operated();
    assert_eq!(status(&fixture, &root), "");
}

/// GIT-2: another `git` holds the index when the repair runs: nothing is set, the user is told, the mark stays; the
/// next opening sets it.
#[test]
fn git2_a_held_index_leaves_the_repair_for_the_next_opening() {
    let fixture = Fixture::new();
    let root = fixture.repository("lock");
    write(&root.join("a.txt"), "a changed in the window\n");
    cut_commit(&fixture, &root, "lock");
    let lock = root.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let again = start_with(&fixture, &root, None);
    again.settled();
    again.operated();
    let told = again.told();
    assert!(!repaired(&told), "{told:?}");
    assert!(
        told.iter().any(|told| told.contains("index.lock")),
        "the user is told why: {told:?}"
    );
    std::fs::remove_file(&lock).unwrap();
    assert_eq!(status(&fixture, &root), "MM a.txt");
    assert!(has_mark(&fixture, &root));
    drop(again);
    let third = start_with(&fixture, &root, None);
    third.settled();
    third.operated();
    let told = third.told();
    assert!(repaired(&told), "{told:?}");
    assert_eq!(status(&fixture, &root), "");
}

/// GIT-2: after a cut commit the user went on in a terminal on another branch that starts at the commit of the
/// mark — `feature`, made before — committed `b.txt` there and staged `b.txt` of before that commit again (to take
/// it back). That commit is not the one of the window: the repair at the next opening does not take it for it, and
/// the staging of the user stays.
#[test]
fn git2_the_repair_does_not_take_a_commit_of_another_branch_for_the_one_of_the_window() {
    let fixture = Fixture::new();
    let root = fixture.repository("branches");
    write(&root.join("b.txt"), "b\n");
    fixture.git(&root, &["add", "b.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "b"]);
    fixture.git(&root, &["branch", "feature"]);
    write(&root.join("a.txt"), "a changed in the window\n");
    cut_commit(&fixture, &root, "branches");
    // In a terminal: to `feature` (the index of a.txt is the one of `feature`), a commit of b.txt, and b.txt of
    // before it staged again.
    fixture.git(&root, &["switch", "-q", "feature"]);
    write(&root.join("b.txt"), "b on feature\n");
    fixture.git(&root, &["add", "b.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "feature b"]);
    fixture.git(&root, &["checkout", "HEAD~1", "--", "b.txt"]);
    let before = status(&fixture, &root);
    assert!(before.contains("M  b.txt"), "{before}");
    let again = start_with(&fixture, &root, None);
    again.settled();
    again.operated();
    let told = again.told();
    assert_eq!(
        status(&fixture, &root),
        before,
        "the staging of the user is kept; told {told:?}"
    );
    assert!(
        !repaired(&told),
        "the commit of feature is not the one of the window: {told:?}"
    );
    assert!(
        told.iter()
            .any(|told| told.starts_with("git.index-not-checked:")),
        "the user is told to look at git status: {told:?}"
    );
}
