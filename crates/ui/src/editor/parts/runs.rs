//! What a person runs (R1–R5, docs/decisions/0201). The commands are the ones of the plugin `runs`, not of the plugin `editor`:
//! this part does them on the main thread.

use super::Part;
use crate::editor::runs::{self, window};

/// What the part keeps for the window, and for the tab of a document.
pub use crate::editor::runs::{InWindow, margin::InTab};

pub(super) const PART: Part = Part {
    name: "runs",
    strings: include_str!("../../../locales/editor/runs.en.toml"),
    run: runs::run,
    poll: runs::poll,
    overlay: |s, _| window::view(s).into_iter().collect(),
    ..Part::NONE
};
