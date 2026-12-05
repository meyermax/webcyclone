//! What a third-party plugin may not register (docs/decisions/0084, the findings of the independent review A of
//! stage 4): the keys of the core, a name that speaks for the product, an id in the namespace of the clients of
//! language servers, a command only a person runs in its permissions, a command of another plugin behind its
//! buttons.

use super::*;
use crate::api::keymap::Platform;

fn registered(registry: &Registry, plugin: Plugin) -> Result<(), String> {
    registry
        .register(plugin, TrustLevel::ThirdParty)
        .map(drop)
        .map_err(|error| error.code)
}

fn binding(command: &str, keys: &str, context: Option<&str>) -> KeyBinding {
    KeyBinding {
        command: command.into(),
        keys: keys.into(),
        platforms: Vec::new(),
        context: context.map(str::to_owned),
    }
}

/// Review A, finding A-1 (UI-1, PL-14): a binding of a third-party plugin takes no keys of the default keymap of
/// the core or of a built-in plugin where both may work, nor the start of them or a chord that starts with them
/// (`keymap.taken`); keys nobody uses, and the keys of a built-in plugin where it never works, are its own.
#[test]
fn ui1_pl14_a_third_party_binding_takes_no_keys_of_the_core_or_a_built_in_plugin() {
    let registry = Registry::new();
    let built_in = full_plugin(
        "tool",
        vec![
            command("tool.run").into(),
            binding(
                "tool.run",
                "ctrl-alt-shift-7",
                Some("tool-window == tool.window"),
            )
            .into(),
        ],
    );
    registry.register(built_in, TrustLevel::BuiltIn).unwrap();
    let with = |keys: &str, context: Option<&str>| {
        full_plugin(
            "acme.keys",
            vec![
                command("acme.keys.go").into(),
                binding("acme.keys.go", keys, context).into(),
            ],
        )
    };
    let save = match crate::keymap::current_platform() {
        Platform::Macos => "cmd-s",
        Platform::Windows | Platform::Linux => "ctrl-s",
    };
    for (keys, context) in [
        (save, None),
        (save, Some("editor")),
        (save, Some("!terminal")),
        (&format!("{save} x") as &str, None),
        ("ctrl-alt-shift-7", None),
        ("ctrl-alt-shift-7", Some("tool-window == tool.window")),
    ] {
        assert_eq!(
            registered(&registry, with(keys, context)),
            Err("keymap.taken".to_owned()),
            "{keys} in {context:?}"
        );
    }
    assert_eq!(
        registered(&registry, with("ctrl-alt-shift-9", None)),
        Ok(())
    );
    registry.unregister("acme.keys").unwrap();
    assert_eq!(
        registered(
            &registry,
            with("ctrl-alt-shift-7", Some("tool-window != tool.window"))
        ),
        Ok(()),
        "where the built-in one never works"
    );
    // A built-in plugin is the product: its keys are checked by the tests of the keymap, not here.
    let other = full_plugin(
        "other",
        vec![
            command("other.go").into(),
            binding("other.go", save, None).into(),
        ],
    );
    assert!(registry.register(other, TrustLevel::BuiltIn).is_ok());
}

/// Review A, finding A-16 (PL-15): the name of a third-party plugin and of the language servers it describes is one
/// line of at most 64 characters, without control characters and marks of direction, and does not say WebCyclone
/// (`plugin.invalid-name`).
#[test]
fn pl15_the_name_of_a_third_party_plugin_is_one_line_that_is_not_the_product() {
    let named = |name: &str| {
        let mut plugin = full_plugin("acme.named", vec![command("acme.named.go").into()]);
        plugin.manifest.strings = vec![StringResource {
            locale: "en".into(),
            toml: format!("title = {}", toml_string(name)),
        }];
        plugin
    };
    for name in [
        "Line\nanother line",
        "Prettier\u{202E}",
        "\u{2066}Lint",
        "Web\u{200B}Cyclone",
        "Lint\u{FEFF}",
        "WebCyclone Helper",
        "the helper of webcyclone",
        "WEBCYCLONE",
        &"x".repeat(65),
    ] {
        let registry = Registry::new();
        assert_eq!(
            registered(&registry, named(name)),
            Err("plugin.invalid-name".to_owned()),
            "{name:?}"
        );
    }
    let registry = Registry::new();
    assert_eq!(registered(&registry, named("Lint — the helper")), Ok(()));
    // A built-in plugin is named by the product.
    let registry = Registry::new();
    let mut built_in = named("WebCyclone Git");
    built_in.manifest.id = "named".into();
    built_in.manifest.contributions = vec![command("named.go").into()];
    assert!(registry.register(built_in, TrustLevel::BuiltIn).is_ok());
}

