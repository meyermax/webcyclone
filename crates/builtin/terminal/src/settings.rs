//! The settings of the terminal (step 11 of stage 3, docs/decisions/0061): the shell and its arguments, the font
//! and its size, Option as Meta on macOS. They are on the page of the plugin in the settings window and found by
//! its search, as every setting of a plugin; a change works without a restart: the font in the next frame, the
//! keys at the next key, the shell in the next tab.

use alacritty_terminal::vte::ansi::CursorShape;
use webcyclone_plugin_api::{
    manifest::Contribution,
    processes::EnvironmentVariable,
    settings::{Setting, SettingChoice, Settings as SettingsService},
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

/// Where the shell of a new tab starts (U30, docs/decisions/0190): from the root of the project, `~` is the home of the
/// user; empty: the root.
pub const START_DIRECTORY: &str = "terminal.start-directory";
/// `NAME=value` for the shell of a new tab; a name without `=` is taken from its environment.
pub const ENVIRONMENT: &str = "terminal.environment";
/// The name of a tab until its program gives one; empty: "Local".
pub const TAB_NAME: &str = "terminal.tab-name";
/// Whether a program that asks for the mouse gets it.
pub const MOUSE_REPORTING: &str = "terminal.mouse-reporting";
pub const COPY_ON_SELECTION: &str = "terminal.copy-on-selection";
pub const PASTE_ON_MIDDLE_CLICK: &str = "terminal.paste-on-middle-click";
/// Whether a tab whose program rang the bell is marked until it is looked at.
pub const BELL: &str = "terminal.bell";
/// Whether the tab of a shell that ended closes by itself.
pub const CLOSE_ON_EXIT: &str = "terminal.close-on-exit";
/// The cursor of the programs that do not choose one.
pub const CURSOR_SHAPE: &str = "terminal.cursor-shape";
/// How many lines a tab keeps above the screen.
pub const SCROLLBACK: &str = "terminal.scrollback";
/// Whether the long lines of a program of the window Run go on in the next one (R6, docs/decisions/0202); off: the window
/// scrolls to the sides.
pub const RUN_SOFT_WRAP: &str = "terminal.run-soft-wrap";
/// The least contrast of the text with its background, as WCAG counts it; 1: the colors as they are.
pub const MINIMUM_CONTRAST: &str = "terminal.minimum-contrast";

/// Whether the marks of the shell say where its commands are, and the shells that the terminal knows get its scripts for
/// it (U29, UI-151, [`crate::integration`]).
pub const SHELL_INTEGRATION: &str = "terminal.shell-integration";
/// When the list of completions opens (UI-150): [`Completes`].
pub const COMPLETION: &str = "terminal.completion";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completes {
    /// With its key only.
    OnRequest,
    /// While what comes after the name of a command is typed.
    Parameters,
    Always,
}

/// The values of [`COMPLETION`] and their titles, the default one first.
const COMPLETIONS: [(&str, Completes, &str); 3] = [
    (
        "on-request",
        Completes::OnRequest,
        "choices.complete-on-request",
    ),
    (
        "parameters",
        Completes::Parameters,
        "choices.complete-parameters",
    ),
    ("always", Completes::Always, "choices.complete-always"),
];

/// What of the tabs comes back with the project (U27, UI-147): [`Restore`].
pub const RESTORE: &str = "terminal.restore";

/// What of the tabs comes back with the project, and what is on the disk for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    TabsAndOutput,
    /// The names and the directories.
    Tabs,
    Nothing,
}

/// The values of [`RESTORE`] and their titles, the default one first.
const RESTORES: [(&str, Restore, &str); 3] = [
    (
        "tabs-and-output",
        Restore::TabsAndOutput,
        "choices.restore-output",
    ),
    ("tabs", Restore::Tabs, "choices.restore-tabs"),
    ("nothing", Restore::Nothing, "choices.restore-nothing"),
];

/// The sizes of the font that are used; another one is the size of the editor.
pub const FONT_SIZES: std::ops::RangeInclusive<f64> = 6.0..=72.0;

/// The lines above the screen when the setting says nothing of use: about 50 MiB for 200 columns (report of the probe,
/// item 4).
pub const SCROLLBACK_LINES: usize = 10_000;
/// Ten times that memory at most.
pub const SCROLLBACK_LIMITS: std::ops::RangeInclusive<i64> = 0..=100_000;

/// The contrast of the text in WCAG 2 (AA).
pub const READABLE: f32 = 4.5;
/// Black on white has 21.
pub const CONTRASTS: std::ops::RangeInclusive<f64> = 1.0..=21.0;

