//! Rollback Changes, the selected file and the message of the last commit (G38, GT-33, GT-34, GT-36, GT-57,
//! docs/decisions/0196) on real repositories.

use std::path::PathBuf;

use webcyclone_builtin_git::commit::Said;

use super::{
    commit::{changes_become, commit, start_on, status},
    support::{Fixture, Running, write},
};

const COMMIT: &str = "git.commit";
const ROLLBACK: &str = "git.rollback";
const CHOSEN: &str = "git.rollback-chosen";
const SHOWN: &str = "show git.commit-window with focus";

/// `a.txt` and `b.txt` are changed, `new.txt` is added to the index, `u.txt` is not in git.
fn started(fixture: &Fixture) -> (PathBuf, Running) {
    let root = fixture.repository("choosing");
    fixture.commit(&root, "b.txt", "b\n", "b");
    write(&root.join("a.txt"), "changed\n");
    write(&root.join("b.txt"), "changed\n");
    write(&root.join("new.txt"), "new\n");
    fixture.git(&root, &["add", "new.txt"]);
    write(&root.join("u.txt"), "u\n");
    let running = start_on(fixture, &root);
    changes_become(
        &running,
        &[
            "a.txt Modified",
            "b.txt Modified",
            "new.txt Added",
            "u.txt Untracked",
        ],
    );
    running.host.take_log();
    (root, running)
}

fn select(running: &Running, row: &str) {
    running.git.commit().set_cursor(Some(row.into()));
}

/// GT-33: only the files with a flag go back to HEAD, and the added one goes to the Trash when the person asked for it; no
/// commit is made meanwhile, and Cancel changes nothing.
#[test]
fn g38_gt33_only_the_chosen_files_are_rolled_back() {
    let fixture = Fixture::new();
    let (root, running) = started(&fixture);
    let window = running.git.commit();
    select(&running, "section:changes");
    running.command(ROLLBACK, Vec::new()).unwrap();
    assert_eq!(running.host.take_log(), [SHOWN]);
    assert!(commit(&running, "Not now", COMMIT).is_none());
    running.command("git.cancel-rollback", Vec::new()).unwrap();
    assert!(window.lock().rollback.is_none());
    let before = [" M a.txt", " M b.txt", "A  new.txt", "?? u.txt"];
    assert_eq!(status(&fixture, &root), before);

    running.command(ROLLBACK, Vec::new()).unwrap();
    running.host.take_log();
    window.change_the_rollback(|choosing| {
        choosing.toggle(1);
        choosing.toggle_deletes_added();
    });
    running.command(CHOSEN, Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.rolled-back: Rolled back the changes of 2 files: a.txt, new.txt"
    );
    assert_eq!(running.host.take_log(), ["delete new.txt"]);
    let after = [" M b.txt", "?? new.txt", "?? u.txt"];
    assert_eq!(status(&fixture, &root), after);
    assert!(window.lock().rollback.is_none());
}

/// GT-33: with no file chosen nothing is done; an added file alone is asked about in the same way, as git leaves it.
#[test]
fn g38_gt33_an_added_file_is_chosen_too() {
    let fixture = Fixture::new();
    let (root, running) = started(&fixture);
    select(&running, "file:new.txt");
    running.command(ROLLBACK, Vec::new()).unwrap();
    assert_eq!(running.host.take_log(), [SHOWN], "not a question");
    let window = running.git.commit();
    window.change_the_rollback(|choosing| choosing.toggle(0));
    running.command(CHOSEN, Vec::new()).unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-roll-back: "));
    window.change_the_rollback(|choosing| choosing.toggle(0));
    running.command(CHOSEN, Vec::new()).unwrap();
    assert!(running.the_told().ends_with(": new.txt"));
    assert!(running.host.take_log().is_empty(), "it stays on the disk");
    assert!(status(&fixture, &root).contains(&"?? new.txt".to_owned()));
}

/// GT-34: Delete of a row asks the core to delete its files that are on the disk, never a whole section.
#[test]
fn g38_gt34_delete_of_the_selected_file() {
    let fixture = Fixture::new();
    let (root, running) = started(&fixture);
    std::fs::remove_file(root.join("b.txt")).unwrap();
    running
        .command("git.refresh-commit-window", Vec::new())
        .unwrap();
    changes_become(
        &running,
        &[
            "a.txt Modified",
            "b.txt Deleted",
            "new.txt Added",
            "u.txt Untracked",
        ],
    );
    running.host.take_log();
    let deleted = |row: &str| {
        select(&running, row);
        running.command("git.delete-selected", Vec::new()).unwrap();
        running.host.take_log()
    };
    assert_eq!(deleted("file:u.txt"), ["delete u.txt"]);
    for row in ["file:b.txt", "section:changes"] {
        assert!(deleted(row).is_empty(), "{row}");
        assert!(running.the_told().starts_with("git.no-source: "), "{row}");
    }
}

/// GT-36: while Preview Diff is on, one tab shows the difference of the file the person goes to, without the focus; it is
/// on when it is turned on, and off nothing opens.
#[test]
fn g38_gt36_the_preview_goes_from_file_to_file() {
    let fixture = Fixture::new();
    let (_, running) = started(&fixture);
    let follow = |row: &str| {
        select(&running, row);
        running.command("git.follow-selected", Vec::new()).unwrap();
        running.host.take_log()
    };
    assert!(follow("file:a.txt").is_empty(), "it is off");
    running.command("git.preview-diff", Vec::new()).unwrap();
    let preview = ["open-view git.diff preview"];
    assert_eq!(running.host.take_log(), preview);
    assert_eq!(follow("file:b.txt"), preview);
    assert!(follow("section:changes").is_empty(), "no file");
    running.command("git.preview-diff", Vec::new()).unwrap();
    assert!(running.host.take_log().is_empty());
    assert!(follow("file:a.txt").is_empty());
}

/// GT-57: Edit Commit Message changes the message of the last commit and nothing else of it, whatever is chosen; what was
/// typed before comes back after it.
#[test]
fn g38_gt57_only_the_message_of_the_last_commit_changes() {
    let fixture = Fixture::new();
    let (root, running) = started(&fixture);
    let window = running.git.commit();
    window.set_message("The next one".into());
    let tree = fixture.git(&root, &["rev-parse", "HEAD^{tree}"]);
    running
        .command("git.edit-last-message", Vec::new())
        .unwrap();
    assert_eq!(window.lock().message, "b");
    let said = commit(&running, "b, in other words", COMMIT);
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    let log = fixture.git(&root, &["log", "--format=%s"]);
    assert_eq!(log, "b, in other words\nfirst");
    assert_eq!(fixture.git(&root, &["rev-parse", "HEAD^{tree}"]), tree);
    let before = [" M a.txt", " M b.txt", "A  new.txt", "?? u.txt"];
    assert_eq!(status(&fixture, &root), before);
    let state = window.lock();
    assert!(!state.amend && !state.only_message);
    assert_eq!(state.message, "The next one");
}
