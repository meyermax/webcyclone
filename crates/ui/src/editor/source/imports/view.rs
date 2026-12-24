//! The hint over an unknown name (N24): what its import is, and the keys that make it. Where it is shown and when is the
//! word of [`shown`](super::shown).

use rune::{Cx, El, Side, Span, TextStyle, Tx, rich, row, text};
use rust_i18n::t;
use webcyclone_view_api::UI_TEXT_SIZE;

use crate::{
    editor::language::{
        SHOW_INTENTIONS,
        view::{GAP, card, place_of},
    },
    tool_windows::shown_keys,
    window::State,
};

/// The key of the hint, for the tests and the scenarios.
pub const HINT: &str = "import-hint";
/// The keys in it.
pub const KEYS: &str = "import-hint-keys";

/// The hint while there is one.
pub(in crate::editor) fn view(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let Some(hint) = super::shown(&s.editor) else {
        return Vec::new();
    };
    let Some(name) = place_of(s, cx, hint.range.clone()) else {
        return Vec::new();
    };
    let look = &s.look;
    let style = TextStyle::new(UI_TEXT_SIZE, 420.);
    let said = match hint.sources.as_slice() {
        [only] => t!(
            "editor.source.imports.one",
            name = hint.name,
            module = only.module
        ),
        _ => t!("editor.source.imports.several", name = hint.name),
    }
    .into_owned();
    let bold = said.find(&hint.name).map(|start| {
        let end = start + hint.name.len();
        Span::new(start, end).weight(600.)
    });
    let keymap = s.project.as_ref().map(|project| project.keymap.keymap());
    let keys = keymap.and_then(|keymap| keymap.shortcuts(SHOW_INTENTIONS).first().cloned());
    let keys = keys.map(|keys| {
        text(shown_keys(&keys))
            .key(KEYS)
            .font(style)
            .color(look.muted())
            .a11y_hidden()
    });
    let line = row()
        .gap(8.)
        .center_y()
        .child(
            rich(said.clone(), Vec::from_iter(bold))
                .font(style)
                .color(look.popup_text()),
        )
        .children(keys);
    let hint = card(HINT, look)
        .role("button")
        .label(said)
        .max_w(560.)
        .px(8.)
        .py(4.)
        .on_press(|s: &mut State, _: &mut Tx| {
            super::take(&mut s.editor);
        })
        .child(line);
    vec![hint.anchored_rect(name, Side::Top, rune::Align::Start, GAP)]
}
