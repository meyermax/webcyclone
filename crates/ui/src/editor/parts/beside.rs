//! The version of version control beside the text (G18, docs/decisions/0198).

use super::Part;
use crate::editor::beside;

/// What the part keeps for the window.
pub type InWindow = beside::Window;

/// What the part keeps for the tab of a document.
pub type InTab = beside::Beside;

pub(super) const PART: Part = Part {
    name: "beside",
    strings: include_str!("../../../locales/editor/beside.en.toml"),
    contributions: beside::contributions,
    run: |s, command, args, _| beside::run(s, command, args),
    poll: |s, _, tx| beside::poll(s, tx),
    asked_for: beside::asked_for,
    bar: beside::view::bar,
    highlights: beside::view::highlights,
    ..Part::NONE
};
