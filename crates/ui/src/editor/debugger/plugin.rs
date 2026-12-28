//! The plugin `debugger` (R7, R8, docs/decisions/0203): its commands with their keys, its settings and the fields that ask
//! for a condition or for an expression. The commands are done by the window on its main thread ([`super::run`]), where
//! the caret is known.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use rust_i18n::t;
use webcyclone_core::{
    ProjectPaths,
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
        settings::{Setting, SettingChoice},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{
            ContentKind, Dock, FormContent, ListItem, TablePage, TableSort, ToolWindow,
            ToolWindowEvent, TreeNode,
        },
        values::{Value, ValueKind},
    },
};
use webcyclone_view_api::MainThreadCommands;

use super::{
    attach,
    model::Breakpoints,
    runs::Runs,
    variables::{self, Looking},
};
use crate::key_contexts::{self, DEBUGGER, DEBUGGER_ROW, RUNS, STANDS, WATCH};

pub const PLUGIN: &str = "debugger";

pub const TOGGLE: &str = "debugger.toggle-breakpoint";
pub const TOGGLE_TEMPORARY: &str = "debugger.toggle-temporary-breakpoint";
pub const TURN: &str = "debugger.toggle-breakpoint-enabled";
pub const CONDITIONAL: &str = "debugger.add-conditional-breakpoint";
pub const LOGGING: &str = "debugger.add-logging-breakpoint";
pub const MUTE: &str = "debugger.mute-breakpoints";
pub const CLEAR: &str = "debugger.remove-all-breakpoints";
pub const CLEAR_FILE: &str = "debugger.remove-breakpoints-in-file";
/// The window of all of them, and the last one that was taken away (R22).
pub const ALL_BREAKPOINTS: &str = "debugger.breakpoints";
pub const RESTORE: &str = "debugger.restore-breakpoint";

/// Runs the file in front under the debugger.
pub const DEBUG_FILE: &str = "debugger.debug-file";
pub const STOP: &str = "debugger.stop";
/// The list of the programs that run already, another port, and the one that a person chose (R12).
pub const ATTACH: &str = "debugger.attach-to-process";
pub const ANOTHER_PORT: &str = "debugger.attach-to-another-port";
pub const ATTACH_TO: &str = "debugger.attach-to";
pub const PROCESSES: &str = "debugger.processes";
pub const PORT_FIELD: &str = "debugger.port";
pub const RESUME: &str = "debugger.resume";
pub const PAUSE: &str = "debugger.pause";
pub const OVER: &str = "debugger.step-over";
pub const INTO: &str = "debugger.step-into";
pub const OUT: &str = "debugger.step-out";
/// Into one of the calls of the line, into the code of others too, past the breakpoints in what the line calls (R22).
pub const SMART_INTO: &str = "debugger.smart-step-into";
pub const FORCE_INTO: &str = "debugger.force-step-into";
pub const FORCE_OVER: &str = "debugger.force-step-over";
pub const TO_CURSOR: &str = "debugger.run-to-cursor";
/// The same past every breakpoint on the way.
pub const ONLY_TO_CURSOR: &str = "debugger.force-run-to-cursor";
pub const SHOW_POINT: &str = "debugger.show-execution-point";

