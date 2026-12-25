//! The plugin `tests` (R13, R14, R23, R25, docs/decisions/0204): its commands with their keys, its settings and the program it
//! runs. The commands are done by the window on its main thread ([`super::run`]), where the caret and the selected test
//! are known.

use std::{path::PathBuf, sync::Arc};

use webcyclone_core::{
    ProjectPaths, SettingsStore, UserPath,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        keymap::{KeyBinding, Platform},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        processes::Process,
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
    test_runs::Framework,
};
use webcyclone_view_api::MainThreadCommands;

use super::runs::Runs;
use crate::{
    editor::bookmarks::plugin::PROJECT_WINDOW,
    key_contexts::{self, DEBUGGER},
};

pub const PLUGIN: &str = "tests";
/// The tool window: it is there from the first run on.
pub const WINDOW: &str = "tests.window";
/// The program of a framework.
pub const PROCESS: &str = "tests.run";

pub const TOGGLE_WINDOW: &str = "tests.toggle-window";
/// The innermost test or suite at the caret, else the file.
pub const RUN_HERE: &str = "tests.run-at-caret";
pub const RUN_FILE: &str = "tests.run-file";
/// Every test of the package of the file in front, or of the project.
pub const RUN_ALL: &str = "tests.run-all";
/// The file or the directory of a row of the window Project.
pub const RUN_ROW: &str = "tests.run-row";
pub const COVER_HERE: &str = "tests.cover-at-caret";
pub const COVER_ROW: &str = "tests.cover-row";
pub const HIDE_COVERAGE: &str = "tests.hide-coverage";
/// Under the debugger (R14, R24): the test at the caret, a row of the window Project, the failed tests, the selected one.
pub const DEBUG_HERE: &str = "tests.debug-at-caret";
pub const DEBUG_ROW: &str = "tests.debug-row";
pub const DEBUG_FAILED: &str = "tests.debug-failed";
pub const DEBUG_SELECTED: &str = "tests.debug-selected";

/// About the run that the window shows.
pub const RERUN: &str = "tests.rerun";
pub const RERUN_FAILED: &str = "tests.rerun-failed";
pub const STOP: &str = "tests.stop";
pub const REPEAT: &str = "tests.toggle-auto-test";
pub const NEXT_FAILED: &str = "tests.next-failed";
pub const PREVIOUS_FAILED: &str = "tests.previous-failed";
pub const SHOW_PASSED: &str = "tests.show-passed";
pub const SHOW_IGNORED: &str = "tests.show-ignored";
pub const SORT_BY_NAME: &str = "tests.sort-by-name";
pub const SORT_BY_DURATION: &str = "tests.sort-by-duration";
pub const EXPAND_ALL: &str = "tests.expand-all";
pub const COLLAPSE_ALL: &str = "tests.collapse-all";
pub const CLOSE_TAB: &str = "tests.close-tab";
/// About the selected test.
pub const RERUN_SELECTED: &str = "tests.rerun-selected";
pub const UPDATE_SNAPSHOTS: &str = "tests.update-snapshots";
pub const OPEN_SOURCE: &str = "tests.open-source";
pub const OPEN_FAILURE: &str = "tests.open-failure";
pub const SHOW_DIFFERENCE: &str = "tests.show-difference";

/// The path of a row of the window Project.
pub const ELEMENT: &str = "element";

pub const ENVIRONMENT: &str = "tests.environment";
pub const HAS_PASSED: &str = "tests.has-passed";
pub const HAS_IGNORED: &str = "tests.has-ignored";
pub const ORDER: &str = "tests.order";
pub const BY_RUN: &str = "run";
pub const BY_NAME: &str = "name";
pub const BY_DURATION: &str = "duration";
pub const DELAY: &str = "tests.auto-test-delay";
pub const MARKS: &str = "tests.marks";

const IN_WINDOW: &str = "tool-window == tests.window";
/// Where the keys of the window work: the negations say to the check of the keymap that the focus is in one place
/// (docs/decisions/0140).
const KEYS: &str =
    "tool-window == tests.window && !editor && !terminal && !view && tool-window-content != tree";
const ON_A_ROW: &str = "tool-window == project-tree.project && !several-elements && (project-element == file || project-element == directory || project-element == root)";

