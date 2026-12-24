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
        // Undo with the focus out of the text, in the window Project: the last move of a file goes back.
        let is_in_the_text = s.editor.front().is_some_and(|tab| tab.edit.focused);
        let is_done =
            command == plugin::UNDO && !is_in_the_text && groups::undo_the_move(&mut s.editor);
        is_done.then_some(Ok(()))
    },
    poll: |s, _, _| {
        asked::poll(&mut s.editor);
        false
    },
    overlay: |s, _| view::overlay(s).into_iter().collect(),
    ..Part::NONE
};
