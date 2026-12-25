//! The menu of the right button in the text, Copy Path/Reference… (E9, E19, docs/decisions/0177), Open In (U35, 0189), Mark Directory As (U36). What they are is in
//! `crate::editor::menu`.

use rune::{PointerPress, Tx};

use super::Part;
use crate::{editor::menu, external_tools, tool_windows, window::State};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The menu while it is open.
    pub open: Option<menu::view::Open>,
    /// A command that waits for what the repository of the file says.
    pub waiting: Option<menu::copy::Waiting>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "menu",
    strings: include_str!("../../../locales/editor/menu.en.toml"),
    contributions: menu::items::contributions,
    run: |s, command, args, tx| {
        menu::copy::run(s, command, tx)
            .or_else(|| menu::open_in::run(s, command, args, tx))
            .or_else(|| menu::marks::run(s, command, args))
            .or_else(|| tool_windows::run_for_the_rows(s, command, tx).then_some(Ok(())))
            .or_else(|| (command == external_tools::EDIT).then(|| external_tools::edit(s)))
    },
    key: menu::view::key,
    poll: menu::copy::poll,
    came_to_the_front: |editor, _| editor.parts.menu.open = None,
    // Instead of the menu of Rune, which has Cut, Copy and Paste only.
    field: |_, tab, field| {
        let id = tab.id;
        field.without_field_menu().on_secondary_press(
            move |s: &mut State, at: PointerPress, tx: &mut Tx| {
                menu::view::open(s, id, (at.x, at.y));
                menu::view::put_the_caret(id, (at.x, at.y), tx);
            },
        )
    },
    overlay: menu::view::overlay,
    ..Part::NONE
};
