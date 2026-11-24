use std::{
    future::ready,
    sync::atomic::{AtomicBool, Ordering},
};

use futures_lite::future::block_on;

use super::*;
use crate::{
    api::{
        Handlers,
        commands::{Command, Parameter},
        keymap::KeyBinding,
        manifest::StringResource,
        settings::Setting,
        themes::Theme,
        tool_windows::{ContentKind, ToolWindow},
        values::{Value, ValueKind},
    },
    testing::{command, handlers, plugin, setting, theme, tool_window},
};

fn key_binding(command: &str) -> KeyBinding {
    KeyBinding {
        command: command.into(),
        keys: "cmd-1".into(),
        platforms: Vec::new(),
        context: None,
    }
}

/// With all handlers; they do nothing.
fn full_plugin(id: &str, contributions: Vec<Contribution>) -> Plugin {
    Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin(id, contributions)
    }
}

/// One contribution per point.
fn everything(id: &str) -> Vec<Contribution> {
    vec![
        command(&format!("{id}.command")).into(),
        key_binding(&format!("{id}.command")).into(),
        setting(&format!("{id}.setting"), 1).into(),
        tool_window(&format!("{id}.window"), ContentKind::Tree).into(),
        theme(&format!("{id}.theme")).into(),
    ]
}

fn register(registry: &Registry, plugin: Plugin) -> Result<PluginId, ApiError> {
    registry.register(plugin, TrustLevel::ThirdParty)
}

fn contribution_count(registry: &Registry) -> usize {
    registry.all::<Command>().len()
        + registry.all::<KeyBinding>().len()
        + registry.all::<Setting>().len()
        + registry.all::<ToolWindow>().len()
        + registry.all::<Theme>().len()
}

/// AG-6: every field says something.
fn assert_complete(error: &ApiError) {
    for text in [&error.place, &error.message, &error.expected, &error.fix] {
        assert!(!text.is_empty(), "{error:?}");
    }
}

#[test]
fn ar3_contributions_of_a_registered_plugin_are_found_in_every_point() {
    let registry = Registry::new();
    let plugin = register(&registry, full_plugin("a", everything("a"))).unwrap();

    let found = registry.find::<Command>("a.command").unwrap();
    assert_eq!(found.plugin, plugin);
    assert_eq!(found.value, command("a.command"));
    assert_eq!(
        registry.get::<Command>(found.id).unwrap().value,
        found.value
    );
    let binding = registry.all::<KeyBinding>().remove(0);
    assert_eq!(binding.value, key_binding("a.command"));
    assert_eq!(
        registry.find::<Setting>("a.setting").unwrap().value.default,
        Value::Integer(1)
    );
    assert!(registry.find::<ToolWindow>("a.window").is_some());
    assert!(registry.find::<Theme>("a.theme").is_some());

    assert!(registry.find::<Command>("a.theme").is_none());
    assert!(registry.find::<KeyBinding>("a.command").is_none());
    let points: Vec<_> = registry
        .contributions("a")
        .into_iter()
        .unzip::<_, _, Vec<_>, _>()
        .1;
    assert_eq!(points, ExtensionPoint::ALL);
    assert!(registry.contributions("b").is_empty());
}

#[test]
fn ar3_contributions_are_listed_in_the_order_they_were_added() {
    let registry = Registry::new();
    let ids = ["b.z", "b.a"].map(|id| command(id).into());
    register(&registry, full_plugin("b", ids.into())).unwrap();
    register(&registry, full_plugin("a", vec![command("a.x").into()])).unwrap();
    registry.contribute("b", command("b.m")).unwrap();

    let commands = registry.all::<Command>();
    let ids: Vec<_> = commands.iter().map(|entry| &entry.value.id).collect();
    assert_eq!(ids, ["b.z", "b.a", "a.x", "b.m"]);
}

#[test]
fn pl2_a_registered_plugin_is_described() {
    let registry = Registry::new();
    registry
        .register(plugin("b", Vec::new()), TrustLevel::BuiltIn)
        .unwrap();
    register(&registry, plugin("a", Vec::new())).unwrap();

    let info = registry.plugin("b").unwrap();
    assert_eq!(info.id.as_str(), "b");
    assert_eq!(info.version.to_string(), "1.0.0");
    assert_eq!(info.api_version.to_string(), crate::api::VERSION);
    assert_eq!(info.trust, TrustLevel::BuiltIn);
    let ids: Vec<_> = registry.plugins().into_iter().map(|info| info.id).collect();
    assert_eq!(ids, [PluginId::new("a"), PluginId::new("b")]);
    assert_eq!(registry.plugin("c"), None);
    assert_eq!(registry.stats("b"), Some(PluginStats::default()));
    assert_eq!(registry.stats("c"), None);
}

