//! The points of the contract 0.3.0 (docs/decisions/0051): each takes the right contribution, refuses a
//! wrong one with a code that says why, and the ones for built-in plugins refuse a third-party plugin. Lists of
//! choices and text prompts are open to third-party plugins since 0.4 (docs/decisions/0070).

use super::*;
use crate::{
    api::{
        commands::Parameter,
        icons::{ActionIcon, Icon},
        tool_windows::{NativeContent, WindowAction},
    },
    condition::CORE_CONTEXT_KEYS,
};

/// A plugin with every handler.
fn built_in(
    registry: &Registry,
    id: &str,
    contributions: Vec<Contribution>,
) -> Result<PluginId, ApiError> {
    registry.register(full_plugin(id, contributions), TrustLevel::BuiltIn)
}

/// The plugin `acme.<id>`: the id of a third-party plugin has an author (docs/decisions/0070), so the ids of the
/// contributions that start with `<id>.` start with `acme.<id>.` there.
fn third_party(
    registry: &Registry,
    id: &str,
    contributions: Vec<Contribution>,
) -> Result<PluginId, ApiError> {
    let own = |name: &mut String| {
        if name.starts_with(&format!("{id}.")) {
            *name = format!("acme.{name}");
        }
    };
    let mut contributions = contributions;
    for contribution in &mut contributions {
        match contribution {
            Contribution::Command(command) => own(&mut command.id),
            Contribution::ToolWindow(window) => {
                own(&mut window.id);
                own(&mut window.toggle_command);
                window
                    .actions
                    .iter_mut()
                    .for_each(|action| own(&mut action.command));
            }
            Contribution::EditorView(view) => own(&mut view.id),
            Contribution::VcsProvider(provider) => {
                own(&mut provider.id);
                provider.annotation_command.iter_mut().for_each(own);
                provider.diff_command.iter_mut().for_each(own);
            }
            Contribution::PickList(list) => own(&mut list.id),
            Contribution::TextPrompt(prompt) => {
                own(&mut prompt.id);
                own(&mut prompt.command);
            }
            Contribution::TerminalProvider(provider) => own(&mut provider.id),
            _ => {}
        }
    }
    let id = format!("acme.{id}");
    registry.register(full_plugin(&id, contributions), TrustLevel::ThirdParty)
}

fn native(id: &str, key_context: Option<&str>) -> ToolWindow {
    let key_context = key_context.map(str::to_owned);
    tool_window(id, ContentKind::Native(NativeContent { key_context }))
}

fn assert_refused(result: Result<PluginId, ApiError>, code: &str, message: &str) -> ApiError {
    let error = match result {
        Ok(plugin) => {
            panic!("the plugin {plugin} was registered; expected the error {code}: {message}")
        }
        Err(error) => error,
    };
    assert_eq!(error.code, code, "{error}");
    assert!(
        error.message.contains(message),
        "`{message}` is not in: {error}"
    );
    assert_complete(&error);
    error
}

/// AR-5, UI-2: a tool window that a built-in plugin draws needs no handler of its content, and a
/// third-party plugin cannot have one: it describes its windows with data.
#[test]
fn ar5_a_tool_window_that_the_plugin_draws_is_for_built_in_plugins_only() {
    let registry = Registry::new();
    let window = || {
        vec![
            command("a.command").into(),
            native("a.terminal", Some("terminal")).into(),
        ]
    };
    let only_commands = Plugin {
        handlers: Handlers {
            command_handler: handlers(|_| ready(Ok(()))).command_handler,
            ..Handlers::default()
        },
        ..plugin("a", window())
    };
    registry
        .register(only_commands, TrustLevel::BuiltIn)
        .unwrap();
    let found = registry.find::<ToolWindow>("a.terminal").unwrap();
    assert!(matches!(found.value.content, ContentKind::Native(_)));
    registry.unregister("a").unwrap();

    let error = assert_refused(
        third_party(&registry, "a", window()),
        "contribution.trust",
        "a third-party plugin contributes a tool window that the plugin draws itself",
    );
    assert_eq!(error.place, "plugin acme.a, tool window acme.a.terminal");
    assert_eq!(error.expected, "a built-in plugin");
    // The same window with data is open to it.
    let tree = vec![
        command("a.command").into(),
        tool_window("a.tree", ContentKind::Tree).into(),
    ];
    third_party(&registry, "a", tree).unwrap();
    let error = registry.contribute("acme.a", native("acme.a.native", None));
    let error = error.expect_err("a third-party plugin cannot add a window that it draws");
    assert_eq!(error.code, "contribution.trust");
}

