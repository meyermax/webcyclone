//! Changes that are not committed do not keep a person from another branch (G2, docs/decisions/0195), on real
//! repositories: Smart Checkout and Smart Merge, Force Checkout and the way back from it, a rebase and Update Project
//! with changes, conflicts when the changes come back or while a merge waits.

use std::path::{Path, PathBuf};

use webcyclone_builtin_git::{conflicts, history, smart};
use webcyclone_core::{api::commands::Argument, testing::wait};

use super::{
    branching::start_in,
    network::server,
    support::{Fixture, Running, Start, executable, write},
};

const LINES: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

/// `main` with `a.txt` and `b.txt`; on `side`, one commit further, the first line of `a.txt` is another one.
fn two_branches(fixture: &Fixture) -> PathBuf {
    let root = fixture.repository("smart");
    fixture.commit(&root, "a.txt", LINES, "lines");
    fixture.commit(&root, "b.txt", "b\n", "b");
    fixture.git(&root, &["switch", "-q", "-c", "side"]);
    fixture.commit(&root, "a.txt", &LINES.replace("one", "SIDE"), "side");
    fixture.git(&root, &["switch", "-q", "main"]);
    root
}

fn read(root: &Path, file: &str) -> String {
    std::fs::read_to_string(root.join(file)).unwrap()
}

fn status(fixture: &Fixture, root: &Path) -> String {
    // The trimmed output has lost the space of the first line.
    let status = fixture.git(root, &["status", "--porcelain"]);
    status.lines().map(str::trim).collect::<Vec<_>>().join(", ")
}

fn stashes(fixture: &Fixture, root: &Path) -> String {
    fixture.git(root, &["stash", "list"])
}

fn on(branch: &str) -> Vec<Argument> {
    vec![Argument::new("branch", format!("refs/heads/{branch}"))]
}

impl Running {
    fn press(&self, command: &str) {
        self.command(command, Vec::new()).unwrap();
    }
}

/// G2, GT-09: git refuses a checkout for the changes; the person is told which files are in the way, and Smart Checkout
/// takes the changes along with what was staged of them. The files that git does not know stay where they are.
#[test]
fn g2_smart_checkout_takes_the_changes_along() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    write(&root.join("a.txt"), &LINES.replace("seven", "MINE"));
    write(&root.join("b.txt"), "staged\n");
    fixture.git(&root, &["add", "b.txt"]);
    write(&root.join("b.txt"), "staged and more\n");
    write(&root.join("new.txt"), "new\n");
    let running = start_in(&fixture, &root, Start::default());
    running.press(smart::SMART);
    assert_eq!(
        running.the_told(),
        "git.nothing-refused: There is no checkout or merge that your changes kept from happening"
    );

    running.command("git.checkout", on("side")).unwrap();
    assert_eq!(
        running.the_told(),
        "git.checkout-refused: side is not checked out: it would overwrite your changes in a.txt. Smart Checkout \
         takes them along"
    );
    assert_eq!(fixture.head(&root), "main");
    running.press(smart::SHOW_FILES);
    assert_eq!(
        running.host.take_log(),
        ["show-list git.files-in-the-way 1 center"]
    );
    assert_eq!(
        running.list(smart::FILES, Some("1")),
        [
            "!Smart Checkout -> git.smart-checkout",
            "!Force Checkout… -> git.force-checkout",
            "[Changed files] a.txt -> git.show-diff",
        ]
    );
    assert!(running.list(smart::FILES, Some("0")).is_empty());

    running.press(smart::SMART);
    assert!(running.told().is_empty());
    assert_eq!(fixture.head(&root), "side");
    let both = LINES.replace("one", "SIDE").replace("seven", "MINE");
    assert_eq!(read(&root, "a.txt"), both);
    assert_eq!(read(&root, "b.txt"), "staged and more\n");
    assert_eq!(status(&fixture, &root), "M a.txt, MM b.txt, ?? new.txt");
    assert_eq!(stashes(&fixture, &root), "");
    running.press(smart::SMART);
    assert!(running.the_told().starts_with("git.nothing-refused:"));
}

