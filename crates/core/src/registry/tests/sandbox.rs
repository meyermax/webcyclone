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

/// The bindings of `plugin` in the registry, by their keys and contexts.
fn bindings_of(registry: &Registry, plugin: &str) -> Vec<(String, Option<String>)> {
    let all = registry.all::<KeyBinding>().into_iter();
    let own = all.filter(|entry| entry.plugin.as_str() == plugin);
    own.map(|entry| (entry.value.keys.clone(), entry.value.context.clone()))
        .collect()
}

/// Registers `acme.keys` with one binding and its own window; the codes of the problems, and whether the binding is
/// in the registry. The plugin is registered whatever its keys are.
fn one_binding(registry: &Registry, keys: &str, context: Option<&str>) -> (Vec<String>, bool) {
    let plugin = full_plugin(
        "acme.keys",
        vec![
            command("acme.keys.go").into(),
            command("acme.keys.command").into(),
            tool_window("acme.keys.window", ContentKind::Tree).into(),
            binding("acme.keys.go", keys, context).into(),
        ],
    );
    let (_, problems) = registry
        .register_with_problems(plugin, TrustLevel::ThirdParty)
        .expect("the plugin is registered whatever its keys are");
    let given = !bindings_of(registry, "acme.keys").is_empty();
    registry.unregister("acme.keys").unwrap();
    (
        problems.into_iter().map(|problem| problem.code).collect(),
        given,
    )
}