/// UI-1, RUN-1: the key context of a window that takes the keys is its own, never one the core sets.
#[test]
fn run1_the_key_context_of_a_native_window_is_not_one_of_the_core() {
    for key in ["terminal", "my-view2"] {
        let window = vec![
            command("a.command").into(),
            native("a.window", Some(key)).into(),
        ];
        built_in(&Registry::new(), "a", window).unwrap_or_else(|error| panic!("{key}: {error}"));
    }
    for (key, message) in CORE_CONTEXT_KEYS
        .iter()
        .map(|key| (*key, "is a context key of the core"))
        .chain([
            ("", "is not a name"),
            ("Terminal", "is not a name"),
            ("a.terminal", "is not a name"),
            ("a b", "is not a name"),
        ])
    {
        let window = vec![
            command("a.command").into(),
            native("a.window", Some(key)).into(),
        ];
        let error = assert_refused(
            built_in(&Registry::new(), "a", window),
            "tool-windows.invalid-key-context",
            message,
        );
        assert_eq!(error.place, "plugin a, tool window a.window");
    }
}

/// The keys of the core are the ones of the contract: a plugin has nothing else to read them in.
#[test]
fn ui1_the_context_keys_of_the_core_are_the_ones_of_the_contract() {
    let keymap = include_str!("../../../../plugin_api/wit/keymap.wit");
    let listed: Vec<_> = keymap
        .lines()
        .filter_map(|line| line.trim().strip_prefix("/// - `")?.split_once('`'))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(listed, CORE_CONTEXT_KEYS);
    assert!(keymap.contains("`native`") && keymap.contains("`terminal`"));
}

/// UI-2, GIT-2: the buttons of a window name commands; one that does not exist yet is not an error.
#[test]
fn ui2_the_buttons_of_a_tool_window_name_commands() {
    let window = |command: &str| {
        let mut window = tool_window("a.window", ContentKind::Tree);
        window.actions = vec![WindowAction {
            command: command.into(),
            icon: Icon::Action(ActionIcon::Run),
        }];
        vec![super::command("a.command").into(), window.into()]
    };
    built_in(&Registry::new(), "a", window("a.command")).unwrap();
    built_in(&Registry::new(), "a", window("other.run")).unwrap();
    third_party(&Registry::new(), "a", window("a.command")).unwrap();
    let error = assert_refused(
        built_in(&Registry::new(), "a", window("a.Run")),
        "contribution.invalid-id",
        "`a.Run` is not an id",
    );
    assert_eq!(error.place, "plugin a, tool window a.window");
}

/// GIT-3, AR-5: a tab that a built-in plugin draws needs no handler; a third-party plugin cannot have one.
#[test]
fn git3_an_editor_view_is_for_built_in_plugins_only() {
    let registry = Registry::new();
    registry
        .register(
            plugin("a", vec![editor_view("a.diff").into()]),
            TrustLevel::BuiltIn,
        )
        .unwrap();
    assert!(registry.find::<EditorView>("a.diff").is_some());
    let error = assert_refused(
        built_in(&Registry::new(), "b", vec![editor_view("a.diff").into()]),
        "contribution.foreign-id",
        "`a.diff` does not belong to the plugin",
    );
    assert_eq!(error.place, "plugin b, editor view a.diff");
    assert_refused(
        third_party(&Registry::new(), "b", vec![editor_view("b.diff").into()]),
        "contribution.trust",
        "to the point \"editor views\"",
    );
}

/// The provider of git with both of its commands.
fn git_provider() -> Vec<Contribution> {
    let mut provider = vcs_provider("a.git");
    provider.annotation_command = Some("a.show-commit".into());
    provider.diff_command = Some("a.show-diff".into());
    provider.ignored = vec![
        "*.lock".into(),
        "objects/".into(),
        "!objects/info/commit-graph".into(),
    ];
    let diff = Command {
        parameters: vec![
            Parameter {
                name: "path".into(),
                kind: ValueKind::Text,
                required: true,
            },
            Parameter {
                name: "line".into(),
                kind: ValueKind::Integer,
                required: true,
            },
        ],
        ..command("a.show-diff")
    };
    vec![
        text_command(
            "a.show-commit",
            &[("path", true), ("revision", true), ("focus", false)],
        )
        .into(),
        diff.into(),
        provider.into(),
    ]
}

