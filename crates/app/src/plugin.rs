//! What the application itself adds through the extension points: the plugin `app`.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_core::api::{
    BoxFuture, Handlers, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    settings::Setting,
    values::{Value, ValueKind},
};
use webcyclone_ui::{State, window::not_yet};
use webcyclone_view_api::{MainThreadCommands, MainThreadRequests, main_thread_commands};

use crate::{
    agent_changes::{
        self, AGENT_CHANGED, AGENT_CHANGES_LISTED, AGENT_CHANGES_MADE_AGAIN,
        AGENT_CHANGES_ROLLED_BACK, CONFIGURATION_REPOSITORY, NO_AGENT_CHANGES, NOTHING_TO_REDO,
        NOTHING_TO_ROLL_BACK, NOTHING_TO_UNDO, REDO_AGENT_CHANGES, ROLL_BACK_AGENT_CHANGE,
        SHOW_AGENT_CHANGES, UNDO_AGENT_CHANGES,
    },
    permissions::{
        self, PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK, REVOKE_PLUGIN_PERMISSIONS,
    },
    plugin_tests::{
        self, NO_PLUGIN_TESTS, PLUGIN_TESTS_FAILED, PLUGIN_TESTS_PASSED, RUN_PLUGIN_TESTS,
    },
    port::{
        self, PORT_ACTIVATE_PLUGIN, PORT_BEGUN, PORT_BEGUN_WITHOUT_AGENT, PORT_FELL_BACK,
        PORT_NOT_BEGUN, PORT_NOT_TURNED_ON, PORT_PLUGIN, PORT_TURNED_ON,
        PORT_TURNED_ON_FAILED_BEFORE, SHOW_FELL_BACK,
    },
    program::{self, Program},
    projects,
    recordings::{RECORDING, RECORDING_KEPT, RECORDING_LOST, STOP_RECORDING},
    rust_compiler::{DOWNLOAD_RUST_COMPILER, RUST_COMPILER_NEEDED},
};

/// The plugin, and what it asks the main thread for. The commands of the windows of `main` — Quit, Open Project, Recent
/// Projects, Close, Next and Previous Project, Trust Project — come with the windows of the program (stage S, RS-3).
pub(crate) fn plugin() -> (Plugin, MainThreadRequests) {
    let (main_thread, requests) = main_thread_commands();
    let commands = [
        // The changes of agents to the configuration (docs/decisions/0094): the window of a project shows them.
        (ROLL_BACK_AGENT_CHANGE, "commands.roll_back_agent_change"),
        (UNDO_AGENT_CHANGES, "commands.undo_agent_changes"),
        (REDO_AGENT_CHANGES, "commands.redo_agent_changes"),
        (SHOW_AGENT_CHANGES, "commands.show_agent_changes"),
        // The compiler of Rust of the ports of plugins (AG-13, docs/decisions/0127): the question.
        (DOWNLOAD_RUST_COMPILER, "commands.download_rust_compiler"),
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
    let manifest = Manifest {
        id: "app".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let handlers = Handlers {
        command_handler: Some(Arc::new(AppCommands(main_thread))),
        ..Handlers::default()
    };
    (Plugin { manifest, handlers }, requests)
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

struct AppCommands(MainThreadCommands);

impl CommandHandler for AppCommands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(self.0.run(command, args))
    }
}

/// Does on the main thread the commands that the plugin of the project `root` asks for, one after another, until the
/// project closes.
pub(crate) fn serve(requests: MainThreadRequests, root: PathBuf, program: &Program) {
    let main = program.main.clone();
    program.spawn(async move {
        while let Some(request) = requests.next().await {
            let (command, args, answer) = request.into_parts();
            let (here, asked) = (root.clone(), command.clone());
            let done = main.update(move |s, _| run(&here, &asked, &args, s));
            answer.send(done.await.unwrap_or_else(|_| Err(not_yet(&command))));
        }
    });
}

/// A command of the plugin in the window of the project `here`.
fn run(here: &Path, command: &str, args: &[Argument], s: &mut State) -> Result<(), ApiError> {
    if agent_changes::run(here, command, s).is_some() {
        return Ok(());
    }
    match command {
        RUN_PLUGIN_TESTS => plugin_tests::run(here, args, s),
        PORT_PLUGIN => port::run(here, args, s),
        PORT_ACTIVATE_PLUGIN => port::turn_on(here, args, s),
        REVOKE_PLUGIN_PERMISSIONS => {
            if let Some(project) = projects::project_of(here, s) {
                return permissions::revoke(&project, args, &program::of_window(s));
            }
        }
        // The questions about permissions and about the compiler wait for their windows (S7).
        _ => return Err(not_yet(command)),
    }
    Ok(())
}
