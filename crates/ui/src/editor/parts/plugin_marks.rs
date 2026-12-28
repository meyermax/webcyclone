//! What the decoration sources of plugins mark in the text (PL-8, docs/decisions/0213).

use super::Part;
use crate::editor::plugin_marks;

pub use crate::editor::plugin_marks::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "plugin_marks",
    strings: include_str!("../../../locales/editor/plugin_marks.en.toml"),
    poll: |s, _, _| plugin_marks::poll(s),
    edited: plugin_marks::edited,
    highlights: plugin_marks::highlights,
    decorations: plugin_marks::decorations,
    ..Part::NONE
};
