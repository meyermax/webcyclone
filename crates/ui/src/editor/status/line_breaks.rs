//! The line breaks of the file in front as the person changes them (U39, ED-155, UI-82): the list over the item of the
//! status bar and the commands of File ▸ File Properties. The file is written with the chosen ones at once, as with
//! another encoding (docs/decisions/0192); its text stays the same.

use rust_i18n::t;
use webcyclone_core::documents::text_file::LineBreak;

use crate::{
    editor::{
        Editor,
        kinds::protection::{self, Wanted},
        menu::view::{List, open_list},
        save,
    },
    menus::{Item, Line},
    shell::status_bar::LINE_BREAKS_KEY,
    window::State,
};

/// The list of the line breaks, over the item of the status bar that says the ones of the file.
pub const CHOOSE: &str = "editor.choose-line-separator";
pub const CRLF: &str = "editor.line-separator-crlf";
pub const LF: &str = "editor.line-separator-lf";
pub const CR: &str = "editor.line-separator-cr";

/// The commands, their titles and what they write, in the order of the reference.
pub const COMMANDS: [(&str, &str, LineBreak); 3] = [
    (CRLF, "editor.status.commands.crlf", LineBreak::CrLf),
    (LF, "editor.status.commands.lf", LineBreak::Lf),
    (CR, "editor.status.commands.cr", LineBreak::Cr),
];

/// The line breaks a command writes.
pub(super) fn of(command: &str) -> Option<LineBreak> {
    let found = COMMANDS.iter().find(|(id, ..)| *id == command);
    found.map(|(_, _, to)| *to)
}

/// `CRLF - Windows (\r\n)`.
fn title(of: LineBreak) -> String {
    let title = match of {
        LineBreak::CrLf => t!("editor.status.line_breaks.crlf"),
        LineBreak::Lf => t!("editor.status.line_breaks.lf"),
        LineBreak::Cr => t!("editor.status.line_breaks.cr"),
    };
    title.into_owned()
}

/// The title of a command in a menu about the line breaks.
pub(crate) fn title_of(command: &str) -> String {
    of(command).map(title).unwrap_or_default()
}

/// Runs a command of the text in front. `None`: it is not one of them; `Some(false)`: there is no text in front.
pub(super) fn run(s: &mut State, command: &str) -> Option<bool> {
    let to = match command {
        CHOOSE => None,
        command => Some(of(command)?),
    };
    let Some((id, now)) = front(&s.editor) else {
        return Some(false);
    };
    match to {
        Some(to) => convert(&mut s.editor, id, to),
        None => choose(s, id, now),
    }
    Some(true)
}

/// The document in front and its line breaks.
fn front(editor: &Editor) -> Option<(u64, LineBreak)> {
    editor.front().map(|tab| (tab.id, tab.format.line_break))
}

fn choose(s: &mut State, id: u64, now: LineBreak) {
    // A file of a library or one that is read-only: the person is asked first, and the list opens after that.
    if protection::asks(&mut s.editor, id, |_| Wanted::Command(CHOOSE)) {
        return;
    }
    let lines = COMMANDS.map(|(id, _, to)| {
        let is_now = to == now;
        Line::Item(Item {
            detail: is_now.then(|| t!("editor.status.line_breaks.now").into_owned()),
            ..Item::new(id, title(to))
        })
    });
    let line = COMMANDS.iter().position(|(_, _, to)| *to == now);
    open_list(
        s,
        List {
            lines: lines.into(),
            line: line.unwrap_or(0),
            over: Some(LINE_BREAKS_KEY),
            // Not as the command it is named after, which may be about the tree.
            chosen: Some(|s, row| {
                if let (Some(to), Some((id, _))) = (of(row), front(&s.editor)) {
                    convert(&mut s.editor, id, to);
                }
                true
            }),
        },
    );
}

/// The file is written with the line breaks `to` now, with what was typed since the last save.
pub(super) fn convert(editor: &mut Editor, id: u64, to: LineBreak) {
    let command = COMMANDS.iter().find(|(_, _, of)| *of == to);
    let command = command.map_or(CHOOSE, |(id, ..)| *id);
    if protection::asks(editor, id, |_| Wanted::Command(command)) {
        return;
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    if !tab.format.break_lines_with(to) {
        return;
    }
    editor.dirty = true;
    save(editor, id, None);
}
