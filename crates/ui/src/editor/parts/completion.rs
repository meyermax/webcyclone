//! The look of the completion list, what is put in after a choice, the templates (E20, E21, E41, E43, E44, E46–E48).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "completion",
    strings: include_str!("../../../locales/editor/completion.en.toml"),
    ..Part::NONE
};
