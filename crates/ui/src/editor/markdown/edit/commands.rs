//! The commands that edit a Markdown text and the keys of its lists (L27, LG-078, ED-146, ED-147, docs/decisions/0208).

use rune::{Caret, Key, KeyEvent, Mods, Tx};
use webcyclone_core::api::{
    commands::Command,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    settings::Setting,
    values::{Value, ValueKind},
};

use super::{
    contents,
    fences::is_in_a_code,
    lists::{self, Kind},
    marks::{self, Mark},
    tables::{self, Act, Side},
};
use crate::{
    editor::{
        menu::items::INSERT,
        no_editor,
        shell::plugin as shell,
        typing::{
            change::Change,
            commands::{Here, make},
        },
    },
    window::State,
};

pub const BOLD: &str = "editor.markdown-bold";
pub const ITALIC: &str = "editor.markdown-italic";
pub const STRUCK: &str = "editor.markdown-strikethrough";
pub const CODE: &str = "editor.markdown-code";
pub const LINK: &str = "editor.markdown-link";
pub const IMAGE: &str = "editor.markdown-image";
pub const BULLETS: &str = "editor.markdown-bullets";
pub const NUMBERS: &str = "editor.markdown-numbers";
pub const TASKS: &str = "editor.markdown-tasks";

/// A new table, and the table of contents.
pub const TABLE: &str = "editor.markdown-table";
pub const CONTENTS: &str = "editor.markdown-contents";

pub const ROW_ABOVE: &str = "editor.markdown-row-above";
pub const ROW_BELOW: &str = "editor.markdown-row-below";
pub const ROW_UP: &str = "editor.markdown-row-up";
pub const ROW_DOWN: &str = "editor.markdown-row-down";
pub const ROW_GOES: &str = "editor.markdown-row-delete";
pub const COLUMN_BEFORE: &str = "editor.markdown-column-before";
pub const COLUMN_AFTER: &str = "editor.markdown-column-after";
pub const COLUMN_LEFT: &str = "editor.markdown-column-left";
pub const COLUMN_RIGHT: &str = "editor.markdown-column-right";
pub const COLUMN_GOES: &str = "editor.markdown-column-delete";
pub const ALIGN_NONE: &str = "editor.markdown-align-none";
pub const ALIGN_LEFT: &str = "editor.markdown-align-left";
pub const ALIGN_CENTER: &str = "editor.markdown-align-center";
pub const ALIGN_RIGHT: &str = "editor.markdown-align-right";

/// Enter, Tab, Shift+Tab and Backspace know the lists.
pub const LISTS: &str = "editor.markdown-lists";
/// Enter, Tab and Shift+Tab know the tables, and a table has its handles.
pub const TABLES: &str = "editor.markdown-tables";
/// The buttons over what is chosen.
pub const TOOLBAR: &str = "editor.markdown-toolbar";

/// Where the commands work.
const HERE: &str = "editor && editor-language == markdown";

