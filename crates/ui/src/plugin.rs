//! What the interface itself adds through the extension points: the plugin `ui`.

use std::sync::Arc;

use webcyclone_core::{
    DOUBLE_TAP_INTERVAL_DEFAULT, DOUBLE_TAP_INTERVAL_SETTING, Registry, SettingsLayer,
    SettingsStore,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        diagnostics::Severity,
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        notifications::Notification,
        settings::Setting,
        themes::Theme,
        values::{Value, ValueKind},
    },
};

use webcyclone_view_api::MainThreadCommands;

use crate::{
    editor::background,
    key_contexts,
    palettes::text_options,
    schemes,
    settings_window::exchange,
    shell::{
        away, cards, compact, history, layouts, moving, options, power, status_widgets, title_menu,
    },
    theme::THEME_SETTING,
    view_modes,
};

/// Command that switches to the theme whose id is the argument `theme`; an empty id is the standard
/// look.
pub const SELECT_THEME: &str = "ui.select-theme";

/// Command that opens the palette with all actions.
pub const FIND_ACTION: &str = "ui.find-action";

/// Command that opens the settings window (UI-6).
pub const OPEN_SETTINGS: &str = "ui.open-settings";
/// Its argument: the page, by its name in `settings_window::pages`.
pub const SETTINGS_PAGE: &str = "page";

/// Command that opens the keymap file of the user, and creates it if there is none (UI-1).
pub const OPEN_KEYMAP_FILE: &str = "ui.open-keymap-file";
/// Makes the sheet of all the keys and opens it in the browser (UI-139).
pub const KEYMAP_SHEET: &str = "ui.keymap-sheet";
/// Opens the settings window with what is not as it came (UI-129).
pub const CHANGED_SETTINGS: &str = "ui.show-changed-settings";

/// Command that opens the settings file of the user, and creates it if there is none (UI-6).
pub const OPEN_SETTINGS_FILE: &str = "ui.open-settings-file";

/// Command that moves the focus from a tool window to the current editor (UI-2).
pub const FOCUS_EDITOR: &str = "ui.focus-editor";

/// Commands that make the place of the tool window with the focus bigger and smaller (UI-2).
pub const STRETCH_TOOL_WINDOW: &str = "ui.stretch-tool-window";
pub const SHRINK_TOOL_WINDOW: &str = "ui.shrink-tool-window";

/// Commands that move the current editor tab into a new split beside its own one (UI-3).
pub const SPLIT_AND_MOVE_RIGHT: &str = "ui.split-and-move-right";
pub const SPLIT_AND_MOVE_LEFT: &str = "ui.split-and-move-left";
pub const SPLIT_AND_MOVE_UP: &str = "ui.split-and-move-up";
pub const SPLIT_AND_MOVE_DOWN: &str = "ui.split-and-move-down";

/// Command that moves the current editor tab into the next split, or a new one on the right (UI-3).
pub const MOVE_TO_NEXT_SPLIT: &str = "ui.move-to-next-split";

/// Command that moves the focus to the tab in front of the next split (UI-3).
pub const NEXT_SPLIT: &str = "ui.next-split";

/// Command that moves the focus to the tab in front of the split before (UI-3).
pub const PREVIOUS_SPLIT: &str = "ui.previous-split";

/// Commands that bring the next and the previous tab of the current split to the front (UI-3).
pub const NEXT_TAB: &str = "ui.next-tab";
pub const PREVIOUS_TAB: &str = "ui.previous-tab";

/// Commands that show the next and the previous tab of the content of the tool window with the focus, else of the one
/// that had it last, when its view has tabs in its title (UI-25, docs/decisions/0150).
pub const NEXT_TOOL_WINDOW_TAB: &str = "ui.next-tool-window-tab";
pub const PREVIOUS_TOOL_WINDOW_TAB: &str = "ui.previous-tool-window-tab";

/// Command that hides the tool window with the focus, else the one that had it last (UI-2).
pub const HIDE_ACTIVE_TOOL_WINDOW: &str = "ui.hide-active-tool-window";

/// Command that hides every tool window that is shown, and shows them again the next time (UI-2).
pub const HIDE_ALL_TOOL_WINDOWS: &str = "ui.hide-all-tool-windows";

/// Command that moves the focus to the tool window that had it last, shown again if it was hidden (UI-2).
pub const JUMP_TO_LAST_TOOL_WINDOW: &str = "ui.jump-to-last-tool-window";

/// Command of the button "…" of the left column (UI-19): the list of every tool window of the project, with its
/// icon and its keys; the chosen one is shown and gets the focus.
pub const MORE_TOOL_WINDOWS: &str = "ui.more-tool-windows";

