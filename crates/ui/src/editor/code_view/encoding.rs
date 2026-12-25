//! The encoding of the file in front as the person changes it (U57, ED-156, UI-83, docs/decisions/0192): the list over
//! the item of the status bar, Add BOM and Remove BOM. The file is written in the chosen encoding at once, as Convert of
//! the reference does; its text stays the same.

use rust_i18n::t;
use webcyclone_core::documents::text_file::Encoding;

use crate::{
    editor::{
        Editor,
        kinds::protection::{self, Wanted},
        menu::{
            model::{Item, Line},
            view::{List, open_list},
        },
        save,
    },
    shell::status_bar::ENCODING_KEY,
    window::State,
};

/// The list of the encodings, over the item of the status bar that says the one of the file.
pub const CHOOSE: &str = "editor.choose-encoding";
pub const ADD_BOM: &str = "editor.add-byte-order-mark";
pub const REMOVE_BOM: &str = "editor.remove-byte-order-mark";

/// The commands and their titles.
pub const COMMANDS: [(&str, &str); 3] = [
    (CHOOSE, "editor.code_view.commands.choose_encoding"),
    (ADD_BOM, "editor.code_view.commands.add_byte_order_mark"),
    (
        REMOVE_BOM,
        "editor.code_view.commands.remove_byte_order_mark",
    ),
];

/// The encodings a file may be written in, and their rows of the list.
const ENCODINGS: [(Encoding, &str); 4] = [
    (Encoding::Utf8, "encoding-utf-8"),
    (Encoding::Utf8WithBom, "encoding-utf-8-bom"),
    (Encoding::Utf16Le, "encoding-utf-16-le"),
    (Encoding::Utf16Be, "encoding-utf-16-be"),
];

/// Runs a command of the encoding. `None`: it is not one of them; `Some(false)`: there is no text in front.
pub fn run(s: &mut State, command: &str) -> Option<bool> {
    let command = COMMANDS.iter().find(|(id, _)| *id == command)?.0;
    let Some((id, now)) = front(&s.editor) else {
        return Some(false);
    };
    let to = match (command, now) {
        (ADD_BOM, Encoding::Utf8) => Encoding::Utf8WithBom,
        (REMOVE_BOM, Encoding::Utf8WithBom) => Encoding::Utf8,
        // The file has the mark or has none already, and UTF-16 is not read without its mark.
        (ADD_BOM | REMOVE_BOM, _) => return Some(true),
        _ => {
            choose(s, id, now);
            return Some(true);
        }
    };
    convert(&mut s.editor, id, to, command);
    Some(true)
}

/// The document in front and its encoding.
fn front(editor: &Editor) -> Option<(u64, Encoding)> {
    editor.front().map(|tab| (tab.id, tab.format.encoding))
}

fn choose(s: &mut State, id: u64, now: Encoding) {
    // A file of a library or one that is read-only: the person is asked first, and the list opens after that.
    if protection::asks(&mut s.editor, id, |_| Wanted::Command(CHOOSE)) {
        return;
    }
    let lines = ENCODINGS.map(|(encoding, row)| {
        let name = encoding.name();
        let is_now = encoding == now;
        Line::Item(Item {
            command: row.to_owned(),
            title: match is_now {
                true => name.to_owned(),
                false => t!("editor.code_view.encoding.convert", encoding = name).into_owned(),
            },
            detail: is_now.then(|| t!("editor.code_view.encoding.now").into_owned()),
            keys: None,
            is_available: true,
        })
    });
    let line = ENCODINGS.iter().position(|(encoding, _)| *encoding == now);
    open_list(
        s,
        List {
            lines: lines.into(),
            line: line.unwrap_or(0),
            over: Some(ENCODING_KEY),
            chosen: Some(|s, row| {
                let chosen = ENCODINGS.iter().find(|(_, id)| *id == row);
                if let (Some((to, _)), Some((id, _))) = (chosen, front(&s.editor)) {
                    convert(&mut s.editor, id, *to, CHOOSE);
                }
                true
            }),
        },
    );
}

/// The file is written in the encoding `to` now, with what was typed since the last save. `command` runs again after the
/// person allowed to change a file that is not their own.
fn convert(editor: &mut Editor, id: u64, to: Encoding, command: &'static str) {
    if protection::asks(editor, id, |_| Wanted::Command(command)) {
        return;
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    if tab.format.encoding == to {
        return;
    }
    tab.format.encoding = to;
    editor.dirty = true;
    save(editor, id, None);
}