/// G2: a new branch from another commit takes the changes along too.
#[test]
fn g2_a_new_branch_takes_the_changes_along() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    write(&root.join("a.txt"), &LINES.replace("seven", "MINE"));
    let running = start_in(&fixture, &root, Start::default());
    let mut from = vec![Argument::new("text", "topic")];
    from.push(Argument::new("from", "refs/heads/side"));
    running.command("git.create-branch", from).unwrap();
    let told = running.the_told();
    assert!(
        told.starts_with("git.checkout-refused: topic is not checked out"),
        "{told}"
    );
    running.press(smart::SMART);
    assert!(running.told().is_empty());
    assert_eq!(fixture.head(&root), "topic");
    assert_eq!(status(&fixture, &root), "M a.txt");
}

/// G2: the commit that is checked out from the log takes the changes along too.
#[test]
fn g2_a_commit_of_the_log_takes_the_changes_along() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let commit = fixture.git(&root, &["rev-parse", "side"]);
    write(&root.join("a.txt"), &LINES.replace("seven", "MINE"));
    let running = start_in(&fixture, &root, Start::default());
    let element = vec![Argument::new("element", commit.as_str())];
    running.command(history::CHECKOUT, element).unwrap();
    let told = running.the_told();
    let refused = format!("git.checkout-refused: {} is not checked out", &commit[..8]);
    assert!(told.starts_with(&refused), "{told}");
    running.press(smart::SMART);
    assert!(running.told().is_empty());
    assert_eq!(fixture.head(&root), "HEAD", "on no branch");
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD"]), commit);
    let both = LINES.replace("one", "SIDE").replace("seven", "MINE");
    assert_eq!(read(&root, "a.txt"), both);
}

/// G2, GT-09: changes that meet conflicts when they come back are in the files with markers, and in the stash too; what
/// was staged does not keep them from coming back.
#[test]
fn g2_changes_that_come_back_with_conflicts_stay_in_the_stash() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    write(&root.join("a.txt"), &LINES.replace("one", "MINE"));
    fixture.git(&root, &["add", "a.txt"]);
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.checkout", on("side")).unwrap();
    running.told();
    running.press(smart::SMART);
    assert_eq!(
        running.the_told(),
        "git.changes-conflict: Your changes met conflicts in a.txt when they came back. The files have conflict \
         markers to resolve; the stash has the changes too"
    );
    assert_eq!(fixture.head(&root), "side");
    let text = read(&root, "a.txt");
    assert!(text.contains("SIDE\n=======\nMINE\n"), "{text}");
    assert_eq!(
        stashes(&fixture, &root),
        "stash@{0}: On main: Put away by WebCyclone before git switch side"
    );
}

/// G2: when git refuses the checkout for another reason, the changes are as they were.
#[test]
fn g2_a_checkout_that_is_refused_again_gives_the_changes_back() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    fixture.git(&root, &["switch", "-q", "side"]);
    fixture.commit(&root, "new.txt", "side\n", "a file");
    fixture.git(&root, &["switch", "-q", "main"]);
    let mine = LINES.replace("one", "MINE");
    write(&root.join("a.txt"), &mine);
    write(&root.join("new.txt"), "mine\n");
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.checkout", on("side")).unwrap();
    assert!(running.the_told().starts_with("git.checkout-refused:"));
    running.press(smart::SMART);
    assert_eq!(
        running.the_told(),
        "git.failed.untracked-files: Untracked files would be overwritten or removed: new.txt. Move or remove them \
         first"
    );
    assert_eq!(fixture.head(&root), "main");
    assert_eq!(read(&root, "a.txt"), mine);
    assert_eq!(read(&root, "new.txt"), "mine\n");
    assert_eq!(stashes(&fixture, &root), "");
}

