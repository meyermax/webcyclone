//! A question over the window: its words, its buttons and the focus on the heading, so that Space and Return of somebody
//! who typed on press no button (the question of trust, docs/decisions/0025; the questions before leaving, 0073). Escape
//! and a press outside of it are the answer that changes nothing.

use rune::{Cursor, El, Key, KeyEvent, TextStyle, Transition, Tx, TxHandler, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, PRIVATE, Says as _};

use crate::{
    surface::{self, Face},
    tool_windows::check_box,
    window::State,
};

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

/// The key of the cross of a question.
pub(crate) fn cross_key(card: &str) -> String {
    format!("{card}-close")
}

/// The card with the question; `close` answers that nothing changes.
pub(crate) fn card(
    look: &Look,
    words: Words,
    close: impl Fn(&mut State) + Clone + 'static,
    buttons: impl IntoIterator<Item = El>,
) -> El {
    card_with(look, words, close, None, buttons)
}

/// The card with something to choose between the words and the buttons.
pub(crate) fn card_with(
    look: &Look,
    words: Words,
    close: impl Fn(&mut State) + Clone + 'static,
    choice: Option<El>,
    buttons: impl IntoIterator<Item = El>,
) -> El {
    let mut footer = row().justify_end().gap(8.);
    for button in buttons {
        footer = footer.child(button);
    }
    let pressed = close.clone();
    let cross = surface::cross(
        &cross_key(words.key),
        t!("dialog.close").into_owned(),
        look,
        TxHandler::new(move |s: &mut State, _tx: &mut Tx| pressed(s)),
    );
    let card = surface::card(look.editor_card(), look);
    surface::springs_in(card, Transition::scale(0.94))
        .key(words.key.to_owned())
        .role("alertdialog")
        .label(words.title.to_owned())
        .w(448.)
        .padding(16.)
        .gap(16.)
        .modal(true, close)
        .child(
            text(words.title)
                .key(words.title_key.to_owned())
                .role("heading")
                // The focus comes here: the first of the card that takes it.
                .focusable(true)
                .wrap()
                .pr(24.)
                .font(TextStyle::new(16., 600.))
                .color(look.text()),
        )
        .child({
            let detail = text(words.detail)
                .key(words.detail_key.to_owned())
                .wrap()
                .font(TextStyle::new(14., 400.))
                .color(look.text());
            match words.is_private {
                true => detail.test_id(PRIVATE),
                false => detail,
            }
        })
        .children(choice)
        .child(footer)
        .child(cross)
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

/// The layer over the window, which it dims, with the card in it.
pub(crate) fn layer(key: &str, look: &Look, card: El) -> El {
    surface::over(key, look, card)
}

/// Something the person may want or not, for the place between the words and the buttons. Return does not press it.
pub(crate) fn check(
    look: &Look,
    key: &str,
    label: String,
    is_on: bool,
    pressed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .role("checkbox")
        .says_checked(is_on)
        .label(label.clone())
        .gap(8.)
        .center_y()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .no_press_on_return()
        .on_press(TxHandler::new(pressed))
        .child(check_box(is_on, look).a11y_hidden())
        .child(
            text(label)
                .font(TextStyle::new(13., 400.))
                .color(look.text())
                .wrap()
                .shrink()
                .a11y_hidden(),
        )
}

/// A button with a text: the filled one is the one the person is expected to press.
pub(crate) fn button(
    look: &Look,
    key: &str,
    label: String,
    is_main: bool,
    pressed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let face = if is_main { Face::Main } else { Face::Plain };
    surface::button(key, label, face, look, TxHandler::new(pressed))
}
