//! What the interface itself adds through the extension points: the plugin `ui`.

use std::sync::Arc;

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    Registry, SettingsLayer, SettingsStore,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        settings::Setting,
        themes::Theme,
        values::{Value, ValueKind},
    },
};

use crate::themes::THEME_SETTING;

/// Command that switches to the theme whose id is the argument `theme`; an empty id is the standard
/// look.
pub const SELECT_THEME: &str = "ui.select-theme";

/// Command that opens the palette with all actions.
pub const FIND_ACTION: &str = "ui.find-action";

const THEME: &str = "theme";

/// Says that the palette with all actions has to be opened, for
/// [`open_main_window`](crate::open_main_window).
pub struct FindActionRequests(pub(crate) Receiver<()>);

/// The plugin, and the requests of its commands to the main window.
pub fn plugin(registry: Registry, settings: SettingsStore) -> (Plugin, FindActionRequests) {
    // One signal is enough: the palette is open or it is not.
    let (find_action, requests) = async_channel::bounded(1);
    let handler = Arc::new(Ui {
        registry,
        settings,
        find_action,
    });
    let manifest = Manifest {
        id: "ui".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: vec![
            Setting {
                key: THEME_SETTING.into(),
                kind: ValueKind::Text,
                default: "".into(),
                description_key: "settings.theme".into(),
            }
            .into(),
            Command {
                id: SELECT_THEME.into(),
                title_key: "commands.select_theme".into(),
                condition: None,
                parameters: vec![Parameter {
                    name: THEME.into(),
                    kind: ValueKind::Text,
                    required: true,
                }],
            }
            .into(),
            Command {
                id: FIND_ACTION.into(),
                title_key: "commands.find_action".into(),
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
        command_handler: Some(handler),
        ..Handlers::default()
    };
    let plugin = Plugin { manifest, handlers };
    (plugin, FindActionRequests(requests))
}

struct Ui {
    registry: Registry,
    settings: SettingsStore,
    find_action: Sender<()>,
}

impl Ui {
    /// Ends when the choice is in the file of the user; it has an effect earlier.
    async fn select_theme(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let theme = args.into_iter().find(|arg| arg.name == THEME);
        let Some(Value::Text(theme)) = theme.map(|arg| arg.value) else {
            return Err(error(
                "ui.invalid-arguments",
                format!("command {SELECT_THEME}"),
                "there is no id of a theme".to_owned(),
                "the argument `theme` of the kind text",
                "pass the id of a registered theme",
            ));
        };
        if !theme.is_empty() && self.registry.find::<Theme>(&theme).is_none() {
            return Err(error(
                "ui.unknown-theme",
                format!("command {SELECT_THEME}, argument `{THEME}`"),
                format!("there is no theme `{theme}`"),
                "the id of a registered theme or an empty text",
                "correct the id or enable the plugin that has the theme",
            ));
        }
        self.settings
            .set(SettingsLayer::User, THEME_SETTING, theme)?
            .await
    }

    fn find_action(&self) -> Result<(), ApiError> {
        // The channel is full when a signal is there already.
        if self.find_action.try_send(()).is_err() && self.find_action.is_closed() {
            return Err(error(
                "ui.no-window",
                format!("command {FIND_ACTION}"),
                "there is no window to open the palette in".to_owned(),
                "an open window of the project",
                "open the project first",
            ));
        }
        Ok(())
    }
}

impl CommandHandler for Ui {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                SELECT_THEME => self.select_theme(args).await,
                FIND_ACTION => self.find_action(),
                _ => Err(error(
                    "ui.unknown-command",
                    format!("command {command}"),
                    "the plugin has no such command".to_owned(),
                    "a command of the plugin `ui`",
                    "make the manifest and the handler agree",
                )),
            }
        })
    }
}

fn error(code: &str, place: String, message: String, expected: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.into(),
        place,
        message,
        expected: expected.into(),
        fix: fix.into(),
    }
}
