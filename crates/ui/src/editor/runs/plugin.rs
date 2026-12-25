//! The plugin `runs` (R1–R5, docs/decisions/0201): its commands with their keys and its settings. The window does the
//! commands.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_core::{
    ProjectPaths, SettingsStore,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        keymap::{KeyBinding, Platform},
        manifest::{Contribution, Manifest, StringResource},
        settings::Setting,
        values::ValueKind,
    },
    run_configurations::List,
};
use webcyclone_view_api::MainThreadCommands;

use super::launch::Launches;
use crate::key_contexts;

pub const PLUGIN: &str = "runs";

/// The selected run, or the file in front (R1).
pub const RUN: &str = "runs.run";
pub const DEBUG: &str = "runs.debug";
/// Ends what runs: the last one that was started and goes on.
pub const STOP: &str = "runs.stop";
/// A run by its name: [`NAME`]; [`HOW`] is `run`, `debug` or `cover`.
pub const START: &str = "runs.start";
/// The test, the script or the file at the caret (R2).
pub const RUN_HERE: &str = "runs.run-at-caret";
pub const DEBUG_HERE: &str = "runs.debug-at-caret";

pub const NAME: &str = "name";
pub const HOW: &str = "how";

/// Node.js that runs the files; empty: the first one in the `PATH` of the shell of the person (R18).
pub const NODE: &str = "runs.node";
/// The package manager; empty: by the lock file.
pub const MANAGER: &str = "runs.package-manager";

/// Everywhere but in a terminal, whose program gets such keys, and in the list of the window Find, which groups and
/// filters its rows with them.
const KEYS: &str = "!terminal && (tool-window != editor.find-results || editor || code-preview)";

/// The runs of a project, which its window and the plugin share.
#[derive(Default)]
pub struct Held {
    pub list: List,
    /// Grows with every change.
    pub version: u64,
}

#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Held>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change<R>(&self, change: impl FnOnce(&mut List) -> R) -> R {
        let mut held = self.lock();
        let before = held.list.clone();
        let result = change(&mut held.list);
        if held.list != before {
            held.version += 1;
        }
        result
    }
}

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub runs: Shared,
    pub launches: Launches,
    /// The services of the plugin.
    pub host: Host,
    pub paths: Arc<ProjectPaths>,
    pub settings: SettingsStore,
}

impl Parts {
    /// The root of the project as the programs say it: without links.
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
    settings: SettingsStore,
) -> (Plugin, Parts) {
    let parts = Parts {
        runs: Shared::default(),
        launches: Launches::default(),
        host,
        paths,
        settings,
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
    command.starts_with("runs.")
}

fn manifest() -> Manifest {
    Manifest {
        id: PLUGIN.into(),
        name_key: "editor.runs.title".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../../locales/editor/runs.en.toml").into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    }
}

/// A command with the key of its title, where it works and its keys: on macOS, and on the other systems.
type Described = (
    &'static str,
    &'static str,
    Option<&'static str>,
    [&'static str; 2],
);

const COMMANDS: [Described; 6] = [
    (
        RUN,
        "editor.runs.commands.run",
        None,
        ["ctrl-r", "shift-f10"],
    ),
    (
        DEBUG,
        "editor.runs.commands.debug",
        None,
        ["ctrl-d", "shift-f9"],
    ),
    (
        STOP,
        "editor.runs.commands.stop",
        None,
        ["cmd-f2", "ctrl-f2"],
    ),
    (START, "editor.runs.commands.start", None, ["", ""]),
    (
        RUN_HERE,
        "editor.runs.commands.run_here",
        Some(key_contexts::EDITOR),
        ["ctrl-shift-r", "ctrl-shift-f10"],
    ),
    (
        DEBUG_HERE,
        "editor.runs.commands.debug_here",
        Some(key_contexts::EDITOR),
        ["ctrl-shift-d", "ctrl-shift-f9"],
    ),
];

fn contributions() -> Vec<Contribution> {
    let mut all = Vec::new();
    for (id, title, condition, [macos, others]) in COMMANDS {
        for (keys, platforms) in [
            (macos, vec![Platform::Macos]),
            (others, vec![Platform::Windows, Platform::Linux]),
        ] {
            if !keys.is_empty() {
                all.push(
                    KeyBinding {
                        command: id.into(),
                        keys: keys.into(),
                        platforms,
                        context: Some(condition.unwrap_or(KEYS).to_owned()),
                    }
                    .into(),
                );
            }
        }
        let parameter = |name: &str, required| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required,
        };
        all.push(
            Command {
                id: id.into(),
                title_key: title.into(),
                condition: condition.map(str::to_owned),
                parameters: match id {
                    START => vec![parameter(NAME, true), parameter(HOW, false)],
                    _ => Vec::new(),
                },
            }
            .into(),
        );
    }
    // Both name programs that run (SEC-1): only the person says them.
    let program = |key: &str, description: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default: "".into(),
            description_key: description.into(),
            choices: Vec::new(),
            program: true,
        })
    };
    all.push(program(NODE, "editor.runs.settings.node"));
    all.push(program(MANAGER, "editor.runs.settings.manager"));
    all
}
