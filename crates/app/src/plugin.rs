//! What the application itself adds through the extension points: the plugin `app`.

use std::sync::Arc;

use webcyclone_core::api::{
    BoxFuture, Handlers, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    manifest::{Contribution, Manifest, StringResource},
    settings::Setting,
    values::{Value, ValueKind},
};
use webcyclone_ui::commands::{MainThreadCommands, MainThreadRequests, main_thread_commands};

use crate::{session::REOPEN_PROJECTS, trust::TRUST_PROJECT};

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
    /// The window without a project: what can be done there, nothing about a project.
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
    let of_project = of_project.iter().filter(|_| scope == Scope::Project);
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
