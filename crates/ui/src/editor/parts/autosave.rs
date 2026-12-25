//! What is saved by itself, and how the disk differs from the editor (ED-5, U48, docs/decisions/0193).

use super::Part;
use crate::editor::{autosave, on_disk};

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::autosave::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "autosave",
    strings: include_str!("../../../locales/editor/autosave.en.toml"),
    contributions: || {
        let mut all = autosave::contributions();
        all.push(on_disk::command());
        all
    },
    run: |s, command, _, _| on_disk::run(s, command),
    poll: |s, _, _| {
        autosave::poll(s);
        false
    },
    edited: |tab, _| tab.parts.autosave.edited(),
    ..Part::NONE
};
