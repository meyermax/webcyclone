//! The splits of the editors: Split Right, Split Down and the moves between them (E26, docs/decisions/0177). What they
//! are is in `crate::editor::splits`.

use rune::{Key, KeyEvent, Tx};
use webcyclone_core::api::{commands::Argument, errors::ApiError};

use super::Part;
use crate::{editor::splits, palettes, window::State};

/// What the part keeps for the window: the groups of the tabs, and the tabs of documents that have several.
pub type InWindow = splits::tabs::Splits;

/// What the part keeps for the tab of a document.
pub type InTab = splits::tabs::InTab;

pub(super) const PART: Part = Part {
    name: "splits",
    strings: include_str!("../../../locales/editor/splits.en.toml"),
    contributions: splits::commands::contributions,
    run,
    key,
    poll: |s, _, _| {
        let is_even = splits::settings::wants(&s.editor, splits::settings::EVEN);
        s.editor.parts.splits.stay_even(is_even);
        false
    },
    opened: |editor, id| editor.parts.splits.opened(id),
    closed: splits::tabs::closed,
    ..Part::NONE
};

fn run(
    s: &mut State,
    command: &str,
    _args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    splits::commands::run(&mut s.editor, command)
}

/// The field takes Tab with every modifier, so the keymap sees Alt+Tab here first: Goto Next Splitter.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    event.key == Key::Tab && event.mods.alt && palettes::on_key(s, event, tx)
}
