//! Who last changed the lines: the column before the numbers and the words after the line of the caret (G16, G17,
//! docs/decisions/0198).

use super::Part;
use crate::editor::blame;

/// What the part keeps for the window.
pub type InWindow = blame::Window;

/// What the part keeps for the tab of a document.
pub type InTab = blame::Blame;

pub(super) const PART: Part = Part {
    name: "blame",
    strings: include_str!("../../../locales/editor/blame.en.toml"),
    contributions: blame::contributions,
    run: |s, command, _, _| blame::run(s, command),
    poll: |s, _, _| blame::poll(s),
    ..Part::NONE
};
