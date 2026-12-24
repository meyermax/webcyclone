//! The card where a digit or a letter for the bookmark of the line of the caret is chosen (N39, NV-93, ⌥F3 of the
//! reference): a key chooses it at once, a press too. The ones that have a bookmark already are marked; choosing one
//! moves it here. Enter puts a bookmark without a sign on the line, or takes the bookmark off.

use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Transition, Tx, col, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{here, model::is_a_sign};
use crate::{
    editor::{self, Editor},
    surface,
    window::State,
};

/// The keys of the card, of the layer under it and of its field.
pub const CARD: &str = "bookmark-signs";
const LAYER: &str = "bookmark-signs-layer";
pub const FIELD: &str = "bookmark-signs-field";

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
/// The rows of the card, as the keys are on a keyboard.
const ROWS: [&str; 4] = ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
const SIDE: f32 = 30.;
const GAP: f32 = 4.;
const PADDING: f32 = 12.;

pub fn sign_key(sign: char) -> String {
    format!("bookmark-sign-{sign}")
}

/// The card while it is open: the line it is about.
pub struct Signs {
    pub tab: u64,
    path: String,
    line: u32,
    /// What is typed: a letter comes from it in any way of typing.
    typed: TextEdit,
}

/// Opens the card for the line of the caret.
pub(super) fn open(s: &mut State) {
    let Some((path, line)) = here(&mut s.editor) else {
        return;
    };
    let Some(tab) = s.editor.front_mut() else {
        return;
    };
    tab.edit.focused = false;
    let tab = tab.id;
    let mut typed = TextEdit::new("");
    typed.focused = true;
    s.editor.parts.bookmarks.signs = Some(Signs {
        tab,
        path,
        line,
        typed,
    });
}

/// Closes the card; the focus goes back to the text.
fn close(editor: &mut Editor) -> Option<Signs> {
    let signs = editor.parts.bookmarks.signs.take();
    if signs.is_some() {
        editor::take_focus(editor);
    }
    signs
}

/// The line gets the sign, or a plain bookmark.
fn choose(s: &mut State, sign: Option<char>) {
    let Some(signs) = close(&mut s.editor) else {
        return;
    };
    let Some(project) = &s.project else {
        return;
    };
    let mut bookmarks = project.bookmarks.bookmarks.lock();
    match sign {
        Some(sign) => bookmarks.sign(&signs.path, signs.line, sign),
        None => bookmarks.toggle(&signs.path, signs.line),
    }
}

/// A letter was typed: the first one that is a sign is chosen, others are forgotten.
fn typed(s: &mut State, _tx: &mut Tx) {
    let Some(signs) = &mut s.editor.parts.bookmarks.signs else {
        return;
    };
    let mut letters = signs.typed.text.chars().map(|it| it.to_ascii_uppercase());
    let sign = letters.find(|sign| is_a_sign(*sign));
    match sign {
        Some(sign) => choose(s, Some(sign)),
        None => {
            signs.typed = TextEdit::new("");
            signs.typed.focused = true;
        }
    }
}

fn key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    if event.mods != Mods::NONE {
        return false;
    }
    match event.key {
        Key::Enter => choose(s, None),
        Key::Escape => {
            close(&mut s.editor);
        }
        _ => return false,
    }
    true
}

/// The card over the window, when it is open.
pub fn view(s: &State) -> Option<El> {
    let signs = s.editor.parts.bookmarks.signs.as_ref()?;
    let bookmarks = s.project.as_ref()?.bookmarks.bookmarks.lock();
    let look = &s.look;
    let title = t!("editor.bookmarks.signs.title");
    let hint = t!("editor.bookmarks.signs.hint");
    let field = text_input(&signs.typed, TEXT)
        .key(FIELD)
        .label(hint.clone())
        .single_line()
        .grow(1.)
        .placeholder(hint, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .autofocus()
        .on_edit_opt(|s: &mut State| {
            let signs = s.editor.parts.bookmarks.signs.as_mut();
            signs.map(|signs| &mut signs.typed)
        })
        .on_input_change(typed)
        .on_input_key(key);
    let own = bookmarks.at(&signs.path, signs.line);
    let own = own.and_then(|bookmark| bookmark.sign);
    let rows = ROWS.map(|signs| {
        let buttons = signs.chars().map(|sign| {
            let there = bookmarks.signed(sign);
            let place = there.map(|it| format!("{}:{}", it.path, it.line + 1));
            button(sign, own == Some(sign), place, look)
        });
        row().gap(GAP).justify_center().children(buttons)
    });
    let width = 10. * SIDE + 9. * GAP + 2. * PADDING;
    let card = surface::card(look.popup(), look);
    let card = surface::springs_in(card, Transition::scale(0.94))
        .key(CARD)
        .role("dialog")
        .label(title)
        .w(width)
        .modal_tx(true, |s: &mut State, _tx: &mut Tx| {
            close(&mut s.editor);
        })
        .child(surface::query_row(field, look))
        .child(col().gap(GAP).padding(PADDING).children(rows));
    Some(surface::over(LAYER, look, card))
}

/// A sign; `place`: the bookmark that has it.
fn button(sign: char, is_own: bool, place: Option<String>, look: &Look) -> El {
    let name = match &place {
        Some(place) => t!("editor.bookmarks.signs.taken", sign = sign, place = place).into_owned(),
        None => sign.to_string(),
    };
    let ground = match (is_own, &place) {
        (true, _) => look.selected_row(),
        (_, Some(_)) => look.button_hover(),
        _ => rune::Color::TRANSPARENT,
    };
    row()
        .key(sign_key(sign))
        .role("button")
        .label(name.clone())
        .help(name)
        .says_selected(is_own)
        .size(SIDE, SIDE)
        .center()
        .radius(surface::ROW_RADIUS)
        .fill(ground)
        .hover(look.button_hover())
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut State, _: &mut Tx| choose(s, Some(sign)))
        .child(text(sign.to_string()).font(TEXT).color(look.popup_text()))
}
