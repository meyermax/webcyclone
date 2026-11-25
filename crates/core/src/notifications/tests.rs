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
    // PL-9: open to third-party plugins.
    registry.register(a, TrustLevel::ThirdParty).unwrap();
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