#[test]
fn ag6_a_plugin_id_can_be_registered_once() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();
    let error = register(&registry, plugin("a", Vec::new())).unwrap_err();
    assert_eq!(error.code, "plugin.duplicate");
    assert_eq!(error.place, "plugin a");
    assert_complete(&error);
    assert_eq!(contribution_count(&registry), 5);

    registry.unregister("a").unwrap();
    register(&registry, plugin("a", Vec::new())).unwrap();
}

#[test]
fn ag6_an_id_in_a_point_can_be_taken_once() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();

    for contribution in everything("a") {
        let is_key_binding = matches!(contribution, Contribution::KeyBinding(_));
        let result = registry.contribute("a", contribution);
        if is_key_binding {
            result.unwrap(); // has no id
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.code, "contribution.duplicate");
            assert_complete(&error);
        }
    }
    let error = registry.contribute("a", command("a.command")).unwrap_err();
    assert_eq!(error.place, "plugin a, command a.command");
    assert_eq!(error.message, "the plugin a already contributes this id");

    // Inside the namespace of the first plugin too.
    registry.contribute("a", command("a.b.c")).unwrap();
    let error = register(&registry, full_plugin("a.b", vec![command("a.b.c").into()])).unwrap_err();
    assert_eq!(error.code, "contribution.duplicate");
    // In one manifest.
    let twice = vec![command("c.x").into(), command("c.x").into()];
    let error = register(&registry, full_plugin("c", twice)).unwrap_err();
    assert_eq!(error.code, "contribution.duplicate");
    assert_eq!(error.message, "the plugin c already contributes this id");
    // The same id in different points is not a duplicate.
    let points = vec![command("d.x").into(), theme("d.x").into()];
    register(&registry, full_plugin("d", points)).unwrap();
}

#[test]
fn ag6_a_plugin_is_registered_with_all_its_contributions_or_not_at_all() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let mut contributions = everything("a");
    contributions.push(command("other.command").into());
    register(&registry, full_plugin("a", contributions)).unwrap_err();

    assert_eq!(registry.plugin("a"), None);
    assert_eq!(contribution_count(&registry), 0);
    assert_eq!(changes.try_next(), None);
}

#[test]
fn ar3_a_contribution_is_removed_alone() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();
    let id = registry.find::<Command>("a.command").unwrap().id;

    registry.withdraw(id).unwrap();
    assert!(registry.find::<Command>("a.command").is_none());
    assert!(registry.get::<Command>(id).is_none());
    assert_eq!(contribution_count(&registry), 4);
    let error = registry.withdraw(id).unwrap_err();
    assert_eq!(error.code, "contribution.unknown");
    assert_complete(&error);

    // The id is free again; the old handle stays dead.
    let again = registry.contribute("a", command("a.command")).unwrap();
    assert_ne!(again, id);
    registry.withdraw(id).unwrap_err();
    // Of the contribution added last too.
    registry.withdraw(again).unwrap();
    let last = registry.contribute("a", command("a.command")).unwrap();
    assert_ne!(last, again);
    for (id, _) in registry.contributions("a") {
        registry.withdraw(id).unwrap();
    }
    assert_eq!(contribution_count(&registry), 0);
}

#[test]
fn ar3_all_contributions_of_a_plugin_are_removed_at_once() {
    let registry = Registry::new();
    register(&registry, full_plugin("a", everything("a"))).unwrap();
    register(&registry, full_plugin("b", everything("b"))).unwrap();

    registry.withdraw_all("a").unwrap();
    assert_eq!(contribution_count(&registry), 5);
    assert!(registry.contributions("a").is_empty());
    assert_eq!(registry.contributions("b").len(), 5);
    registry.contribute("a", command("a.command")).unwrap();

    registry.unregister("b").unwrap();
    assert_eq!(registry.plugin("b"), None);
    assert_eq!(contribution_count(&registry), 1);

    for error in [
        registry.unregister("b").unwrap_err(),
        registry.withdraw_all("b").unwrap_err(),
        registry.contribute("b", command("b.command")).unwrap_err(),
    ] {
        assert_eq!(error.code, "plugin.unknown");
        assert_eq!(error.place, "plugin b");
        assert_complete(&error);
    }
}