/// The window Debug (R9): the calls of a program that stands and the variables of one of them.
pub const WINDOW: &str = "debugger.window";
pub const TOGGLE_WINDOW: &str = "debugger.toggle-window";
pub const SET_VALUE: &str = "debugger.set-value";
pub const COPY_VALUE: &str = "debugger.copy-value";
pub const COPY_NAME: &str = "debugger.copy-name";
pub const LIBRARIES: &str = "debugger.toggle-library-frames";
/// Works out an expression that the person types, and the one at the caret (R10).
pub const EVALUATE: &str = "debugger.evaluate-expression";
pub const QUICK_EVALUATE: &str = "debugger.quick-evaluate";
/// The console of the program in the window Debug (R21).
pub const SHOW_CONSOLE: &str = "debugger.show-console";
/// The watches (R21).
pub const ADD_WATCH: &str = "debugger.add-to-watches";
pub const NEW_WATCH: &str = "debugger.new-watch";
pub const INLINE_WATCH: &str = "debugger.add-inline-watch";
pub const EDIT_WATCH: &str = "debugger.edit-watch";
pub const REMOVE_WATCH: &str = "debugger.remove-watch";
pub const REMOVE_WATCHES: &str = "debugger.remove-all-watches";
pub const WATCH_UP: &str = "debugger.move-watch-up";
pub const WATCH_DOWN: &str = "debugger.move-watch-down";
pub const PAUSE_WATCHES: &str = "debugger.pause-watches";
/// What the field for a watch runs, and the field.
pub const SET_WATCH: &str = "debugger.set-watch";
pub const WATCH_FIELD: &str = "debugger.watch";
/// What the field for a new value runs, and the field.
pub const SET_VALUE_TO: &str = "debugger.set-value-to";
pub const NEW_VALUE: &str = "debugger.new-value";
const IN_WINDOW: &str = "tool-window == debugger.window";
const KEYS: &str = "tool-window == debugger.window && !editor && !terminal && !view";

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
/// An expression: an error stops the program only while it is true.
pub const ERROR_CONDITION: &str = "debugger.stop-on-errors-if";
/// The window Debug comes when a program stops, and goes when the last one is over (R22, RN-59).
pub const SHOWS_THE_WINDOW: &str = "debugger.show-window-at-stop";
pub const HIDES_THE_WINDOW: &str = "debugger.hide-window-at-end";
/// The pointer that rests on a name shows its value while a program stands.
pub const UNDER_THE_POINTER: &str = "debugger.values-under-the-pointer";
/// The parts of an object are in the order of their names, not of the object.
pub const SORTS: &str = "debugger.sort-values";
/// A click on a breakpoint takes it away; else it turns it off, and the menu takes it away.
pub const CLICK_REMOVES: &str = "debugger.click-removes-breakpoint";
/// The files that a step does not go into, as patterns.
pub const SKIPPED: &str = "debugger.skipped-files";
/// The values of the variables stand after the lines of the code while a program stands (R11).
pub const VALUES_IN_THE_CODE: &str = "debugger.show-values-inline";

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
    /// The frame whose variables the window Debug shows.
    pub looking: Looking,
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
        looking: Looking::default(),
    };
    let handler = Arc::new(Handler {
        parts: parts.clone(),
        main_thread,
    });
    let plugin = Plugin {
        manifest: manifest(),
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            tool_window_handler: Some(handler.clone()),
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
            match command.as_str() {
                TOGGLE_WINDOW => self.parts.host.tool_windows.toggle(WINDOW.into()),
                ATTACH => {
                    let lists = &self.parts.host.pick_lists;
                    lists.show(PROCESSES.into(), None, PickAnchor::Center)
                }
                _ => self.main_thread.run(command, args).await,
            }
        })
    }
}

impl ToolWindowHandler for Handler {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            match window.as_str() {
                WINDOW => variables::nodes(&self.parts.looking, parent.as_deref()).await,
                _ => Err(unexpected(&window)),
            }
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<TablePage, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    fn form(&self, window: String) -> BoxFuture<'_, Result<FormContent, ApiError>> {
        Box::pin(std::future::ready(Err(unexpected(&window))))
    }

    /// Enter on a value that a function works out has it worked out (RN-48).
    fn event(&self, window: String, event: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let (WINDOW, ToolWindowEvent::Activated(node)) = (window.as_str(), event) else {
                return Ok(());
            };
            let looking = &self.parts.looking;
            if looking.known(&node).is_none() && variables::work_out(looking, &node).await.is_ok() {
                let parent = node.rsplit_once('/').map(|(parent, _)| parent.to_owned());
                self.parts
                    .host
                    .tool_windows
                    .refresh(WINDOW.into(), parent)?;
            }
            Ok(())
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
            match list.as_str() {
                PROCESSES => Ok(attach::items().await),
                _ => Err(unexpected(&list)),
            }
        })
    }
}

fn unexpected(window: &str) -> ApiError {
    ApiError {
        code: "debugger.unexpected-call".into(),
        place: window.into(),
        message: "the plugin has no such window, or it is a tree".into(),
        expected: "the window of the manifest".into(),
        fix: "make the manifest and the handler agree".into(),
        source: None,
    }
}

/// Whether the window does the command itself, in the keystroke that runs it.
pub fn is_window_command(command: &str) -> bool {
    command.starts_with("debugger.") && !matches!(command, TOGGLE_WINDOW | ATTACH)
}