/// G2, GT-09: Force Checkout asks with the names of all the files that lose something, and throws nothing away before
/// the answer; an answer to an earlier question does nothing. What went can still go into the stash.
#[test]
fn g2_force_checkout_asks_and_what_it_threw_away_can_be_kept() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let mine = LINES.replace("one", "MINE");
    write(&root.join("a.txt"), &mine);
    write(&root.join("b.txt"), "mine\n");
    let running = start_in(&fixture, &root, Start::default());
    for _ in 0..2 {
        running.command("git.checkout", on("side")).unwrap();
        assert!(running.the_told().starts_with("git.checkout-refused:"));
    }
    running.press(smart::FORCE);
    assert_eq!(
        running.host.take_log(),
        [
            "confirm git.confirm-force-checkout branch=side count=2 files=a.txt\nb.txt -> \
             git.force-checkout-confirmed refusal=2"
        ]
    );
    let answer = |refusal: &str| {
        let refusal = vec![Argument::new("refusal", refusal)];
        running.confirmed(smart::CONFIRM, refusal).unwrap();
    };
    answer("1");
    assert!(running.the_told().starts_with("git.nothing-refused:"));
    assert_eq!(fixture.head(&root), "main");
    assert_eq!(read(&root, "a.txt"), mine);

    answer("2");
    assert_eq!(
        running.the_told(),
        "git.changes-thrown-away: Checked out side and threw your changes away. Files: 2. They can still go into the \
         stash"
    );
    assert_eq!(fixture.head(&root), "side");
    assert_eq!(status(&fixture, &root), "");
    assert_eq!(stashes(&fixture, &root), "");

    running.press(smart::KEEP);
    assert!(running.the_told().starts_with("git.stashed:"));
    assert_eq!(
        stashes(&fixture, &root),
        "stash@{0}: On main: Put away by WebCyclone before git switch side"
    );
    let kept = fixture.git(&root, &["show", "stash@{0}:a.txt"]);
    assert_eq!(kept, mine.trim());
    running.press(smart::KEEP);
    assert_eq!(
        running.the_told(),
        "git.nothing-thrown-away: There are no changes that Force Checkout threw away"
    );
}

/// G2, GT-158: a merge that the changes keep from happening is told with Smart Merge, which cannot throw them away; the
/// merge is done and the changes are back.
#[test]
fn g2_smart_merge_puts_the_changes_away_and_brings_them_back() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    fixture.commit(&root, "m.txt", "m\n", "main went on");
    write(&root.join("a.txt"), &LINES.replace("seven", "MINE"));
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.merge", on("side")).unwrap();
    assert_eq!(
        running.the_told(),
        "git.merge-refused: side is not merged: it would overwrite your changes in a.txt. Smart Merge puts them away \
         and brings them back"
    );
    assert_eq!(
        running.list(smart::FILES, Some("1")),
        [
            "!Smart Merge -> git.smart-checkout",
            "[Changed files] a.txt -> git.show-diff",
        ]
    );
    running.press(smart::FORCE);
    assert!(running.the_told().starts_with("git.nothing-refused:"));
    running.press(smart::SMART);
    assert_eq!(running.the_told(), "git.merged: Merged side into main");
    let both = LINES.replace("one", "SIDE").replace("seven", "MINE");
    assert_eq!(read(&root, "a.txt"), both);
    assert_eq!(status(&fixture, &root), "M a.txt");
    assert_eq!(stashes(&fixture, &root), "");
}

/// G2, GT-158: a Smart Merge that stops with conflicts keeps the changes away until it is over: Continue and Abort bring
/// them back.
#[test]
fn g2_the_changes_wait_for_the_end_of_a_merge_with_conflicts() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    let main = LINES.replace("one", "MAIN");
    fixture.commit(&root, "a.txt", &main, "main has another one");
    let mine = main.replace("seven", "MINE");
    for goes_on in [true, false] {
        write(&root.join("a.txt"), &mine);
        let running = start_in(&fixture, &root, Start::default());
        running.command("git.merge", on("side")).unwrap();
        assert!(running.the_told().starts_with("git.merge-refused:"));
        running.press(smart::SMART);
        let told = running.told();
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(
            told[0].starts_with("git.failed.conflict-merge:"),
            "{told:?}"
        );
        assert_eq!(
            told[1],
            "git.changes-wait: Your changes that are not committed are put away. Git brings them back when the merge \
             or the rebase is finished or aborted"
        );
        assert_eq!(stashes(&fixture, &root), "");
        assert!(!read(&root, "a.txt").contains("MINE"));

        let first = match goes_on {
            true => {
                write(&root.join("a.txt"), &LINES.replace("one", "BOTH"));
                running.press(conflicts::CONTINUE);
                assert!(running.the_told().starts_with("git.continued:"));
                "BOTH"
            }
            false => {
                running.press(conflicts::ABORT);
                let operation = vec![Argument::new("operation", "merge")];
                running.confirmed("git.confirm-abort", operation).unwrap();
                assert!(running.the_told().starts_with("git.aborted:"));
                "MAIN"
            }
        };
        let back = LINES.replace("one", first).replace("seven", "MINE");
        assert_eq!(read(&root, "a.txt"), back);
        assert_eq!(status(&fixture, &root), "M a.txt");
        if goes_on {
            fixture.git(&root, &["reset", "-q", "--hard", "HEAD~1"]);
        }
    }
}

