//! The splits of the editors: Split Right, Split Down and the moves between them (E26).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "splits",
    strings: include_str!("../../../locales/editor/splits.en.toml"),
    ..Part::NONE
};
