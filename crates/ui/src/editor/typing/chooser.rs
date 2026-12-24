//! The list where a person chooses what an edit of the text does (docs/decisions/0178): the copies of Paste from History (E31).
//! A field looks for the words of a row, the arrows move over the rows, Enter and a press choose, Escape closes.

use rune::{
    El, Key, KeyEvent, Mods, PointerPress, ScrollSpec, TextEdit, TextStyle, Transition, Tx, col,
    row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, PRIVATE, Says as _, UI_TEXT_SIZE};

use super::{copies, copying};
use crate::{
    editor::{self, Editor},
    surface::{self, LIST_PADDING, ROW_HEIGHT, ROW_PADDING},
    window::State,
};

/// The keys of the card, of the layer under it, of its field and of its rows.
pub const CARD: &str = "editor-chooser";
const LAYER: &str = "editor-chooser-layer";
pub const FIELD: &str = "editor-chooser-field";
const ROWS: &str = "editor-chooser-rows";
const NOTE: &str = "editor-chooser-note";

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
const WIDTH: f32 = 560.;
/// The rows below this height scroll.
const MOST_HEIGHT: f32 = 420.;
/// How many rows Page Down goes over.
const PAGE: isize = 10;

pub fn row_key(index: usize) -> String {
    format!("editor-chooser-row-{index}")
}

/// What is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// One of the last copies, to paste it.
    Copies,
}

/// A row: what it shows, and which one it is of everything there is to choose from.
struct Choice {
    index: usize,
    label: String,
}

pub struct Chooser {
    /// The tab whose text is edited.
    tab: u64,
    purpose: Purpose,
    pub query: TextEdit,
    rows: Vec<Choice>,
    selected: usize,
}

/// Opens the list over the text in front. Whether there is one.
pub fn open(editor: &mut Editor, purpose: Purpose) -> bool {
    let Some(tab) = editor.front_mut() else {
        return false;
    };
    tab.edit.focused = false;
    let tab = tab.id;
    let mut query = TextEdit::new("");
    query.focused = true;
    editor.parts.typing.chooser = Some(Chooser {
        tab,
        purpose,
        query,
        rows: Vec::new(),
        selected: 0,
    });
    refresh(editor);
    true
}

/// Closes the list; the focus goes back to the text. Whether it was open.
pub fn close(editor: &mut Editor) -> bool {
    let was_open = editor.parts.typing.chooser.take().is_some();
    if was_open {
        editor::take_focus(editor);
    }
    was_open
}

/// Whether the keys go to the list, not to the text.
pub fn is_open(editor: &Editor) -> bool {
    editor.parts.typing.chooser.is_some()
}

/// The rows for the words in the field; the first one is the highlighted one.
pub fn refresh(editor: &mut Editor) {
    let part = &mut editor.parts.typing;
    let Some(chooser) = &mut part.chooser else {
        return;
    };
    let query = &chooser.query.text;
    chooser.rows = match chooser.purpose {
        Purpose::Copies => {
            let found = part.copies.found(query).into_iter();
            let row = |index| {
                let label = copies::row(&part.copies.get(index)?.text);
                Some(Choice { index, label })
            };
            found.filter_map(row).collect()
        }
    };
    chooser.selected = 0;
}

/// Does what the row stands for, in the text as it is now.
fn choose(s: &mut State, row: usize, tx: &mut Tx) {
    let editor = &mut s.editor;
    let Some(chooser) = &editor.parts.typing.chooser else {
        return;
    };
    let Some(index) = chooser.rows.get(row).map(|choice| choice.index) else {
        return;
    };
    let (tab, purpose) = (chooser.tab, chooser.purpose);
    close(editor);
    match purpose {
        Purpose::Copies => copying::paste_again(editor, tab, index, tx),
    }
}

/// Forgets the highlighted copy, as the reference does with Delete.
fn forget(editor: &mut Editor) {
    let part = &mut editor.parts.typing;
    let Some(chooser) = &part.chooser else {
        return;
    };
    let selected = chooser.selected;
    let Some(choice) = chooser.rows.get(selected) else {
        return;
    };
    match chooser.purpose {
        Purpose::Copies => part.copies.remove(choice.index),
    }
    refresh(editor);
    if let Some(chooser) = &mut editor.parts.typing.chooser {
        chooser.selected = selected.min(chooser.rows.len().saturating_sub(1));
    }
}

