//! The routes of the servers (R29, docs/decisions/0205). The commands are the ones of the plugin `endpoints`, not of the
//! plugin `editor`.

use super::Part;
use crate::editor::endpoints;

pub(super) const PART: Part = Part {
    name: "endpoints",
    strings: include_str!("../../../locales/editor/endpoints.en.toml"),
    run: endpoints::run,
    ..Part::NONE
};
