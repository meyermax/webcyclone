//! The menu of the right button in the text, Copy Path/Reference… (E9, E19).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "menu",
    strings: include_str!("../../../locales/editor/menu.en.toml"),
    ..Part::NONE
};
