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
    permissions::{PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK, REVOKE_PLUGIN_PERMISSIONS},
    recordings::{RECORDING, RECORDING_KEPT, RECORDING_LOST, STOP_RECORDING},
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
    ];
    // The trust is of a project that is put together.
    let of_project = of_project
        .iter()
        .filter(|(id, _)| scope == Scope::Project || *id != TRUST_PROJECT);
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
            (
                REVOKE_PLUGIN_PERMISSIONS,
                "commands.revoke_plugin_permissions",
                true,
            ),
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

struct AppCommands(MainThreadCommands);

impl CommandHandler for AppCommands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(self.0.run(command, args))
    }
}
