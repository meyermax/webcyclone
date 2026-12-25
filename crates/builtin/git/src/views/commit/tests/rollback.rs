//! Rollback Changes and the preview in the window Commit (G38, GT-33, GT-36, GT-57, docs/decisions/0196).

use super::*;
use crate::commit::{
    Said,
    amended::{CHOOSE, Earlier},
    choosing::{CANCEL_ROLLBACK, Choosing, ROLL_BACK_CHOSEN},
    message::EDIT_LAST,
    selected::{FOLLOW, PREVIEW},
};

fn choosing() -> (Arc<Commit>, Opened) {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    focus(&mut window.rt, CHANGES);
    let tracked = changes()
        .into_iter()
        .filter(|change| change.kind != Kind::Untracked);
    commit.choose_for_rollback(Some(Choosing::of(tracked.collect())));
    window.settle();
    (commit, window)
}

fn chosen(commit: &Commit) -> Vec<String> {
    let state = commit.lock();
    let choosing = state.rollback.as_ref().expect("the files are chosen");
    let chosen = choosing.chosen().map(|change| change.in_project.clone());
    chosen.collect()
}

/// GT-33: the files of the rollback stand in the place of the changes with the focus, all with their flags; Space and a
/// press take one away, the flag above takes all, and Rollback is off with none. The flag that deletes is there for a file
/// that git leaves.
#[test]
fn g38_gt33_the_files_of_a_rollback() {
    let (commit, mut window) = choosing();
    assert!(element(&window.rt, ROLLBACK_LIST).focused);
    assert!(found(&window.rt, CHANGES).is_none() && found(&window.rt, MESSAGE).is_none());
    let all = chosen(&commit);
    assert_eq!(all.len(), 3);
    let flag = |window: &Opened, key: &str| is_checked(&window.rt, key).unwrap();
    assert_eq!(flag(&window, ALL), "checked");
    assert_eq!(flag(&window, DELETES), "unchecked", "of the renamed file");
    window.press(Key::Down);
    window.press(Key::Text(" ".into()));
    assert_eq!(chosen(&commit), [all[0].clone(), all[2].clone()]);
    assert_eq!(flag(&window, ALL), "mixed");
    assert_eq!(label(&window.rt, ALL).as_deref(), Some("2 of 3 files"));
    click(&mut window.rt, &rollback_check_key(&all[1]));
    assert_eq!(chosen(&commit), all);
    click(&mut window.rt, DELETES);
    assert!(commit.lock().rollback.as_ref().unwrap().deletes_added());
    click(&mut window.rt, ROLL_BACK_CHOSEN);
    assert_eq!(window.host.take_ran(), [ROLL_BACK_CHOSEN]);
    click(&mut window.rt, ALL);
    assert!(chosen(&commit).is_empty());
    assert!(is_off(&window.rt, ROLL_BACK_CHOSEN));
}

/// GT-33: Escape and the button are Cancel; the changes come back with the focus.
#[test]
fn g38_gt33_the_rollback_is_cancelled() {
    let (commit, mut window) = choosing();
    window.press(Key::Escape);
    click(&mut window.rt, CANCEL_ROLLBACK);
    assert_eq!(window.host.take_ran(), [CANCEL_ROLLBACK; 2]);
    focus(&mut window.rt, ROLLBACK_LIST);
    commit.choose_for_rollback(None);
    window.settle();
    assert!(element(&window.rt, CHANGES).focused);
    assert!(found(&window.rt, ROLLBACK_LIST).is_none());
}

/// GT-36: while the preview is on, the keys and a press that go to a file show it.
#[test]
fn g38_gt36_the_preview_follows_the_selection() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    focus(&mut window.rt, CHANGES);
    window.press(Key::Down);
    assert!(window.host.take_ran().is_empty());
    assert_eq!(
        is_checked(&window.rt, PREVIEW).as_deref(),
        Some("unchecked")
    );
    commit.set_previews(true);
    window.settle();
    assert_eq!(is_checked(&window.rt, PREVIEW).as_deref(), Some("checked"));
    window.press(Key::Down);
    click(&mut window.rt, &change_key("file:notes.txt"));
    assert_eq!(window.host.take_ran(), [FOLLOW; 2]);
}

/// GT-57: what the last commit said has Edit Commit Message; while only the message changes the window says so in the place
/// of the count.
#[test]
fn g38_gt57_the_message_of_the_last_commit() {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.lock().last_commit = Some(LastCommit {
        id: "abc".into(),
        message: "Fix".into(),
        has_parent: true,
    });
    commit.lock().said = Some(Said::Committed {
        commit: "abc".into(),
        subject: "Fix".into(),
    });
    let mut window = open(&commit, TestShelf::default());
    click(&mut window.rt, EDIT_LAST);
    assert_eq!(window.host.take_ran(), [EDIT_LAST]);
    assert!(commit.edit_the_last_message());
    window.settle();
    let count = label(&window.rt, "commit-count");
    let only = "Only the message of the last commit changes";
    assert_eq!(count.as_deref(), Some(only));
    assert_eq!(commit.lock().message, "Fix");
}

/// GT-47: while the last commit is amended its files are a section with flags, after the changes; Space takes one out. What
/// an earlier commit is joined by is said over the message, and the flag Amend is on for it too.
#[test]
fn g38_gt47_the_files_of_the_last_commit_have_flags() {
    let commit = Commit::new();
    commit.set_changes(changes());
    commit.set_last_commit(Some(LastCommit {
        id: "abc".into(),
        message: "Fix".into(),
        has_parent: true,
    }));
    commit.set_last_files(vec![
        change("src/a.ts", Kind::Modified),
        change("z.ts", Kind::Added),
    ]);
    let mut window = open(&commit, TestShelf::default());
    assert_eq!(window.drawn(CHANGES).len(), 6);
    commit.set_amend(true);
    commit.set_cursor(Some("amended:z.ts".into()));
    window.settle();
    focus(&mut window.rt, CHANGES);
    window.press(Key::Text(" ".into()));
    assert_eq!(
        window.drawn(CHANGES)[6..],
        [
            "[-] Files of the Last Commit · 2 files",
            "  [x] a.ts · src",
            "  [ ] z.ts",
        ]
    );
    commit.amend_earlier(Some(Earlier {
        id: "def0".into(),
        short: "def".into(),
        subject: "Parse".into(),
        message: "Parse".into(),
    }));
    window.settle();
    assert_eq!(window.drawn(CHANGES).len(), 6);
    assert_eq!(is_checked(&window.rt, AMEND).as_deref(), Some("checked"));
    let joins = element(&window.rt, JOINS).text;
    let expected = "Joins def Parse at the next git rebase --autosquash";
    assert_eq!(joins.as_deref(), Some(expected));
    click(&mut window.rt, CHOOSE);
    assert_eq!(window.host.take_ran(), [CHOOSE]);
}