/// The title of a button of the window Debug.
pub fn title_of(command: &str) -> String {
    let title = match command {
        RESUME => t!("editor.debugger.commands.resume"),
        PAUSE => t!("editor.debugger.commands.pause"),
        STOP => t!("editor.debugger.commands.stop"),
        OVER => t!("editor.debugger.commands.over"),
        INTO => t!("editor.debugger.commands.into"),
        OUT => t!("editor.debugger.commands.out"),
        _ => t!("editor.debugger.commands.mute"),
    };
    title.into_owned()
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
        author: None,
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
        (
            ALL_BREAKPOINTS,
            "editor.debugger.commands.breakpoints",
            None,
            ["shift-cmd-f8", "ctrl-shift-f8"],
        ),
        (RESTORE, "editor.debugger.commands.restore", None, ["", ""]),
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
            // Debug Context Configuration of the runs has the keys (R2).
            ["", ""],
        ),
        (
            ATTACH,
            "editor.debugger.commands.attach",
            None,
            ["alt-shift-f5", "ctrl-alt-f5"],
        ),
        (
            ANOTHER_PORT,
            "editor.debugger.commands.another_port",
            None,
            ["", ""],
        ),
        (
            STOP,
            "editor.debugger.commands.stop",
            there(),
            // Stop of the runs has them everywhere (R1).
            ["", ""],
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
            SMART_INTO,
            "editor.debugger.commands.smart_into",
            stands(),
            ["shift-f7", "shift-f7"],
        ),
        (
            FORCE_INTO,
            "editor.debugger.commands.force_into",
            stands(),
            ["alt-shift-f7", "alt-shift-f7"],
        ),
        (
            FORCE_OVER,
            "editor.debugger.commands.force_over",
            stands(),
            ["alt-shift-f8", "alt-shift-f8"],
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
            ONLY_TO_CURSOR,
            "editor.debugger.commands.only_to_cursor",
            Some(format!(
                "{DEBUGGER} == {STANDS} && {}",
                key_contexts::EDITOR
            )),
            ["alt-cmd-f9", "ctrl-alt-f9"],
        ),
        (
            SHOW_POINT,
            "editor.debugger.commands.show_point",
            stands(),
            ["alt-f10", "alt-f10"],
        ),
        (
            EVALUATE,
            "editor.debugger.commands.evaluate",
            stands(),
            ["alt-f8", "alt-f8"],
        ),
        (
            QUICK_EVALUATE,
            "editor.debugger.commands.quick_evaluate",
            Some(format!(
                "{DEBUGGER} == {STANDS} && {}",
                key_contexts::EDITOR
            )),
            ["alt-cmd-f8", "ctrl-alt-f8"],
        ),
        (
            SHOW_CONSOLE,
            "editor.debugger.commands.console",
            None,
            ["", ""],
        ),
        (
            INLINE_WATCH,
            "editor.debugger.commands.inline_watch",
            editor(),
            ["", ""],
        ),
        (
            TOGGLE_WINDOW,
            "editor.debugger.commands.toggle_window",
            None,
            ["cmd-5", "alt-5"],
        ),
        (
            LIBRARIES,
            "editor.debugger.commands.libraries",
            Some(IN_WINDOW.to_owned()),
            ["", ""],
        ),
    ]
}

/// The commands of a row of the window, with their titles, their places in its menu and their keys.
const OF_A_ROW: [(&str, &str, i32, [&str; 2]); 11] = [
    (
        SET_VALUE,
        "editor.debugger.commands.set_value",
        10,
        ["f2", "f2"],
    ),
    (
        ADD_WATCH,
        "editor.debugger.commands.add_watch",
        30,
        ["", ""],
    ),
    (
        NEW_WATCH,
        "editor.debugger.commands.new_watch",
        30,
        ["", ""],
    ),
    (
        EDIT_WATCH,
        "editor.debugger.commands.edit_watch",
        40,
        ["f2", "f2"],
    ),
    (
        WATCH_UP,
        "editor.debugger.commands.watch_up",
        40,
        ["alt-shift-up", "alt-shift-up"],
    ),
    (
        WATCH_DOWN,
        "editor.debugger.commands.watch_down",
        40,
        ["alt-shift-down", "alt-shift-down"],
    ),
    (
        REMOVE_WATCH,
        "editor.debugger.commands.remove_watch",
        40,
        ["backspace", "delete"],
    ),
    (
        REMOVE_WATCHES,
        "editor.debugger.commands.remove_watches",
        50,
        ["", ""],
    ),
    (
        PAUSE_WATCHES,
        "editor.debugger.commands.pause_watches",
        50,
        ["", ""],
    ),
    (
        COPY_VALUE,
        "editor.debugger.commands.copy_value",
        20,
        ["cmd-c", "ctrl-c"],
    ),
    (
        COPY_NAME,
        "editor.debugger.commands.copy_name",
        20,
        ["", ""],
    ),
];

