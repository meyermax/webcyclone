//! Built-in plugin: the light themes, the dark ones and the one of high contrast.
//!
//! Of our crates it depends only on `webcyclone-plugin-api` (AR-3). The themes are data; the plugin
//! does not know how they are applied: it asks the core to select one of them.

// AR-3: no `unsafe`, so no `extern "C"`, and no path that crates/builtin/clippy.toml forbids; `forbid`
// cannot be undone by an `allow` below it (crates/app/tests/policy/disk.rs).
#![forbid(unsafe_code, clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    errors::ApiError,
    manifest::{Contribution, Manifest, StringResource},
    themes::{Appearance, Theme},
    values::Value,
};

mod palette;

const TOGGLE: &str = "themes.toggle";
const LIGHT: &str = "themes.light";
const DARK: &str = "themes.dark";
const HIGH_CONTRAST: &str = "themes.high-contrast";
const GRAY: &str = "themes.gray";
const PAPER: &str = "themes.paper";

/// A command and a setting of the core. An empty value of the setting is the look the core has
/// without a theme.
const SELECT_THEME: &str = "ui.select-theme";
const CURRENT_THEME: &str = "ui.theme";

pub fn plugin(host: Host) -> Plugin {
    Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(Arc::new(Themes { host })),
            ..Handlers::default()
        },
    }
}

/// The themes alone, without the command that needs the host: for the window without a project, which has
/// no plugins of a project (UI-8). The core still applies them by the setting of the user.
pub fn themes() -> Plugin {
    let mut manifest = manifest();
    let is_theme = |contribution: &Contribution| matches!(contribution, Contribution::Theme(_));
    manifest.contributions.retain(is_theme);
    Plugin {
        manifest,
        handlers: Handlers::default(),
    }
}

fn manifest() -> Manifest {
    Manifest {
        id: "themes".into(),
        name_key: "plugin.name".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: "0.4.0".into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../locales/en.toml").into(),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        Theme {
            id: LIGHT.into(),
            name_key: "themes.light".into(),
            appearance: Appearance::Light,
            colors: palette::LIGHT.colors(),
        }
        .into(),
        Theme {
            id: DARK.into(),
            name_key: "themes.dark".into(),
            appearance: Appearance::Dark,
            colors: palette::DARK.colors(),
        }
        .into(),
        Theme {
            id: HIGH_CONTRAST.into(),
            name_key: "themes.high_contrast".into(),
            appearance: Appearance::Dark,
            colors: palette::HIGH_CONTRAST.colors(),
        }
        .into(),
        Theme {
            id: GRAY.into(),
            name_key: "themes.gray".into(),
            appearance: Appearance::Dark,
            colors: palette::GRAY.colors(),
        }
        .into(),
        Theme {
            id: PAPER.into(),
            name_key: "themes.paper".into(),
            appearance: Appearance::Light,
            colors: palette::PAPER.colors(),
        }
        .into(),
        Command {
            id: TOGGLE.into(),
            title_key: "commands.toggle".into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
    ]
}

struct Themes {
    host: Host,
}

impl Themes {
    /// Selects the light theme after the dark one and the dark one after anything else: the core
    /// without a theme is light, and a theme of another plugin is not worth guessing about.
    fn toggle(&self) -> Result<(), ApiError> {
        let current = self.host.settings.get(CURRENT_THEME.into())?;
        let other = match current {
            Value::Text(current) if current == DARK => LIGHT,
            _ => DARK,
        };
        let args = vec![Argument::new("theme", other)];
        self.host.commands.execute(SELECT_THEME.into(), args)
    }
}

impl CommandHandler for Themes {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                TOGGLE => self.toggle(),
                // The core calls only what the manifest contributes, so this is a defect of the plugin.
                _ => Err(ApiError {
                    code: "themes.unexpected-call".into(),
                    place: format!("plugin themes, command {command}"),
                    message: "the plugin has nothing for this call".into(),
                    expected: "a call for a contribution of the manifest".into(),
                    fix: "make the manifest and the handlers of the plugin agree".into(),
                    source: None,
                }),
            }
        })
    }
}
