//! A click with modifiers in the text of an editor (U46, docs/decisions/0191): the keymap says what it does, as it does of
//! the keys. The caret goes where the pointer is first, so the command is about that place.

use rune::{InputPress, Mods, Tx};
use webcyclone_core::ContextKeys;

use super::{
    language::{self, GO_TO_DECLARATION, GO_TO_IMPLEMENTATION, link},
    menu,
};
use crate::{
    palettes::{self, keys},
    window::State,
};

/// The command of a click in the text of the tab in front, whatever has the focus.
fn command(s: &State, clicks: u32, mods: Mods) -> Option<(String, ContextKeys)> {
    let did = keys::click(clicks, mods)?;
    let mut context = menu::view::context(s.editor.front()?);
    crate::shell::add_the_debugger(s, &mut context);
    let command = palettes::of_the_mouse(s, &did, &context)?;
    Some((command, context))
}

/// A press in the text. Whether the keymap has it; else it puts a caret or selects, as the field does.
pub(super) fn press(s: &mut State, press: &InputPress, tx: &mut Tx) -> bool {
    let Some(at) = press.offset() else {
        return false;
    };
    let (point, mods) = (press.point(), press.mods());
    let (now, interval) = (tx.clock(), tx.double_click_interval());
    let in_a_row = &mut s.palettes.clicks;
    let clicks = in_a_row.count(press.clicks(), (point.x, point.y), mods, now, interval);
    let Some((command, context)) = command(s, clicks, mods) else {
        return false;
    };
    match command.as_str() {
        GO_TO_DECLARATION if link::open_page(s, at, tx) => {}
        GO_TO_DECLARATION | GO_TO_IMPLEMENTATION => {
            language::go_from(&mut s.editor, at, &command);
        }
        _ => {
            language::enter_at(&mut s.editor, at);
            palettes::run_bound(s, &command, &context, tx);
        }
    }
    true
}

/// The modifier keys changed (`App::on_modifiers`): the name under the pointer is underlined while a click goes from it.
pub fn modifiers(s: &mut State, mods: Mods) {
    let goes = command(s, 1, mods).is_some_and(|(command, _)| {
        matches!(command.as_str(), GO_TO_DECLARATION | GO_TO_IMPLEMENTATION)
    });
    link::modifiers(&mut s.editor, mods, goes);
}
