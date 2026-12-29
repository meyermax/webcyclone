use super::*;
use crate::{
    api::manifest::StringResource,
    point::TrustLevel,
    testing::{command, notification, plugin},
};

fn registry() -> Registry {
    let registry = Registry::new();
    let mut a = plugin(
        "a",
        vec![
            notification("a.missing", "a.install").into(),
            notification("a.update", "app.trust-project").into(),
        ],
    );
    a.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"TypeScript %{version}\"".into(),
    }];
    // PL-9: open to third-party plugins too (`registry::tests`, `ar5_…`).
    registry.register(a, TrustLevel::BuiltIn).unwrap();
    registry
}

fn version(version: &str) -> Vec<MessageArgument> {
    Message::new("").with("version", version).arguments
}

fn shown(store: &NotificationStore) -> Vec<(String, String)> {
    let shown = store.shown("en").into_iter();
    shown
        .map(|notification| (notification.id, notification.text))
        .collect()
}

fn pair(id: &str, text: &str) -> (String, String) {
    (id.to_owned(), text.to_owned())
}

#[test]
fn nav1_a_notification_is_shown_until_it_is_hidden() {
    let store = NotificationStore::new(registry());
    let mut updates = store.subscribe();
    store.show("a.missing".into(), version("7")).unwrap();
    assert!(updates.try_next().contains("a.missing"));
    let first = store.shown("en").remove(0);
    assert_eq!(first.severity, Severity::Warning);
    assert_eq!(first.text, "TypeScript 7");
    assert_eq!(first.actions[0].command, "a.install");
    assert_eq!(first.actions[0].title, "TypeScript %{version}");
    store.hide("a.missing".into()).unwrap();
    assert!(updates.try_next().contains("a.missing"));
    assert!(store.shown("en").is_empty());
    store.hide("a.missing".into()).unwrap();
    assert!(updates.try_next().is_empty());
}

/// Nagging does not move it around.
#[test]
fn nav1_a_notification_that_is_shown_again_stays_where_it_is() {
    let store = NotificationStore::new(registry());
    store.show("a.update".into(), version("7")).unwrap();
    store.show("a.missing".into(), Vec::new()).unwrap();
    let mut updates = store.subscribe();
    store.show("a.update".into(), version("7")).unwrap();
    assert!(updates.try_next().is_empty(), "nothing changed");
    store.show("a.update".into(), version("8")).unwrap();
    let expected = [
        pair("a.update", "TypeScript 8"),
        pair("a.missing", "TypeScript %{version}"),
    ];
    assert_eq!(shown(&store), expected);
    // Hidden and shown: the last one.
    store.hide("a.update".into()).unwrap();
    store.show("a.update".into(), version("8")).unwrap();
    assert_eq!(shown(&store)[1].0, "a.update");
}

#[test]
fn rel1_the_notification_of_a_removed_plugin_is_not_shown() {
    let registry = registry();
    let store = NotificationStore::new(registry.clone());
    store.show("a.missing".into(), version("7")).unwrap();
    registry.unregister("a").unwrap();
    assert!(store.shown("en").is_empty());
    let error = store.show("a.missing".into(), Vec::new()).unwrap_err();
    assert_eq!(error.code, "notifications.unknown");
    let again = plugin(
        "a",
        vec![
            command("a.x").into(),
            notification("a.missing", "a.x").into(),
        ],
    );
    let again = crate::api::Plugin {
        handlers: crate::testing::handlers(|_| std::future::ready(Ok(()))),
        ..again
    };
    registry.register(again, TrustLevel::BuiltIn).unwrap();
    assert!(store.shown("en").is_empty());
    store.show("a.missing".into(), Vec::new()).unwrap();
    assert_eq!(lock(&store.state).shown.len(), 1, "the old one is gone");
}

/// Question 19 of docs/decisions/0050 (docs/decisions/0061): what only informs hides by itself, unless it was
/// shown again meanwhile; a warning or a notification with buttons does not; the history keeps what was shown,
/// at most `HISTORY`, the latest first.
#[test]
fn pl9_what_only_informs_hides_by_itself_and_stays_in_the_history() {
    let registry = registry();
    let informs = Notification {
        severity: Severity::Information,
        actions: Vec::new(),
        ..notification("b.done", "b.x")
    };
    let offers = Notification {
        severity: Severity::Information,
        ..notification("b.offer", "b.x")
    };
    let b = plugin(
        "b",
        vec![command("b.x").into(), informs.into(), offers.into()],
    );
    let b = crate::api::Plugin {
        handlers: crate::testing::handlers(|_| std::future::ready(Ok(()))),
        ..b
    };
    registry.register(b, TrustLevel::BuiltIn).unwrap();
    let store = NotificationStore::new(registry);
    store.show("b.done".into(), Vec::new()).unwrap();
    store.show("b.offer".into(), Vec::new()).unwrap();
    store.show("a.missing".into(), version("7")).unwrap();
    let hides: Vec<_> = store
        .shown("en")
        .iter()
        .map(|shown| shown.hides_by_itself)
        .collect();
    assert_eq!(hides, [true, false, false]);
    let first = store.shown("en")[0].show;
    let mut updates = store.subscribe();
    // The same again counts its time again.
    store.show("b.done".into(), Vec::new()).unwrap();
    assert!(updates.try_next().contains("b.done"));
    store.hide_shown("b.done", first);
    assert_eq!(shown(&store).len(), 3, "shown again meanwhile");
    let again = store.shown("en")[0].show;
    assert!(again > first);
    store.hide_shown("b.done", again);
    store.hide_shown("b.offer", store.shown("en")[0].show);
    store.hide_shown("a.missing", store.shown("en")[1].show);
    let ids: Vec<_> = shown(&store).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids, ["b.offer", "a.missing"], "only the one that informs");

    let history = store.history("en").into_iter();
    let history: Vec<_> = history.map(|shown| shown.id).collect();
    assert_eq!(history, ["b.done", "a.missing", "b.offer", "b.done"]);
    for number in 0..HISTORY {
        store
            .show("a.missing".into(), version(&number.to_string()))
            .unwrap();
    }
    let history = store.history("en");
    assert_eq!(history.len(), HISTORY);
    assert_eq!(history[0].text, format!("TypeScript {}", HISTORY - 1));
}

