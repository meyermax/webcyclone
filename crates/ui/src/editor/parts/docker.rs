//! A Dockerfile in the editors (R31, docs/decisions/0205). The commands and the setting are the ones of the plugin
//! `docker`, not of the plugin `editor`.

use super::Part;
use crate::editor::docker;

/// What the part keeps for the tab of a document.
pub use crate::editor::docker::InTab;

pub(super) const PART: Part = Part {
    name: "docker",
    strings: include_str!("../../../locales/editor/docker.en.toml"),
    opened: docker::read,
    text_changed: |editor, id, _| docker::read(editor, id),
    ..Part::NONE
};
