//! What the menu of the text has (E19, ED-40, docs/decisions/0177): the items for the commands the editors have already,
//! in the groups of the menu of WebStorm. A part of the editor and a plugin add their own (`MenuItem`, `Menu::Editor`) by
//! the same numbers; the submenus know the commands that go into them by their ids.

use rust_i18n::t;
use webcyclone_core::api::{
    manifest::Contribution,
    menus::{Menu, MenuItem},
};

use super::{
    super::{
        language,
        markdown::edit::commands::INSERTS,
        plugin,
        refactor::{
            copying::COPY_TO,
            declarations::MOVE_SYMBOL,
            delete::SAFE_DELETE,
            extract,
            inline::INLINE,
            introduce::{CONSTANT, FIELD, INTERFACE, PARAMETER, TYPE_ALIAS, VARIABLE},
            signature::changing::CHANGE_SIGNATURE,
            this::REFACTOR_THIS,
        },
        source::prettier,
        splits::commands::SHOW_IN_RIGHT_SPLIT,
        typing::commands::PASTE_FROM_HISTORY,
    },
    copy, git, marks, open_in, run,
};
use crate::{
    menus::model::Theme,
    plugin::FIND_IN_FILES,
    tool_windows::{options, speed_search},
};

/// Show Context Actions.
const ACTIONS: i32 = 0;
/// Cut, Copy, Paste, Copy / Paste Special, Column Selection Mode.
const CLIPBOARD: i32 = 10;
/// Find Usages, Go To, Folding.
const PLACES: i32 = 20;
/// Rename…, Refactor, Generate….
const REFACTORING: i32 = 30;
/// Insert, of a Markdown text.
pub const INSERT: i32 = 35;
/// Reformat with Prettier.
const FORMATTING: i32 = 40;
/// Open in Right Split, Open In.
pub const OPENING: i32 = 60;

/// The command, its group and its order there. The orders leave room for the items of the others.
const ITEMS: [(&str, i32, i32); 14] = [
    (language::SHOW_INTENTIONS, ACTIONS, 10),
    (plugin::CUT, CLIPBOARD, 10),
    (plugin::COPY, CLIPBOARD, 20),
    (plugin::PASTE, CLIPBOARD, 30),
    (copy::COPY_PATH_OR_REFERENCE, CLIPBOARD, 40),
    (PASTE_FROM_HISTORY, CLIPBOARD, 50),
    (language::FIND_USAGES, PLACES, 10),
    (language::GO_TO_DECLARATION, PLACES, 20),
    (language::GO_TO_IMPLEMENTATION, PLACES, 21),
    (language::GO_TO_TYPE_DECLARATION, PLACES, 22),
    (FIND_IN_FILES, PLACES, 30),
    (language::RENAME, REFACTORING, 10),
    (prettier::REFORMAT, FORMATTING, 10),
    (SHOW_IN_RIGHT_SPLIT, OPENING, 10),
];

/// The submenus. A command that nobody has yet, or whose item nobody adds, is not shown.
pub static THEMES: [Theme; 9] = [
    Theme {
        name: "insert",
        commands: &INSERTS,
    },
    Theme {
        name: "open-in",
        commands: &[
            open_in::FINDER,
            open_in::ASSOCIATED,
            open_in::BROWSER,
            open_in::TERMINAL,
            open_in::FILE_PATH,
            open_in::HOSTING,
        ],
    },
    Theme {
        name: "copy-paste-special",
        commands: &[
            copy::COPY_PATH_OR_REFERENCE,
            "editor.paste-as-plain-text",
            PASTE_FROM_HISTORY,
        ],
    },
    Theme {
        name: "go-to",
        commands: &[
            language::GO_TO_DECLARATION,
            language::GO_TO_IMPLEMENTATION,
            language::GO_TO_TYPE_DECLARATION,
            "editor.go-to-source-definition",
            "editor.go-to-super-method",
            "editor.go-to-related-symbol",
            "editor.go-to-test",
        ],
    },
    Theme {
        name: "folding",
        commands: &[
            "editor.fold",
            "editor.unfold",
            "editor.fold-recursively",
            "editor.unfold-recursively",
            "editor.fold-all",
            "editor.unfold-all",
            "editor.toggle-fold",
            "editor.fold-selection",
        ],
    },
    Theme {
        name: "refactor",
        commands: &[
            REFACTOR_THIS,
            CHANGE_SIGNATURE,
            MOVE_SYMBOL,
            COPY_TO,
            VARIABLE,
            CONSTANT,
            FIELD,
            PARAMETER,
            extract::METHOD,
            TYPE_ALIAS,
            INTERFACE,
            INLINE,
            SAFE_DELETE,
        ],
    },
    Theme {
        name: "local-history",
        commands: &[
            crate::local_history::SHOW,
            crate::local_history::SHOW_SELECTION,
            crate::local_history::PUT_LABEL,
        ],
    },
    Theme {
        name: git::NAME,
        commands: &git::COMMANDS,
    },
    Theme {
        name: run::NAME,
        commands: &run::COMMANDS,
    },
];

/// What the row of a submenu says.
pub fn title_of(theme: &Theme) -> String {
    let title = match theme.name {
        "copy-paste-special" => t!("editor.menu.themes.copy_paste_special"),
        "go-to" => t!("editor.menu.themes.go_to"),
        "insert" => t!("editor.menu.themes.insert"),
        "open-in" => return open_in::title(),
        "folding" => t!("editor.menu.themes.folding"),
        "refactor" => t!("editor.menu.themes.refactor"),
        "local-history" => t!("local_history.title"),
        git::NAME => t!("menus.themes.git"),
        run::NAME => t!("editor.runs.menu.more"),
        name => name.into(),
    };
    title.into_owned()
}

pub(in crate::editor) fn contributions() -> Vec<Contribution> {
    let items = ITEMS.into_iter().map(|(command, group, order)| MenuItem {
        command: command.into(),
        menu: Menu::Editor,
        group,
        order,
    });
    let items = items.map(Contribution::from);
    // The part has the commands of the menus and of the rows of the tool windows too (U6, U7, U9, docs/decisions/0189).
    let of_the_rows = speed_search::contributions().into_iter();
    let of_the_rows = of_the_rows.chain(options::contributions());
    let of_the_rows = of_the_rows.chain(crate::tool_windows::list_of_new());
    let commands = copy::contributions().into_iter().chain(of_the_rows);
    let commands = commands.chain(open_in::contributions());
    let commands = commands.chain(marks::contributions());
    let commands = commands.chain([crate::external_tools::command_to_edit()]);
    commands.chain(items).collect()
}
