use super::*;
use crate::{
    api::{manifest::StringResource, texts::Message},
    point::TrustLevel,
    testing::{plugin, status_item},
};

fn registry() -> Registry {
    let registry = Registry::new();
    let mut a = plugin(
        "a",
        vec![
            StatusItem {
                side: Side::Right,
                order: 5,
                ..status_item("a.server")
            }
            .into(),
            StatusItem {
                side: Side::Left,
                order: -1,
                ..status_item("a.branch")
            }
            .into(),
        ],
    );
    a.manifest.strings = vec![
        StringResource {
            locale: "en".into(),
            toml: "title = \"A\"\nready = \"TypeScript %{version}\"\nbusy = \"Loading\"".into(),
        },
        StringResource {
            locale: "ru".into(),
            toml: "ready = \"TypeScript %{version}: готов\"".into(),
        },
    ];
    // PL-9: open to third-party plugins too (`registry::tests`, `ar5_…`).
    registry.register(a, TrustLevel::BuiltIn).unwrap();
    registry
}

fn status(key: &str) -> Status {
    Status {
        text: Message::new(key).with("version", "7.0.2"),
        tooltip: None,
        level: StatusLevel::Normal,
        command: Some("a.restart".into()),
        icon: None,
    }
}

#[test]
fn ui7_an_item_shows_what_the_plugin_said_last() {
    let items = StatusItems::new(registry());
    let mut updates = items.subscribe();
    assert_eq!(items.items("en"), []);
    let busy = Status {
        level: StatusLevel::Busy,
        tooltip: Some(Message::new("ready").with("version", "7")),
        ..status("busy")
    };
    items.update("a.server".into(), Some(busy)).unwrap();
    items
        .update("a.server".into(), Some(status("ready")))
        .unwrap();
    assert!(updates.try_next().contains("a.server"));
    let shown = items.items("ru").remove(0);
    assert_eq!(shown.id, "a.server");
    assert_eq!(shown.text, "TypeScript 7.0.2: готов");
    assert_eq!((shown.side, shown.order), (Side::Right, 5));
    assert_eq!(shown.level, StatusLevel::Normal);
    assert_eq!(shown.command.as_deref(), Some("a.restart"));
    assert_eq!(shown.tooltip, None);

    items
        .update("a.server".into(), Some(status("ready")))
        .unwrap();
    assert!(updates.try_next().is_empty(), "nothing changed");
    items.update("a.server".into(), None).unwrap();
    assert_eq!(items.items("en"), []);
    assert!(updates.try_next().contains("a.server"));
    items.update("a.server".into(), None).unwrap();
    assert!(updates.try_next().is_empty(), "it was hidden already");
}

/// UI-7, GIT-4 (0.3): the icon of an item is shown before its text: the branch of the repository.
#[test]
fn ui7_an_item_has_the_icon_the_plugin_gave() {
    use crate::api::icons::{ActionIcon, Icon};
    let items = StatusItems::new(registry());
    let branch = Status {
        icon: Some(Icon::Action(ActionIcon::Branch)),
        ..status("ready")
    };
    items.update("a.branch".into(), Some(branch)).unwrap();
    let shown = items.items("en").remove(0);
    assert_eq!(shown.icon, Some(Icon::Action(ActionIcon::Branch)));
    items
        .update("a.branch".into(), Some(status("ready")))
        .unwrap();
    assert_eq!(items.items("en").remove(0).icon, None, "taken away");
}

#[test]
fn ui7_items_are_in_the_order_they_are_drawn() {
    let registry = registry();
    let more = vec![
        StatusItem {
            order: 1,
            ..status_item("b.first")
        }
        .into(),
        StatusItem {
            side: Side::Left,
            order: 0,
            ..status_item("b.left")
        }
        .into(),
    ];
    registry
        .register(plugin("b", more), TrustLevel::BuiltIn)
        .unwrap();
    let items = StatusItems::new(registry);
    for id in ["a.server", "a.branch"] {
        items.update(id.into(), Some(status("ready"))).unwrap();
    }
    for id in ["b.first", "b.left"] {
        items.update(id.into(), Some(status("title"))).unwrap();
    }
    let items = items.items("en").into_iter().map(|item| item.id);
    let expected = ["a.branch", "b.left", "b.first", "a.server"];
    assert_eq!(items.collect::<Vec<_>>(), expected);
}

#[test]
fn rel1_the_item_of_a_removed_plugin_is_not_shown() {
    let registry = registry();
    let items = StatusItems::new(registry.clone());
    items
        .update("a.server".into(), Some(status("ready")))
        .unwrap();
    registry.unregister("a").unwrap();
    assert_eq!(items.items("en"), []);
    // The same plugin again says nothing yet.
    let again = plugin("a", vec![status_item("a.server").into()]);
    registry.register(again, TrustLevel::BuiltIn).unwrap();
    assert_eq!(items.items("en"), []);
    items
        .update("a.server".into(), Some(status("title")))
        .unwrap();
    assert_eq!(lock(&items.state).shown.len(), 1, "the old one is gone");
}

#[test]
fn ag6_an_update_names_an_item_and_texts_of_the_plugin() {
    let items = StatusItems::new(registry());
    let error = items.update("a.other".into(), None).unwrap_err();
    assert_eq!(error.code, "status-bar.unknown");
    let tooltip = Status {
        tooltip: Some(Message::new("absent")),
        ..status("ready")
    };
    for status in [status("absent"), tooltip] {
        let error = items.update("a.server".into(), Some(status)).unwrap_err();
        assert_eq!(error.code, "strings.missing-text");
        assert_eq!(error.place, "plugin a, status item a.server");
    }
    assert_eq!(items.items("en"), []);
}

/// PL-3: a third-party plugin is not woken at the start; its item shows what its manifest says until the plugin
/// says something itself, also nothing.
#[test]
fn pl3_an_item_shows_its_initial_status_until_the_plugin_speaks() {
    let registry = registry();
    let waiting = Status {
        command: Some("b.wake".into()),
        ..status("title")
    };
    let item = StatusItem {
        initial: Some(waiting),
        ..status_item("b.idle")
    };
    registry
        .register(plugin("b", vec![item.into()]), TrustLevel::BuiltIn)
        .unwrap();
    let items = StatusItems::new(registry);
    let mut updates = items.subscribe();
    let shown = items.items("en");
    let shown: Vec<_> = shown
        .iter()
        .map(|item| (item.id.as_str(), item.text.as_str()))
        .collect();
    assert_eq!(shown, [("b.idle", "Title")]);
    assert_eq!(items.items("en")[0].command.as_deref(), Some("b.wake"));

    items
        .update("b.idle".into(), Some(status("title")))
        .unwrap();
    assert!(updates.try_next().contains("b.idle"));
    assert_eq!(items.items("en")[0].command.as_deref(), Some("a.restart"));
    items.update("b.idle".into(), None).unwrap();
    assert_eq!(
        items.items("en"),
        [],
        "hidden by the plugin, not shown as it was"
    );
}
