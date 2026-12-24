//! The notes TODO in the editors (N40, docs/decisions/0185). The commands and the settings are the ones of the plugin
//! `todo`, not of the plugin `editor`.

use super::Part;
use crate::editor::todo;

/// What the part keeps for the window.
pub use crate::editor::todo::InWindow;

/// What the part keeps for the tab of a document: nothing, the notes of a text are read with its structure
/// (`code_view`).
#[derive(Default)]
pub struct InTab;

pub(super) const PART: Part = Part {
    name: "todo",
    strings: include_str!("../../../locales/editor/todo.en.toml"),
    run: |s, command, args, _| todo::run(s, command, args),
    poll: todo::poll,
    highlights: todo::highlights,
    ..Part::NONE
};
