//! What the interface itself adds through the extension points: the plugin `ui`.

use std::sync::Arc;

use async_channel::Sender;
use webcyclone_core::{
    Registry,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        settings::Setting,
        settings_handler::SettingsHandler,
        themes::Theme,
        values::{Value, ValueKind},
    },
};

use crate::themes::{THEME_SETTING, ThemeChanges, ThemeSetting};

/// Command that switches to the theme whose id is the argument `theme`; an empty id is the standard
/// look.
pub const SELECT_THEME: &str = "ui.select-theme";

const THEME: &str = "theme";

/// The plugin, and the changes of its setting for [`follow_theme`](crate::follow_theme).
pub fn plugin(registry: Registry, theme: Arc<dyn ThemeSetting>) -> (Plugin, ThemeChanges) {
    // One signal is enough: whoever takes it looks at the value.
    let (changed, changes) = async_channel::bounded(1);
    let handler = Arc::new(Ui {
        registry,
        theme,
        changed,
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
        ],
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
    };
    let handlers = Handlers {
        command_handler: Some(handler.clone()),
        settings_handler: Some(handler),
        ..Handlers::default()
    };
    (Plugin { manifest, handlers }, ThemeChanges(changes))
}

struct Ui {
    registry: Registry,
    theme: Arc<dyn ThemeSetting>,
    changed: Sender<()>,
}

impl Ui {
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
        self.theme.set(theme).await
    }
}

impl CommandHandler for Ui {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                SELECT_THEME => self.select_theme(args).await,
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

impl SettingsHandler for Ui {
    fn changed(&self, _key: String, _value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async {
            // The channel is full when a signal is there already.
            let _ = self.changed.try_send(());
            Ok(())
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
