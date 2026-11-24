//! What the application itself adds through the extension points: the plugin `app`.

use std::sync::Arc;

use async_channel::{Receiver, Sender};
use webcyclone_core::api::{
    BoxFuture, Handlers, Plugin, VERSION,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    manifest::{Manifest, StringResource},
};

/// Command that ends the application.
pub const QUIT: &str = "app.quit";

/// The plugin, and its requests to quit: only the main thread can.
pub(crate) fn plugin() -> (Plugin, Receiver<()>) {
    let (quit, requests) = async_channel::bounded(1);
    let manifest = Manifest {
        id: "app".into(),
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
        ],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
    };
    let handlers = Handlers {
        command_handler: Some(Arc::new(AppCommands { quit })),
        ..Handlers::default()
    };
    (Plugin { manifest, handlers }, requests)
}

struct AppCommands {
    quit: Sender<()>,
}

impl CommandHandler for AppCommands {
    fn run(&self, command: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            if command != QUIT {
                return Err(ApiError {
                    code: "app.unexpected-call".into(),
                    place: format!("command {command}"),
                    message: "the plugin has no such command".into(),
                    expected: "a command of the plugin `app`".into(),
                    fix: "make the manifest and the handler agree".into(),
                });
            }
            // The channel is full when it was asked for already.
            let _ = self.quit.try_send(());
            Ok(())
        })
    }
}