/// The setting with the options of a framework.
pub fn options_of(framework: Framework) -> &'static str {
    match framework {
        Framework::Vitest => "tests.vitest-options",
        Framework::Jest => "tests.jest-options",
        Framework::Mocha => "tests.mocha-options",
        Framework::Playwright => "tests.playwright-options",
        Framework::Node => "tests.node-options",
    }
}

/// What the plugin and the window of its project share.
#[derive(Clone)]
pub struct Parts {
    pub runs: Runs,
    /// The services of the plugin.
    pub host: Host,
    pub paths: Arc<ProjectPaths>,
    pub settings: SettingsStore,
    /// Where Node.js of the person is: the program may have been started from the Dock.
    pub user_path: UserPath,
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
    user_path: UserPath,
) -> (Plugin, Parts) {
    let parts = Parts {
        runs: Runs::default(),
        host,
        paths,
        settings,
        user_path,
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
    command.starts_with("tests.")
}

fn manifest() -> Manifest {
    Manifest {
        id: PLUGIN.into(),
        name_key: "editor.tests.title".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        api_version: VERSION.into(),
        contributions: contributions(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: include_str!("../../../locales/editor/tests.en.toml").into(),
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

const COMMANDS: [Described; 30] = [
    (
        TOGGLE_WINDOW,
        "editor.tests.commands.toggle_window",
        None,
        ["", ""],
    ),
    (
        RUN_HERE,
        "editor.tests.commands.run_here",
        Some(key_contexts::EDITOR),
        ["ctrl-shift-r", "ctrl-shift-f10"],
    ),
    (
        RUN_FILE,
        "editor.tests.commands.run_file",
        Some(key_contexts::EDITOR),
        ["", ""],
    ),
    (RUN_ALL, "editor.tests.commands.run_all", None, ["", ""]),
    (
        COVER_HERE,
        "editor.tests.commands.cover_here",
        Some(key_contexts::EDITOR),
        ["", ""],
    ),
    (
        DEBUG_HERE,
        "editor.tests.commands.debug_here",
        Some(key_contexts::EDITOR),
        // Debug File of the debugger has the keys, and debugs the test at the caret where there is one.
        ["", ""],
    ),
    (
        HIDE_COVERAGE,
        "editor.tests.commands.hide_coverage",
        None,
        ["", ""],
    ),
    (
        RERUN,
        "editor.tests.commands.rerun",
        Some(IN_WINDOW),
        ["cmd-r", "ctrl-f5"],
    ),
    (
        RERUN_FAILED,
        "editor.tests.commands.rerun_failed",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        DEBUG_FAILED,
        "editor.tests.commands.debug_failed",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        STOP,
        "editor.tests.commands.stop",
        Some(IN_WINDOW),
        ["cmd-f2", "ctrl-f2"],
    ),
    (
        REPEAT,
        "editor.tests.commands.repeat",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        NEXT_FAILED,
        "editor.tests.commands.next_failed",
        Some(IN_WINDOW),
        // The keys of Next Occurrence, which goes through every list, go through the failed tests here.
        ["", ""],
    ),
    (
        PREVIOUS_FAILED,
        "editor.tests.commands.previous_failed",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        SHOW_PASSED,
        "editor.tests.commands.show_passed",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        SHOW_IGNORED,
        "editor.tests.commands.show_ignored",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        SORT_BY_NAME,
        "editor.tests.commands.sort_by_name",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        SORT_BY_DURATION,
        "editor.tests.commands.sort_by_duration",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        EXPAND_ALL,
        "editor.tests.commands.expand_all",
        Some(IN_WINDOW),
        ["cmd-+", "ctrl-+"],
    ),
    (
        COLLAPSE_ALL,
        "editor.tests.commands.collapse_all",
        Some(IN_WINDOW),
        ["cmd--", "ctrl--"],
    ),
    (
        CLOSE_TAB,
        "editor.tests.commands.close_tab",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        RERUN_SELECTED,
        "editor.tests.commands.rerun_selected",
        Some(IN_WINDOW),
        ["ctrl-shift-r", "ctrl-shift-f10"],
    ),
    (
        DEBUG_SELECTED,
        "editor.tests.commands.debug_selected",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        UPDATE_SNAPSHOTS,
        "editor.tests.commands.update_snapshots",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        OPEN_SOURCE,
        "editor.tests.commands.open_source",
        Some(IN_WINDOW),
        ["f4", "f4"],
    ),
    (
        OPEN_FAILURE,
        "editor.tests.commands.open_failure",
        Some(IN_WINDOW),
        ["", ""],
    ),
    (
        SHOW_DIFFERENCE,
        "editor.tests.commands.show_difference",
        Some(IN_WINDOW),
        ["cmd-d", "ctrl-d"],
    ),
    (
        RUN_ROW,
        "editor.tests.commands.run_row",
        Some(ON_A_ROW),
        ["", ""],
    ),
    (
        DEBUG_ROW,
        "editor.tests.commands.debug_row",
        Some(ON_A_ROW),
        ["", ""],
    ),
    (
        COVER_ROW,
        "editor.tests.commands.cover_row",
        Some(ON_A_ROW),
        ["", ""],
    ),
];

fn contributions() -> Vec<Contribution> {
    let mut all = vec![Contribution::from(Process { id: PROCESS.into() })];
    for (id, title, condition, [macos, others]) in COMMANDS {
        for (keys, platforms) in [
            (macos, vec![Platform::Macos]),
            (others, vec![Platform::Windows, Platform::Linux]),
        ] {
            let context = match condition {
                // The keys of Stop are the ones of the debugged program while there is one.
                Some(IN_WINDOW) if id == STOP => Some(format!("{KEYS} && !{DEBUGGER}")),
                Some(IN_WINDOW) => Some(KEYS.to_owned()),
                other => other.map(str::to_owned),
            };
            if !keys.is_empty() {
                all.push(
                    KeyBinding {
                        command: id.into(),
                        keys: keys.into(),
                        platforms,
                        context,
                    }
                    .into(),
                );
            }
        }
        let parameters = match condition {
            Some(ON_A_ROW) => vec![Parameter {
                name: ELEMENT.into(),
                kind: ValueKind::Text,
                required: false,
            }],
            _ => Vec::new(),
        };
        all.push(
            Command {
                id: id.into(),
                title_key: title.into(),
                condition: condition.map(str::to_owned),
                parameters,
            }
            .into(),
        );
    }
    // After the history of the window Project and before the bookmarks.
    let rows = [(RUN_ROW, 10), (DEBUG_ROW, 15), (COVER_ROW, 20)];
    all.extend(rows.map(|(command, order)| {
        Contribution::from(MenuItem {
            command: command.into(),
            menu: Menu::ToolWindow(PROJECT_WINDOW.into()),
            group: 75,
            order,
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
    // The options of a framework name files that it runs, and the variables what Node.js loads (SEC-1).
    let of_a_program = |key: &str, description: &str| {
        Contribution::from(Setting {
            program: true,
            ..setting(key, ValueKind::Text, "".into(), description)
        })
    };
    let options = [
        (Framework::Jest, "editor.tests.settings.jest"),
        (Framework::Vitest, "editor.tests.settings.vitest"),
        (Framework::Mocha, "editor.tests.settings.mocha"),
        (Framework::Playwright, "editor.tests.settings.playwright"),
        (Framework::Node, "editor.tests.settings.node"),
    ];
    all.extend(options.map(|(of, description)| of_a_program(options_of(of), description)));
    all.push(of_a_program(
        ENVIRONMENT,
        "editor.tests.settings.environment",
    ));
    let switches = [
        (HAS_PASSED, "editor.tests.settings.show_passed"),
        (HAS_IGNORED, "editor.tests.settings.show_ignored"),
        (MARKS, "editor.tests.settings.marks"),
    ];
    all.extend(switches.map(|(key, description)| {
        Contribution::from(setting(key, ValueKind::Boolean, true.into(), description))
    }));
    let choice = |value: &str, title: &str| SettingChoice {
        value: value.into(),
        title_key: title.into(),
    };
    all.push(
        Setting {
            choices: vec![
                choice(BY_RUN, "editor.tests.order.run"),
                choice(BY_NAME, "editor.tests.order.name"),
                choice(BY_DURATION, "editor.tests.order.duration"),
            ],
            ..setting(
                ORDER,
                ValueKind::Text,
                BY_RUN.into(),
                "editor.tests.settings.order",
            )
        }
        .into(),
    );
    all.push(
        setting(
            DELAY,
            ValueKind::Integer,
            Value::Integer(2),
            "editor.tests.settings.delay",
        )
        .into(),
    );
    all
}