/// The shapes of the cursor: the value and its shape, the default one first.
const CURSOR_SHAPES: [(&str, CursorShape, &str); 3] = [
    ("block", CursorShape::Block, "choices.cursor-block"),
    (
        "underline",
        CursorShape::Underline,
        "choices.cursor-underline",
    ),
    ("beam", CursorShape::Beam, "choices.cursor-beam"),
];

/// What the settings say now.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub shell_path: Option<String>,
    pub shell_arguments: Vec<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    /// What the setting says; on Linux and Windows Alt is Meta anyway ([`Settings::is_option_meta`]).
    pub option_as_meta: bool,
    pub programs_write_the_clipboard: bool,
    pub start_directory: Option<String>,
    pub environment: Vec<EnvironmentVariable>,
    pub tab_name: Option<String>,
    pub mouse_reporting: bool,
    pub copy_on_selection: bool,
    pub paste_on_middle_click: bool,
    pub bell: bool,
    pub close_on_exit: bool,
    pub cursor_shape: CursorShape,
    pub scrollback: usize,
    pub run_soft_wrap: bool,
    pub minimum_contrast: f32,
    pub restore: Restore,
    pub shell_integration: bool,
    pub completes: Completes,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shell_path: None,
            shell_arguments: Vec::new(),
            font_family: None,
            font_size: None,
            option_as_meta: false,
            programs_write_the_clipboard: false,
            start_directory: None,
            environment: Vec::new(),
            tab_name: None,
            mouse_reporting: true,
            copy_on_selection: false,
            paste_on_middle_click: true,
            bell: true,
            close_on_exit: false,
            cursor_shape: CursorShape::Block,
            scrollback: SCROLLBACK_LINES,
            run_soft_wrap: true,
            minimum_contrast: READABLE,
            restore: Restore::TabsAndOutput,
            shell_integration: true,
            completes: Completes::OnRequest,
        }
    }
}

