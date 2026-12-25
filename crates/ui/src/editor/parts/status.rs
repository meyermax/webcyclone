//! What the items of the status bar do (U39, docs/decisions/0191).

use super::Part;
use crate::editor::status::{self, directory, indents};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub directory: directory::Window,
    pub indents: indents::Window,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// What says the indentation of the file.
    pub from: indents::From,
}

pub(super) const PART: Part = Part {
    name: "status",
    strings: include_str!("../../../locales/editor/status.en.toml"),
    contributions: status::contributions,
    run: status::run,
    poll: |s, _, _| status::poll(s),
    opened: indents::opened,
    overlay: |s, _| directory::overlay(s).into_iter().collect(),
    scenes: status::SCENES,
    ..Part::NONE
};
