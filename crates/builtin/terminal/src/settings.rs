//! The settings of the terminal (step 11 of stage 3, docs/decisions/0061): the shell and its arguments, the font
//! and its size, Option as Meta on macOS. They are on the page of the plugin in the settings window and found by
//! its search, as every setting of a plugin; a change works without a restart: the font in the next frame, the
//! keys at the next key, the shell in the next tab.

use webcyclone_plugin_api::{
    manifest::Contribution,
    settings::{Setting, Settings as SettingsService},
    values::{Value, ValueKind},
};

/// The program of the shell of a new tab; empty: the shell of the user (`SHELL`).
pub const SHELL_PATH: &str = "terminal.shell-path";
/// What the shell of a new tab gets after its name; a login shell either way.
pub const SHELL_ARGUMENTS: &str = "terminal.shell-arguments";
/// Empty: the monospace font of the editor.
pub const FONT_FAMILY: &str = "terminal.font-family";
/// In points; 0: the size of the editor.
pub const FONT_SIZE: &str = "terminal.font-size";
/// macOS: Option is Meta for the shell (Esc before the key), and no character of the layout comes with it.
pub const OPTION_AS_META: &str = "terminal.option-as-meta";

/// Whether a program may put a text on the clipboard of the user (OSC 52): off by default, because any output —
/// a file shown with `cat`, a log, a script of a project that is not trusted — could replace what the user
/// copied (finding 3 of the review B, docs/decisions/0063). Reading the clipboard is never allowed.
pub const PROGRAMS_WRITE_THE_CLIPBOARD: &str = "terminal.programs-write-the-clipboard";

/// The sizes of the font that are used; another one is the size of the editor.
pub const FONT_SIZES: std::ops::RangeInclusive<f64> = 6.0..=72.0;

/// What the settings say now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub shell_path: Option<String>,
    pub shell_arguments: Vec<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    /// What the setting says; on Linux and Windows Alt is Meta anyway ([`Settings::is_option_meta`]).
    pub option_as_meta: bool,
    pub programs_write_the_clipboard: bool,
}

impl Settings {
    /// Reads them through the service of the host; a setting it does not give has its default.
    pub fn read(service: &dyn SettingsService) -> Self {
        let get = |key: &str| service.get(key.into()).ok();
        let text = |key: &str| match get(key) {
            Some(Value::Text(text)) if !text.trim().is_empty() => Some(text.trim().to_owned()),
            _ => None,
        };
        let shell_arguments = match get(SHELL_ARGUMENTS) {
            Some(Value::Texts(arguments)) => arguments,
            _ => Vec::new(),
        };
        let font_size = match get(FONT_SIZE) {
            Some(Value::Number(size)) if FONT_SIZES.contains(&size) => Some(size as f32),
            Some(Value::Integer(size)) if FONT_SIZES.contains(&(size as f64)) => Some(size as f32),
            _ => None,
        };
        Self {
            shell_path: text(SHELL_PATH),
            shell_arguments,
            font_family: text(FONT_FAMILY),
            font_size,
            option_as_meta: matches!(get(OPTION_AS_META), Some(Value::Boolean(true))),
            programs_write_the_clipboard: matches!(
                get(PROGRAMS_WRITE_THE_CLIPBOARD),
                Some(Value::Boolean(true))
            ),
        }
    }

    /// Whether Alt (Option) is Meta for the shell: on macOS as the setting says, elsewhere always. On macOS
    /// without it Option makes the characters of the layout (`å`, the dead keys), as in Terminal.app, and only
    /// the keys without a character — the arrows, Backspace, Enter — go with Esc.
    pub fn is_option_meta(&self) -> bool {
        self.option_as_meta || !cfg!(target_os = "macos")
    }

