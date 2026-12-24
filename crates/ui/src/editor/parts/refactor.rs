//! The refactorings (stage N, docs/decisions/0187): the dialogs of Rename and Move of a file (N17).

use super::Part;
use crate::editor::{
    groups, plugin,
    refactor::{
        asked::{self, Dialog},
        view,
    },
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The dialog that is open.
    pub dialog: Option<Dialog>,
    /// The directory of the window Project that what is dragged is over (N17).
    pub drop_target: Option<String>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "refactor",
    strings: include_str!("../../../locales/editor/refactor.en.toml"),
    run: |s, command, _, _| {
        // Undo in the window Project: the last move of a file goes back, never a text that nobody looks at.
        let is_in_a_tool_window = crate::tool_windows::focused_context_keys(s).is_some();
        (command == plugin::UNDO && is_in_a_tool_window).then(|| {
            groups::undo_the_move(&mut s.editor);
            Ok(())
        })
    },
    key: |s, event, _| groups::undo_key(&mut s.editor, event),
    poll: |s, _, _| {
        asked::poll(&mut s.editor);
        false
    },
    overlay: |s, _| view::overlay(s).into_iter().collect(),
    ..Part::NONE
};
