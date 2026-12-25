//! The plugin `debugger` (R7, R8, docs/decisions/0203): its commands with their keys, its settings and the fields that ask
//! for a condition or for an expression. The commands are done by the window on its main thread ([`super::run`]), where
//! the caret is known.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_core::{
    ProjectPaths,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::TextPrompt,
        errors::ApiError,
        keymap::{KeyBinding, Platform},
        manifest::{Contribution, Manifest, StringResource},
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
};
use webcyclone_view_api::MainThreadCommands;

use super::{model::Breakpoints, runs::Runs};
use crate::key_contexts::{self, DEBUGGER, RUNS, STANDS};

pub const PLUGIN: &str = "debugger";

pub const TOGGLE: &str = "debugger.toggle-breakpoint";
pub const TOGGLE_TEMPORARY: &str = "debugger.toggle-temporary-breakpoint";
pub const TURN: &str = "debugger.toggle-breakpoint-enabled";
pub const CONDITIONAL: &str = "debugger.add-conditional-breakpoint";
pub const LOGGING: &str = "debugger.add-logging-breakpoint";
pub const MUTE: &str = "debugger.mute-breakpoints";
pub const CLEAR: &str = "debugger.remove-all-breakpoints";
pub const CLEAR_FILE: &str = "debugger.remove-breakpoints-in-file";

/// Runs the file in front under the debugger.
pub const DEBUG_FILE: &str = "debugger.debug-file";
pub const STOP: &str = "debugger.stop";
pub const RESUME: &str = "debugger.resume";
pub const PAUSE: &str = "debugger.pause";
pub const OVER: &str = "debugger.step-over";
pub const INTO: &str = "debugger.step-into";
pub const OUT: &str = "debugger.step-out";
pub const TO_CURSOR: &str = "debugger.run-to-cursor";
pub const SHOW_POINT: &str = "debugger.show-execution-point";

/// What the fields run, and the fields.
pub const SET_CONDITION: &str = "debugger.set-condition";
pub const SET_EXPRESSION: &str = "debugger.set-expression";
pub const CONDITION: &str = "debugger.condition";
pub const EXPRESSION: &str = "debugger.expression";

/// Arguments: the breakpoint by its number or by its place ([`super::Of`]), and what the person typed.
pub const ELEMENT: &str = "element";
pub const TEXT: &str = "text";

/// Which errors stop the program.
pub const ERRORS: &str = "debugger.stop-on-errors";
pub const NONE: &str = "none";
pub const UNCAUGHT: &str = "uncaught";
pub const ALL: &str = "all";
/// The names of the errors that it is about; empty: every one.
pub const ERROR_NAMES: &str = "debugger.stop-on-errors-named";
/// The files that a step does not go into, as patterns.
pub const SKIPPED: &str = "debugger.skipped-files";

/// The breakpoints of a project, which its window and its history share.
#[derive(Clone, Debug, Default)]
pub struct Shared(Arc<Mutex<Breakpoints>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Breakpoints> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub breakpoints: Shared,
    /// The services of the plugin.
    pub host: Host,
    pub paths: Arc<ProjectPaths>,
    pub runs: Runs,
}

impl Parts {
    /// The root of the project as Node.js says it: without links.
    pub fn root(&self) -> PathBuf {
        let root = self.paths.real_root().unwrap_or(self.paths.root());
        root.to_owned()
    }
}

/// The plugin of a project, with its services; `main_thread` asks the window of the project for the commands it does.
pub fn plugin(
    host: Host,
    main_thread: MainThreadCommands,
    paths: Arc<ProjectPaths>,
) -> (Plugin, Parts) {
    let parts = Parts {
        breakpoints: Shared::default(),
        host,
        paths,
        runs: Runs::default(),
    };
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(Arc::new(Handler { main_thread })),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

struct Handler {
    main_thread: MainThreadCommands,
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(self.main_thread.run(command, args))
    }
}

/// Whether the window does the command itself, in the keystroke that runs it.
pub fn is_window_command(command: &str) -> bool {
    command.starts_with("debugger.")
}

