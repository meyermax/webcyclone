//! What is about the message in the window Commit (G7, GT-40, GT-41, GT-46, GT-50, docs/decisions/0196).

use super::*;
use crate::commit::message::{HISTORY, TOGGLE_HOOKS};

/// GT-41, GT-50: beside Amend are the flag of the hooks, on until it is turned off, and at the right the button of the
/// messages before; each runs its command.
#[test]
fn g7_what_is_above_the_message() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    let on = |window: &Opened| is_checked(&window.rt, HOOKS);
    assert_eq!(on(&window).as_deref(), Some("checked"));
    let why = element(&window.rt, HOOKS).description;
    assert!(why.is_some_and(|why| why.contains("--no-verify")));
    let rect = |key: &str| element(&window.rt, key).rect;
    let (amend, hooks, history) = (rect(AMEND), rect(HOOKS), rect(HISTORY));
    assert!(amend[0] + amend[2] < hooks[0] && hooks[0] + hooks[2] < history[0]);
    assert_eq!((amend[1], amend[3]), (hooks[1], hooks[3]));
    let place = rect("commit-message-place");
    assert!(((history[0] + history[2]) - (place[0] + place[2])).abs() < 1.);
    click(&mut window.rt, HOOKS);
    click(&mut window.rt, HISTORY);
    assert_eq!(window.host.take_ran(), [TOGGLE_HOOKS, HISTORY]);
    commit.set_without_hooks(true);
    window.settle();
    assert_eq!(on(&window).as_deref(), Some("unchecked"));
}

/// GT-46: while something waits the button says what the commit ends.
#[test]
fn g7_gt46_the_button_says_what_the_commit_ends() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    let cases = [
        (Some(Operation::Merge), "Commit Merge"),
        (Some(Operation::CherryPick), "Commit Cherry-Pick"),
        (Some(Operation::Revert), "Commit Revert"),
        (Some(Operation::Rebase), "Commit"),
        (None, "Commit"),
    ];
    for (operation, expected) in cases {
        commit.set_operation(operation);
        window.settle();
        let said = label(&window.rt, COMMIT_BUTTON);
        assert_eq!(said.as_deref(), Some(expected), "{operation:?}");
    }
}

/// GT-40: the command brings the focus into the message, from the list and from the shelf.
#[test]
fn g7_gt40_a_command_asks_for_the_message() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    focus(&mut window.rt, CHANGES);
    commit.ask_for_the_message();
    window.settle();
    assert!(element(&window.rt, MESSAGE).focused);
    commit.ask_to_show(WindowTab::Shelf);
    window.settle();
    assert!(found(&window.rt, MESSAGE).is_none());
    commit.ask_for_the_message();
    window.settle();
    assert!(element(&window.rt, MESSAGE).focused);
    // Once: the person goes where they want then.
    focus(&mut window.rt, CHANGES);
    commit.set_cursor(Some("file:README.md".into()));
    window.settle();
    assert!(element(&window.rt, CHANGES).focused);
}
