//! The part `problems` of the editors (docs/decisions/0175, 0184): the window Problems.

use super::Part;
use crate::editor::problems;

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "problems",
    strings: include_str!("../../../locales/editor/problems.en.toml"),
    poll: |s, _, _| {
        problems::follow_the_front(&s.editor);
        false
    },
    ..Part::NONE
};