/// What the window of the history shows of an entry: its text, whether it was read, whether its buttons act.
fn entries(store: &NotificationStore) -> Vec<(String, bool, bool)> {
    let past = store.past("en").into_iter();
    past.map(|past| (past.notification.text, past.is_read, past.can_act))
        .collect()
}

/// U12: the person who closes a notification has read it, and its buttons stay; the plugin that hides it says it is over.
#[test]
fn u12_what_the_person_closed_can_be_acted_on_and_what_is_over_can_not() {
    let store = NotificationStore::new(registry());
    let entry = |text: &str, is_read, can_act| (text.to_owned(), is_read, can_act);
    store.show("a.missing".into(), version("7")).unwrap();
    assert_eq!(entries(&store), [entry("TypeScript 7", false, true)]);
    store.close("a.missing");
    assert!(store.shown("en").is_empty());
    assert_eq!(entries(&store), [entry("TypeScript 7", true, true)]);
    assert!(!store.past("en")[0].is_answered);
    store.answer("a.missing");
    assert!(store.past("en")[0].is_answered);

    // One more is about something else: only the last one has the buttons.
    store.show("a.missing".into(), version("8")).unwrap();
    assert_eq!(
        entries(&store),
        [
            entry("TypeScript 8", false, true),
            entry("TypeScript 7", true, false)
        ]
    );
    let mut updates = store.subscribe();
    store.close("a.missing");
    updates.try_next();
    store.hide("a.missing".into()).unwrap();
    assert!(
        updates.try_next().contains("a.missing"),
        "the history changed"
    );
    assert_eq!(entries(&store)[0], entry("TypeScript 8", true, false));
    store.hide("a.missing".into()).unwrap();
    assert!(updates.try_next().is_empty());
}

/// U12: seeing the history reads it all; an entry that is taken out takes its card along, and only its own.
#[test]
fn u12_the_history_is_read_and_forgotten() {
    let store = NotificationStore::new(registry());
    store.show("a.missing".into(), version("7")).unwrap();
    store.show("a.update".into(), version("7")).unwrap();
    assert!(store.read_all());
    assert!(!store.read_all());
    assert!(entries(&store).iter().all(|(_, is_read, _)| *is_read));

    store.show("a.missing".into(), version("8")).unwrap();
    let shows: Vec<u64> = store
        .past("en")
        .iter()
        .map(|past| past.notification.show)
        .collect();
    let [latest, _, first] = shows[..] else {
        panic!("{shows:?}");
    };
    store.forget(first);
    assert_eq!(store.past("en").len(), 2);
    assert_eq!(store.shown("en").len(), 2, "the card is of the later one");
    store.forget(latest);
    let ids: Vec<String> = store.shown("en").into_iter().map(|it| it.id).collect();
    assert_eq!(ids, ["a.update"]);
    store.forget(latest);
    assert_eq!(store.past("en").len(), 1);
}

/// U40: who asked to be asked decides whether one of its kind is shown and kept, until they are gone; the other kinds ask
/// nobody. They may look at the store meanwhile.
#[test]
fn u40_one_of_a_kind_is_shown_when_who_is_asked_says_so() {
    let store = NotificationStore::new(registry());
    let own = store.clone();
    let asked: Arc<AskedFirst> = Arc::new(move |arguments: &[MessageArgument]| {
        assert!(own.shown("en").len() < 2);
        arguments[0].value == "8"
    });
    store.ask_first("a.missing", &asked);
    store.show("a.missing".into(), version("7")).unwrap();
    assert!(store.shown("en").is_empty() && store.past("en").is_empty());
    store.show("a.missing".into(), version("8")).unwrap();
    assert_eq!(store.shown("en")[0].text, "TypeScript 8");
    store.show("a.update".into(), version("7")).unwrap();
    assert_eq!(store.shown("en").len(), 2);
    drop(asked);
    store.show("a.missing".into(), version("9")).unwrap();
    assert_eq!(store.past("en").len(), 3);
}