/// G2, GT-158: a rebase needs no question: the changes go away and come back, also when it stops with conflicts; the ones
/// that meet conflicts themselves are told.
#[test]
fn g2_a_rebase_takes_the_changes_along() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    fixture.commit(&root, "b.txt", "main\n", "main went on");
    let running = start_in(&fixture, &root, Start::default());
    write(&root.join("a.txt"), &LINES.replace("seven", "MINE"));
    running.command("git.rebase", on("side")).unwrap();
    assert_eq!(running.the_told(), "git.rebased: Rebased main onto side");
    let both = LINES.replace("one", "SIDE").replace("seven", "MINE");
    assert_eq!(read(&root, "a.txt"), both);
    assert_eq!(stashes(&fixture, &root), "");
    fixture.git(&root, &["commit", "-q", "-a", "-m", "mine"]);

    // Conflicts of the rebase itself: the changes come back after Continue.
    fixture.git(&root, &["switch", "-q", "-c", "other", "side~1"]);
    fixture.commit(&root, "b.txt", "other\n", "another b");
    write(&root.join("a.txt"), &LINES.replace("four", "MINE TOO"));
    running.settled();
    running.command("git.rebase", on("main")).unwrap();
    let told = running.told();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told[0].starts_with("git.failed.conflict-rebase:"),
        "{told:?}"
    );
    assert!(told[1].starts_with("git.changes-wait:"), "{told:?}");
    write(&root.join("b.txt"), "both\n");
    running.press(conflicts::CONTINUE);
    assert!(running.the_told().starts_with("git.continued:"));
    assert_eq!(read(&root, "a.txt"), both.replace("four", "MINE TOO"));

    // Conflicts of the changes.
    fixture.git(&root, &["checkout", "-q", "--", "a.txt"]);
    fixture.git(&root, &["switch", "-q", "-c", "third", "side~1"]);
    write(&root.join("a.txt"), &LINES.replace("one", "MINE"));
    running.settled();
    running.command("git.rebase", on("side")).unwrap();
    let told = running.told();
    assert_eq!(told.len(), 2, "{told:?}");
    assert_eq!(told[0], "git.rebased: Rebased third onto side");
    assert!(
        told[1].starts_with("git.changes-conflict: Your changes met conflicts in a.txt"),
        "{told:?}"
    );
}

