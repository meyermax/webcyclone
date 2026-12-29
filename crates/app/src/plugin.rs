//! What the program behind the windows adds through the extension points: its part of the plugin `app`.

use webcyclone_core::api::{
    Plugin,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::{Contribution, StringResource},
    notifications::{Notification, NotificationAction},
    settings::Setting,
    values::{Value, ValueKind},
};
use webcyclone_ui::State;

use crate::{
    agent_changes::{
        self, AGENT_CHANGED, AGENT_CHANGES_LISTED, AGENT_CHANGES_MADE_AGAIN,
        AGENT_CHANGES_ROLLED_BACK, CONFIGURATION_REPOSITORY, NO_AGENT_CHANGES, NOTHING_TO_REDO,
        NOTHING_TO_ROLL_BACK, NOTHING_TO_UNDO, REDO_AGENT_CHANGES, ROLL_BACK_AGENT_CHANGE,
        SHOW_AGENT_CHANGES, UNDO_AGENT_CHANGES,
    },
    agent_edits,
    agent_session::{self, COPY_MCP_SETTINGS},
    launcher::{
        self, CREATE_LAUNCHER, LAUNCHER_CREATED, LAUNCHER_NOT_CREATED, LAUNCHER_NOT_IN_PATH,
    },
    permissions::{
        self, PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK, REVOKE_PLUGIN_PERMISSIONS,
    },
    plugin_folders::{
        self, INSTALL_PLUGIN, ORIGIN_ARGUMENT, PLUGIN_INSTALLED, PLUGIN_REMOVED, REMOVE_PLUGIN,
    },
    plugin_tests::{
        self, NO_PLUGIN_TESTS, PLUGIN_TESTS_FAILED, PLUGIN_TESTS_PASSED, RUN_PLUGIN_TESTS,
    },
    port::{
        self, PORT_ACTIVATE_PLUGIN, PORT_BEGUN, PORT_BEGUN_WITHOUT_AGENT, PORT_FELL_BACK,
        PORT_NOT_BEGUN, PORT_NOT_TURNED_ON, PORT_PLUGIN, PORT_TURNED_ON,
        PORT_TURNED_ON_FAILED_BEFORE, SHOW_FELL_BACK,
    },
    program, projects,
    recordings::{RECORDING, RECORDING_KEPT, RECORDING_LOST, STOP_RECORDING},
    rust_compiler::{
        self, DOWNLOAD_RUST_COMPILER, RUST_COMPILER_COMES, RUST_COMPILER_INSTALLED,
        RUST_COMPILER_NEEDED,
    },
};

