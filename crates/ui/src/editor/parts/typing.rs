//! The edits of lines and the smart typing: comments, lines that are copied, moved and joined, pairs of brackets, Surround
//! With (E4–E8, E27–E31, E45).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "typing",
    strings: include_str!("../../../locales/editor/typing.en.toml"),
    ..Part::NONE
};