/// G2, GT-158: Update Project with changes in the files that come: by a merge and by a rebase, and after a checkout that
/// the changes kept from happening.
#[test]
fn g2_update_project_takes_the_changes_along() {
    let fixture = Fixture::new();
    let (origin, work) = server(&fixture);
    fixture.commit(&work, "a.txt", LINES, "lines");
    fixture.git(&work, &["push", "-q", "origin", "main"]);
    fixture.git(&work, &["switch", "-q", "-c", "behind"]);
    fixture.git(&work, &["branch", "-q", "-u", "origin/main"]);
    let other = fixture.path("other");
    let from = [origin.to_str().unwrap(), other.to_str().unwrap()];
    fixture.git(&fixture.top, &["clone", "-q", from[0], from[1]]);
    let send = |first: &str| {
        let text = LINES.replace("one", first);
        fixture.commit(&other, "a.txt", &text, first);
        fixture.git(&other, &["push", "-q", "origin", "main"]);
    };
    let with_mine = |first: &str| LINES.replace("one", first).replace("seven", "MINE");
    let running = start_in(&fixture, &work, Start::default());
    for (rebase, first) in [("false", "MERGED"), ("true", "REBASED")] {
        send(first);
        fixture.git(&work, &["config", "pull.rebase", rebase]);
        // A commit of its own, so that nothing moves forward only.
        fixture.commit(&work, &format!("{first}.txt"), "own\n", first);
        write(
            &work.join("a.txt"),
            &read(&work, "a.txt").replace("seven", "MINE"),
        );
        running.settled();
        running.press("git.pull");
        let told = running.the_told();
        assert!(told.starts_with("git.pulled:"), "{rebase}: {told}");
        assert_eq!(read(&work, "a.txt"), with_mine(first));
        assert_eq!(status(&fixture, &work), "M a.txt");
        assert_eq!(stashes(&fixture, &work), "");
    }

    // The branch `main` is behind: Checkout and Update of it.
    send("LAST");
    running.settled();
    running
        .command(
            "git.branch-checkout-update",
            vec![Argument::new("element", "refs/heads/main")],
        )
        .unwrap();
    assert!(running.the_told().starts_with("git.checkout-refused: main"));
    running.press(smart::SMART);
    let told = running.the_told();
    assert!(told.starts_with("git.pulled:"), "{told}");
    assert_eq!(fixture.head(&work), "main");
    assert_eq!(read(&work, "a.txt"), with_mine("LAST"));
}

/// A program that is `git`, but the first merge gives up as git does where the files were written in the second of the
/// index.
fn git_that_gives_up(fixture: &Fixture) -> String {
    let path = fixture.path("git-that-gives-up");
    let mark = fixture.path("gave-up");
    let script = format!(
        "#!/bin/sh\nfor word in \"$@\"; do\n  if [ \"$word\" = merge ] && [ ! -e '{mark}' ]; then\n    touch '{mark}'\n    \
         echo 'fatal: stash failed' >&2\n    exit 128\n  fi\ndone\nexec git \"$@\"\n",
        mark = mark.display()
    );
    executable(&path, &script);
    path.to_str().unwrap().to_owned()
}

/// G2: git gives up a merge before it began, with `stash failed`, when the files are as new as the index: it runs again.
#[test]
fn g2_a_merge_that_git_gave_up_runs_again() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    fixture.commit(&root, "m.txt", "m\n", "main went on");
    let start = Start {
        git_path: Some(git_that_gives_up(&fixture)),
        ..Start::default()
    };
    let running = start_in(&fixture, &root, start);
    running.command("git.merge", on("side")).unwrap();
    assert!(fixture.path("gave-up").exists(), "git gave up once");
    assert_eq!(running.the_told(), "git.merged: Merged side into main");
}

/// G2, REL-3: a Smart Checkout that a person stops in the middle leaves the changes in the stash, and says so.
#[test]
fn g2_a_stopped_checkout_says_where_the_changes_are() {
    let fixture = Fixture::new();
    let root = two_branches(&fixture);
    write(&root.join("a.txt"), &LINES.replace("seven", "MINE"));
    let mark = fixture.path("the-hook-runs");
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.checkout", on("side")).unwrap();
    running.told();
    let hook = format!("touch '{}'\nsleep 60", mark.display());
    fixture.hook(&root, "post-checkout", &hook);
    let call = running.host.calls.run_command(smart::SMART, Vec::new());
    wait(call.unwrap()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !mark.exists() {
        assert!(std::time::Instant::now() < deadline, "the hook did not run");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let cancel = running.host.calls.run_command("git.cancel", Vec::new());
    wait(cancel.unwrap()).unwrap();
    running.host.take_log();
    let stop = vec![Argument::new("operation", "2")];
    running.confirmed("git.confirm-stop", stop).unwrap();
    let told = running.told();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].starts_with("git.stopped:"), "{told:?}");
    assert!(
        told[1].starts_with(
            "git.changes-in-stash: Your changes are in the stash and were not put back: On main: Put away by \
             WebCyclone before git switch side"
        ),
        "{told:?}"
    );
    assert!(stashes(&fixture, &root).starts_with("stash@{0}: On main: Put away"));
}