/// The plugin `app` of the windows (`webcyclone_ui::projects::plugin`: the commands of the set of projects, the trust, the
/// projects of the last run) with what the program behind them adds: the changes of agents, the permissions, the tests and
/// the ports of plugins, the recordings, the control API. One plugin has one manifest, so they are joined before it is
/// registered; its commands come to the window the same way (`webcyclone_ui::window::run_command`), and the ones the
/// windows do not know to [`run`].
pub(crate) fn with_the_program(mut app: Plugin) -> Plugin {
    let commands = [
        // The changes of agents to the configuration (docs/decisions/0094): the window of a project shows them.
        (ROLL_BACK_AGENT_CHANGE, "commands.roll_back_agent_change"),
        (UNDO_AGENT_CHANGES, "commands.undo_agent_changes"),
        (REDO_AGENT_CHANGES, "commands.redo_agent_changes"),
        (SHOW_AGENT_CHANGES, "commands.show_agent_changes"),
        // The compiler of Rust of the ports of plugins (AG-13, docs/decisions/0127): the question.
        (DOWNLOAD_RUST_COMPILER, "commands.download_rust_compiler"),
        // A plugin from a folder of the computer (PL-20, docs/decisions/0214).
        (INSTALL_PLUGIN, "commands.install_plugin"),
        // The command `webcyclone` of a terminal (U20, docs/decisions/0190).
        (CREATE_LAUNCHER, "commands.create_launcher"),
        // The server of MCP for an agent that WebCyclone does not start (L39, docs/decisions/0212).
        (COPY_MCP_SETTINGS, "commands.copy_mcp_settings"),
        // The edits that Claude Code asks about (L11, docs/decisions/0212).
        (agent_edits::ACCEPT, "commands.accept_agent_edit"),
        (agent_edits::REJECT, "commands.reject_agent_edit"),
        (agent_edits::REJECT_WITH, "commands.reject_agent_edit_with"),
        (agent_edits::SHOW, "commands.show_agent_edit"),
    ];
    let mut contributions: Vec<Contribution> = commands
        .into_iter()
        .map(|(id, title_key)| {
            Command {
                id: id.into(),
                title_key: title_key.into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into()
        })
        .collect();
    // The permissions of the third-party plugins of the project (PL-15, docs/decisions/0078): the question with
    // the id of a plugin or the first that asks, taking back with the id; the notification while one asks.
    {
        let plugin = |required| Parameter {
            name: PLUGIN_ARGUMENT.into(),
            kind: ValueKind::Text,
            required,
        };
        for (id, title_key, required) in [
            (PLUGIN_PERMISSIONS, "commands.plugin_permissions", false),
            // The tests of the plugins (AG-11, docs/decisions/0098): of the one named, or of each one with recordings.
            (RUN_PLUGIN_TESTS, "commands.run_plugin_tests", false),
            (
                REVOKE_PLUGIN_PERMISSIONS,
                "commands.revoke_plugin_permissions",
                true,
            ),
            // The port to Rust of a person (AG-12, docs/decisions/0130): the window Plugins runs it with the id.
            (PORT_PLUGIN, "commands.port_plugin", true),
            // Turns the version in Rust of a person on (AG-15, docs/decisions/0133): Turn On the Rust Version of the
            // window Plugins runs it with the id.
            (PORT_ACTIVATE_PLUGIN, "commands.port_activate_plugin", true),
        ] {
            contributions.push(
                Command {
                    id: id.into(),
                    title_key: title_key.into(),
                    condition: None,
                    parameters: vec![plugin(required)],
                }
                .into(),
            );
        }
        // The folder of a plugin goes to the Trash: the window Plugins runs it with the id and where the plugin is.
        let origin = Parameter {
            name: ORIGIN_ARGUMENT.into(),
            kind: ValueKind::Text,
            required: true,
        };
        contributions.push(
            Command {
                id: REMOVE_PLUGIN.into(),
                title_key: "commands.remove_plugin".into(),
                condition: None,
                parameters: vec![plugin(true), origin],
            }
            .into(),
        );
        contributions.push(
            Notification {
                id: PLUGINS_ASK.into(),
                severity: Severity::Warning,
                text_key: "notifications.plugins_ask".into(),
                actions: vec![NotificationAction {
                    title_key: "notifications.review_permissions".into(),
                    command: PLUGIN_PERMISSIONS.into(),
                }],
            }
            .into(),
        );
        // The compiler of Rust of the ports of plugins: the notification while something needs it.
        contributions.push(
            Notification {
                id: RUST_COMPILER_NEEDED.into(),
                severity: Severity::Warning,
                text_key: "notifications.rust_compiler_needed".into(),
                actions: vec![NotificationAction {
                    title_key: "notifications.review_rust_compiler".into(),
                    command: DOWNLOAD_RUST_COMPILER.into(),
                }],
            }
            .into(),
        );
        contributions.extend(agent_change_notifications().into_iter().map(Into::into));
        // A version in Rust that fell back in its work (AG-16, docs/decisions/0133): the button shows the plugin in the
        // window Plugins.
        contributions.push(
            Notification {
                id: PORT_FELL_BACK.into(),
                severity: Severity::Warning,
                text_key: "notifications.port_fell_back".into(),
                actions: vec![NotificationAction {
                    title_key: "notifications.show_in_plugins".into(),
                    command: SHOW_FELL_BACK.into(),
                }],
            }
            .into(),
        );
        // The recordings of the calls of plugins (AG-9, docs/decisions/0095): while one runs, with Stop; when one
        // ends, its file.
        contributions.push(
            Notification {
                id: RECORDING.into(),
                severity: Severity::Warning,
                text_key: "notifications.recording".into(),
                actions: vec![NotificationAction {
                    title_key: "notifications.stop_recording".into(),
                    command: STOP_RECORDING.into(),
                }],
            }
            .into(),
        );
        for (id, severity, text_key) in [
            (
                PLUGIN_INSTALLED,
                Severity::Information,
                "notifications.plugin_installed",
            ),
            (
                RUST_COMPILER_INSTALLED,
                Severity::Information,
                "notifications.rust_compiler_installed",
            ),
            (
                RUST_COMPILER_COMES,
                Severity::Information,
                "notifications.rust_compiler_comes",
            ),
            (
                PLUGIN_REMOVED,
                Severity::Information,
                "notifications.plugin_removed",
            ),
            (
                LAUNCHER_CREATED,
                Severity::Information,
                "notifications.launcher_created",
            ),
            (
                LAUNCHER_NOT_IN_PATH,
                Severity::Warning,
                "notifications.launcher_not_in_path",
            ),
            (
                LAUNCHER_NOT_CREATED,
                Severity::Warning,
                "notifications.launcher_not_created",
            ),
            (
                PLUGIN_TESTS_PASSED,
                Severity::Information,
                "notifications.plugin_tests_passed",
            ),
            (
                PLUGIN_TESTS_FAILED,
                Severity::Warning,
                "notifications.plugin_tests_failed",
            ),
            (
                NO_PLUGIN_TESTS,
                Severity::Information,
                "notifications.no_plugin_tests",
            ),
            (
                PORT_BEGUN,
                Severity::Information,
                "notifications.port_begun",
            ),
            (
                PORT_BEGUN_WITHOUT_AGENT,
                Severity::Information,
                "notifications.port_begun_without_agent",
            ),
            (
                PORT_NOT_BEGUN,
                Severity::Warning,
                "notifications.port_not_begun",
            ),
            (
                PORT_TURNED_ON,
                Severity::Information,
                "notifications.port_turned_on",
            ),
            (
                PORT_TURNED_ON_FAILED_BEFORE,
                Severity::Warning,
                "notifications.port_turned_on_failed_before",
            ),
            (
                PORT_NOT_TURNED_ON,
                Severity::Warning,
                "notifications.port_not_turned_on",
            ),
            (
                RECORDING_KEPT,
                Severity::Information,
                "notifications.recording_kept",
            ),
            (
                RECORDING_LOST,
                Severity::Error,
                "notifications.recording_lost",
            ),
        ] {
            contributions.push(
                Notification {
                    id: id.into(),
                    severity,
                    text_key: text_key.into(),
                    actions: Vec::new(),
                }
                .into(),
            );
        }
    }
    contributions.extend(agent_edits());
    // The control API (docs/decisions/0093): read from the settings of the user only; a change works at once.
    contributions.push(
        Setting {
            key: crate::control::SETTING.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.control_api".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    );
    app.manifest.contributions.extend(contributions);
    app.manifest.strings = joined_strings(
        std::mem::take(&mut app.manifest.strings),
        include_str!("../locales/en.toml"),
    );
    app
}

/// The English texts of a plugin with `more` of them: a plugin has one resource for each language. A key that both have
/// is an error of this build, which a test finds; the text that was there stays.
fn joined_strings(mut strings: Vec<StringResource>, more: &str) -> Vec<StringResource> {
    fn join(into: &mut toml::Table, more: toml::Table) {
        for (key, value) in more {
            match (into.get_mut(&key), value) {
                (Some(toml::Value::Table(into)), toml::Value::Table(more)) => join(into, more),
                (Some(_), _) => {}
                (None, value) => {
                    into.insert(key, value);
                }
            }
        }
    }
    for resource in strings.iter_mut().filter(|it| it.locale == "en") {
        // A resource that is not TOML is the registry's to refuse.
        if let (Ok(mut known), Ok(more)) = (resource.toml.parse(), more.parse()) {
            join(&mut known, more);
            resource.toml = known.to_string();
        }
    }
    strings
}

/// The question about an edit of Claude Code, and the field for what the person says when they reject it (L11).
fn agent_edits() -> [Contribution; 3] {
    let button = |title_key: &str, command: &str| NotificationAction {
        title_key: title_key.into(),
        command: command.into(),
    };
    [
        Notification {
            id: agent_edits::ASKS.into(),
            severity: Severity::Warning,
            text_key: "notifications.agent_asks_to_edit".into(),
            actions: vec![
                button("notifications.accept_edit", agent_edits::ACCEPT),
                button("notifications.reject_edit", agent_edits::REJECT),
                button("notifications.reject_edit_with", agent_edits::REJECT_WITH),
                button("notifications.show_edit", agent_edits::SHOW),
            ],
        }
        .into(),
        TextPrompt {
            id: agent_edits::WORDS.into(),
            title_key: "agent_edits.words".into(),
            placeholder_key: Some("agent_edits.words_example".into()),
            command: agent_edits::REJECT_SAYING.into(),
        }
        .into(),
        Command {
            id: agent_edits::REJECT_SAYING.into(),
            title_key: "commands.reject_agent_edit".into(),
            condition: None,
            parameters: vec![Parameter {
                name: agent_edits::TEXT.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
    ]
}

/// What the person sees of the changes of agents to the configuration (docs/decisions/0094).
fn agent_change_notifications() -> Vec<Notification> {
    let button = |title_key: &str, command: &str| NotificationAction {
        title_key: title_key.into(),
        command: command.into(),
    };
    let undo = button("notifications.undo", UNDO_AGENT_CHANGES);
    let show = button("notifications.show_changes", SHOW_AGENT_CHANGES);
    let redo = button("notifications.redo", REDO_AGENT_CHANGES);
    let with_buttons = [
        (
            AGENT_CHANGED,
            "notifications.agent_changes",
            vec![undo.clone(), show],
        ),
        (
            AGENT_CHANGES_LISTED,
            "notifications.agent_changes",
            vec![undo],
        ),
        (
            AGENT_CHANGES_ROLLED_BACK,
            "notifications.agent_changes_rolled_back",
            vec![redo],
        ),
    ];
    let without = [
        (
            AGENT_CHANGES_MADE_AGAIN,
            "notifications.agent_changes_made_again",
        ),
        (NOTHING_TO_ROLL_BACK, "notifications.nothing_to_roll_back"),
        (NOTHING_TO_UNDO, "notifications.nothing_to_undo"),
        (NOTHING_TO_REDO, "notifications.nothing_to_redo"),
        (NO_AGENT_CHANGES, "notifications.no_agent_changes"),
    ];
    let without = without.map(|(id, text_key)| (id, text_key, Vec::new()));
    let informing = with_buttons.into_iter().chain(without);
    let mut notifications: Vec<Notification> = informing
        .map(|(id, text_key, actions)| Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text_key.into(),
            actions,
        })
        .collect();
    notifications.push(Notification {
        id: CONFIGURATION_REPOSITORY.into(),
        severity: Severity::Warning,
        text_key: "notifications.configuration_repository".into(),
        actions: Vec::new(),
    });
    notifications
}

/// A command of the program in the window of a project; `None`: it is not one the program does.
pub(crate) fn run(
    command: &str,
    args: &[Argument],
    s: &mut State,
    tx: &mut rune::Tx,
) -> Option<Result<(), ApiError>> {
    let here = s.project.as_ref()?.root.clone();
    if agent_changes::run(&here, command, s).is_some()
        || agent_edits::run(&here, command, args, s).is_some()
    {
        return Some(Ok(()));
    }
    match command {
        CREATE_LAUNCHER => launcher::run(&here, s),
        COPY_MCP_SETTINGS => agent_session::copy_settings(&here, s),
        RUN_PLUGIN_TESTS => plugin_tests::run(&here, args, s),
        PORT_PLUGIN => port::run(&here, args, s),
        PORT_ACTIVATE_PLUGIN => port::turn_on(&here, args, s),
        INSTALL_PLUGIN => plugin_folders::ask_for_a_folder(here, tx),
        PLUGIN_PERMISSIONS | REVOKE_PLUGIN_PERMISSIONS | REMOVE_PLUGIN => {
            let project = projects::project_of(&here, s)?;
            let program = program::of_window(s);
            return Some(match command {
                PLUGIN_PERMISSIONS => permissions::ask(&project, args, &program, s.bell.clone()),
                REMOVE_PLUGIN => plugin_folders::remove(&project, args, &program),
                _ => permissions::revoke(&project, args, &program),
            });
        }
        DOWNLOAD_RUST_COMPILER => {
            let project = projects::project_of(&here, s)?;
            rust_compiler::ask(&project, &program::of_window(s), s.bell.clone());
        }
        _ => return None,
    }
    Some(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-8, RS-4: the plugin `app` is one: the commands of the windows and the ones of the program, each with its text.
    /// No key of the texts of the two crates is the same: one of the texts would be lost.
    #[test]
    fn sa_ui8_the_two_parts_of_the_plugin_app_are_one() {
        let of_the_windows = || {
            webcyclone_ui::projects::plugin::plugin(webcyclone_ui::projects::plugin::Scope::Project)
                .0
        };
        let (windows, app) = (of_the_windows(), with_the_program(of_the_windows()));
        assert_eq!(app.manifest.id, "app");
        let registry = webcyclone_core::Registry::new();
        registry
            .register(app, webcyclone_core::TrustLevel::BuiltIn)
            .expect("every text is there and no contribution is there twice");
        for command in [
            webcyclone_ui::projects::plugin::OPEN_PROJECT,
            UNDO_AGENT_CHANGES,
        ] {
            assert!(registry.find::<Command>(command).is_some(), "{command}");
        }

        fn keys(table: &toml::Table, before: &str, into: &mut Vec<String>) {
            for (key, value) in table {
                let key = format!("{before}{key}");
                match value {
                    toml::Value::Table(inner) => keys(inner, &format!("{key}."), into),
                    _ => into.push(key),
                }
            }
        }
        let keys_of = |text: &str| {
            let mut found = Vec::new();
            keys(&text.parse().expect("TOML"), "", &mut found);
            found
        };
        let ours = keys_of(include_str!("../locales/en.toml"));
        let theirs = keys_of(&windows.manifest.strings[0].toml);
        let both: Vec<_> = ours.iter().filter(|key| theirs.contains(key)).collect();
        assert_eq!(both, Vec::<&String>::new());
    }
}