struct Edits {
    id: &'static str,
    title_key: &'static str,
    /// `None`: nothing to do here.
    change: fn(&Here<'_>) -> Option<Change>,
}

fn mark(here: &Here<'_>, mark: Mark) -> Option<Change> {
    Some(marks::toggle(here.text, &here.carets, mark))
}

fn link(here: &Here<'_>, is_a_picture: bool) -> Option<Change> {
    Some(marks::link(here.text, here.carets.first()?, is_a_picture))
}

fn heading(here: &Here<'_>, level: usize) -> Option<Change> {
    Some(lists::heading(here.text, here.carets.first()?, level))
}

fn list(here: &Here<'_>, kind: Kind) -> Option<Change> {
    lists::toggle(here.text, &here.carets, kind)
}

/// How big a new table is: a column and a row more are a key away.
const COLUMNS: usize = 2;
const ROWS: usize = 2;

/// What is done to the table at the caret.
const OF_A_TABLE: [(&str, &str, Act); 14] = [
    (
        ROW_ABOVE,
        "editor.markdown.commands.row_above",
        Act::RowAbove,
    ),
    (
        ROW_BELOW,
        "editor.markdown.commands.row_below",
        Act::RowBelow,
    ),
    (ROW_UP, "editor.markdown.commands.row_up", Act::RowUp),
    (ROW_DOWN, "editor.markdown.commands.row_down", Act::RowDown),
    (
        ROW_GOES,
        "editor.markdown.commands.row_delete",
        Act::RowGoes,
    ),
    (
        COLUMN_BEFORE,
        "editor.markdown.commands.column_before",
        Act::ColumnBefore,
    ),
    (
        COLUMN_AFTER,
        "editor.markdown.commands.column_after",
        Act::ColumnAfter,
    ),
    (
        COLUMN_LEFT,
        "editor.markdown.commands.column_left",
        Act::ColumnLeft,
    ),
    (
        COLUMN_RIGHT,
        "editor.markdown.commands.column_right",
        Act::ColumnRight,
    ),
    (
        COLUMN_GOES,
        "editor.markdown.commands.column_delete",
        Act::ColumnGoes,
    ),
    (
        ALIGN_NONE,
        "editor.markdown.commands.align_none",
        Act::Align(Side::None),
    ),
    (
        ALIGN_LEFT,
        "editor.markdown.commands.align_left",
        Act::Align(Side::Left),
    ),
    (
        ALIGN_CENTER,
        "editor.markdown.commands.align_center",
        Act::Align(Side::Center),
    ),
    (
        ALIGN_RIGHT,
        "editor.markdown.commands.align_right",
        Act::Align(Side::Right),
    ),
];

/// The levels of the headings, from the plain line.
pub const HEADINGS: [(&str, &str); 7] = [
    (
        "editor.markdown-paragraph",
        "editor.markdown.commands.paragraph",
    ),
    (
        "editor.markdown-heading-1",
        "editor.markdown.commands.heading_1",
    ),
    (
        "editor.markdown-heading-2",
        "editor.markdown.commands.heading_2",
    ),
    (
        "editor.markdown-heading-3",
        "editor.markdown.commands.heading_3",
    ),
    (
        "editor.markdown-heading-4",
        "editor.markdown.commands.heading_4",
    ),
    (
        "editor.markdown-heading-5",
        "editor.markdown.commands.heading_5",
    ),
    (
        "editor.markdown-heading-6",
        "editor.markdown.commands.heading_6",
    ),
];

const COMMANDS: [Edits; 11] = [
    Edits {
        id: BOLD,
        title_key: "editor.markdown.commands.bold",
        change: |here| mark(here, Mark::Bold),
    },
    Edits {
        id: ITALIC,
        title_key: "editor.markdown.commands.italic",
        change: |here| mark(here, Mark::Italic),
    },
    Edits {
        id: STRUCK,
        title_key: "editor.markdown.commands.strikethrough",
        change: |here| mark(here, Mark::Struck),
    },
    Edits {
        id: CODE,
        title_key: "editor.markdown.commands.code",
        change: |here| mark(here, Mark::Code),
    },
    Edits {
        id: LINK,
        title_key: "editor.markdown.commands.link",
        change: |here| link(here, false),
    },
    Edits {
        id: IMAGE,
        title_key: "editor.markdown.commands.image",
        change: |here| link(here, true),
    },
    Edits {
        id: BULLETS,
        title_key: "editor.markdown.commands.bullets",
        change: |here| list(here, Kind::Bullets),
    },
    Edits {
        id: NUMBERS,
        title_key: "editor.markdown.commands.numbers",
        change: |here| list(here, Kind::Numbers),
    },
    Edits {
        id: TASKS,
        title_key: "editor.markdown.commands.tasks",
        change: |here| list(here, Kind::Tasks),
    },
    Edits {
        id: TABLE,
        title_key: "editor.markdown.commands.table",
        change: |here| tables::insert(here.text, here.carets.first()?, COLUMNS, ROWS),
    },
    Edits {
        id: CONTENTS,
        title_key: "editor.markdown.commands.contents",
        change: |here| contents::put(here.text, here.carets.first()?),
    },
];

/// The commands that the menu of the text has under Insert.
pub const INSERTS: [&str; 4] = [LINK, IMAGE, TABLE, CONTENTS];

/// Whether an item of the menu of a text is for a text of this language.
pub fn is_shown(command: &str, language: &str) -> bool {
    match command {
        shell::EXPLAIN => language == shell::LANGUAGE,
        command => language == "markdown" || !INSERTS.contains(&command),
    }
}

pub fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = COMMANDS.iter().map(|it| (it.id, it.title_key));
    let of_a_table = OF_A_TABLE
        .iter()
        .map(|(id, title_key, _)| (*id, *title_key));
    let commands = commands.chain(HEADINGS).chain(of_a_table);
    let commands = commands.map(|(id, title_key)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(HERE.into()),
            parameters: Vec::new(),
        })
    });
    let settings = [
        (LISTS, "editor.markdown.settings.lists"),
        (TABLES, "editor.markdown.settings.tables"),
        (TOOLBAR, "editor.markdown.settings.toolbar"),
    ];
    let settings = settings.into_iter().map(|(key, description_key)| {
        Contribution::from(Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        })
    });
    let items = INSERTS.iter().zip(1..).map(|(command, order)| {
        Contribution::from(MenuItem {
            command: (*command).into(),
            menu: Menu::Editor,
            group: INSERT,
            order,
        })
    });
    commands.chain(settings).chain(items)
}

