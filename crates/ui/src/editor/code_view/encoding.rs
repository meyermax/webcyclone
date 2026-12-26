//! The encoding of the file in front as the person changes it (U57, ED-156, UI-83, docs/decisions/0192): the list over
//! the item of the status bar, Add BOM and Remove BOM. The file is written in the chosen encoding at once, as Convert of
//! the reference does; its text stays the same. A file in an encoding of one byte, whose bytes do not say which one, can be
//! read again in another one ([`encodings`]).

use rust_i18n::t;
use webcyclone_core::documents::text_file::{Encoding, OneByte};

use super::encodings;

use crate::{
    editor::{
        Editor,
        kinds::protection::{self, Wanted},
        language::tools,
        menu::view::{List, open_list},
        save,
    },
    menus::{Item, Line},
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

/// The encodings of Unicode, and their rows of the list.
const ENCODINGS: [(Encoding, &str); 4] = [
    (Encoding::Utf8, "encoding-utf-8"),
    (Encoding::Utf8WithBom, "encoding-utf-8-bom"),
    (Encoding::Utf16Le, "encoding-utf-16-le"),
    (Encoding::Utf16Be, "encoding-utf-16-be"),
];

/// Before the name of an encoding of one byte in the rows that convert the file to it, and in the ones that read it again.
const CONVERT: &str = "encoding-";
const RELOAD: &str = "reload-";
/// The submenus with them.
const TO_ANOTHER: &str = "convert-to-another";
const IN_ANOTHER: &str = "reload-in-another";

/// Runs a command of the encoding. `None`: it is not one of them; `Some(false)`: there is no text in front.
pub fn run(s: &mut State, command: &str) -> Option<bool> {
    let command = COMMANDS.iter().find(|(id, _)| *id == command)?.0;
    let Some((id, now)) = front(&s.editor) else {
        return Some(false);
    };
    let to = match (command, now) {
        (ADD_BOM, Encoding::Utf8) => Encoding::Utf8WithBom,
        (REMOVE_BOM, Encoding::Utf8WithBom) => Encoding::Utf8,
        // The file has the mark or has none already, UTF-16 is not read without its mark, and the others have none.
        (ADD_BOM | REMOVE_BOM, _) => return Some(true),
        _ => {
            choose(s, id, now);
            return Some(true);
        }
    };
    convert(s, id, to, command);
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
    let (lines, line) = lines(now);
    open_list(
        s,
        List {
            lines,
            line,
            over: Some(ENCODING_KEY),
            chosen: Some(|s, row| {
                if let Some((id, _)) = front(&s.editor) {
                    chose(s, id, row);
                }
                true
            }),
        },
    );
}

/// The rows of the list with the one of the encoding the file has: the ones of Unicode, then the ones of one byte in a
/// submenu. A file in such a one may be in another one of them: its bytes do not say it, so it can be read again.
fn lines(now: Encoding) -> (Vec<Line>, usize) {
    let current = || t!("editor.code_view.encoding.now").into_owned();
    let row = |row: String, title: String, is_now: bool| {
        Line::Item(Item {
            detail: is_now.then(current),
            ..Item::new(row, title)
        })
    };
    let to = |name: &str| t!("editor.code_view.encoding.convert", encoding = name).into_owned();
    let mut lines: Vec<Line> = ENCODINGS
        .iter()
        .map(|(encoding, id)| match *encoding == now {
            true => row((*id).to_owned(), encoding.name().to_owned(), true),
            false => row((*id).to_owned(), to(encoding.name()), false),
        })
        .collect();
    let others = OneByte::ALL.map(OneByte::name).into_iter();
    let others = others.filter(|name| *name != now.name());
    let convert = others
        .clone()
        .map(|name| row(format!("{CONVERT}{name}"), to(name), false));
    lines.push(Line::Submenu {
        name: TO_ANOTHER.into(),
        title: t!("editor.code_view.encoding.convert_to_another").into_owned(),
        lines: convert.collect(),
    });
    let Encoding::OneByte(of_one_byte) = now else {
        let line = ENCODINGS.iter().position(|(encoding, _)| *encoding == now);
        return (lines, line.unwrap_or(0));
    };
    let name = of_one_byte.name();
    lines.insert(0, row(format!("{CONVERT}{name}"), name.to_owned(), true));
    let reload = others.map(|name| {
        let title = t!("editor.code_view.encoding.reload", encoding = name);
        row(format!("{RELOAD}{name}"), title.into_owned(), false)
    });
    lines.push(Line::Submenu {
        name: IN_ANOTHER.into(),
        title: t!("editor.code_view.encoding.reload_in_another").into_owned(),
        lines: reload.collect(),
    });
    (lines, 0)
}

fn chose(s: &mut State, id: u64, row: &str) {
    if let Some(encoding) = row.strip_prefix(RELOAD).and_then(Encoding::named) {
        return read_again(s, id, encoding);
    }
    let of_unicode = ENCODINGS.iter().find(|(_, id)| *id == row);
    let of_unicode = of_unicode.map(|(encoding, _)| *encoding);
    let to = of_unicode.or_else(|| Encoding::named(row.strip_prefix(CONVERT)?));
    if let Some(to) = to {
        convert(s, id, to, CHOOSE);
    }
}

/// The bytes of the file are other letters: the text is read from the disk in this encoding, and so it is from now on.
fn read_again(s: &mut State, id: u64, encoding: Encoding) {
    let Some(tab) = s.editor.tab_mut(id) else {
        return;
    };
    if tab.is_modified() || tab.conflict.is_some() {
        let text = t!("editor.code_view.encoding.has_changes").into_owned();
        return tools::say(&mut s.editor, text);
    }
    tab.format.encoding_on_disk = encoding;
    let name = tab.name.clone();
    crate::editor::reload(&mut s.editor, id);
    encodings::keep_later(s, name, encoding);
}

/// The file is written in the encoding `to` now, with what was typed since the last save. `command` runs again after the
/// person allowed to change a file that is not their own.
fn convert(s: &mut State, id: u64, to: Encoding, command: &'static str) {
    let editor = &mut s.editor;
    if protection::asks(editor, id, |_| Wanted::Command(command)) {
        return;
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let now = tab.format.encoding;
    if now == to {
        return;
    }
    if let Encoding::OneByte(of_one_byte) = to
        && let Err(missing) = of_one_byte.check(&tab.edit.text)
    {
        let text = t!(
            "editor.code_view.encoding.no_letter",
            encoding = to.name(),
            letter = missing.letter,
            now = now.name()
        );
        return tools::say(editor, text.into_owned());
    }
    tab.format.encoding = to;
    let name = tab.name.clone();
    editor.dirty = true;
    save(editor, id, None);
    encodings::keep_later(s, name, to);
}
