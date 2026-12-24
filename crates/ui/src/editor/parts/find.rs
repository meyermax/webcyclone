//! Find and Replace in the file (E13, E14, E34).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "find",
    strings: include_str!("../../../locales/editor/find.en.toml"),
    ..Part::NONE
};