fn manifest() -> Manifest {
    Manifest {
        id: PLUGIN.into(),
        name_key: "editor.debugger.title".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../../locales/editor/debugger.en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

/// The commands with their titles, where they work and their keys: on macOS, and on the other systems.
fn commands() -> Vec<(
    &'static str,
    &'static str,
    Option<String>,
    [&'static str; 2],
)> {
    let editor = || Some(key_contexts::EDITOR.to_owned());
    let stands = || Some(format!("{DEBUGGER} == {STANDS}"));
    let there = || Some(DEBUGGER.to_owned());
    vec![
        (
            TOGGLE,
            "editor.debugger.commands.toggle",
            editor(),
            ["cmd-f8", "ctrl-f8"],
        ),
        (
            TOGGLE_TEMPORARY,
            "editor.debugger.commands.toggle_temporary",
            editor(),
            ["alt-shift-cmd-f8", "ctrl-alt-shift-f8"],
        ),
        (TURN, "editor.debugger.commands.turn", editor(), ["", ""]),
        (
            CONDITIONAL,
            "editor.debugger.commands.conditional",
            editor(),
            ["", ""],
        ),
        (
            LOGGING,
            "editor.debugger.commands.logging",
            editor(),
            ["", ""],
        ),
        (MUTE, "editor.debugger.commands.mute", None, ["", ""]),
        (CLEAR, "editor.debugger.commands.clear", None, ["", ""]),
        (
            CLEAR_FILE,
            "editor.debugger.commands.clear_file",
            editor(),
            ["", ""],
        ),
        (
            DEBUG_FILE,
            "editor.debugger.commands.debug_file",
            editor(),
            ["ctrl-shift-d", "ctrl-shift-f9"],
        ),
        (
            STOP,
            "editor.debugger.commands.stop",
            there(),
            ["cmd-f2", "ctrl-f2"],
        ),
        (
            RESUME,
            "editor.debugger.commands.resume",
            stands(),
            ["alt-cmd-r", "f9"],
        ),
        (
            PAUSE,
            "editor.debugger.commands.pause",
            Some(format!("{DEBUGGER} == {RUNS}")),
            ["", ""],
        ),
        (
            OVER,
            "editor.debugger.commands.over",
            stands(),
            ["f8", "f8"],
        ),
        (
            INTO,
            "editor.debugger.commands.into",
            stands(),
            ["f7", "f7"],
        ),
        (
            OUT,
            "editor.debugger.commands.out",
            stands(),
            ["shift-f8", "shift-f8"],
        ),
        (
            TO_CURSOR,
            "editor.debugger.commands.to_cursor",
            Some(format!(
                "{DEBUGGER} == {STANDS} && {}",
                key_contexts::EDITOR
            )),
            ["alt-f9", "alt-f9"],
        ),
        (
            SHOW_POINT,
            "editor.debugger.commands.show_point",
            stands(),
            ["alt-f10", "alt-f10"],
        ),
    ]
}

fn contributions() -> Vec<Contribution> {
    let mut all = Vec::new();
    for (id, title, condition, [macos, others]) in commands() {
        for (keys, platforms) in [
            (macos, vec![Platform::Macos]),
            (others, vec![Platform::Windows, Platform::Linux]),
        ] {
            if keys.is_empty() {
                continue;
            }
            // In the tab of a difference and of a merge F7 goes to the next change, a stopped program or not.
            let context = match id {
                INTO => condition
                    .as_ref()
                    .map(|condition| format!("{condition} && !view")),
                _ => condition.clone(),
            };
            all.push(Contribution::from(KeyBinding {
                command: id.into(),
                keys: keys.into(),
                platforms,
                context,
            }));
        }
        all.push(
            Command {
                id: id.into(),
                title_key: title.into(),
                condition,
                parameters: Vec::new(),
            }
            .into(),
        );
    }
    // Only the fields run them: required parameters keep them out of Find Action.
    let typed = [
        (SET_CONDITION, "editor.debugger.commands.set_condition"),
        (SET_EXPRESSION, "editor.debugger.commands.set_expression"),
    ];
    all.extend(typed.map(|(id, title)| {
        let parameters = [TEXT, ELEMENT].map(|name| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required: true,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameters.into(),
        })
    }));
    let fields = [
        (
            CONDITION,
            "editor.debugger.condition",
            "editor.debugger.condition_hint",
            SET_CONDITION,
        ),
        (
            EXPRESSION,
            "editor.debugger.expression",
            "editor.debugger.expression_hint",
            SET_EXPRESSION,
        ),
    ];
    all.extend(fields.map(|(id, title, hint, runs)| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: Some(hint.into()),
            command: runs.into(),
        })
    }));
    let setting = |key: &str, kind, default: Value, description: &str| Setting {
        key: key.into(),
        kind,
        default,
        description_key: description.into(),
        choices: Vec::new(),
        program: false,
    };
    let choice = |value: &str, name: &str| SettingChoice {
        value: value.into(),
        title_key: name.into(),
    };
    let texts = || Value::Texts(Vec::new());
    all.extend([
        Contribution::from(Setting {
            choices: vec![
                choice(NONE, "editor.debugger.errors.none"),
                choice(UNCAUGHT, "editor.debugger.errors.uncaught"),
                choice(ALL, "editor.debugger.errors.all"),
            ],
            ..setting(
                ERRORS,
                ValueKind::Text,
                NONE.into(),
                "editor.debugger.settings.errors",
            )
        }),
        setting(
            ERROR_NAMES,
            ValueKind::Texts,
            texts(),
            "editor.debugger.settings.error_names",
        )
        .into(),
        setting(
            SKIPPED,
            ValueKind::Texts,
            texts(),
            "editor.debugger.settings.skipped",
        )
        .into(),
    ]);
    all
}
