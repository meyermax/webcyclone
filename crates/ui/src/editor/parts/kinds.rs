//! What a file is and what may be done to it: the files of libraries, pictures, the indentation, the type a person chose
//! (E22, E49, E52, E57).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "kinds",
    strings: include_str!("../../../locales/editor/kinds.en.toml"),
    ..Part::NONE
};
