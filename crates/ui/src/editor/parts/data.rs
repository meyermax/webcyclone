//! The files beside the code: YAML, `.env`, SQL and others (L1, docs/decisions/0207).

use super::Part;
use crate::editor::data;

pub(super) const PART: Part = Part {
    name: "data",
    strings: include_str!("../../../locales/editor/data.en.toml"),
    contributions: data::contributions,
    ..Part::NONE
};
