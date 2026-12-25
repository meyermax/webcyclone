//! Colors by what a name means (L15, docs/decisions/0210).

use super::Part;
use crate::editor::meaning;

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::meaning::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "meaning",
    strings: include_str!("../../../locales/editor/meaning.en.toml"),
    contributions: meaning::contributions,
    poll: |s, _, _| meaning::poll(s),
    edited: meaning::edited,
    highlights: meaning::highlights,
    decorations: meaning::decorations,
    ..Part::NONE
};