/// Runs a command of the text in front; `None`: it is another one's.
pub fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    let edits = COMMANDS.iter().find(|edits| edits.id == command);
    let level = HEADINGS.iter().position(|(id, _)| *id == command);
    let act = OF_A_TABLE.iter().find(|(id, ..)| *id == command);
    if edits.is_none() && level.is_none() && act.is_none() {
        return None;
    }
    let front = s.editor.front();
    let Some(id) = front
        .filter(|tab| tab.language == "markdown")
        .map(|tab| tab.id)
    else {
        return Some(Err(no_editor(command)));
    };
    let change = Here::of(&s.editor, id).and_then(|here| {
        // Between fences the signs of Markdown are a part of the code.
        let at = here.carets.first()?.range().0;
        if is_in_a_code(here.text, at) {
            return None;
        }
        match (edits, act) {
            (Some(edits), _) => (edits.change)(&here),
            (_, Some((.., act))) => tables::act(here.text, here.carets.first()?, *act),
            _ => heading(&here, level?),
        }
    });
    if let Some(change) = change {
        make(&mut s.editor, id, &change);
    }
    Some(Ok(()))
}

type Rule = fn(&str, &Caret) -> Option<Change>;

/// A key of the tables and of the lists in the text in front; whether it is done with.
pub fn on_key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    let (of_a_table, of_a_list): (Option<Rule>, Rule) = match (&event.key, event.mods) {
        (Key::Enter, Mods::NONE) => (Some(tables::enter), lists::enter),
        (Key::Tab, Mods::NONE) => (
            Some(|text, caret| tables::step(text, caret, false)),
            lists::tab,
        ),
        (Key::Tab, Mods::SHIFT) => (
            Some(|text, caret| tables::step(text, caret, true)),
            lists::back,
        ),
        (Key::Backspace, Mods::NONE) => (None, lists::backspace),
        _ => return false,
    };
    let Some(tab) = s.editor.front() else {
        return false;
    };
    if tab.language != "markdown" || tab.is_composing() {
        return false;
    }
    let id = tab.id;
    let change = Here::of(&s.editor, id).and_then(|here| match here.carets.as_slice() {
        [caret] => {
            let of_a_table = of_a_table.filter(|_| here.is_on(TABLES));
            let in_a_table = of_a_table.and_then(|rule| rule(here.text, caret));
            in_a_table.or_else(|| here.is_on(LISTS).then(|| of_a_list(here.text, caret))?)
        }
        _ => None,
    });
    let Some(change) = change else {
        return false;
    };
    make(&mut s.editor, id, &change);
    true
}
