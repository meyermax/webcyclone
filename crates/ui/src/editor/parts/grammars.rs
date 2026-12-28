//! The languages of plugins in the colors of their grammars (PL-11, docs/decisions/0215).

use super::Part;
use crate::editor::grammars;

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::grammars::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "grammars",
    strings: include_str!("../../../locales/editor/grammars.en.toml"),
    poll: grammars::poll,
    closed: grammars::closed,
    edited: grammars::edited,
    highlights: grammars::highlights,
    ..Part::NONE
};
