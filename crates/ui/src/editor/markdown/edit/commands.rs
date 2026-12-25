//! The commands that edit a Markdown text and the keys of its lists (L27, LG-078, ED-146, ED-147, docs/decisions/0208).

use rune::{Caret, Key, KeyEvent, Mods, Tx};
use webcyclone_core::api::{
    commands::Command,
    errors::ApiError,
    manifest::Contribution,
    settings::Setting,
    values::{Value, ValueKind},
};

use super::{
    is_in_a_code,
    lists::{self, Kind},
    marks::{self, Mark},
};
use crate::{
    editor::{
        no_editor,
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

/// Enter, Tab, Shift+Tab and Backspace know the lists.
pub const LISTS: &str = "editor.markdown-lists";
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

const COMMANDS: [Edits; 9] = [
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
];

pub fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = COMMANDS.iter().map(|it| (it.id, it.title_key));
    let commands = commands.chain(HEADINGS).map(|(id, title_key)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(HERE.into()),
            parameters: Vec::new(),
        })
    });
    let settings = [
        (LISTS, "editor.markdown.settings.lists"),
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
    commands.chain(settings)
}

/// Runs a command of the text in front; `None`: it is another one's.
pub fn run(s: &mut State, command: &str) -> Option<Result<(), ApiError>> {
    let edits = COMMANDS.iter().find(|edits| edits.id == command);
    let level = HEADINGS.iter().position(|(id, _)| *id == command);
    if edits.is_none() && level.is_none() {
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
        match (edits, level) {
            (Some(edits), _) => (edits.change)(&here),
            (None, level) => heading(&here, level?),
        }
    });
    if let Some(change) = change {
        make(&mut s.editor, id, &change);
    }
    Some(Ok(()))
}

type Rule = fn(&str, &Caret) -> Option<Change>;

/// A key of the lists in the text in front; whether it is done with.
pub fn on_key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    let rule: Rule = match (&event.key, event.mods) {
        (Key::Enter, Mods::NONE) => lists::enter,
        (Key::Tab, Mods::NONE) => lists::tab,
        (Key::Tab, Mods::SHIFT) => lists::back,
        (Key::Backspace, Mods::NONE) => lists::backspace,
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
        [caret] if here.is_on(LISTS) => rule(here.text, caret),
        _ => None,
    });
    change.is_some_and(|change| make(&mut s.editor, id, &change))
}