/// GIT-1, GIT-3, GIT-6: a provider of version control names its commands with the parameters the core
/// passes, and patterns of paths; one in a registry; for built-in plugins only.
#[test]
fn git1_a_provider_of_version_control_is_checked() {
    let registry = Registry::new();
    built_in(&registry, "a", git_provider()).unwrap();
    let found = registry.find::<VcsProvider>("a.git").unwrap();
    assert_eq!(found.value.diff_command.as_deref(), Some("a.show-diff"));
    // Contributed later, with the commands contributed before.
    registry.withdraw(found.id).unwrap();
    let Contribution::VcsProvider(provider) = git_provider().remove(2) else {
        unreachable!()
    };
    registry.contribute("a", provider).unwrap();

    // Without commands, the click does nothing and there is no Show Diff.
    built_in(&Registry::new(), "b", vec![vcs_provider("b.git").into()]).unwrap();

    let changed = |change: fn(&mut Vec<Contribution>)| {
        let mut contributions = git_provider();
        change(&mut contributions);
        built_in(&Registry::new(), "a", contributions)
    };
    for (change, message) in [
        (
            (|c: &mut Vec<Contribution>| {
                c.remove(0);
            }) as fn(&mut Vec<Contribution>),
            "the plugin contributes no command `a.show-commit`",
        ),
        (
            |c| {
                let Contribution::Command(command) = &mut c[0] else {
                    unreachable!()
                };
                command
                    .parameters
                    .retain(|parameter| parameter.name != "revision");
            },
            "the command `a.show-commit` has no parameter `revision`",
        ),
        (
            |c| {
                let Contribution::Command(command) = &mut c[1] else {
                    unreachable!()
                };
                command.parameters[1].kind = ValueKind::Text;
            },
            "the parameter `line` of the command `a.show-diff` has the kind text",
        ),
        (
            |c| {
                let Contribution::Command(command) = &mut c[0] else {
                    unreachable!()
                };
                command.parameters[2].required = true;
            },
            "the command `a.show-commit` requires the parameter `focus`, which the core does not pass",
        ),
        (
            |c| {
                let Contribution::VcsProvider(provider) = &mut c[2] else {
                    unreachable!()
                };
                provider.ignored.push("objects/*".into());
            },
            "`objects/*` is not a pattern of a path",
        ),
    ] {
        let error = assert_refused(changed(change), "vcs.invalid-provider", message);
        assert_eq!(error.place, "plugin a, version control a.git");
    }

    // A command of another plugin is not one of the provider.
    let registry = Registry::new();
    let commands = vec![git_provider().remove(0), git_provider().remove(1)];
    built_in(&registry, "a", commands).unwrap();
    let mut provider = vcs_provider("b.git");
    provider.diff_command = Some("a.show-diff".into());
    assert_refused(
        built_in(&registry, "b", vec![provider.into()]),
        "vcs.invalid-provider",
        "the plugin contributes no command `a.show-diff`",
    );

    // The handler that the core asks for bases and annotations.
    let without = Plugin {
        handlers: Handlers {
            vcs_handler: None,
            ..handlers(|_| ready(Ok(())))
        },
        ..plugin("a", git_provider())
    };
    let error = Registry::new().register(without, TrustLevel::BuiltIn);
    let error = error.expect_err("a provider without the vcs-handler is refused");
    assert_eq!(error.code, "plugin.missing-handler");
    assert_eq!(error.message, "the plugin has no vcs-handler");

    assert_refused(
        third_party(&Registry::new(), "a", git_provider()),
        "contribution.trust",
        "to the point \"version control\"",
    );
}

/// GIT-1, RUN-2: one repository for a project, one terminal: the second provider is refused whoever
/// brings it, and is taken once the first one is gone.
#[test]
fn git1_run2_a_registry_has_one_provider_of_version_control_and_one_of_the_terminal() {
    for (first, second) in [
        (
            vcs_provider("a.git").into(),
            Contribution::from(vcs_provider("b.git")),
        ),
        (
            terminal_provider("a.terminal").into(),
            terminal_provider("b.terminal").into(),
        ),
    ] {
        let point = ExtensionPoint::of(&first);
        assert!(point.takes_one(), "{point}");
        let registry = Registry::new();
        built_in(&registry, "a", vec![first.clone()]).unwrap();
        let error = assert_refused(
            built_in(&registry, "b", vec![second.clone()]),
            "contribution.only-one",
            &format!("the plugin a already contributes to the point \"{point}\""),
        );
        assert!(error.place.starts_with("plugin b, "), "{}", error.place);
        // And from the plugin that has it, with another id.
        let again: Contribution = match &second {
            Contribution::VcsProvider(_) => vcs_provider("a.other").into(),
            _ => terminal_provider("a.other").into(),
        };
        let error = registry.contribute("a", again);
        let error = error.expect_err("a second provider of the plugin that has one is refused");
        assert_eq!(error.code, "contribution.only-one");

        // Two in one manifest.
        let other: Contribution = match &second {
            Contribution::VcsProvider(_) => vcs_provider("b.other").into(),
            _ => terminal_provider("b.other").into(),
        };
        let both = vec![second.clone(), other];
        assert_refused(
            built_in(&Registry::new(), "b", both),
            "contribution.only-one",
            "the plugin b already contributes",
        );

        registry.unregister("a").unwrap();
        built_in(&registry, "b", vec![second]).unwrap();
    }
    for point in ExtensionPoint::ALL {
        let takes_one = matches!(
            point,
            ExtensionPoint::VcsProviders | ExtensionPoint::TerminalProviders
        );
        assert_eq!(point.takes_one(), takes_one, "{point}");
    }
}

