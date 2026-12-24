//! Several carets, the selection by the structure of the code and by columns, the moves of the caret (E10, E11, E12, E32,
//! E33, E42).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "carets",
    strings: include_str!("../../../locales/editor/carets.en.toml"),
    ..Part::NONE
};
