//! Strings in another language: their colors, the comment that says the language, the card with their text (L45,
//! docs/decisions/0210).

use super::Part;
use crate::editor::injected::{self, card};

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::injected::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "injected",
    strings: include_str!("../../../locales/editor/injected.en.toml"),
    contributions: injected::contributions,
    run: |s, command, args, _| injected::run(s, command, args),
    poll: |s, _, _| injected::poll(s),
    edited: injected::edited,
    closed: |editor, _| card::close(editor),
    came_to_the_front: |editor, _| card::close(editor),
    highlights: injected::highlights,
    overlay: |s, _| card::view(s).into_iter().collect(),
    ..Part::NONE
};
