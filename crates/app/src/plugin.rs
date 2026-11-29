//! What the application itself adds through the extension points: the plugin `app`.

use std::sync::Arc;

use webcyclone_core::api::{
    BoxFuture, Handlers, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    manifest::{Manifest, StringResource},
    settings::Setting,
    values::{Value, ValueKind},
};
use webcyclone_ui::commands::{MainThreadCommands, MainThreadRequests, main_thread_commands};

use crate::{session::REOPEN_PROJECTS, trust::TRUST_PROJECT};

/// Command that ends the application.
pub const QUIT: &str = "app.quit";

/// The plugin, and what it asks the main thread for: only there the application can quit.
pub(crate) fn plugin() -> (Plugin, MainThreadRequests) {
    let (main_thread, requests) = main_thread_commands();
    let manifest = Manifest {
        id: "app".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: vec![
            Command {
                id: QUIT.into(),
                title_key: "commands.quit".into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into(),
            Command {
                id: TRUST_PROJECT.into(),
                title_key: "commands.trust_project".into(),
                condition: None,
                parameters: Vec::new(),
            }
            .into(),
            // Read at the start from the settings of the user only (REL-3, docs/decisions/0041).
            Setting {
                key: REOPEN_PROJECTS.into(),
                kind: ValueKind::Boolean,
                default: Value::Boolean(true),
                description_key: "settings.reopen_projects".into(),
                choices: Vec::new(),
            }
            .into(),
        ],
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
