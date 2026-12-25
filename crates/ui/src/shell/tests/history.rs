//! The window Notifications (U12, docs/decisions/0188): what is in it, the dot of its button, and what its buttons do.

use std::sync::atomic::Ordering;

use rune::Runtime;
use webcyclone_core::{
    HIDES_AFTER,
    api::{diagnostics::Severity, notifications::Notifications as _},
};

use super::{command, error, opened, plugin, with_t};
use crate::{
    shell::{
        cards,
        history::{self, CLEAR_KEY, Entry, TOGGLE, UNREAD_KEY, WINDOW, action_key, remove_key},
        stripes,
    },
    testing::{click, element, element_text, settle, wait_until},
    window::State,
};

/// The entries of the history, as "suggestion: text" for the ones that wait for the person.
fn entries(s: &State) -> Vec<String> {
    let history = s.shell.history.borrow();
    let entries = history.entries().iter().map(|entry| {
        let text = entry.text.lines().next().unwrap_or_default();
        match entry.is_suggestion {
            true => format!("suggestion: {text}"),
            false => text.to_owned(),
        }
    });
    entries.collect()
}

fn entry(s: &State, words: &str) -> Entry {
    let history = s.shell.history.borrow();
    let entry = history.entries().iter().find(|it| it.text.contains(words));
    entry.unwrap_or_else(|| panic!("no {words}")).clone()
}

fn unread(rt: &Runtime<State>) -> Option<Severity> {
    let unread = rt.state.shell.history.borrow().unread();
    assert_eq!(rt.find(UNREAD_KEY).is_some(), unread.is_some());
    unread
}

/// U12, UI-86: a card that is gone is in the window, the one with buttons above; the button of the window has a dot until the
/// window is shown; a button there does what the one of the card does, and the entry waits no more.
#[test]
fn u12_a_missed_card_is_found_in_the_window() {
    let project = with_t();
    let mut rt = opened(&project);
    let store = rt.state.project.as_ref().unwrap().services.clone();
    let store = store.notifications;
    assert_eq!(unread(&rt), None);
    store.show("t.info".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the first card", |s| entries(s).len() == 1);
    settle(&mut rt, 2);
    assert_eq!(unread(&rt), Some(Severity::Information));
    store.show("t.install".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the second card", |s| entries(s).len() == 2);
    settle(&mut rt, 2);
    assert_eq!(unread(&rt), Some(Severity::Warning), "the more severe one");
    let button = element_text(&rt, &stripes::button_key(WINDOW)).unwrap();
    assert!(button.contains("Notifications, unread"), "{button}");

    // Closed without an answer: it still waits, but was read.
    let card = cards::notification_key("t.install");
    settle(&mut rt, 60);
    click(&mut rt, &cards::close_key(&card));
    wait_until(&mut rt, "the card is closed", |s| {
        entry(s, "packages").is_read
    });
    assert_eq!(unread(&rt), Some(Severity::Information));

    command(&mut rt, TOGGLE);
    assert!(rt.state.shell.places.has_focus(WINDOW));
    assert_eq!(unread(&rt), None, "what is seen is read");
    let install = entry(&rt.state, "packages").source.key();
    let info = entry(&rt.state, "Pushed").source.key();
    let top = |rt: &Runtime<State>, key: &str| element(rt, key).rect[1];
    assert!(top(&rt, history::SUGGESTIONS_KEY) < top(&rt, &install));
    assert!(top(&rt, &install) < top(&rt, history::TIMELINE_KEY));
    assert!(top(&rt, history::TIMELINE_KEY) < top(&rt, &info));

    let installs = plugin::INSTALLS.load(Ordering::SeqCst);
    click(&mut rt, &action_key(&install, 0));
    wait_until(&mut rt, "the command ran", |s| {
        plugin::INSTALLS.load(Ordering::SeqCst) == installs + 1
            && !entry(s, "packages").is_suggestion
    });
    settle(&mut rt, 2);
    assert!(rt.find(history::SUGGESTIONS_KEY).is_none());
    assert!(
        rt.find(&action_key(&install, 0)).is_some(),
        "once more, later"
    );

    // The plugin says that it is over.
    store.hide("t.install".into()).unwrap();
    wait_until(&mut rt, "nothing to press", |s| {
        entry(s, "packages").actions.is_empty()
    });
    settle(&mut rt, 2);
    assert!(rt.find(&action_key(&install, 0)).is_none());
}

/// U12: Clear All takes what waits for nobody, the cross one entry, and its card goes with it.
#[test]
fn u12_the_history_is_cleared() {
    let project = with_t();
    let mut rt = opened(&project);
    let store = rt.state.project.as_ref().unwrap().services.clone();
    let store = store.notifications;
    store.show("t.info".into(), Vec::new()).unwrap();
    store.show("t.install".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "the cards", |s| entries(s).len() == 2);
    command(&mut rt, TOGGLE);
    click(&mut rt, CLEAR_KEY);
    settle(&mut rt, 2);
    assert_eq!(
        entries(&rt.state),
        ["suggestion: The packages are not installed"]
    );
    wait_until(&mut rt, "its card is gone", |s| {
        s.shell.cards.notifications.len() == 1
    });
    let install = entry(&rt.state, "packages").source.key();
    click(&mut rt, &remove_key(&install));
    wait_until(&mut rt, "no cards", |s| {
        s.shell.cards.notifications.is_empty()
    });
    settle(&mut rt, 2);
    assert!(entries(&rt.state).is_empty());
    let list = element_text(&rt, history::LIST_KEY).unwrap();
    assert!(list.contains("No notifications"), "{list}");
}

/// U12: a command that did not work and what is not used are in the history with all their errors, though a card names five;
/// what is not true any more leaves it.
#[test]
fn u12_the_messages_of_the_window_are_in_the_history() {
    let project = with_t();
    let mut rt = opened(&project);
    let messages = rt.state.project.as_ref().unwrap().messages.clone();
    messages.command_failed(error("f"));
    wait_until(&mut rt, "the card", |s| s.shell.cards.commands.len() == 1);
    settle(&mut rt, (HIDES_AFTER.as_secs_f64() * 60.) as usize + 30);
    assert!(rt.state.shell.cards.commands.is_empty());
    let failed = entry(&rt.state, "error f");
    assert_eq!(failed.title.as_deref(), Some("The action did not work"));
    assert!(!failed.is_read, "nobody closed its card");

    let names = ["a1", "a2", "a3", "a4", "a5", "a6"];
    messages.not_used(names.map(error).to_vec());
    messages.not_used(vec![error("b1")]);
    wait_until(&mut rt, "both", |s| entries(s).len() == 3);
    let text = entry(&rt.state, "error a1").text;
    assert!(text.contains("error a6"), "{text}");
    messages.withdraw(vec![error("b1")]);
    wait_until(&mut rt, "b1 leaves", |s| entries(s).len() == 2);
    settle(&mut rt, 60);
    click(&mut rt, &cards::close_key(cards::NOT_USED_KEY));
    assert!(entry(&rt.state, "error a1").is_read);
    assert!(!entry(&rt.state, "error f").is_read);

    command(&mut rt, TOGGLE);
    let key = entry(&rt.state, "error f").source.key();
    let drawn = element_text(&rt, &key).unwrap();
    assert!(drawn.contains("Just now"), "{drawn}");
}
