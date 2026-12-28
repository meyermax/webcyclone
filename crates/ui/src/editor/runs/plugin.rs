//! The plugin `runs` (R1–R5, docs/decisions/0201): its commands with their keys and its settings. The window does the
//! commands.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use webcyclone_core::{
    ProjectPaths, SettingsStore, UserPath,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        dialogs::TextPrompt,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        keymap::{KeyBinding, Platform},
        manifest::{Contribution, Manifest, StringResource},
        menus::{Menu, MenuItem},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        search::CommandTarget,
        settings::Setting,
        texts::{Label, Message},
        values::ValueKind,
    },
    run_configurations::List,
};
use webcyclone_view_api::MainThreadCommands;

use super::{launch::Launches, margin::Does, runtimes};
use crate::{
    editor::{
        bookmarks::plugin::PROJECT_WINDOW, code_view::settings::choice, test_runs::runs::How,
    },
    key_contexts,
};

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
pub const COVER_HERE: &str = "runs.cover-at-caret";
/// Opens its run in Run/Debug Configurations.
pub const MODIFY_HERE: &str = "runs.modify-at-caret";
/// The same with a row of the window Project ([`ELEMENT`]): a file that runs, a file or a directory with tests.
pub const RUN_ROW: &str = "runs.run-row";
pub const DEBUG_ROW: &str = "runs.debug-row";
pub const COVER_ROW: &str = "runs.cover-row";
pub const MODIFY_ROW: &str = "runs.modify-row";
/// The path of a row.
pub const ELEMENT: &str = "element";

/// Starts again what a tab of the window Run has: [`TERMINAL`], the number of its run in the terminal (RN-29); without it the
/// last start.
pub const RERUN: &str = "runs.rerun";
pub const TERMINAL: &str = "terminal";
/// Run/Debug Configurations (R3).
pub const EDIT: &str = "runs.edit-configurations";
/// The lists of the runs, to start one of them, and of what goes on, to end one of it (RN-03, RN-06).
pub const CHOOSE_AND_RUN: &str = "runs.choose-and-run";
pub const CHOOSE_AND_DEBUG: &str = "runs.choose-and-debug";
pub const SHOW_RUNNING: &str = "runs.show-running";
/// The list of what may run the files and the scripts (R18), and what its items do with their [`PROGRAM`].
pub const CHOOSE_RUNTIME: &str = "runs.choose-runtime";
pub const USE_RUNTIME: &str = "runs.use-runtime";
pub const USE_MANAGER: &str = "runs.use-manager";
pub const PROGRAM: &str = "program";
const TO_RUN: &str = "runs.to-run";
const TO_DEBUG: &str = "runs.to-debug";
const RUNNING: &str = "runs.running";
const RUNTIMES: &str = "runs.runtimes";

/// One field for all of it (R15), and what its rows do besides [`START`]: a script by [`PACKAGE`] and [`SCRIPT`], a [`LINE`]
/// for the shell.
pub const RUN_ANYTHING: &str = "runs.run-anything";
pub const RUN_SCRIPT: &str = "runs.run-script";
pub const RUN_LINE: &str = "runs.run-line";
pub const PACKAGE: &str = "package";
pub const SCRIPT: &str = "script";
pub const LINE: &str = "line";

/// Asks for `$Prompt$` of a run (RN-19): the answer comes to [`START`] as [`TEXT`].
pub const PROMPT: &str = "runs.prompt";
pub const TEXT: &str = "text";
/// Which start [`STOP`] ends, by its number; without it the last one.
pub const LAUNCH: &str = "launch";
pub const NAME: &str = "name";
pub const HOW: &str = "how";

/// Node.js, Bun or Deno that runs the files; empty: the first Node.js in the `PATH` of the shell of the person (R18).
pub const NODE: &str = "runs.node";
/// The package manager; empty: by the lock file.
pub const MANAGER: &str = "runs.package-manager";
/// The run that is started before a commit when the person wants the tests there (G40); empty: the tests that the files of the
/// commit have to do with.
pub const BEFORE_A_COMMIT: &str = "runs.before-commit";

