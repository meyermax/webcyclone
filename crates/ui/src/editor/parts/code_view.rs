//! The folding of the code, the marks and the menu of the numbers of the lines, the stripes of the errors and of the
//! scroll, the lines that stay at the top, the wrapping (E15–E18, E35–E40, E50, E51).

use super::Part;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "code_view",
    strings: include_str!("../../../locales/editor/code_view.en.toml"),
    ..Part::NONE
};
