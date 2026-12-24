//! The edits of lines and the smart typing: comments, lines that are copied, moved and joined, pairs of brackets, Surround
//! With (E4–E8, E27–E31, E45).

use rune::{ClipboardContent, Tx};
use rune_kit::CodeEditor;

use super::Part;
use crate::{
    editor::{
        Tab,
        typing::{commands, copying, keys},
    },
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub copied: copying::Copied,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "typing",
    strings: include_str!("../../../locales/editor/typing.en.toml"),
    contributions: commands::contributions,
    run: commands::run,
    key: keys::on_key,
    field,
    ..Part::NONE
};

/// What is pasted with the key of the field goes the way of the command Paste.
fn field(_: &State, tab: &Tab, field: CodeEditor) -> CodeEditor {
    let id = tab.id;
    field.on_input_paste(
        move |s: &mut State, content: &ClipboardContent, _tx: &mut Tx| {
            copying::paste(&mut s.editor, id, content.text())
        },
    )
}