/// U40: a kind the person does not want on the screen is in the history only; when it comes back, the old one does not.
#[test]
fn u40_a_quiet_kind_is_in_the_history_only() {
    let store = NotificationStore::new(registry());
    let mut updates = store.subscribe();
    store.set_quiet(BTreeSet::from(["a.missing".to_owned()]));
    assert!(updates.try_next().is_empty(), "nothing is shown of it");
    store.show("a.missing".into(), version("7")).unwrap();
    store.show("a.update".into(), version("7")).unwrap();
    let on_the_screen = |store: &NotificationStore| -> Vec<String> {
        store.shown("en").into_iter().map(|it| it.id).collect()
    };
    assert_eq!(on_the_screen(&store), ["a.update"]);
    let past = store.past("en");
    let past: Vec<_> = past
        .iter()
        .map(|past| (past.notification.id.as_str(), past.shown))
        .collect();
    assert_eq!(past, [("a.update", true), ("a.missing", false)]);
    // The same again is no news.
    store.show("a.missing".into(), version("7")).unwrap();
    assert_eq!(store.past("en").len(), 2);

    let mut updates = store.subscribe();
    store.set_quiet(BTreeSet::from(["a.update".to_owned()]));
    let changed = updates.try_next();
    assert!(changed.contains("a.missing") && changed.contains("a.update"));
    assert!(on_the_screen(&store).is_empty());
    store.show("a.missing".into(), version("7")).unwrap();
    assert_eq!(on_the_screen(&store), ["a.missing"]);
}

/// A third-party plugin with ten notifications `acme.loud.n0`… beside the built-in `a`.
fn with_a_loud_plugin() -> Registry {
    let registry = registry();
    let mut contributions: Vec<crate::api::manifest::Contribution> =
        vec![command("acme.loud.go").into()];
    for i in 0..10 {
        contributions.push(notification(&format!("acme.loud.n{i}"), "acme.loud.go").into());
    }
    let mut loud = plugin("acme.loud", contributions);
    loud.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Loud %{version}\"".into(),
    }];
    loud.handlers = crate::testing::handlers(|_| std::future::ready(Ok(())));
    registry.register(loud, TrustLevel::ThirdParty).unwrap();
    registry
}

/// PL-16, UI-1, docs/decisions/0216: a third-party plugin that shows a notification after another takes neither the
/// screen nor the history: three of its cards at once, the last ones, and twenty entries; what the others said stays.
#[test]
fn s7_pl16_a_loud_plugin_pushes_nobody_out() {
    let store = NotificationStore::new(with_a_loud_plugin());
    store.show("a.missing".into(), version("7")).unwrap();
    let mut updates = store.subscribe();
    for i in 0..10 {
        let _ = updates.try_next();
        store.show(format!("acme.loud.n{i}"), version("1")).unwrap();
    }
    let ids = || -> Vec<String> { shown(&store).into_iter().map(|(id, _)| id).collect() };
    let last = ["a.missing", "acme.loud.n7", "acme.loud.n8", "acme.loud.n9"];
    assert_eq!(ids(), last);
    let changed = updates.try_next();
    let expected = ["acme.loud.n6", "acme.loud.n9"].map(str::to_owned);
    assert_eq!(
        changed,
        expected.into(),
        "the window hears of the one that left too"
    );
    for i in 0..HISTORY * 3 {
        store
            .show("acme.loud.n1".into(), version(&i.to_string()))
            .unwrap();
    }
    let past = store.past("en");
    let of = |plugin: &str| past.iter().filter(|past| past.plugin == plugin).count();
    assert_eq!(of("acme.loud"), HISTORY_OF_A_PLUGIN);
    assert_eq!(of("a"), 1, "what the program said is still there");
    let newest = format!("Loud {}", HISTORY * 3 - 1);
    assert_eq!(past[0].notification.text, newest, "its last ones stay");
    // A built-in plugin has the whole history, as before.
    for i in 0..HISTORY + 5 {
        store
            .show("a.update".into(), version(&i.to_string()))
            .unwrap();
    }
    assert_eq!(store.past("en").len(), HISTORY);
}

/// PL-16, REL-1: the history keeps no megabytes of what a third-party plugin said.
#[test]
fn s7_pl16_the_history_keeps_no_megabytes_of_a_plugin() {
    let store = NotificationStore::new(with_a_loud_plugin());
    let long = "x".repeat(4 << 20);
    store.show("acme.loud.n1".into(), version(&long)).unwrap();
    store.show("a.missing".into(), version(&long)).unwrap();
    let kept = |plugin: &str| -> usize {
        let past = store.past("en").into_iter();
        let past = past.filter(|past| past.plugin == plugin);
        past.flat_map(|past| past.arguments)
            .map(|argument| argument.value.chars().count())
            .sum()
    };
    assert_eq!(kept("acme.loud"), crate::shown::SHOWN_TEXT + 1);
    assert_eq!(
        kept("a"),
        4 << 20,
        "the words of the program are as they are"
    );
}