#[test]
fn ar5_a_point_can_require_a_trust_level() {
    let registry = Registry::with_required_trust(|point| match point {
        ExtensionPoint::ToolWindows => TrustLevel::BuiltIn,
        _ => TrustLevel::ThirdParty,
    });
    let window = || vec![tool_window("a.window", ContentKind::Tree).into()];

    let error = registry
        .register(full_plugin("a", window()), TrustLevel::ThirdParty)
        .unwrap_err();
    assert_eq!(error.code, "contribution.trust");
    assert_eq!(error.place, "plugin a, tool window a.window");
    assert_eq!(error.expected, "a built-in plugin");
    assert_complete(&error);

    let other = vec![command("a.command").into()];
    registry
        .register(full_plugin("a", other), TrustLevel::ThirdParty)
        .unwrap();
    let error = registry
        .contribute("a", tool_window("a.window", ContentKind::Tree))
        .unwrap_err();
    assert_eq!(error.code, "contribution.trust");

    registry.unregister("a").unwrap();
    registry
        .register(full_plugin("a", window()), TrustLevel::BuiltIn)
        .unwrap();
}

#[test]
fn ar5_the_points_of_stage_1_are_open_to_third_party_plugins() {
    for point in ExtensionPoint::ALL {
        assert_eq!(point.required_trust(), TrustLevel::ThirdParty, "{point}");
    }
    let registry = Registry::new();
    registry
        .register(full_plugin("a", everything("a")), TrustLevel::ThirdParty)
        .unwrap();
}

#[test]
fn pl4_a_plugin_for_another_api_version_is_rejected() {
    let with_api_version = |api_version: &str| {
        let mut plugin = plugin("a", Vec::new());
        plugin.manifest.api_version = api_version.into();
        register(&Registry::new(), plugin)
    };
    with_api_version("0.1.0").unwrap();
    for version in ["0.0.1", "0.1.1", "0.2.0", "1.0.0"] {
        let error = with_api_version(version).unwrap_err();
        assert_eq!(error.code, "plugin.incompatible-api");
        assert_eq!(error.place, "plugin a, api-version");
        assert_eq!(
            error.expected,
            "a version that the API 0.1.0 is compatible with"
        );
        assert_complete(&error);
    }
    for version in ["", "0.1", "^0.1.0", "latest"] {
        let error = with_api_version(version).unwrap_err();
        assert_eq!(error.code, "plugin.invalid-version");
        assert_complete(&error);
    }
}

#[test]
fn ag6_a_broken_manifest_is_reported_with_the_place() {
    let cases: Vec<(&str, &str, Plugin)> = vec![
        ("plugin.invalid-id", "plugin A b", plugin("A b", Vec::new())),
        ("plugin.invalid-version", "plugin a, version", {
            let mut plugin = plugin("a", Vec::new());
            plugin.manifest.version = "one".into();
            plugin
        }),
        ("strings.invalid-resource", "plugin a, strings `ru`", {
            let mut plugin = plugin("a", Vec::new());
            plugin.manifest.strings.push(StringResource {
                locale: "ru".into(),
                toml: "=".into(),
            });
            plugin
        }),
        (
            "contribution.invalid-id",
            "plugin a, command a.X",
            full_plugin("a", vec![command("a.X").into()]),
        ),
        (
            "contribution.foreign-id",
            "plugin a, theme b.theme",
            plugin("a", vec![theme("b.theme").into()]),
        ),
        (
            "contribution.invalid-id",
            "plugin a, key binding cmd-1 of ",
            plugin("a", vec![key_binding("").into()]),
        ),
        (
            "plugin.missing-handler",
            "plugin a, command a.command",
            plugin("a", vec![command("a.command").into()]),
        ),
        (
            "plugin.missing-handler",
            "plugin a, tool window a.window",
            plugin("a", vec![tool_window("a.window", ContentKind::Text).into()]),
        ),
        (
            "commands.duplicate-parameter",
            "plugin a, command a.command",
            {
                let parameter = Parameter {
                    name: "path".into(),
                    kind: ValueKind::Text,
                    required: true,
                };
                let command = Command {
                    parameters: vec![parameter.clone(), parameter],
                    ..command("a.command")
                };
                full_plugin("a", vec![command.into()])
            },
        ),
        ("settings.default-kind", "plugin a, setting a.setting", {
            let setting = Setting {
                kind: ValueKind::Text,
                ..setting("a.setting", 1)
            };
            plugin("a", vec![setting.into()])
        }),
    ];
    for (code, place, plugin) in cases {
        let error = register(&Registry::new(), plugin).unwrap_err();
        assert_eq!((error.code.as_str(), error.place.as_str()), (code, place));
        assert_complete(&error);
    }
}