/// GIT-4: the list of branches: its texts are in the resources, its items come from its handler.
#[test]
fn git4_a_pick_list_is_checked() {
    let registry = Registry::new();
    built_in(&registry, "a", vec![pick_list("a.branches").into()]).unwrap();
    assert!(registry.find::<PickList>("a.branches").is_some());

    for (list, key) in [
        (
            PickList {
                title_key: "branches".into(),
                ..pick_list("a.branches")
            },
            "branches",
        ),
        (
            PickList {
                placeholder_key: Some("filter".into()),
                ..pick_list("a.branches")
            },
            "filter",
        ),
    ] {
        let error = assert_refused(
            built_in(&Registry::new(), "a", vec![list.into()]),
            "strings.missing-text",
            &format!("there is no English text `{key}`"),
        );
        assert_eq!(error.place, "plugin a, pick list a.branches");
    }
    let without = Plugin {
        handlers: Handlers {
            pick_list_handler: None,
            ..handlers(|_| ready(Ok(())))
        },
        ..plugin("a", vec![pick_list("a.branches").into()])
    };
    let error = Registry::new().register(without, TrustLevel::BuiltIn);
    let error = error.expect_err("a pick list without the pick-list-handler is refused");
    assert_eq!(error.message, "the plugin has no pick-list-handler");
    // Open to third-party plugins since 0.4: the core names the plugin over the list (docs/decisions/0070).
    third_party(&Registry::new(), "a", vec![pick_list("a.branches").into()]).unwrap();
}

/// GIT-4: "New Branch…": the prompt names the command that gets the text, with the parameter `text`.
#[test]
fn git4_a_text_prompt_names_the_command_that_gets_the_text() {
    let prompt = || text_prompt("a.new-branch", "a.create-branch");
    // Other required parameters come with the arguments of `ask-text`.
    let command = text_command("a.create-branch", &[("text", true), ("from", true)]);
    let registry = Registry::new();
    built_in(
        &registry,
        "a",
        vec![command.clone().into(), prompt().into()],
    )
    .unwrap();
    assert!(registry.find::<TextPrompt>("a.new-branch").is_some());

    let without_text = text_command("a.create-branch", &[("name", true)]);
    let number = Command {
        parameters: vec![Parameter {
            name: "text".into(),
            kind: ValueKind::Integer,
            required: true,
        }],
        ..super::command("a.create-branch")
    };
    for (contributions, message) in [
        (
            vec![prompt().into()],
            "the plugin contributes no command `a.create-branch`",
        ),
        (
            vec![without_text.into(), prompt().into()],
            "the command `a.create-branch` has no parameter `text`",
        ),
        (
            vec![number.into(), prompt().into()],
            "the parameter `text` of the command `a.create-branch` has the kind integer",
        ),
    ] {
        let error = assert_refused(
            built_in(&Registry::new(), "a", contributions),
            "dialogs.invalid-prompt",
            message,
        );
        assert_eq!(error.place, "plugin a, text prompt a.new-branch");
    }
    let mut untitled = prompt();
    untitled.title_key = "name".into();
    assert_refused(
        built_in(
            &Registry::new(),
            "a",
            vec![command.clone().into(), untitled.into()],
        ),
        "strings.missing-text",
        "there is no English text `name`",
    );
    // Open to third-party plugins since 0.4: the core names the plugin in the dialog (docs/decisions/0070).
    third_party(&Registry::new(), "a", vec![command.into(), prompt().into()]).unwrap();
}

/// RUN-2: the terminal for other plugins: its provider has the handler the core calls.
#[test]
fn run2_a_terminal_provider_is_checked() {
    let registry = Registry::new();
    built_in(&registry, "a", vec![terminal_provider("a.terminal").into()]).unwrap();
    assert!(registry.find::<TerminalProvider>("a.terminal").is_some());
    let without = Plugin {
        handlers: Handlers {
            terminal_handler: None,
            ..handlers(|_| ready(Ok(())))
        },
        ..plugin("a", vec![terminal_provider("a.terminal").into()])
    };
    let error = Registry::new().register(without, TrustLevel::BuiltIn);
    let error = error.expect_err("a terminal provider without the terminal-handler is refused");
    assert_eq!(error.message, "the plugin has no terminal-handler");
    assert_refused(
        third_party(
            &Registry::new(),
            "a",
            vec![terminal_provider("a.terminal").into()],
        ),
        "contribution.trust",
        "to the point \"terminal providers\"",
    );
}