impl Settings {
    /// Reads them through the service of the host; a setting it does not give has its default.
    pub fn read(service: &dyn SettingsService) -> Self {
        let get = |key: &str| service.get(key.into()).ok();
        let text = |key: &str| match get(key) {
            Some(Value::Text(text)) if !text.trim().is_empty() => Some(text.trim().to_owned()),
            _ => None,
        };
        let texts = |key: &str| match get(key) {
            Some(Value::Texts(texts)) => texts,
            _ => Vec::new(),
        };
        let default = Self::default();
        let switch = |key: &str, default: bool| match get(key) {
            Some(Value::Boolean(is_on)) => is_on,
            _ => default,
        };
        let shape = text(CURSOR_SHAPE);
        let shape = CURSOR_SHAPES
            .iter()
            .find(|(value, ..)| shape.as_deref() == Some(*value));
        let completes = text(COMPLETION);
        let completes = COMPLETIONS
            .iter()
            .find(|(value, ..)| completes.as_deref() == Some(*value));
        // Without a value that is known nothing is kept: the person wanted another one than the default.
        let restore = text(RESTORE).map_or(default.restore, |chosen| {
            let known = RESTORES.iter().find(|(value, ..)| *value == chosen);
            known.map_or(Restore::Nothing, |(_, restore, _)| *restore)
        });
        let scrollback = match get(SCROLLBACK) {
            Some(Value::Integer(lines)) if SCROLLBACK_LIMITS.contains(&lines) => lines as usize,
            _ => default.scrollback,
        };
        let minimum_contrast = match get(MINIMUM_CONTRAST) {
            Some(Value::Number(least)) if CONTRASTS.contains(&least) => least as f32,
            Some(Value::Integer(least)) if CONTRASTS.contains(&(least as f64)) => least as f32,
            _ => default.minimum_contrast,
        };
        let font_size = match get(FONT_SIZE) {
            Some(Value::Number(size)) if FONT_SIZES.contains(&size) => Some(size as f32),
            Some(Value::Integer(size)) if FONT_SIZES.contains(&(size as f64)) => Some(size as f32),
            _ => None,
        };
        Self {
            shell_path: text(SHELL_PATH),
            shell_arguments: texts(SHELL_ARGUMENTS),
            font_family: text(FONT_FAMILY),
            font_size,
            option_as_meta: switch(OPTION_AS_META, false),
            programs_write_the_clipboard: switch(PROGRAMS_WRITE_THE_CLIPBOARD, false),
            start_directory: text(START_DIRECTORY),
            environment: texts(ENVIRONMENT)
                .iter()
                .filter_map(|line| variable(line))
                .collect(),
            tab_name: text(TAB_NAME),
            mouse_reporting: switch(MOUSE_REPORTING, default.mouse_reporting),
            copy_on_selection: switch(COPY_ON_SELECTION, default.copy_on_selection),
            paste_on_middle_click: switch(PASTE_ON_MIDDLE_CLICK, default.paste_on_middle_click),
            bell: switch(BELL, default.bell),
            close_on_exit: switch(CLOSE_ON_EXIT, default.close_on_exit),
            cursor_shape: shape.map_or(default.cursor_shape, |(_, shape, _)| *shape),
            scrollback,
            run_soft_wrap: switch(RUN_SOFT_WRAP, default.run_soft_wrap),
            minimum_contrast,
            restore,
            shell_integration: switch(SHELL_INTEGRATION, default.shell_integration),
            completes: completes.map_or(default.completes, |(_, completes, _)| *completes),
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
                // The program of the shell of a new tab, its arguments and its environment: only a person names them
                // (docs/decisions/0102).
                program: [SHELL_PATH, SHELL_ARGUMENTS, ENVIRONMENT].contains(&key),
            }
            .into()
        };
        // The first one is the default.
        let choice = |key: &str, choices: &[(&str, &str)], description: &str| -> Contribution {
            let choices = choices.iter().map(|(value, title)| SettingChoice {
                value: Value::Text((*value).into()),
                title_key: (*title).into(),
            });
            let choices: Vec<_> = choices.collect();
            Setting {
                key: key.into(),
                kind: ValueKind::Text,
                default: choices[0].value.clone(),
                description_key: description.into(),
                choices,
                program: false,
            }
            .into()
        };
        let shapes = CURSOR_SHAPES.map(|(value, _, title)| (value, title));
        let restores = RESTORES.map(|(value, _, title)| (value, title));
        let completions = COMPLETIONS.map(|(value, _, title)| (value, title));
        let default = Self::default();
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
            setting(
                START_DIRECTORY,
                ValueKind::Text,
                Value::Text(String::new()),
                "settings.start-directory",
            ),
            setting(
                ENVIRONMENT,
                ValueKind::Texts,
                Value::Texts(Vec::new()),
                "settings.environment",
            ),
            setting(
                TAB_NAME,
                ValueKind::Text,
                Value::Text(String::new()),
                "settings.tab-name",
            ),
            setting(
                CLOSE_ON_EXIT,
                ValueKind::Boolean,
                Value::Boolean(default.close_on_exit),
                "settings.close-on-exit",
            ),
            setting(
                MOUSE_REPORTING,
                ValueKind::Boolean,
                Value::Boolean(default.mouse_reporting),
                "settings.mouse-reporting",
            ),
            setting(
                COPY_ON_SELECTION,
                ValueKind::Boolean,
                Value::Boolean(default.copy_on_selection),
                "settings.copy-on-selection",
            ),
            setting(
                PASTE_ON_MIDDLE_CLICK,
                ValueKind::Boolean,
                Value::Boolean(default.paste_on_middle_click),
                "settings.paste-on-middle-click",
            ),
            setting(
                BELL,
                ValueKind::Boolean,
                Value::Boolean(default.bell),
                "settings.bell",
            ),
            choice(CURSOR_SHAPE, &shapes, "settings.cursor-shape"),
            setting(
                SCROLLBACK,
                ValueKind::Integer,
                Value::Integer(SCROLLBACK_LINES as i64),
                "settings.scrollback",
            ),
            setting(
                RUN_SOFT_WRAP,
                ValueKind::Boolean,
                Value::Boolean(default.run_soft_wrap),
                "settings.run-soft-wrap",
            ),
            setting(
                MINIMUM_CONTRAST,
                ValueKind::Number,
                Value::Number(f64::from(READABLE)),
                "settings.minimum-contrast",
            ),
            choice(RESTORE, &restores, "settings.restore"),
            setting(
                SHELL_INTEGRATION,
                ValueKind::Boolean,
                Value::Boolean(default.shell_integration),
                "settings.shell-integration",
            ),
            choice(COMPLETION, &completions, "settings.completion"),
        ]
    }
}