/// Command that opens the list of the operations that run, above the indicator of the status bar (UI-10).
pub const SHOW_BACKGROUND_OPERATIONS: &str = "ui.show-background-operations";

/// Commands of a tree in the tool window with the focus, else the one that had it last (UI-13): the selected node and
/// what is below it expanded, at most 2000 elements below it; every node collapsed.
pub const EXPAND_SELECTED: &str = "ui.expand-selected";
pub const COLLAPSE_ALL: &str = "ui.collapse-all";
/// Mutes the rows of the trees with the path of the project that Cut of the window Project took (UI-23): the path
/// from the root, the empty one for none. The project tree runs it; with its required parameter it is not in Find
/// Action.
pub const SHOW_CUT: &str = "ui.show-cut";

/// The notification that Expand Selected stopped at its limit (UI-13, docs/decisions/0140).
pub const EXPAND_SELECTED_STOPPED: &str = "ui.expand-selected-stopped";

/// The commands that the main thread does.
const MAIN_THREAD: [&str; 28] = [
    FIND_ACTION,
    OPEN_SETTINGS,
    OPEN_KEYMAP_FILE,
    KEYMAP_SHEET,
    CHANGED_SETTINGS,
    OPEN_SETTINGS_FILE,
    FOCUS_EDITOR,
    STRETCH_TOOL_WINDOW,
    SHRINK_TOOL_WINDOW,
    SPLIT_AND_MOVE_RIGHT,
    SPLIT_AND_MOVE_LEFT,
    SPLIT_AND_MOVE_UP,
    SPLIT_AND_MOVE_DOWN,
    MOVE_TO_NEXT_SPLIT,
    NEXT_SPLIT,
    PREVIOUS_SPLIT,
    NEXT_TAB,
    PREVIOUS_TAB,
    HIDE_ACTIVE_TOOL_WINDOW,
    HIDE_ALL_TOOL_WINDOWS,
    JUMP_TO_LAST_TOOL_WINDOW,
    MORE_TOOL_WINDOWS,
    SHOW_BACKGROUND_OPERATIONS,
    EXPAND_SELECTED,
    COLLAPSE_ALL,
    SHOW_CUT,
    NEXT_TOOL_WINDOW_TAB,
    PREVIOUS_TOOL_WINDOW_TAB,
];

const THEME: &str = "theme";
/// Whether the recent files that fit the query stand above the other files in Search Everywhere (NV-62, N8).
pub const RECENT_FILES_FIRST_SETTING: &str = "ui.recent-files-first";
/// Whether the tab of everything of Search Everywhere looks for a text too when it finds little else (NV-57, N34).
pub const TEXT_IN_ALL_SETTING: &str = "ui.text-in-search-everywhere";
/// Whether Search Everywhere has the tab Git (NV-67, N56).
pub const GIT_TAB_SETTING: &str = "ui.git-in-search-everywhere";
/// Whether the code of the highlighted row is shown under the list of Search Everywhere (NV-61, N34).
pub const PREVIEW_SETTING: &str = "ui.search-everywhere-preview";

/// The plugin; `main_thread` asks the window of the project for the commands it does on the main thread when it polls
/// (`crate::window`).
pub fn plugin(
    registry: Registry,
    settings: SettingsStore,
    main_thread: MainThreadCommands,
) -> Plugin {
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
    };
    let handlers = Handlers {
        command_handler: Some(handler),
        ..Handlers::default()
    };
    Plugin { manifest, handlers }
}

/// What the plugin adds. The parts are put together one by one and not in one chain: a chain of so many iterators takes
/// more of the stack than a thread of a test has.
fn contributions() -> Vec<Contribution> {
    let mut all = own_contributions();
    all.extend(search_contributions());
    all.extend(schemes::contributions());
    all.extend(status_widgets::contributions());
    all.extend(title_menu::contributions());
    all.extend(background::contributions());
    all.extend(power::contributions());
    all.extend(crate::own_menus::contributions());
    all.extend(crate::navigation_bar::contributions());
    all.extend(moving::contributions());
    all.extend(away::contributions());
    all.extend(options::contributions());
    all.extend(history::contributions());
    all.extend(cards::contributions());
    all.extend(compact::contributions());
    all.extend(layouts::contributions());
    all.extend(view_modes::contributions());
    all.extend(exchange::contributions());
    all
}