/// Everywhere but in a terminal, whose program gets such keys, and in the list of the window Find, which groups and
/// filters its rows with them.
const KEYS: &str = "!terminal && (tool-window != editor.find-results || editor || code-preview)";

const ON_A_ROW: &str = "tool-window == project-tree.project && !several-elements && (project-element == file || project-element == directory || project-element == root)";
/// The negations say to the check of the keymap that the focus is in one place (docs/decisions/0140).
const KEYS_ON_A_ROW: &str =
    "tool-window == project-tree.project && !editor && !terminal && !view && !find-in-files";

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
        runs: Shared::default(),
        launches: Launches::default(),
        host,
        paths,
        settings,
        user_path,
    };
    let handler = Arc::new(Handler {
        parts: parts.clone(),
        main_thread,
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            pick_list_handler: Some(handler),
            ..Handlers::default()
        },
    };
    (plugin, parts)
}

struct Handler {
    parts: Parts,
    main_thread: MainThreadCommands,
}

impl CommandHandler for Handler {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let list = match command.as_str() {
                CHOOSE_AND_RUN => TO_RUN,
                CHOOSE_AND_DEBUG => TO_DEBUG,
                SHOW_RUNNING => RUNNING,
                CHOOSE_RUNTIME => RUNTIMES,
                _ => return self.main_thread.run(command, args).await,
            };
            let lists = &self.parts.host.pick_lists;
            lists.show(list.into(), None, PickAnchor::Center)
        })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        list: String,
        _context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            Ok(match list.as_str() {
                TO_RUN => self.runs("run"),
                TO_DEBUG => self.runs("debug"),
                RUNTIMES => self.runtimes().await,
                _ => self.running(),
            })
        })
    }
}

/// A choice of a program: what it is called, what stands beside that, and the program; empty: none is chosen.
type Choice = (Label, Option<String>, String);

/// An item that runs a command of the plugin.
fn item(label: Label, detail: Option<String>, command: &str, arguments: Vec<Argument>) -> PickItem {
    PickItem {
        label,
        detail,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments,
        },
    }
}

impl Handler {
    /// The runs to start: the selected one first, then the others in their order.
    fn runs(&self, how: &str) -> Vec<PickItem> {
        let edit = Label::Message(Message::new("editor.runs.commands.edit"));
        let edit = PickItem {
            pinned: true,
            ..item(edit, None, EDIT, Vec::new())
        };
        let held = self.parts.runs.lock();
        let is_selected = |name: &str| held.list.selected.as_deref() == Some(name);
        let mut all: Vec<_> = held.list.all.iter().collect();
        all.sort_by_key(|run| !is_selected(&run.name));
        let runs = all.into_iter().map(|run| {
            let folder = (!run.folder.is_empty()).then(|| run.folder.clone());
            let arguments = vec![
                Argument::new(NAME, run.name.clone()),
                Argument::new(HOW, how),
            ];
            item(Label::Data(run.name.clone()), folder, START, arguments)
        });
        std::iter::once(edit).chain(runs).collect()
    }

    /// What runs the files, and what runs the scripts; the chosen ones have a mark.
    async fn runtimes(&self) -> Vec<PickItem> {
        let path = self.parts.user_path.get().await.path.clone();
        let of_a_group = |group: &str, command: &str, setting: &str, programs: Vec<Choice>| {
            let now = choice(&self.parts.settings, setting);
            let items = programs.into_iter().map(|(label, detail, program)| {
                let is_chosen = now.trim() == program;
                PickItem {
                    icon: is_chosen.then_some(Icon::Action(ActionIcon::Run)),
                    group_key: Some(group.into()),
                    ..item(
                        label,
                        detail,
                        command,
                        vec![Argument::new(PROGRAM, program)],
                    )
                }
            });
            items.collect::<Vec<_>>()
        };
        let message = |key: &str| Label::Message(Message::new(key));
        let first = (message("editor.runs.runtimes.first"), None, String::new());
        let found = runtimes::found(&path).into_iter().map(|runtime| {
            let program = runtime.program.to_string_lossy().into_owned();
            (Label::Data(runtime.name), Some(program.clone()), program)
        });
        let by_lock = (message("editor.runs.runtimes.by_lock"), None, String::new());
        let managers = ["npm", "pnpm", "yarn", "bun"].map(|name| {
            let label = Label::Data(name.to_owned());
            (label, None, name.to_owned())
        });
        let runtimes = std::iter::once(first).chain(found).collect();
        let managers = std::iter::once(by_lock).chain(managers).collect();
        let mut items = of_a_group("editor.runs.runtimes.runtime", USE_RUNTIME, NODE, runtimes);
        items.extend(of_a_group(
            "editor.runs.runtimes.manager",
            USE_MANAGER,
            MANAGER,
            managers,
        ));
        items
    }