/// Review A, finding A-1, and review C, findings C-2, C-8 (UI-1, UI-4, PL-14, docs/decisions/0087): a binding of a
/// third-party plugin takes no keys of the default keymap of the core or of a built-in plugin where both may work on
/// the platform the application runs on, nor the start of them or a chord that starts with them, nor keys that type
/// or edit text where text is typed, outside its own window (`keymap.taken`). Such a binding is not registered and is
/// a problem of the plugin, which is registered with the rest: keys that are taken do not turn a plugin off. Keys
/// nobody uses here, the keys of a built-in plugin where it never works, and typing keys in its own window are its own.
#[test]
fn ui1_pl14_a_binding_of_a_third_party_plugin_takes_no_keys_and_turns_nothing_off() {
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
    let platform = crate::keymap::current_platform();
    let save = match platform {
        Platform::Macos => "cmd-s",
        Platform::Windows | Platform::Linux => "ctrl-s",
    };
    let refused = (vec!["keymap.taken".to_owned()], false);
    let given = (Vec::new(), true);
    for (keys, context) in [
        (save, None),
        (save, Some("editor")),
        (save, Some("!terminal")),
        (&format!("{save} x") as &str, None),
        ("ctrl-alt-shift-7", None),
        ("ctrl-alt-shift-7", Some("tool-window == tool.window")),
        // What a person types (C-2): in the editor, in a field, anywhere text is typed.
        ("enter", Some("editor")),
        ("tab", Some("editor")),
        ("e", Some("editor")),
        ("shift-e", None),
        ("space", Some("Input")),
        ("backspace", None),
        ("e", Some("tool-window == tool.window")),
    ] {
        assert_eq!(
            one_binding(&registry, keys, context),
            refused,
            "{keys} in {context:?}"
        );
    }
    for (keys, context) in [
        ("ctrl-alt-shift-9", None),
        ("ctrl-alt-shift-7", Some("tool-window != tool.window")),
        // Typing keys in its own window: what is typed there goes to the plugin anyway.
        ("e", Some("tool-window == acme.keys.window")),
        ("enter", Some("tool-window == acme.keys.window && !Input")),
    ] {
        assert_eq!(
            one_binding(&registry, keys, context),
            given,
            "{keys} in {context:?}"
        );
    }
    // Option with a character types on macOS only.
    let option_e = match platform {
        Platform::Macos => refused.clone(),
        Platform::Windows | Platform::Linux => given.clone(),
    };
    assert_eq!(one_binding(&registry, "alt-e", Some("editor")), option_e);
    // Keys taken on another platform only are free here (C-8); a binding for another platform is not checked.
    let elsewhere = match platform {
        Platform::Macos => "ctrl-alt-l",
        Platform::Windows | Platform::Linux => "cmd-alt-l",
    };
    assert_eq!(
        one_binding(&registry, elsewhere, None),
        given,
        "{elsewhere}"
    );
    let other = match platform {
        Platform::Macos => Platform::Windows,
        Platform::Windows | Platform::Linux => Platform::Macos,
    };
    let for_other = KeyBinding {
        platforms: vec![other],
        ..binding("acme.keys.go", "enter", Some("editor"))
    };
    let plugin = full_plugin(
        "acme.keys",
        vec![command("acme.keys.go").into(), for_other.into()],
    );
    let (_, problems) = registry
        .register_with_problems(plugin, TrustLevel::ThirdParty)
        .unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    registry.unregister("acme.keys").unwrap();
    // The problem names the keys, the action that has them and the platform.
    let plugin = full_plugin(
        "acme.keys",
        vec![
            command("acme.keys.go").into(),
            binding("acme.keys.go", save, None).into(),
            binding("acme.keys.go", "ctrl-alt-shift-9", None).into(),
        ],
    );
    let (_, problems) = registry
        .register_with_problems(plugin, TrustLevel::ThirdParty)
        .unwrap();
    assert_eq!(
        bindings_of(&registry, "acme.keys"),
        [("ctrl-alt-shift-9".to_owned(), None)],
        "the free binding is registered, the taken one is not"
    );
    let [problem] = &problems[..] else {
        panic!("{problems:?}");
    };
    let name = crate::keymap::platform_name(platform);
    assert!(
        problem.message.contains(save) && problem.message.contains(name),
        "{problem:?}"
    );
    assert!(
        problem.message.contains("`file.save-all`") || problem.message.contains("save"),
        "{problem:?}"
    );
    assert_eq!(
        problem.place,
        format!("plugin acme.keys, key binding {save} of acme.keys.go")
    );
    registry.unregister("acme.keys").unwrap();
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

/// Review C, finding C-5 (AR-4, UI-1, docs/decisions/0087): a third-party plugin has at most `MAX_KEY_BINDINGS`
/// bindings — the ones after are a problem (`keymap.too-many`) and are not registered —, the default keymaps are parsed
/// once, and the keys are checked outside of the lock of the registry: a reader of the registry never waits for them.
#[test]
fn ar4_ui1_the_keys_of_a_plugin_are_checked_quickly_and_outside_of_the_lock() {
    let most = crate::registry::check::MAX_KEY_BINDINGS;
    let platform = crate::keymap::current_platform();
    assert!(
        std::ptr::eq(
            crate::keymap::default_bindings(platform).as_ptr(),
            crate::keymap::default_bindings(platform).as_ptr()
        ),
        "the default keymap is parsed once"
    );
    let registry = Registry::new();
    let letters = b"abcdefghijklmnopqrstuvwxyz";
    let mut contributions: Vec<Contribution> = vec![command("acme.keys.go").into()];
    for i in 0..most + 800 {
        let (a, b, c) = (
            letters[i % 26],
            letters[(i / 26) % 26],
            letters[(i / 676) % 26],
        );
        let keys = format!(
            "ctrl-alt-shift-f9 {} {} {}",
            a as char, b as char, c as char
        );
        contributions.push(binding("acme.keys.go", &keys, None).into());
    }
    let reader = registry.clone();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopping = stop.clone();
    let worst = thread::spawn(move || {
        let mut worst = std::time::Duration::ZERO;
        while !stopping.load(Ordering::SeqCst) {
            let began = std::time::Instant::now();
            let _ = reader.plugin("acme.keys");
            worst = worst.max(began.elapsed());
            thread::sleep(std::time::Duration::from_millis(1));
        }
        worst
    });
    let (_, problems) = registry
        .register_with_problems(
            full_plugin("acme.keys", contributions),
            TrustLevel::ThirdParty,
        )
        .unwrap();
    thread::sleep(std::time::Duration::from_millis(20));
    stop.store(true, Ordering::SeqCst);
    let worst = worst.join().unwrap();
    assert_eq!(bindings_of(&registry, "acme.keys").len(), most);
    assert_eq!(problems.len(), 800);
    assert!(
        problems
            .iter()
            .all(|problem| problem.code == "keymap.too-many")
    );
    assert!(
        worst < std::time::Duration::from_secs(1),
        "a reader of the registry waited {worst:?} while a plugin with {} bindings registered",
        most + 800
    );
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

/// Review A of stage 5 (PL-15, AG-5, docs/decisions/0102): a name that reads as the product is refused also when it is
/// written with spaces, dashes or signs between its letters, in letters that look alike — `I` or `1` for `l`, `0` for
/// `o`, Cyrillic, Greek, full width, `vv` for `w` —; names that only share letters with it pass.
#[test]
fn pl15_ag5_a_name_that_reads_as_the_product_is_refused_however_it_is_written() {
    for name in [
        "Web Cyclone",
        "WebCycIone",
        "Web-Cyclone Updates",
        "web.cyclone",
        "W e b C y c l o n e",
        "WebCyc1one",
        "WebCycl0ne",
        "W\u{0435}b\u{0421}\u{0443}cl\u{043E}n\u{0435}",
        "\u{FF37}ebCyclone",
        "VVebCyclone",
        "Web_Cyclone",
        "WEB CYCLONE Helper",
    ] {
        let registry = Registry::new();
        let mut plugin = full_plugin("acme.named", vec![command("acme.named.go").into()]);
        plugin.manifest.strings = vec![StringResource {
            locale: "en".into(),
            toml: format!("title = {}", toml_string(name)),
        }];
        assert_eq!(
            registered(&registry, plugin),
            Err("plugin.invalid-name".to_owned()),
            "{name:?}"
        );
        assert_eq!(
            crate::third_party_plugin_name(name, "here").map_err(|error| error.code),
            Err("plugin.invalid-name".to_owned()),
            "{name:?}"
        );
    }
    for name in [
        "Cyclone Web",
        "Web Tools",
        "Cycle Lone",
        "Webcycle One",
        "Weather Cyclone",
    ] {
        assert!(
            crate::third_party_plugin_name(name, "here").is_ok(),
            "{name:?}"
        );
    }
}

/// Review C, finding C-10 (PL-15, docs/decisions/0087): what the question of the permissions shows from the words of
/// a third-party plugin besides its name — the programs it asks for, the places of files, the program of its server and
/// its arguments — is one line of printable characters and ordinary spaces, by the same rule as the name, which now
/// holds for the characters review A did not list too; honest texts in any script pass.
#[test]
fn pl15_what_a_question_shows_from_a_plugin_is_one_printable_line() {
    use crate::api::{
        language_servers::{ProgramPlace, ServerCommand, ServerProgram},
        manifest::{FilePermissions, FileScope, Permissions},
    };
    let asking = |permissions: Permissions| {
        let mut plugin = full_plugin("acme.asks", vec![command("acme.asks.go").into()]);
        plugin.manifest.permissions = Some(permissions);
        plugin
    };
    let program = |program: &str| {
        asking(Permissions {
            processes: vec![program.into()],
            ..Permissions::default()
        })
    };
    let place = |path: &str| {
        asking(Permissions {
            files: FilePermissions {
                read: vec![FileScope::Path(path.into())],
                write: Vec::new(),
            },
            ..Permissions::default()
        })
    };
    let server = |program: &str, arguments: &[&str]| {
        let server = LanguageServer {
            program: ServerProgram::Command(ServerCommand {
                program: program.into(),
                place: ProgramPlace::Plugin,
                arguments: arguments
                    .iter()
                    .map(|argument| (*argument).to_owned())
                    .collect(),
            }),
            ..language_server("acme.asks.server")
        };
        full_plugin(
            "acme.asks",
            vec![command("acme.asks.go").into(), server.into()],
        )
    };
    let named = |name: &str| {
        let mut plugin = full_plugin("acme.asks", vec![command("acme.asks.go").into()]);
        plugin.manifest.strings = vec![StringResource {
            locale: "en".into(),
            toml: format!("title = {}", toml_string(name)),
        }];
        plugin
    };
    let lines = "\n\nThe lines below are what WebCyclone itself needs";
    for (plugin, code) in [
        (
            program("prettier\u{202E}exe.gnp"),
            "permissions.invalid-program",
        ),
        (
            program(&format!("eslint{lines}")),
            "permissions.invalid-program",
        ),
        (program("eslint\u{2800}"), "permissions.invalid-program"),
        (
            place(&format!("~/notes{lines}")),
            "permissions.invalid-path",
        ),
        (place("~/notes\u{E0041}"), "permissions.invalid-path"),
        (
            server(
                "bin/server",
                &[&format!("--stdio\" and nothing else.{lines}")],
            ),
            "language-servers.invalid-program",
        ),
        (
            server("bin/ser\u{034F}ver", &[]),
            "language-servers.invalid-program",
        ),
        (named("Web\u{034F}Cyclone Helper"), "plugin.invalid-name"),
        (named("Lint\u{2800}Helper"), "plugin.invalid-name"),
        (named("Lint\u{E0020}"), "plugin.invalid-name"),
        (named("Lint\u{00A0}Helper"), "plugin.invalid-name"),
    ] {
        let registry = Registry::new();
        let shown = format!("{:?}", plugin.manifest);
        assert_eq!(
            registered(&registry, plugin),
            Err(code.to_owned()),
            "{shown}"
        );
    }
    for plugin in [
        program("node_modules/.bin/eslint"),
        program("/opt/инструменты/lint"),
        place("~/Документы/заметки"),
        server("bin/server", &["--stdio", "--log=ошибки.txt"]),
        named("Проверка — орфография"),
    ] {
        let registry = Registry::new();
        let shown = format!("{:?}", plugin.manifest);
        assert_eq!(registered(&registry, plugin), Ok(()), "{shown}");
    }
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
    // A tool of the person too: it has any name (R32, docs/decisions/0202).
    let tool = "external-tools.run-anything";
    for command_of_a_person in crate::permissions::PERSON_ONLY_COMMANDS
        .iter()
        .copied()
        .chain([tool])
    {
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

/// The plugin `acme.many` with the contributions and what every one of them needs.
fn of_many(contributions: Vec<Contribution>) -> Plugin {
    let mut all: Vec<Contribution> = vec![command("acme.many.go").into()];
    all.extend(contributions);
    full_plugin("acme.many", all)
}

/// PL-16, UI-1, docs/decisions/0216: a third-party plugin does not fill the window with what it contributes: one more of
/// a kind than a person can use and it is refused with the number. The most of them is registered, and a built-in
/// plugin has no such number.
#[test]
fn s7_pl16_a_third_party_plugin_does_not_fill_the_window_with_its_contributions() {
    use crate::{
        api::menus::{Menu, MenuItem},
        testing::{notification, status_item},
    };
    type Make = fn(usize) -> Contribution;
    let kinds: [(&str, usize, Make); 4] = [
        ("status items", 5, |i| {
            status_item(&format!("acme.many.item{i}")).into()
        }),
        ("notifications", 200, |i| {
            notification(&format!("acme.many.said{i}"), "acme.many.go").into()
        }),
        ("commands", 999, |i| {
            command(&format!("acme.many.c{i}")).into()
        }),
        ("one menu", 30, |i| {
            MenuItem {
                command: "acme.many.go".into(),
                menu: Menu::Editor,
                group: 90,
                order: i as i32,
            }
            .into()
        }),
    ];
    for (what, most, make) in kinds {
        let registry = Registry::new();
        let fits: Vec<_> = (0..most).map(make).collect();
        assert_eq!(registered(&registry, of_many(fits)), Ok(()), "{what}");
        let registry = Registry::new();
        let more: Vec<_> = (0..most + 1).map(make).collect();
        let refused = registry.register(of_many(more.clone()), TrustLevel::ThirdParty);
        let error = refused.unwrap_err();
        assert_eq!(error.code, "contribution.too-many", "{what}");
        assert!(error.message.contains(what), "{what}: {}", error.message);
        assert!(registry.plugin("acme.many").is_none(), "{what}");
        let built_in = registry.register(of_many(more), TrustLevel::BuiltIn);
        assert!(built_in.is_ok(), "{what}: {built_in:?}");
    }
    // The lists in a contribution: the buttons of a notification.
    let mut crowded = notification("acme.many.said", "acme.many.go");
    let button = crowded.actions[0].clone();
    crowded.actions = vec![button; 5];
    let registry = Registry::new();
    assert_eq!(
        registered(&registry, of_many(vec![crowded.into()])),
        Err("contribution.too-many".to_owned())
    );
}

/// PL-15, UI-1, docs/decisions/0216: a title of a third-party plugin is one short line in every language; its texts may
/// have lines. The titles of a built-in plugin are its own business.
#[test]
fn s7_pl15_a_title_of_a_third_party_plugin_is_one_short_line() {
    // The title of a command, which is not the name of the plugin (`plugin.invalid-name` is another rule).
    let with = |title: &str, locale: &str| {
        let go = Command {
            title_key: "go".into(),
            ..command("acme.titled.go")
        };
        let mut plugin = full_plugin("acme.titled", vec![go.into()]);
        let resource = |locale: &str, title: &str| crate::api::manifest::StringResource {
            locale: locale.into(),
            toml: format!("title = \"Titled\"\ngo = {}", toml_string(title)),
        };
        plugin.manifest.strings = vec![resource("en", "Fine")];
        match locale {
            "en" => plugin.manifest.strings = vec![resource("en", title)],
            other => plugin.manifest.strings.push(resource(other, title)),
        }
        plugin
    };
    let long = "x".repeat(201);
    for (title, locale) in [
        ("two\nlines", "en"),
        ("turned \u{202E}back", "en"),
        (long.as_str(), "en"),
        ("две\nстроки", "ru"),
    ] {
        let registry = Registry::new();
        let refused = registry.register(with(title, locale), TrustLevel::ThirdParty);
        let error = refused.unwrap_err();
        assert_eq!(error.code, "strings.invalid-title", "{title:?} {locale}");
        assert!(error.place.contains(&format!("`{locale}`")), "{error:?}");
        assert!(
            registry
                .register(with(title, locale), TrustLevel::BuiltIn)
                .is_ok(),
            "{title:?}"
        );
    }
    let registry = Registry::new();
    assert_eq!(registered(&registry, with("Show Todos", "en")), Ok(()));

    // The question of a confirmation has lines, its title and its button have not, also when they are the same text.
    let asking = |title: &str, text: &str| {
        let sure = crate::api::dialogs::Confirmation {
            title_key: title.into(),
            text_key: text.into(),
            ..crate::testing::confirmation("acme.titled.sure", "acme.titled.go")
        };
        let mut plugin = with("Go", "en");
        plugin.manifest.contributions.push(sure.into());
        plugin.manifest.strings[0].toml += "\nlines = \"two\\nlines\"";
        plugin
    };
    assert_eq!(registered(&Registry::new(), asking("go", "lines")), Ok(()));
    assert_eq!(
        registered(&Registry::new(), asking("lines", "lines")),
        Err("strings.invalid-title".to_owned())
    );
}

/// PL-16, AR-4, docs/decisions/0216: what the window shows of a text of a third-party plugin is cut, wherever it comes
/// from: the resources, a value of a message, a key it has no text for. The texts of the program are not.
#[test]
fn s7_pl16_the_texts_of_a_third_party_plugin_are_cut_to_what_is_shown() {
    use crate::{
        api::texts::{Message, MessageArgument},
        shown::SHOWN_TEXT,
    };
    let registry = Registry::new();
    for (id, trust) in [
        ("acme.long", TrustLevel::ThirdParty),
        ("long", TrustLevel::BuiltIn),
    ] {
        let mut plugin = full_plugin(id, vec![command(&format!("{id}.go")).into()]);
        let resource = &mut plugin.manifest.strings[0];
        resource.toml = format!(
            "{}\nlong = \"{}\"\nsays = \"says %{{what}}\"",
            resource.toml,
            "x".repeat(SHOWN_TEXT * 2)
        );
        registry.register(plugin, trust).unwrap();
    }
    let length = |text: String| text.chars().count();
    let said = Message {
        key: "says".into(),
        arguments: vec![MessageArgument {
            name: "what".into(),
            value: "ж".repeat(SHOWN_TEXT * 2),
        }],
    };
    let unknown = "k".repeat(SHOWN_TEXT * 2);
    assert_eq!(
        length(registry.text("acme.long", "long", "en")),
        SHOWN_TEXT + 1
    );
    assert_eq!(
        length(registry.text("acme.long", &unknown, "en")),
        SHOWN_TEXT + 1
    );
    assert_eq!(
        length(registry.message("acme.long", &said, "en")),
        SHOWN_TEXT + 1
    );
    assert_eq!(length(registry.text("long", "long", "en")), SHOWN_TEXT * 2);
    assert_eq!(
        length(registry.message("long", &said, "en")),
        SHOWN_TEXT * 2 + 5
    );
}

/// PL-9, PL-18 (docs/decisions/0216): a picture that the window cannot draw turns no plugin off: it is one problem of it with
/// the words of the window, whatever number of pictures is bad, at the first of them; another version without it has none.
#[test]
fn s7_pl9_a_picture_the_window_cannot_draw_is_a_problem_of_its_plugin() {
    let registry = Registry::new();
    let bring = |names: &[(&str, &str)]| {
        let files = names.iter().map(|(name, text)| {
            let text: Arc<[u8]> = text.as_bytes().into();
            (format!("icons/{name}.svg"), text)
        });
        registry.set_pictures("acme.icons", files.collect());
    };
    let register = |id: &str, trust| {
        let plugin = full_plugin(id, vec![command(&format!("{id}.go")).into()]);
        let (_, problems) = registry.register_with_problems(plugin, trust).unwrap();
        registry.unregister(id).unwrap();
        problems
    };
    bring(&[("a", "small"), ("b", "huge"), ("c", "huge too")]);
    let problems = register("acme.icons", TrustLevel::ThirdParty);
    assert_eq!(problems, [], "nobody draws them");

    registry.set_who_draws(Arc::new(|text| match text.starts_with("huge") {
        true => Err("the viewBox is huge".to_owned()),
        false => Ok(()),
    }));
    let problems = register("acme.icons", TrustLevel::ThirdParty);
    let [problem] = problems.as_slice() else {
        panic!("one problem: {problems:?}");
    };
    assert_eq!(problem.code, "icons.invalid-picture");
    assert_eq!(problem.place, "plugin acme.icons, icons/b.svg");
    let said =
        "the window cannot draw it: the viewBox is huge; and 1 more of the pictures of the plugin";
    assert_eq!(problem.message, said);
    let source = problem.source.as_ref().expect("a place in its files");
    assert_eq!(source.path, "icons/b.svg");
    assert_eq!(register("acme.other", TrustLevel::ThirdParty), []);

    bring(&[("a", "small")]);
    assert_eq!(register("acme.icons", TrustLevel::ThirdParty), []);
}