fn own_contributions() -> Vec<Contribution> {
    vec![
        Setting {
            key: THEME_SETTING.into(),
            kind: ValueKind::Text,
            default: "".into(),
            description_key: "settings.theme".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: DOUBLE_TAP_INTERVAL_SETTING.into(),
            kind: ValueKind::Integer,
            default: DOUBLE_TAP_INTERVAL_DEFAULT.into(),
            description_key: "settings.double_tap_interval".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        crate::keymap::setting().into(),
        crate::abbreviations::setting().into(),
        Setting {
            key: RECENT_FILES_FIRST_SETTING.into(),
            kind: ValueKind::Boolean,
            default: true.into(),
            description_key: "settings.recent_files_first".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: TEXT_IN_ALL_SETTING.into(),
            kind: ValueKind::Boolean,
            default: true.into(),
            description_key: "settings.text_in_search_everywhere".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: GIT_TAB_SETTING.into(),
            kind: ValueKind::Boolean,
            default: true.into(),
            description_key: "settings.git_in_search_everywhere".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: PREVIEW_SETTING.into(),
            kind: ValueKind::Boolean,
            default: false.into(),
            description_key: "settings.search_everywhere_preview".into(),
            choices: Vec::new(),
            program: false,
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
        // At a page when a plugin or a list names one (L17).
        Command {
            id: OPEN_SETTINGS.into(),
            title_key: "commands.open_settings".into(),
            condition: None,
            parameters: vec![Parameter {
                name: SETTINGS_PAGE.into(),
                kind: ValueKind::Text,
                required: false,
            }],
        }
        .into(),
        action(OPEN_KEYMAP_FILE, "commands.open_keymap_file"),
        action(KEYMAP_SHEET, "commands.keymap_sheet"),
        action(CHANGED_SETTINGS, "commands.changed_settings"),
        action(OPEN_SETTINGS_FILE, "commands.open_settings_file"),
        // Where the focus is in a tool window.
        action_in(FOCUS_EDITOR, "commands.focus_editor", TOOL_WINDOW),
        action_in(
            STRETCH_TOOL_WINDOW,
            "commands.stretch_tool_window",
            TOOL_WINDOW,
        ),
        action_in(
            SHRINK_TOOL_WINDOW,
            "commands.shrink_tool_window",
            TOOL_WINDOW,
        ),
        // Where the focus is in an editor.
        action_in(
            SPLIT_AND_MOVE_RIGHT,
            "commands.split_and_move_right",
            EDITOR,
        ),
        action_in(SPLIT_AND_MOVE_LEFT, "commands.split_and_move_left", EDITOR),
        action_in(SPLIT_AND_MOVE_UP, "commands.split_and_move_up", EDITOR),
        action_in(SPLIT_AND_MOVE_DOWN, "commands.split_and_move_down", EDITOR),
        action_in(MOVE_TO_NEXT_SPLIT, "commands.move_to_next_split", EDITOR),
        action_in(NEXT_SPLIT, "commands.next_split", EDITOR),
        action_in(PREVIOUS_SPLIT, "commands.previous_split", EDITOR),
        action_in(NEXT_TAB, "commands.next_tab", EDITOR),
        action_in(PREVIOUS_TAB, "commands.previous_tab", EDITOR),
        // Anywhere: without the focus in a tool window it is the one that had it last.
        action(HIDE_ACTIVE_TOOL_WINDOW, "commands.hide_active_tool_window"),
        action(HIDE_ALL_TOOL_WINDOWS, "commands.hide_all_tool_windows"),
        // In a tool window the focus is where it would go.
        action_in(
            JUMP_TO_LAST_TOOL_WINDOW,
            "commands.jump_to_last_tool_window",
            NOT_IN_TOOL_WINDOW,
        ),
        action(MORE_TOOL_WINDOWS, "commands.more_tool_windows"),
        action(
            SHOW_BACKGROUND_OPERATIONS,
            "commands.show_background_operations",
        ),
        // In a tree; Expand Selected takes the selected node, so its button is inactive without one.
        Command {
            id: EXPAND_SELECTED.into(),
            title_key: "commands.expand_selected".into(),
            condition: Some(TREE.into()),
            parameters: vec![Parameter {
                name: webcyclone_core::ELEMENT.into(),
                kind: ValueKind::Text,
                required: false,
            }],
        }
        .into(),
        action_in(COLLAPSE_ALL, "commands.collapse_all", TREE),
        // In a window whose content has tabs in its title (UI-25).
        action_in(
            NEXT_TOOL_WINDOW_TAB,
            "commands.next_tool_window_tab",
            WITH_TABS,
        ),
        action_in(
            PREVIOUS_TOOL_WINDOW_TAB,
            "commands.previous_tool_window_tab",
            WITH_TABS,
        ),
        Command {
            id: SHOW_CUT.into(),
            title_key: "commands.show_cut".into(),
            condition: None,
            parameters: vec![Parameter {
                name: "path".into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into(),
        Notification {
            id: EXPAND_SELECTED_STOPPED.into(),
            severity: Severity::Information,
            text_key: "notifications.expand_selected_stopped".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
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
                command
                    if MAIN_THREAD.contains(&command)
                        || is_search_command(command)
                        || schemes::COMMANDS.contains(&command)
                        || status_widgets::COMMANDS.contains(&command)
                        || [title_menu::TOGGLE_TOOLBAR, power::TOGGLE].contains(&command)
                        || background::COMMANDS.contains(&command)
                        || moving::is_command(command)
                        || away::is_command(command)
                        || options::is_command(command)
                        || layouts::is_command(command)
                        || [history::TOGGLE, compact::TOGGLE].contains(&command)
                        || [cards::CLOSE_FIRST, cards::CLOSE_ALL, cards::GO_TO_QUESTION]
                            .contains(&command)
                        || view_modes::COMMANDS.contains(&command)
                        || exchange::COMMANDS.contains(&command) =>
                {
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

/// A command without parameters that works where a key context is.
fn action_in(id: &str, title_key: &str, context: &str) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: Some(context.into()),
        parameters: Vec::new(),
    }
    .into()
}

const TOOL_WINDOW: &str = key_contexts::TOOL_WINDOW;
const EDITOR: &str = key_contexts::EDITOR;
const NOT_IN_TOOL_WINDOW: &str = "!tool-window";
const TREE: &str = "tool-window-content == tree";
const WITH_TABS: &str = key_contexts::TOOL_WINDOW_TAB;

fn error(code: &str, place: String, message: String, expected: &str, fix: &str) -> ApiError {
    ApiError {
        code: code.into(),
        place,
        message,
        expected: expected.into(),
        fix: fix.into(),
        source: None,
    }
}

/// Command that opens Search Everywhere on the tab with everything.
pub const SEARCH_EVERYWHERE: &str = "ui.search-everywhere";
/// The same on the tab of classes (NV-56, N34).
pub const GO_TO_CLASS: &str = "ui.go-to-class";
/// The same on the tab of files.
pub const GO_TO_FILE: &str = "ui.go-to-file";
/// The same on the tab of symbols.
pub const GO_TO_SYMBOL: &str = "ui.go-to-symbol";
/// The same on the tab of text (NV-57, N34).
pub const GO_TO_TEXT: &str = "ui.go-to-text";
/// Command that opens Find in Files.
pub const FIND_IN_FILES: &str = "ui.find-in-files";
/// Command that shows what Find in Files found in the tool window Find and closes Find in Files (UI-21).
pub const OPEN_IN_FIND_WINDOW: &str = "ui.open-in-find-window";
/// The notification of the plugin `ui` when Open in Find Window has no search to show: Find in Files has not
/// looked for anything in this window yet.
pub const NOTHING_FOR_FIND_WINDOW: &str = "ui.nothing-for-find-window";
/// The parameter of Find in Files: the directory to search in (UI-23).
pub const DIRECTORY: &str = "directory";

/// The commands of search and the keys of their titles in the string resources of the plugin `ui`.
const SEARCH_COMMANDS: [(&str, &str); 7] = [
    (SEARCH_EVERYWHERE, "commands.search_everywhere"),
    (GO_TO_CLASS, "commands.go_to_class"),
    (GO_TO_FILE, "commands.go_to_file"),
    (GO_TO_SYMBOL, "commands.go_to_symbol"),
    (GO_TO_TEXT, "commands.go_to_text"),
    (FIND_IN_FILES, "commands.find_in_files"),
    (OPEN_IN_FIND_WINDOW, "commands.open_in_find_window"),
];

/// The commands of search, and the notification of Open in Find Window without a search.
fn search_contributions() -> Vec<Contribution> {
    let switches = text_options::COMMANDS.into_iter();
    let switches = switches.map(|(id, title_key)| action_in(id, title_key, text_options::CONTEXT));
    let commands = SEARCH_COMMANDS.into_iter().map(|(id, title_key)| {
        // Find in Files may get the directory to search in (UI-23).
        let parameters = match id {
            FIND_IN_FILES => vec![Parameter {
                name: DIRECTORY.into(),
                kind: ValueKind::Text,
                required: false,
            }],
            _ => Vec::new(),
        };
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters,
        }
        .into()
    });
    let nothing = Notification {
        id: NOTHING_FOR_FIND_WINDOW.into(),
        severity: Severity::Information,
        text_key: "notifications.nothing_for_find_window".into(),
        actions: Vec::new(),
    };
    let commands = commands.chain(switches);
    commands.chain([nothing.into()]).collect()
}

/// Whether the window does the command of search.
fn is_search_command(id: &str) -> bool {
    let mut commands = SEARCH_COMMANDS.iter().chain(&text_options::COMMANDS);
    commands.any(|(command, _)| *command == id)
}
