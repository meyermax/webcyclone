//! The files beside the code: YAML, `.env`, SQL and others (L1, docs/decisions/0207).

use super::Part;
use crate::editor::data;

/// What the part keeps for the window.
pub use crate::editor::data::view::InWindow;

pub(super) const PART: Part = Part {
    name: "data",
    strings: include_str!("../../../locales/editor/data.en.toml"),
    contributions: data::contributions,
    poll: |s, _, _| data::view::poll(s),
    bar: data::view::bar,
    ..Part::NONE
};