/// A line of [`ENVIRONMENT`]: `NAME=value`, the value as it is; `NAME` alone takes the variable away.
fn variable(line: &str) -> Option<EnvironmentVariable> {
    let (name, value) = match line.split_once('=') {
        Some((name, value)) => (name.trim(), Some(value.to_owned())),
        None => (line.trim(), None),
    };
    (!name.is_empty()).then(|| EnvironmentVariable {
        name: name.to_owned(),
        value,
    })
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

    /// U29: the marks of the commands are on, the list of completions opens with its key; another value is the default.
    #[test]
    fn u29_the_settings_of_the_commands() {
        let read = |completion: &str| {
            let given = Given(BTreeMap::from([
                (SHELL_INTEGRATION, Value::Boolean(false)),
                (COMPLETION, Value::Text(completion.into())),
            ]));
            let settings = Settings::read(&given);
            assert!(!settings.shell_integration);
            settings.completes
        };
        let read = ["on-request", "parameters", "always", "never"].map(read);
        use Completes::{Always, OnRequest, Parameters};
        assert_eq!(read, [OnRequest, Parameters, Always, OnRequest]);
        let defaults = Settings::default();
        assert!(defaults.shell_integration);
        assert_eq!(defaults.completes, OnRequest);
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
                ..Settings::default()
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
                PROGRAMS_WRITE_THE_CLIPBOARD,
                START_DIRECTORY,
                ENVIRONMENT,
                TAB_NAME,
                CLOSE_ON_EXIT,
                MOUSE_REPORTING,
                COPY_ON_SELECTION,
                PASTE_ON_MIDDLE_CLICK,
                BELL,
                CURSOR_SHAPE,
                SCROLLBACK,
                RUN_SOFT_WRAP,
                MINIMUM_CONTRAST,
                RESTORE,
                SHELL_INTEGRATION,
                COMPLETION,
            ]
        );
    }

    /// U30, UI-154, UI-155: what each of the settings says, and what is taken for a value that is of no use.
    #[test]
    fn u30_ui154_the_settings_of_the_behavior() {
        let given = Given(BTreeMap::from([
            (START_DIRECTORY, Value::Text(" ~/work ".into())),
            (
                ENVIRONMENT,
                Value::Texts(vec![
                    " EDITOR =vim -u NONE ".into(),
                    "A=b=c".into(),
                    "EMPTY=".into(),
                    " GIT_DIR ".into(),
                    "=nothing".into(),
                    String::new(),
                ]),
            ),
            (TAB_NAME, Value::Text("zsh".into())),
            (CLOSE_ON_EXIT, Value::Boolean(true)),
            (MOUSE_REPORTING, Value::Boolean(false)),
            (COPY_ON_SELECTION, Value::Boolean(true)),
            (PASTE_ON_MIDDLE_CLICK, Value::Boolean(false)),
            (BELL, Value::Boolean(false)),
            (CURSOR_SHAPE, Value::Text("beam".into())),
            (SCROLLBACK, Value::Integer(0)),
            (MINIMUM_CONTRAST, Value::Integer(7)),
            (RESTORE, Value::Text("tabs".into())),
        ]));
        assert_eq!(
            Settings::read(&given),
            Settings {
                start_directory: Some("~/work".into()),
                environment: vec![
                    EnvironmentVariable::set("EDITOR", "vim -u NONE "),
                    EnvironmentVariable::set("A", "b=c"),
                    EnvironmentVariable::set("EMPTY", ""),
                    EnvironmentVariable::remove("GIT_DIR"),
                ],
                tab_name: Some("zsh".into()),
                mouse_reporting: false,
                copy_on_selection: true,
                paste_on_middle_click: false,
                bell: false,
                close_on_exit: true,
                cursor_shape: CursorShape::Beam,
                scrollback: 0,
                minimum_contrast: 7.,
                restore: Restore::Tabs,
                ..Settings::default()
            }
        );
        for (lines, used) in [(100_000, 100_000), (100_001, 10_000), (-1, 10_000)] {
            let given = Given(BTreeMap::from([(SCROLLBACK, Value::Integer(lines))]));
            assert_eq!(Settings::read(&given).scrollback, used, "{lines}");
        }
        for (least, used) in [(1., 1.), (0.9, 4.5), (21., 21.), (21.5, 4.5)] {
            let given = Given(BTreeMap::from([(MINIMUM_CONTRAST, Value::Number(least))]));
            assert_eq!(Settings::read(&given).minimum_contrast, used, "{least}");
        }
        let given = Given(BTreeMap::from([(
            CURSOR_SHAPE,
            Value::Text("circle".into()),
        )]));
        assert_eq!(Settings::read(&given).cursor_shape, CursorShape::Block);
    }

    /// U27: a value that nobody knows keeps nothing: the output may have a secret in it.
    #[test]
    fn u27_an_unknown_value_keeps_nothing() {
        for (value, restore) in [
            ("tabs-and-output", Restore::TabsAndOutput),
            ("nothing", Restore::Nothing),
            ("never", Restore::Nothing),
            ("", Restore::TabsAndOutput),
        ] {
            let given = Given(BTreeMap::from([(RESTORE, Value::Text(value.into()))]));
            assert_eq!(Settings::read(&given).restore, restore, "{value}");
        }
    }

    /// U30, AG-5: the environment of the shell is the person's to change, as its program and its arguments are.
    #[test]
    fn u30_ag5_the_environment_is_closed_to_agents() {
        let settings = Settings::contributions();
        let closed = settings.iter().filter_map(|it| match it {
            Contribution::Setting(it) if it.program => Some(it.key.as_str()),
            _ => None,
        });
        assert_eq!(
            closed.collect::<Vec<_>>(),
            [SHELL_PATH, SHELL_ARGUMENTS, ENVIRONMENT]
        );
    }
}