#[test]
fn qa4_every_text_of_a_contribution_must_be_in_english() {
    for contribution in everything("a") {
        let mut plugin = full_plugin("a", vec![contribution]);
        plugin.manifest.strings[0].locale = "ru".into();
        let is_key_binding = matches!(
            plugin.manifest.contributions[0],
            Contribution::KeyBinding(_)
        );
        match register(&Registry::new(), plugin) {
            Ok(_) => assert!(is_key_binding, "only a key binding shows no text"),
            Err(error) => {
                assert_eq!(error.code, "strings.missing-text");
                assert_complete(&error);
            }
        }
    }
}

#[test]
fn qa4_a_text_comes_from_the_resources_of_the_plugin() {
    let registry = Registry::new();
    let mut translated = plugin("a", Vec::new());
    translated.manifest.strings.push(StringResource {
        locale: "ru".into(),
        toml: "title = \"Заголовок\"".into(),
    });
    register(&registry, translated).unwrap();

    assert_eq!(registry.text("a", "title", "ru"), "Заголовок");
    assert_eq!(registry.text("a", "title", "de"), "Title");
    assert_eq!(registry.text("a", "missing", "en"), "missing");
    assert_eq!(registry.text("b", "title", "en"), "title");
}

#[test]
fn ar3_subscribers_see_the_changes_in_order() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let mut dropped = registry.subscribe();
    let plugin = register(&registry, full_plugin("a", everything("a"))).unwrap();
    let mut late = registry.subscribe();
    let contributions = registry.contributions("a");
    registry.unregister("a").unwrap();

    assert_eq!(
        changes.try_next(),
        Some(Change::PluginRegistered(plugin.clone()))
    );
    for &(id, point) in &contributions {
        let plugin = plugin.clone();
        assert_eq!(
            changes.try_next(),
            Some(Change::Added { point, id, plugin })
        );
    }
    for changes in [&mut changes, &mut late] {
        for &(id, point) in &contributions {
            let plugin = plugin.clone();
            assert_eq!(
                changes.try_next(),
                Some(Change::Removed { point, id, plugin })
            );
        }
        let unregistered = Some(Change::PluginUnregistered(plugin.clone()));
        assert_eq!(changes.try_next(), unregistered);
        assert_eq!(changes.try_next(), None);
    }

    assert!(dropped.try_next().is_some());
    drop(dropped);
    register(&registry, full_plugin("b", everything("b"))).unwrap();
    assert_eq!(lock(&registry.state).subscribers.len(), 2);
    let next = block_on(changes.next());
    assert_eq!(next, Some(Change::PluginRegistered(PluginId::new("b"))));

    drop(registry);
    while late.try_next().is_some() {}
    assert_eq!(block_on(late.next()), None);
}

#[test]
fn rel1_dropped_subscriptions_are_not_collected() {
    let registry = Registry::new();
    let _changes = registry.subscribe();
    for _ in 0..10 {
        drop(registry.subscribe());
    }
    assert_eq!(lock(&registry.state).subscribers.len(), 2);
}

#[test]
fn ar4_a_waiting_subscriber_is_woken_by_a_change_on_another_thread() {
    let registry = Registry::new();
    let mut changes = registry.subscribe();
    let thread = std::thread::spawn({
        let registry = registry.clone();
        move || register(&registry, plugin("a", Vec::new()))
    });
    assert!(matches!(
        block_on(changes.next()),
        Some(Change::PluginRegistered(_))
    ));
    thread.join().unwrap().unwrap();
}

/// REL-1: the handlers are foreign code when they are dropped too.
#[test]
fn rel1_dropping_a_plugin_may_use_the_registry_and_panic() {
    static DROPPED: AtomicBool = AtomicBool::new(false);

    struct UsesRegistryOnDrop(Registry);

    impl Drop for UsesRegistryOnDrop {
        fn drop(&mut self) {
            assert!(self.0.plugins().is_empty());
            DROPPED.store(true, Ordering::Relaxed);
            panic!("dropped");
        }
    }

    let registry = Registry::new();
    let value = UsesRegistryOnDrop(registry.clone());
    let handlers: Handlers = handlers(move |_| {
        let _captured = &value;
        ready(Ok(()))
    });
    let plugin = Plugin {
        handlers,
        ..plugin("a", Vec::new())
    };
    register(&registry, plugin).unwrap();
    registry.unregister("a").unwrap();
    assert!(DROPPED.load(Ordering::Relaxed));
    assert!(registry.plugins().is_empty());
}
