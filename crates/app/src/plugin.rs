//! What the application itself adds through the extension points: the plugin `app`.

use std::sync::Arc;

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
use webcyclone_ui::commands::{MainThreadCommands, MainThreadRequests, main_thread_commands};

use crate::{
    agent_changes::{
        AGENT_CHANGED, AGENT_CHANGES_LISTED, AGENT_CHANGES_MADE_AGAIN, AGENT_CHANGES_ROLLED_BACK,
        CONFIGURATION_REPOSITORY, NO_AGENT_CHANGES, NOTHING_TO_REDO, NOTHING_TO_ROLL_BACK,
        NOTHING_TO_UNDO, REDO_AGENT_CHANGES, ROLL_BACK_AGENT_CHANGE, SHOW_AGENT_CHANGES,
        UNDO_AGENT_CHANGES,
    },
    permissions::{PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK, REVOKE_PLUGIN_PERMISSIONS},
    plugin_tests::{NO_PLUGIN_TESTS, PLUGIN_TESTS_FAILED, PLUGIN_TESTS_PASSED, RUN_PLUGIN_TESTS},
    port::{
        PORT_ACTIVATE_PLUGIN, PORT_BEGUN, PORT_BEGUN_WITHOUT_AGENT, PORT_FELL_BACK, PORT_NOT_BEGUN,
        PORT_NOT_TURNED_ON, PORT_PLUGIN, PORT_TURNED_ON, PORT_TURNED_ON_FAILED_BEFORE,
        SHOW_FELL_BACK,
    },
    recordings::{RECORDING, RECORDING_KEPT, RECORDING_LOST, STOP_RECORDING},
    rust_compiler::{DOWNLOAD_RUST_COMPILER, RUST_COMPILER_NEEDED},
    session::REOPEN_PROJECTS,
    trust::TRUST_PROJECT,
};

/// Command that ends the application.
pub const QUIT: &str = "app.quit";

/// Command that asks the system for a directory and opens it as a project (UI-8).
pub const OPEN_PROJECT: &str = "app.open-project";

/// Command that shows the projects opened before; one of them opens, or comes to the front if it is open.
pub const RECENT_PROJECTS: &str = "app.recent-projects";

/// Command that closes the project of the window, after the question about its documents.
pub const CLOSE_PROJECT: &str = "app.close-project";

/// Commands that bring the next and the previous project to the front, round (UI-8).
pub const NEXT_PROJECT: &str = "app.next-project";
pub const PREVIOUS_PROJECT: &str = "app.previous-project";

/// Where the plugin is: in a project, or in the windows without one (UI-8).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Project,
    /// The windows that are not the window of a project put together: the window without a project, and the
    /// windows of the projects that wait (REL-3) — they are projects for these commands too
    /// (docs/decisions/0044). Without a project in front, Close, Next and Previous Project do nothing.
    Process,
}

/// The plugin, and what it asks the main thread for: only there the application can quit.
pub(crate) fn plugin(scope: Scope) -> (Plugin, MainThreadRequests) {
    let (main_thread, requests) = main_thread_commands();
    let of_process = [
        (QUIT, "commands.quit"),
        (OPEN_PROJECT, "commands.open_project"),
        (RECENT_PROJECTS, "commands.recent_projects"),
    ];
    let of_project = [
        (TRUST_PROJECT, "commands.trust_project"),
        (CLOSE_PROJECT, "commands.close_project"),
        (NEXT_PROJECT, "commands.next_project"),
        (PREVIOUS_PROJECT, "commands.previous_project"),
        // The changes of agents to the configuration (docs/decisions/0094): the window of a project shows them.
        (ROLL_BACK_AGENT_CHANGE, "commands.roll_back_agent_change"),
        (UNDO_AGENT_CHANGES, "commands.undo_agent_changes"),
        (REDO_AGENT_CHANGES, "commands.redo_agent_changes"),
        (SHOW_AGENT_CHANGES, "commands.show_agent_changes"),
    ];
    // The trust and the changes of agents are of a project that is put together.
    let of_project = of_project.iter().filter(|(id, _)| {
        scope == Scope::Project
            || ![
                TRUST_PROJECT,
                ROLL_BACK_AGENT_CHANGE,
                UNDO_AGENT_CHANGES,
                REDO_AGENT_CHANGES,
                SHOW_AGENT_CHANGES,
            ]
            .contains(id)
    });
    let commands = of_process.iter().chain(of_project);
    let mut contributions: Vec<Contribution> = commands
        .map(|(id, title_key)| {
            Command {
                id: (*id).into(),
                title_key: (*title_key).into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into()
        })
        .collect();
    // The permissions of the third-party plugins of the project (PL-15, docs/decisions/0078): the question with
    // the id of a plugin or the first that asks, taking back with the id; the notification while one asks.
    if scope == Scope::Project {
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
        // The compiler of Rust of the ports of plugins (AG-13, docs/decisions/0127): the question, and the
        // notification while something needs it.
        contributions.push(
            Command {
                id: DOWNLOAD_RUST_COMPILER.into(),
                title_key: "commands.download_rust_compiler".into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into(),
        );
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
    // Read at the start from the settings of the user only (REL-3, docs/decisions/0041); known in the window
    // without a project too, whose store reads the same file.
    contributions.push(
        Setting {
            key: REOPEN_PROJECTS.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.reopen_projects".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    );
    // The control API (docs/decisions/0093): read from the settings of the user only, as the one above; a change
    // works at once.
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