fn move_by(chooser: &mut Chooser, by: isize, tx: &mut Tx) {
    let count = chooser.rows.len() as isize;
    if count == 0 {
        return;
    }
    let next = chooser.selected as isize + by;
    let next = match by.abs() {
        1 => next.rem_euclid(count),
        _ => next.clamp(0, count - 1),
    };
    chooser.selected = next as usize;
    tx.scroll_into_view(row_key(chooser.selected));
}

/// A key in the field, before the field takes it.
fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::NONE {
        return false;
    }
    let Some(chooser) = &mut s.editor.parts.typing.chooser else {
        return false;
    };
    match event.key {
        Key::Down => move_by(chooser, 1, tx),
        Key::Up => move_by(chooser, -1, tx),
        Key::PageDown => move_by(chooser, PAGE, tx),
        Key::PageUp => move_by(chooser, -PAGE, tx),
        Key::Enter => {
            let selected = chooser.selected;
            choose(s, selected, tx);
        }
        // At the end of the words there is nothing in the field to delete.
        Key::Delete if chooser.query.focus == chooser.query.text.len() => {
            forget(&mut s.editor);
        }
        Key::Escape => {
            close(&mut s.editor);
        }
        _ => return false,
    }
    true
}

/// The list over the window, when it is open.
pub fn view(s: &State) -> Option<El> {
    let chooser = s.editor.parts.typing.chooser.as_ref()?;
    let look = &s.look;
    let (title, nothing) = match chooser.purpose {
        Purpose::Copies => (
            t!("editor.typing.copies.title"),
            t!("editor.typing.copies.nothing"),
        ),
    };
    let placeholder = t!("editor.typing.copies.placeholder");
    let field = text_input(&chooser.query, TEXT)
        .key(FIELD)
        .label(placeholder.clone())
        .single_line()
        .grow(1.)
        .placeholder(placeholder, look.muted())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.popup_text())
        .autofocus()
        .on_edit_opt(|s: &mut State| {
            let chooser = s.editor.parts.typing.chooser.as_mut();
            chooser.map(|chooser| &mut chooser.query)
        })
        .on_input_change(|s: &mut State, _tx: &mut Tx| refresh(&mut s.editor))
        .on_input_key(key);
    let card = surface::card(look.popup(), look);
    let mut card = surface::springs_in(card, Transition::scale(0.94))
        .key(CARD)
        .role("dialog")
        .label(title.clone())
        .w(WIDTH)
        .modal_tx(true, |s: &mut State, _tx: &mut Tx| {
            close(&mut s.editor);
        })
        .child(surface::query_row(field, look));
    if chooser.purpose == Purpose::Copies {
        // A password may be among the copies: no agent sees them (SEC-1).
        card = card.test_id(PRIVATE);
    }
    let card = match chooser.rows.is_empty() {
        true => card.child(
            text(nothing)
                .key(NOTE)
                .role("status")
                .px(16.)
                .py(12.)
                .font(TEXT)
                .color(look.muted()),
        ),
        false => card.child(rows(chooser, &title, look)),
    };
    Some(surface::over(LAYER, look, card))
}

fn rows(chooser: &Chooser, title: &str, look: &Look) -> El {
    let mut list = col()
        .key("editor-chooser-rows-content")
        .padding(LIST_PADDING);
    for (at, choice) in chooser.rows.iter().enumerate() {
        let is_on = at == chooser.selected;
        let label = choice.label.clone();
        list = list.child(
            row()
                .key(row_key(at))
                .role("option")
                .label(label.clone())
                .says_selected(is_on)
                .h(ROW_HEIGHT)
                .px(ROW_PADDING)
                .center_y()
                .radius(surface::ROW_RADIUS)
                .fill(surface::row_ground(is_on, look))
                .on_pointer_move(move |s: &mut State, _: PointerPress| {
                    if let Some(chooser) = &mut s.editor.parts.typing.chooser {
                        chooser.selected = at;
                    }
                })
                .on_press(move |s: &mut State, tx: &mut Tx| choose(s, at, tx))
                .child(text(label).truncate().font(TEXT).color(look.popup_text())),
        );
    }
    let height = chooser.rows.len() as f32 * ROW_HEIGHT + 2. * LIST_PADDING;
    col()
        .key(ROWS)
        .role("listbox")
        .label(title.to_owned())
        .h(height.min(MOST_HEIGHT))
        .scroll(ScrollSpec::default())
        .child(list)
}
