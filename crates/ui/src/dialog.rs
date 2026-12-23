//! A question over the window: its words, its buttons and the focus on the heading, so that Space and Return of somebody
//! who typed on press no button (the question of trust, docs/decisions/0025; the questions before leaving, 0073). Escape
//! and a press outside of it are the answer that changes nothing.

use rune::{Color, El, Key, KeyEvent, TextStyle, Transition, Tx, col, el, row, text};
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, PRIVATE};

use crate::window::State;

/// The keys and the words of a question.
pub(crate) struct Words<'a> {
    pub key: &'a str,
    /// The key of the heading: its text is the question.
    pub title_key: &'a str,
    pub title: &'a str,
    pub detail_key: &'a str,
    pub detail: &'a str,
    /// Plugins wrote a part of the detail, one of them may show there what no agent reads (docs/decisions/0165).
    pub is_private: bool,
}

/// The card with the question; `close` answers that nothing changes.
pub(crate) fn card(
    look: &Look,
    words: Words,
    close: impl Fn(&mut State) + 'static,
    buttons: impl IntoIterator<Item = El>,
) -> El {
    let mut footer = row().justify_end().gap(8.);
    for button in buttons {
        footer = footer.child(button);
    }
    col()
        .key(words.key.to_owned())
        .role("alertdialog")
        .label(words.title.to_owned())
        .w(460.)
        .padding(20.)
        .gap(12.)
        .radius(12.)
        .continuous_corners()
        .backdrop_blur(30.)
        .fill(look.popup().alpha(if look.dark { 0.86 } else { 0.92 }))
        .border(1., look.border())
        .shadow(22., 60., Color::BLACK.alpha(0.35))
        .transition(Transition::scale(0.94).combined(Transition::opacity()))
        .modal(true, close)
        .child(
            text(words.title)
                .key(words.title_key.to_owned())
                .role("heading")
                // The focus comes here: the first of the card that takes it.
                .focusable(true)
                .wrap()
                .font(TextStyle::new(15., 600.))
                .color(look.text()),
        )
        .child({
            let detail = text(words.detail)
                .key(words.detail_key.to_owned())
                .wrap()
                .font(TextStyle::new(13., 420.))
                .color(look.muted());
            match words.is_private {
                true => detail.test_id(PRIVATE),
                false => detail,
            }
        })
        .child(footer)
}

/// Return closes the question, whatever has the focus: nobody who types on loses anything by it.
pub(crate) fn return_closes(card: El, close: impl Fn(&mut State) + 'static) -> El {
    card.key_layer(move |s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
        let is_return = matches!(event.key, Key::Enter);
        if is_return {
            close(s);
        }
        is_return
    })
}

/// The layer over the window with the card in its middle.
pub(crate) fn layer(key: &str, card: El) -> El {
    el().key(key.to_owned())
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .fill(Color::BLACK.alpha(0.2))
        .child(card)
}

/// A button with a text: the filled one is the one the person is expected to press.
pub(crate) fn button(
    look: &Look,
    key: &str,
    label: String,
    is_main: bool,
    pressed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let accent = look.accent();
    let (fill, border, color) = match is_main {
        true => (accent, accent, look.color(ColorRole::AccentForeground)),
        false => (Color::TRANSPARENT, look.border(), look.text()),
    };
    let hovered = match is_main {
        true => accent.alpha(0.85),
        false => look.hover(),
    };
    row()
        .key(key.to_owned())
        .h(28.)
        .px(14.)
        .center()
        .radius(6.)
        .fill(fill)
        .border(1., border)
        .hover(hovered)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .on_press(pressed)
        .child(
            text(label)
                .font(TextStyle::new(13., 500.))
                .color(color)
                .a11y_hidden(),
        )
}
