//! What the editor adds through the extension points: the plugin `editor`.

use std::sync::Arc;

use async_channel::Sender;
use webcyclone_core::{
    LocalProject,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        values::{Value, ValueKind},
    },
};

use crate::{
    file,
    tabs::{self, TabRequest, TabRequests},
};

/// Command that opens a file of the project in a tab or brings its tab to the front. The argument
/// `path` is relative to the root of the project, as in `project.read-directory`.
pub const OPEN_FILE: &str = "editor.open-file";

const PATH: &str = "path";

/// The plugin for this project, and the requests for [`EditorTabs`](crate::EditorTabs).
pub fn plugin(project: Arc<LocalProject>) -> (Plugin, TabRequests) {
    let (tabs, requests) = tabs::requests();
    let manifest = Manifest {
        id: "editor".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: vec![
            Command {
                id: OPEN_FILE.into(),
                title_key: "commands.open_file".into(),
                condition: None,
                parameters: vec![Parameter {
                    name: PATH.into(),
                    kind: ValueKind::Text,
                    required: true,
                }],
            }
            .into(),
        ],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
    };
    let handlers = Handlers {
        command_handler: Some(Arc::new(EditorCommands { project, tabs })),
        ..Handlers::default()
    };
    (Plugin { manifest, handlers }, requests)
}

struct EditorCommands {
    project: Arc<LocalProject>,
    tabs: Sender<TabRequest>,
}

impl EditorCommands {
    /// The file is read here, on a background thread; tabs are made in the main one.
    async fn open_file(&self, path: String) -> Result<(), ApiError> {
        if self
            .ask(|answer| TabRequest::Select(path.clone(), answer))
            .await?
        {
            return Ok(());
        }
        let text = file::read(&self.project, &path)?.into();
        self.ask(|answer| TabRequest::Open(path, text, answer))
            .await?;
        Ok(())
    }

    /// Waits for the main thread.
    async fn ask<T>(&self, request: impl FnOnce(Sender<T>) -> TabRequest) -> Result<T, ApiError> {
        let (answer, answers) = async_channel::bounded(1);
        // A request that cannot be sent is dropped together with the sender of the answer.
        let _ = self.tabs.try_send(request(answer));
        answers.recv().await.map_err(|_| ApiError {
            code: "editor.no-window".into(),
            place: format!("command {OPEN_FILE}"),
            message: "there is no window to open a tab in".into(),
            expected: "an open window of the project".into(),
            fix: "open the project first".into(),
        })
    }
}

impl CommandHandler for EditorCommands {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let path = args.into_iter().find(|arg| arg.name == PATH);
            match (command.as_str(), path.map(|arg| arg.value)) {
                (OPEN_FILE, Some(Value::Text(path))) => self.open_file(path).await,
                _ => Err(ApiError {
                    code: "editor.unexpected-call".into(),
                    place: format!("command {command}"),
                    message: "the plugin has no such command or the arguments do not fit".into(),
                    expected: "a command of the manifest with its arguments".into(),
                    fix: "make the manifest and the handler agree".into(),
                }),
            }
        })
    }
}
