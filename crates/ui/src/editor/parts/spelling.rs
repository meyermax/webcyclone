//! Typos in the editors (L31, docs/decisions/0211).

use super::Part;
use crate::editor::spelling;

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::spelling::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "spelling",
    strings: include_str!("../../../locales/editor/spelling.en.toml"),
    contributions: spelling::contributions,
    run: |s, command, args, _| spelling::run(s, command, args),
    poll: |s, _, _| spelling::poll(s),
    edited: spelling::edited,
    decorations: spelling::decorations,
    ..Part::NONE
};
