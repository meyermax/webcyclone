//! The window Notifications (U12, docs/decisions/0188): what is in it, the dot of its button, and what its buttons do.

use std::sync::atomic::Ordering;

use rune::Runtime;
use webcyclone_core::{
    HIDES_AFTER, SettingsLayer,
    api::{
        diagnostics::Severity, notifications::Notifications as _, settings::Settings as _,
        values::Value,
    },
};

use super::{command, error, opened, plugin, with_t};
use crate::{
    shell::{
        cards,
        history::{
            self, CLEAR_KEY, Entry, KINDS_TAB, TOGGLE, UNREAD_KEY, WINDOW, action_key,
            kinds::{How, SETTING, choice_key},
            remove_key,
        },
        stripes,
    },
    testing::{click, element, element_text, settle, wait_until},
    tool_windows::content_tab_key,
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

/// U40, UI-87: the tab Kinds chooses how a kind is heard of: only in the window, or nowhere; the setting is the person's, so
/// the one of a project silences nothing.
#[test]
fn u40_a_kind_is_only_in_the_window_or_nowhere() {
    let project = with_t();
    let mut rt = opened(&project);
    let store = rt.state.project.as_ref().unwrap().services.clone();
    let store = store.notifications;
    command(&mut rt, TOGGLE);
    click(&mut rt, &content_tab_key(WINDOW, KINDS_TAB));
    settle(&mut rt, 2);
    let kind = element_text(&rt, "notification-kind-t.info").unwrap();
    assert!(kind.contains("Pushed … commits"), "{kind}");
    let checked = |rt: &Runtime<State>, how: How| {
        let choice = element_text(rt, &choice_key("t.info", how)).unwrap();
        !choice.contains("unchecked")
    };
    assert!(checked(&rt, How::Card) && !checked(&rt, How::Window));

    let choose = |rt: &mut Runtime<State>, how: How, line: &str| {
        // The kinds of the core are before the ones of the test: a person scrolls to the row.
        let choice = choice_key("t.info", how);
        let shown = choice.clone();
        rt.update(move |_, tx| tx.scroll_into_view(shown));
        settle(rt, 20);
        click(rt, &choice);
        let value = Value::Texts(vec![line.to_owned()]);
        wait_until(rt, "the setting", |s| {
            let settings = &s.project.as_ref().unwrap().settings;
            settings.get(SETTING.into()).as_ref() == Ok(&value)
        });
        settle(rt, 2);
        assert!(checked(rt, how));
    };
    choose(&mut rt, How::Window, "t.info: window");
    command(&mut rt, TOGGLE);
    store.show("t.info".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "it is in the history", |s| entries(s).len() == 1);
    settle(&mut rt, 2);
    assert!(rt.state.shell.cards.notifications.is_empty(), "no card");
    assert_eq!(unread(&rt), Some(Severity::Information));

    command(&mut rt, TOGGLE);
    choose(&mut rt, How::Off, "t.info: off");
    wait_until(&mut rt, "nowhere", |s| entries(s).is_empty());
    assert_eq!(unread(&rt), None);

    let settings = rt.state.project.as_ref().unwrap().settings.clone();
    let of_the_project = Value::Texts(vec!["t.install: off".into()]);
    let call = settings.set(SettingsLayer::Project, SETTING, of_the_project);
    call.unwrap().detach();
    wait_until(&mut rt, "the value of the project", |s| {
        let settings = &s.project.as_ref().unwrap().settings;
        settings.origin(SETTING) == Ok(Some(SettingsLayer::Project))
    });
    store.show("t.install".into(), Vec::new()).unwrap();
    wait_until(&mut rt, "its card", |s| {
        s.shell.cards.notifications.len() == 1
    });
}

/// U40, UI-89: the commands close the card at the top, or all of them; what they said stays in the history.
#[test]
fn u40_the_cards_are_closed_by_commands() {
    let project = with_t();
    let mut rt = opened(&project);
    let services = rt.state.project.as_ref().unwrap().services.clone();
    let messages = rt.state.project.as_ref().unwrap().messages.clone();
    services
        .notifications
        .show("t.info".into(), Vec::new())
        .unwrap();
    services
        .notifications
        .show("t.install".into(), Vec::new())
        .unwrap();
    messages.not_used(vec![error("a")]);
    wait_until(&mut rt, "the cards", |s| {
        s.shell.cards.notifications.len() == 2 && s.shell.cards.not_used.len() == 1
    });
    command(&mut rt, cards::CLOSE_FIRST);
    assert!(
        rt.state.shell.cards.not_used.is_empty(),
        "the one at the top"
    );
    assert_eq!(rt.state.shell.cards.notifications.len(), 2);
    command(&mut rt, cards::CLOSE_FIRST);
    let left: Vec<&str> = rt
        .state
        .shell
        .cards
        .notifications
        .iter()
        .map(|it| &*it.id)
        .collect();
    assert_eq!(left, ["t.install"]);
    services
        .notifications
        .show("t.info".into(), Vec::new())
        .unwrap();
    messages.command_failed(error("b"));
    wait_until(&mut rt, "one more of each", |s| {
        s.shell.cards.notifications.len() == 2 && s.shell.cards.commands.len() == 1
    });
    command(&mut rt, cards::CLOSE_ALL);
    let cards = &rt.state.shell.cards;
    assert!(cards.notifications.is_empty() && cards.commands.is_empty());
    assert_eq!(entries(&rt.state).len(), 5);
    assert_eq!(unread(&rt), None);
}
