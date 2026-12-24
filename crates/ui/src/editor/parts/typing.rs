//! The edits of lines and the smart typing: comments, lines that are copied, moved and joined, pairs of brackets, Surround
//! With (E4–E8, E27–E31, E45).

use rune::{Key, KeyEvent, Mods, Tx};

use super::Part;
use crate::{editor::typing::commands, window::State};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "typing",
    strings: include_str!("../../../locales/editor/typing.en.toml"),
    contributions: commands::contributions,
    run: commands::run,
    key,
    ..Part::NONE
};

/// Rune's field takes Backspace and Delete with every modifier: the keymap sees them first, so that ⌘⌫ is Delete Line.
/// What the keymap has no action for stays the field's.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let deletes = matches!(event.key, Key::Backspace | Key::Delete);
    deletes && event.mods != Mods::NONE && crate::palettes::on_key(s, event, tx)
}