    /// The settings in the manifest.
    pub fn contributions() -> Vec<Contribution> {
        let setting = |key: &str, kind, default, description: &str| -> Contribution {
            Setting {
                key: key.into(),
                kind,
                default,
                description_key: description.into(),
                choices: Vec::new(),
                // The program of the shell of a new tab and its arguments: only a person names them
                // (docs/decisions/0102).
                program: key == SHELL_PATH || key == SHELL_ARGUMENTS,
            }
            .into()
        };
        vec![
            setting(
                SHELL_PATH,
                ValueKind::Text,
                Value::Text(String::new()),
                "settings.shell-path",
            ),
            setting(
                SHELL_ARGUMENTS,
                ValueKind::Texts,
                Value::Texts(Vec::new()),
                "settings.shell-arguments",
            ),
            setting(
                FONT_FAMILY,
                ValueKind::Text,
                Value::Text(String::new()),
                "settings.font-family",
            ),
            setting(
                FONT_SIZE,
                ValueKind::Number,
                Value::Number(0.0),
                "settings.font-size",
            ),
            setting(
                OPTION_AS_META,
                ValueKind::Boolean,
                Value::Boolean(false),
                "settings.option-as-meta",
            ),
            setting(
                PROGRAMS_WRITE_THE_CLIPBOARD,
                ValueKind::Boolean,
                Value::Boolean(false),
                "settings.programs-write-the-clipboard",
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use webcyclone_plugin_api::errors::ApiError;

    use super::*;

    struct Given(BTreeMap<&'static str, Value>);

    impl SettingsService for Given {
        fn get(&self, key: String) -> Result<Value, ApiError> {
            self.0.get(key.as_str()).cloned().ok_or_else(|| ApiError {
                code: "settings.unknown".into(),
                place: key,
                message: "no such setting".into(),
                expected: String::new(),
                fix: String::new(),
                source: None,
            })
        }
    }

    /// RUN-1 (docs/decisions/0061): what the settings say, and the defaults: the shell of the user, the font of the
    /// editor, Option for the characters of the layout on macOS; a size out of 6–72 and an empty text are the
    /// defaults.
    #[test]
    fn run1_the_settings_and_their_defaults() {
        let defaults = Settings::read(&Given(BTreeMap::new()));
        assert_eq!(defaults, Settings::default());
        assert_eq!(defaults.is_option_meta(), !cfg!(target_os = "macos"));
        let given = Given(BTreeMap::from([
            (SHELL_PATH, Value::Text(" /bin/bash ".into())),
            (
                SHELL_ARGUMENTS,
                Value::Texts(vec!["-o".into(), "vi".into()]),
            ),
            (FONT_FAMILY, Value::Text("Menlo".into())),
            (FONT_SIZE, Value::Number(11.5)),
            (OPTION_AS_META, Value::Boolean(true)),
            (PROGRAMS_WRITE_THE_CLIPBOARD, Value::Boolean(true)),
        ]));
        let read = Settings::read(&given);
        assert_eq!(
            read,
            Settings {
                shell_path: Some("/bin/bash".into()),
                shell_arguments: vec!["-o".into(), "vi".into()],
                font_family: Some("Menlo".into()),
                font_size: Some(11.5),
                option_as_meta: true,
                programs_write_the_clipboard: true,
            }
        );
        assert!(read.is_option_meta());
        for (size, used) in [
            (Value::Number(0.0), None),
            (Value::Number(5.9), None),
            (Value::Number(72.0), Some(72.0)),
            (Value::Number(73.0), None),
            (Value::Integer(14), Some(14.0)),
        ] {
            let given = Given(BTreeMap::from([
                (FONT_SIZE, size.clone()),
                (FONT_FAMILY, Value::Text("  ".into())),
            ]));
            let read = Settings::read(&given);
            assert_eq!(read.font_size, used, "{size:?}");
            assert_eq!(read.font_family, None);
        }
        let keys: Vec<String> = Settings::contributions()
            .into_iter()
            .filter_map(|contribution| match contribution {
                Contribution::Setting(setting) => Some(setting.key),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            [
                SHELL_PATH,
                SHELL_ARGUMENTS,
                FONT_FAMILY,
                FONT_SIZE,
                OPTION_AS_META,
                PROGRAMS_WRITE_THE_CLIPBOARD
            ]
        );
    }
}