/// Whether a command of a row is about a watch only.
fn of_a_watch(command: &str) -> bool {
    matches!(command, EDIT_WATCH | WATCH_UP | WATCH_DOWN | REMOVE_WATCH)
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
                INTO | SMART_INTO => condition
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
    // A click with Alt is another caret only while no program stands.
    all.push(Contribution::from(KeyBinding {
        command: QUICK_EVALUATE.into(),
        keys: "alt-click".into(),
        platforms: Vec::new(),
        context: Some(format!(
            "{DEBUGGER} == {STANDS} && {}",
            key_contexts::EDITOR
        )),
    }));
    for (order, (id, title, group, [macos, others])) in (0..).zip(OF_A_ROW) {
        for (keys, platforms) in [
            (macos, vec![Platform::Macos]),
            (others, vec![Platform::Windows, Platform::Linux]),
        ] {
            if !keys.is_empty() {
                all.push(Contribution::from(KeyBinding {
                    command: id.into(),
                    keys: keys.into(),
                    platforms,
                    context: Some(match (id, of_a_watch(id)) {
                        (SET_VALUE, _) => format!("{KEYS} && {DEBUGGER_ROW} != {WATCH}"),
                        (_, true) => format!("{KEYS} && {DEBUGGER_ROW} == {WATCH}"),
                        _ => KEYS.to_owned(),
                    }),
                }));
            }
        }
        all.push(
            Command {
                id: id.into(),
                title_key: title.into(),
                condition: Some(match (id, of_a_watch(id)) {
                    // From the code too: what is selected, or the name at the caret.
                    (ADD_WATCH, _) => DEBUGGER.to_owned(),
                    (_, true) => format!("{IN_WINDOW} && {DEBUGGER_ROW} == {WATCH}"),
                    _ => IN_WINDOW.to_owned(),
                }),
                parameters: vec![Parameter {
                    name: ELEMENT.into(),
                    kind: ValueKind::Text,
                    required: false,
                }],
            }
            .into(),
        );
        all.push(
            MenuItem {
                command: id.into(),
                menu: Menu::ToolWindow(WINDOW.into()),
                group,
                order,
            }
            .into(),
        );
    }
    all.push(
        ToolWindow {
            id: WINDOW.into(),
            title_key: "editor.debugger.window".into(),
            location: Dock::Bottom,
            icon: Some(Icon::Action(ActionIcon::Run)),
            toggle_command: TOGGLE_WINDOW.into(),
            content: ContentKind::Tree,
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
    );
    all.push(
        PickList {
            id: PROCESSES.into(),
            title_key: "editor.debugger.commands.attach".into(),
            placeholder_key: Some("editor.debugger.processes_hint".into()),
        }
        .into(),
    );
    all.push(
        Command {
            id: ATTACH_TO.into(),
            title_key: "editor.debugger.commands.attach".into(),
            condition: None,
            parameters: vec![Parameter {
                name: TEXT.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
    );
    // Only the fields run them: required parameters keep them out of Find Action.
    let typed = [
        (SET_VALUE_TO, "editor.debugger.commands.set_value"),
        (SET_WATCH, "editor.debugger.commands.set_watch"),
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
        (
            NEW_VALUE,
            "editor.debugger.new_value",
            "editor.debugger.new_value_hint",
            SET_VALUE_TO,
        ),
        (
            WATCH_FIELD,
            "editor.debugger.watch",
            "editor.debugger.watch_hint",
            SET_WATCH,
        ),
        (
            PORT_FIELD,
            "editor.debugger.port",
            "editor.debugger.port_hint",
            ATTACH_TO,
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
    let switch = |key: &str, is_on: bool, description: &str| {
        Contribution::from(setting(key, ValueKind::Boolean, is_on.into(), description))
    };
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
            ERROR_CONDITION,
            ValueKind::Text,
            "".into(),
            "editor.debugger.settings.error_condition",
        )
        .into(),
        switch(
            SHOWS_THE_WINDOW,
            true,
            "editor.debugger.settings.shows_the_window",
        ),
        switch(
            HIDES_THE_WINDOW,
            false,
            "editor.debugger.settings.hides_the_window",
        ),
        switch(
            UNDER_THE_POINTER,
            true,
            "editor.debugger.settings.under_the_pointer",
        ),
        switch(SORTS, false, "editor.debugger.settings.sorts"),
        switch(
            CLICK_REMOVES,
            true,
            "editor.debugger.settings.click_removes",
        ),
        setting(
            VALUES_IN_THE_CODE,
            ValueKind::Boolean,
            true.into(),
            "editor.debugger.settings.values_in_the_code",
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
