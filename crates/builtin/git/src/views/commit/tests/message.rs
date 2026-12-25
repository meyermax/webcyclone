//! What is about the message in the window Commit (G7, G39, GT-40, GT-41, GT-43, GT-46, GT-50, docs/decisions/0196).

use rune::{KeyEvent, Mods};

use super::*;
use crate::commit::{
    Said,
    form::{Limits, REFORMAT},
    message::{HISTORY, TOGGLE_HOOKS},
    start::Start,
};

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

/// GT-40: whatever comes and goes in the tab while a commit is made and after it, the focus stays in the message.
#[test]
fn g7_gt40_the_focus_stays_in_the_message() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    focus(&mut window.rt, MESSAGE);
    let mut lost = Vec::new();
    let mut after = |window: &mut Opened, what: &str| {
        window.settle();
        if !element(&window.rt, MESSAGE).focused {
            lost.push(what.to_owned());
            focus(&mut window.rt, MESSAGE);
        }
    };
    commit.set_message("Fix it and say so in a line that is longer than the first one of a message may be, as this".into());
    after(&mut window, "a remark");
    commit.set_busy(true);
    after(&mut window, "the commit");
    commit.lock().said = Some(Said::Committed {
        commit: "abc".into(),
        subject: "Fix".into(),
    });
    commit.replace_message(String::new());
    commit.set_busy(false);
    after(&mut window, "what the commit said");
    commit.set_changes(Vec::new());
    after(&mut window, "no changes");
    commit.set_changes(changes());
    after(&mut window, "changes again");
    commit.toggle_the_steps();
    after(&mut window, "the flags of the checks");
    commit.set_operation(Some(Operation::Merge));
    after(&mut window, "an operation that waits");
    commit.set_operation(None);
    commit.toggle_the_steps();
    after(&mut window, "neither of them");
    assert!(lost.is_empty(), "the focus went with: {lost:?}");
}

/// GT-40: Cmd+Enter in the message commits, or Ctrl+Enter; Enter alone is a line of it.
#[test]
fn g7_gt40_enter_with_a_modifier_commits_from_the_message() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    focus(&mut window.rt, MESSAGE);
    let mut enter = |mods: Mods| {
        window.rt.key(KeyEvent {
            key: Key::Enter,
            mods,
        });
        window.settle();
        window.host.take_ran()
    };
    let (cmd, ctrl, shift) = (true, true, true);
    let none = Mods::default();
    assert!(enter(none).is_empty());
    assert_eq!(enter(Mods { cmd, ..none }), [COMMIT]);
    assert_eq!(enter(Mods { ctrl, ..none }), [COMMIT]);
    assert!(enter(Mods { cmd, shift, ..none }).is_empty());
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

/// G39, GT-43: what is not right in the message is said under the field, as the person types; Reformat is there for what it
/// can put right. A message that only begins says nothing.
#[test]
fn g39_gt43_the_remarks_under_the_message() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let long = "word ".repeat(20);
    commit.set_start(Start {
        text: long.clone(),
        caret: 4,
    });
    let mut window = open(&commit, TestShelf::default());
    let said = |window: &Opened| {
        let block = found(&window.rt, REMARKS)?;
        Some(words_of(&window.rt, &block))
    };
    assert_eq!(said(&window), None, "it only begins");
    commit.replace_message(long.trim_end().to_owned() + "s");
    window.settle();
    let subject = "The subject has 100 characters, more than 72".to_owned();
    assert_eq!(said(&window), Some(vec![subject]));
    assert!(found(&window.rt, REFORMAT).is_none());

    commit.replace_message(format!("Fix it\n{long}\nfine\n{long}"));
    window.settle();
    let form = [
        "There is no empty line after the subject",
        "2 lines are longer than 72 characters, the first of them is line 2",
    ];
    assert_eq!(said(&window), Some(form.map(str::to_owned).to_vec()));
    let (remarks, button) = (
        element(&window.rt, REMARKS).rect,
        element(&window.rt, COMMIT_BUTTON).rect,
    );
    assert!(remarks[1] + remarks[3] <= button[1]);
    click(&mut window.rt, REFORMAT);
    assert_eq!(window.host.take_ran(), [REFORMAT]);
    commit.reformat(Limits::default());
    window.settle();
    assert_eq!(said(&window), None);
}

/// G39: the caret stands after the number of the task, before the template.
#[test]
fn g39_the_caret_stands_after_the_task() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    commit.set_start(Start {
        text: "ABC-12: \n\nWhy:".into(),
        caret: 8,
    });
    commit.ask_for_the_message();
    window.settle();
    window.press(Key::Text("x".into()));
    assert_eq!(commit.lock().message, "ABC-12: x\n\nWhy:");
}
