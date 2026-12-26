//! What is looked at before a commit, in the window Commit (G40, GT-52, GT-53, GT-54, docs/decisions/0196).

use std::collections::BTreeSet;

use super::*;
use crate::commit::checks::{ANYWAY, Finding, SHOW, Step, What};

/// GT-52, GT-53: the button beside the history shows the flags of the steps and hides them, each flag runs its command and
/// shows whether its step is on; the message stays under them.
#[test]
fn g40_the_flags_of_the_steps() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    assert!(found(&window.rt, CHECKS).is_none(), "hidden at first");
    let rect = |window: &Opened, key: &str| element(&window.rt, key).rect;
    let (button, history) = (
        rect(&window, SHOW),
        rect(&window, crate::commit::message::HISTORY),
    );
    assert!(button[0] + button[2] <= history[0] && button[1] == history[1]);
    click(&mut window.rt, SHOW);
    assert_eq!(window.host.take_ran(), [SHOW]);
    commit.toggle_the_steps();
    commit.set_steps(BTreeSet::from([Step::Format]));
    window.settle();
    let is_on = |window: &Opened, step: Step| is_checked(&window.rt, step.command());
    let states = Step::ALL.map(|step| is_on(&window, step).unwrap());
    let off = "unchecked";
    assert_eq!(states, [off, "checked", off, off, off]);
    let labels = Step::ALL.map(|step| label(&window.rt, step.command()).unwrap());
    assert_eq!(
        labels,
        [
            "Optimize imports",
            "Reformat code",
            "Check for known errors",
            "Check for new TODO",
            "Run tests",
        ]
    );
    for step in Step::ALL {
        click(&mut window.rt, step.command());
        assert_eq!(window.host.take_ran(), [step.command()]);
    }
    let (block, message) = (rect(&window, CHECKS), rect(&window, "commit-message-place"));
    assert!(block[1] + block[3] <= message[1]);
    commit.toggle_the_steps();
    window.settle();
    assert!(found(&window.rt, CHECKS).is_none());
}

/// GT-53, GT-54: what the checks found is under the buttons with its place, a press brings the file into sight in the list,
/// and Commit Anyway is there; another refusal has neither.
#[test]
fn g40_what_the_checks_found() {
    let commit = Commit::new();
    commit.set_changes(changes());
    let mut window = open(&commit, TestShelf::default());
    let finding = |path: &str, line, what| Finding {
        path: path.into(),
        line,
        what,
    };
    let of_checks = Reason::Checks {
        found: vec![
            finding("", None, What::NoBranch),
            finding("src/core/b.ts", Some(12), What::Note("TODO later".into())),
            finding("notes.txt", None, What::Large(70)),
        ],
        push: false,
    };
    commit.refused(Failure::new(of_checks, ""));
    window.settle();
    let said = label(&window.rt, SAID);
    assert_eq!(said.as_deref(), Some("Not committed: the checks found 3"));
    let lines = [0, 1, 2].map(|index| label(&window.rt, &format!("{FOUND}-{index}")).unwrap());
    assert_eq!(
        lines,
        [
            "HEAD is on no branch: a commit here is easy to lose",
            "src/core/b.ts:12 TODO later",
            "notes.txt is a file of 70 MB",
        ]
    );
    commit.set_cursor(Some("file:README.md".into()));
    window.settle();
    click(&mut window.rt, &format!("{FOUND}-1"));
    window.settle();
    assert_eq!(commit.lock().cursor.as_deref(), Some("file:src/core/b.ts"));
    // The file opens at the line; what has no line only stands in the list.
    assert_eq!(window.host.take_ran(), [JUMP_TO_SOURCE]);
    click(&mut window.rt, &format!("{FOUND}-2"));
    window.settle();
    assert_eq!(commit.lock().cursor.as_deref(), Some("file:notes.txt"));
    assert!(window.host.take_ran().is_empty());
    click(&mut window.rt, ANYWAY);
    assert_eq!(window.host.take_ran(), [ANYWAY]);

    commit.refused(Failure::new(Reason::EmptyMessage, ""));
    window.settle();
    assert!(found(&window.rt, FOUND).is_none() && found(&window.rt, ANYWAY).is_none());
}