fn toml_string(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// Review A, finding A-15 (PL-11): no third-party id starts with `lsp-`, the prefix of the clients of the language
/// servers of plugins: a plugin of a project does not take the place of the client of another one
/// (`plugin.reserved-id`).
#[test]
fn pl11_no_third_party_id_is_in_the_namespace_of_the_clients_of_servers() {
    let registry = Registry::new();
    let squatter = full_plugin(
        "lsp-4-acme-4-toml-5-taplo.x",
        vec![command("lsp-4-acme-4-toml-5-taplo.x.go").into()],
    );
    assert_eq!(
        registered(&registry, squatter),
        Err("plugin.reserved-id".to_owned())
    );
}

/// Review A, finding A-20 (AG-5): a plugin may not ask for a command that only a person runs: its manifest is refused
/// (`permissions.invalid-command`) rather than a person being asked to allow it.
#[test]
fn ag5_a_plugin_does_not_ask_for_a_command_that_only_a_person_runs() {
    for command_of_a_person in crate::permissions::PERSON_ONLY_COMMANDS {
        let registry = Registry::new();
        let mut asking = full_plugin("acme.asks", vec![command("acme.asks.go").into()]);
        asking.manifest.permissions = Some(crate::api::manifest::Permissions {
            commands: vec![command_of_a_person.into()],
            ..Default::default()
        });
        assert_eq!(
            registered(&registry, asking),
            Err("permissions.invalid-command".to_owned()),
            "{command_of_a_person}"
        );
    }
}

/// Review A, finding A-5 (PL-14, AG-5): a key binding, a menu item, a button of a notification or of a window and an
/// item of the status bar of a third-party plugin run its own commands or `editor.open-file`
/// (`contribution.foreign-command`); a built-in plugin's may run any.
#[test]
fn pl14_ag5_the_buttons_of_a_third_party_plugin_run_its_own_commands() {
    let foreign = "git.push";
    let mut window = tool_window("acme.btn.window", ContentKind::List);
    window.actions = vec![crate::api::tool_windows::WindowAction {
        command: foreign.into(),
        icon: crate::api::icons::Icon::Action(crate::api::icons::ActionIcon::Refresh),
    }];
    let mut status = status_item("acme.btn.status");
    status.initial = Some(crate::api::status_bar::Status {
        text: Message {
            key: "title".into(),
            arguments: Vec::new(),
        },
        tooltip: None,
        level: crate::api::status_bar::StatusLevel::Normal,
        command: Some(foreign.into()),
        icon: None,
    });
    let cases: Vec<(&str, Vec<Contribution>)> = vec![
        (
            "key binding",
            vec![binding(foreign, "ctrl-alt-shift-8", None).into()],
        ),
        ("menu item", vec![menu_item(foreign, Menu::Editor).into()]),
        (
            "notification",
            vec![notification("acme.btn.note", foreign).into()],
        ),
        (
            "window",
            vec![
                command(&window.toggle_command).into(),
                window.clone().into(),
            ],
        ),
        ("status item", vec![status.into()]),
    ];
    for (what, contributions) in cases {
        let registry = Registry::new();
        let mut buttons = full_plugin("acme.btn", contributions.clone());
        buttons
            .manifest
            .contributions
            .push(command("acme.btn.go").into());
        assert_eq!(
            registered(&registry, buttons),
            Err("contribution.foreign-command".to_owned()),
            "{what}"
        );
        let mut built_in = full_plugin("acme.btn", contributions);
        built_in
            .manifest
            .contributions
            .push(command("acme.btn.go").into());
        built_in.manifest.id = "btn".into();
        let built_in = Plugin {
            manifest: Manifest {
                contributions: rename(&built_in.manifest.contributions),
                ..built_in.manifest
            },
            ..built_in
        };
        assert!(
            registry.register(built_in, TrustLevel::BuiltIn).is_ok(),
            "{what} of a built-in plugin"
        );
    }
}

/// The contributions of `acme.btn` as the ones of the built-in `btn`.
fn rename(contributions: &[Contribution]) -> Vec<Contribution> {
    let text = |id: &str| id.replace("acme.btn", "btn");
    contributions
        .iter()
        .map(|contribution| match contribution.clone() {
            Contribution::Command(mut command) => {
                command.id = text(&command.id);
                command.into()
            }
            Contribution::ToolWindow(mut window) => {
                window.id = text(&window.id);
                window.toggle_command = text(&window.toggle_command);
                window.into()
            }
            Contribution::Notification(mut notification) => {
                notification.id = text(&notification.id);
                notification.into()
            }
            Contribution::StatusItem(mut item) => {
                item.id = text(&item.id);
                item.into()
            }
            other => other,
        })
        .collect()
}
