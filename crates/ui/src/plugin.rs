//! What the interface itself adds through the extension points: the plugin `ui`.

use std::sync::Arc;

use webcyclone_core::{
    DOUBLE_TAP_INTERVAL_DEFAULT, DOUBLE_TAP_INTERVAL_SETTING, Registry, SettingsLayer,
    SettingsStore,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        settings::Setting,
        themes::Theme,
        values::{Value, ValueKind},
    },
};

use crate::{
    commands::{MainThreadCommands, MainThreadRequests, main_thread_commands},
    search,
    themes::THEME_SETTING,
};

/// Command that switches to the theme whose id is the argument `theme`; an empty id is the standard
/// look.
pub const SELECT_THEME: &str = "ui.select-theme";

/// Command that opens the palette with all actions.
pub const FIND_ACTION: &str = "ui.find-action";

/// Command that opens the settings window (UI-6).
pub const OPEN_SETTINGS: &str = "ui.open-settings";

/// Command that opens the keymap file of the user, and creates it if there is none (UI-1).
pub const OPEN_KEYMAP_FILE: &str = "ui.open-keymap-file";

/// Command that opens the settings file of the user, and creates it if there is none (UI-6).
pub const OPEN_SETTINGS_FILE: &str = "ui.open-settings-file";

/// The commands that the main thread does.
const MAIN_THREAD: [&str; 4] = [
    FIND_ACTION,
    OPEN_SETTINGS,
    OPEN_KEYMAP_FILE,
    OPEN_SETTINGS_FILE,
];

const THEME: &str = "theme";

/// The plugin, and the requests of its commands to the main window, for
/// [`open_main_window`](crate::open_main_window).
pub fn plugin(registry: Registry, settings: SettingsStore) -> (Plugin, MainThreadRequests) {
    let (main_thread, requests) = main_thread_commands();
    let handler = Arc::new(Ui {
        registry,
        settings,
        main_thread,
    });
    let manifest = Manifest {
        id: "ui".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: [
            Setting {
                key: THEME_SETTING.into(),
                kind: ValueKind::Text,
                default: "".into(),
                description_key: "settings.theme".into(),
                choices: Vec::new(),
            }
            .into(),
            Setting {
                key: DOUBLE_TAP_INTERVAL_SETTING.into(),
                kind: ValueKind::Integer,
                default: DOUBLE_TAP_INTERVAL_DEFAULT.into(),
                description_key: "settings.double_tap_interval".into(),
                choices: Vec::new(),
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
            action(OPEN_SETTINGS, "commands.open_settings"),
            action(OPEN_KEYMAP_FILE, "commands.open_keymap_file"),
            action(OPEN_SETTINGS_FILE, "commands.open_settings_file"),
        ]
        .into_iter()
        .chain(search::contributions())
        .collect(),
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
    (plugin, requests)
}

struct Ui {
    registry: Registry,
    settings: SettingsStore,
    main_thread: MainThreadCommands,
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
}

impl CommandHandler for Ui {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                SELECT_THEME => self.select_theme(args).await,
                command if MAIN_THREAD.contains(&command) || search::is_command(command) => {
                    self.main_thread.run(command.to_owned(), args).await
                }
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

/// A command without parameters.
fn action(id: &str, title_key: &str) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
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
