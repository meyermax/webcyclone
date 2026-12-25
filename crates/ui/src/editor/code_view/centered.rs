//! The text in the middle of its place, for Distraction-Free Mode and Zen Mode (U58, UI-102, UI-103,
//! docs/decisions/0192): as wide as the lines may be, without the numbers of the lines. What stands before the text is
//! wider for that ([`Gutter`]), so everything that is drawn over the text finds its place by itself.

use webcyclone_core::{SettingsStore, api::settings::Settings as _, api::values::Value};

use super::{
    lines::{HARD_WRAP, HARD_WRAP_STANDARD},
    stripe,
};
use crate::{
    editor::{Tab, body::Gutter, view::PAD_X},
    fonts::CodeFont,
    window::State,
};

/// Where the text of a tab stands in the middle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Centered {
    /// The room before what stands before the text.
    pub lead: f32,
    /// How wide the text is.
    pub width: f32,
}

/// Puts the texts in sight in the middle, or back when the mode is over; `false`: they stand where they did.
pub(in crate::editor) fn follow(s: &mut State) -> bool {
    let is_centered = s.view_modes.is_centered();
    let editor = &mut s.editor;
    let Some(settings) = editor.link.as_ref().map(|link| link.settings.clone()) else {
        return false;
    };
    let mut changed = false;
    for id in editor.texts_in_sight() {
        let across = editor.height.across_of(id);
        let Some(tab) = editor.tab_mut(id) else {
            continue;
        };
        let before = tab.parts.code_view.centered.take();
        if is_centered {
            place(tab, &settings, &s.code_font, across);
        }
        changed |= tab.parts.code_view.centered != before;
    }
    changed
}

fn place(tab: &mut Tab, settings: &SettingsStore, font: &CodeFont, across: f32) {
    let style = font.style_of(tab.lines);
    let columns = match settings.get(HARD_WRAP.into()) {
        Ok(Value::Integer(columns)) if columns > 0 => columns,
        _ => HARD_WRAP_STANDARD,
    };
    let width = (columns as f32 * rune::text::advance("0", style)).ceil();
    // The room of the numbers is not there any more.
    tab.parts.code_view.centered = Some(Centered { lead: 0., width });
    let before = Gutter::of(Some(settings), tab, style).width();
    let left = across - before - width - 2. * PAD_X - stripe::WIDTH;
    let lead = (left / 2.).floor().max(0.);
    tab.parts.code_view.centered = Some(Centered { lead, width });
}