    fn running(&self) -> Vec<PickItem> {
        let launches = self.parts.launches.lock();
        let mut items: Vec<PickItem> = launches
            .running()
            .map(|launch| {
                let which = vec![Argument::new(LAUNCH, launch.id.to_string())];
                item(Label::Data(launch.name.clone()), None, STOP, which)
            })
            .collect();
        if items.is_empty() {
            let nothing = Label::Message(Message::new("editor.runs.nothing_runs"));
            items.push(item(nothing, None, CHOOSE_AND_RUN, Vec::new()));
        }
        items
    }
}

/// Whether the window does the command itself, in the keystroke that runs it.
pub fn is_window_command(command: &str) -> bool {
    let is_a_list = matches!(
        command,
        CHOOSE_AND_RUN | CHOOSE_AND_DEBUG | SHOW_RUNNING | CHOOSE_RUNTIME
    );
    command.starts_with("runs.") && !is_a_list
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
        author: None,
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

const COMMANDS: [Described; 23] = [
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
    (EDIT, "editor.runs.commands.edit", None, ["", ""]),
    (
        RUN_ANYTHING,
        "editor.runs.commands.anything",
        None,
        ["ctrl ctrl", "ctrl ctrl"],
    ),
    (
        CHOOSE_RUNTIME,
        "editor.runs.commands.choose_runtime",
        None,
        ["", ""],
    ),
    (
        USE_RUNTIME,
        "editor.runs.commands.use_runtime",
        None,
        ["", ""],
    ),
    (
        USE_MANAGER,
        "editor.runs.commands.use_manager",
        None,
        ["", ""],
    ),
    (RUN_SCRIPT, "editor.runs.commands.script", None, ["", ""]),
    (RUN_LINE, "editor.runs.commands.line", None, ["", ""]),
    (RERUN, "editor.runs.commands.rerun", None, ["", ""]),
    (
        CHOOSE_AND_RUN,
        "editor.runs.commands.choose_and_run",
        None,
        ["ctrl-alt-r", "alt-shift-f10"],
    ),
    (
        CHOOSE_AND_DEBUG,
        "editor.runs.commands.choose_and_debug",
        None,
        ["ctrl-alt-d", "alt-shift-f9"],
    ),
    (
        SHOW_RUNNING,
        "editor.runs.commands.show_running",
        None,
        ["shift-cmd-f2", "ctrl-shift-f2"],
    ),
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
    (
        COVER_HERE,
        "editor.runs.commands.cover_here",
        Some(key_contexts::EDITOR),
        ["", ""],
    ),
    (
        MODIFY_HERE,
        "editor.runs.commands.modify",
        Some(key_contexts::EDITOR),
        ["", ""],
    ),
    (
        RUN_ROW,
        "editor.runs.commands.run_row",
        Some(ON_A_ROW),
        ["ctrl-shift-r", "ctrl-shift-f10"],
    ),
    (
        DEBUG_ROW,
        "editor.runs.commands.debug_row",
        Some(ON_A_ROW),
        ["ctrl-shift-d", "ctrl-shift-f9"],
    ),
    (
        COVER_ROW,
        "editor.runs.commands.cover_row",
        Some(ON_A_ROW),
        ["", ""],
    ),
    (
        MODIFY_ROW,
        "editor.runs.commands.modify",
        Some(ON_A_ROW),
        ["", ""],
    ),
];

/// What a command does with the run at the caret or of a row; `None`: it is about something else.
pub fn does_of(command: &str) -> Option<Does> {
    Some(match command {
        RUN_HERE | RUN_ROW => Does::Start(How::Run),
        DEBUG_HERE | DEBUG_ROW => Does::Start(How::Debug),
        COVER_HERE | COVER_ROW => Does::Start(How::Cover),
        MODIFY_HERE | MODIFY_ROW => Does::Modify,
        _ => return None,
    })
}

/// Whether a command is about a row of the window Project, not about the text in front.
pub fn is_of_a_row(command: &str) -> bool {
    matches!(command, RUN_ROW | DEBUG_ROW | COVER_ROW | MODIFY_ROW)
}

/// The items of the menu of the text, and the ones of the window Project, after the history and before the bookmarks.
fn items() -> impl Iterator<Item = Contribution> {
    let of_the_text = [RUN_HERE, DEBUG_HERE, COVER_HERE, MODIFY_HERE];
    let of_a_row = [RUN_ROW, DEBUG_ROW, COVER_ROW, MODIFY_ROW];
    let the_tree = Menu::ToolWindow(PROJECT_WINDOW.into());
    let menus = [(Menu::Editor, 50, of_the_text), (the_tree, 75, of_a_row)];
    menus.into_iter().flat_map(|(menu, group, commands)| {
        (10..)
            .step_by(10)
            .zip(commands)
            .map(move |(order, command)| {
                Contribution::from(MenuItem {
                    command: command.into(),
                    menu: menu.clone(),
                    group,
                    order,
                })
            })
    })
}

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
                        context: Some(match condition {
                            None => KEYS.to_owned(),
                            Some(ON_A_ROW) => KEYS_ON_A_ROW.to_owned(),
                            Some(condition) => condition.to_owned(),
                        }),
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
                    START => vec![
                        parameter(NAME, true),
                        parameter(HOW, false),
                        parameter(TEXT, false),
                    ],
                    STOP => vec![parameter(LAUNCH, false)],
                    USE_RUNTIME | USE_MANAGER => vec![parameter(PROGRAM, true)],
                    RUN_SCRIPT => vec![
                        parameter(PACKAGE, true),
                        parameter(SCRIPT, true),
                        parameter(HOW, false),
                    ],
                    RUN_LINE => vec![parameter(LINE, true), parameter(HOW, false)],
                    RERUN => vec![parameter(TERMINAL, false)],
                    _ if is_of_a_row(id) => vec![parameter(ELEMENT, false)],
                    _ => Vec::new(),
                },
            }
            .into(),
        );
    }
    for (list, title) in [
        (TO_RUN, "editor.runs.commands.choose_and_run"),
        (TO_DEBUG, "editor.runs.commands.choose_and_debug"),
        (RUNNING, "editor.runs.commands.show_running"),
        (RUNTIMES, "editor.runs.commands.choose_runtime"),
    ] {
        let list = PickList {
            id: list.into(),
            title_key: title.into(),
            placeholder_key: None,
        };
        all.push(list.into());
    }
    all.extend(items());
    let prompt = TextPrompt {
        id: PROMPT.into(),
        title_key: "editor.runs.prompt.title".into(),
        placeholder_key: Some("editor.runs.prompt.placeholder".into()),
        command: START.into(),
    };
    all.push(prompt.into());
    // Both name programs that run (SEC-1): only the person says them.
    let text = |key: &str, description: &str, program| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default: "".into(),
            description_key: description.into(),
            choices: Vec::new(),
            program,
        })
    };
    all.push(text(NODE, "editor.runs.settings.node", true));
    all.push(text(MANAGER, "editor.runs.settings.manager", true));
    // It names a run that is there, which the person looks at before the first start.
    let before_a_commit = "editor.runs.settings.before_a_commit";
    all.push(text(BEFORE_A_COMMIT, before_a_commit, false));
    all
}
