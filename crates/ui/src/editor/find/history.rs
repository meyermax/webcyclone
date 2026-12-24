//! The list of the texts that were searched for, or put in the place of what was found, under the field with the focus
//! (E34, ED-73): Alt+Down opens it, the arrows go through it, Enter or a press takes a text, Escape closes it.

use std::ops::Range;

use rune::{Align, El, Key, KeyEvent, Mods, Side, TextStyle, Tx, row, text};
use rust_i18n::t;
use webcyclone_view_api::{Look, Says, UI_TEXT_SIZE};

use super::{Panel, open_panel, panel, view};
use crate::{
    editor::Editor,
    surface::{LIST_PADDING, ROW_RADIUS, card},
    window::State,
};

/// The key of the list, and of a row of it.
pub const LIST: &str = "find-history";

pub fn row_key(at: usize) -> String {
    format!("{LIST}-{at}")
}

/// So many rows are seen at once.
const ROWS: usize = 10;
const ROW: f32 = 24.;

/// The open list of a panel.
#[derive(Clone, Copy, Debug)]
pub struct History {
    /// Whether it is of the texts of the replacement.
    of_replacement: bool,
    selected: usize,
}

/// The rows that are seen: the selected one is among them.
fn seen(selected: usize, count: usize) -> Range<usize> {
    let first = (selected + 1).saturating_sub(ROWS);
    first..count.min(first + ROWS)
}

/// The texts of a list, the last one first.
fn texts(editor: &Editor, history: History) -> &[String] {
    let finding = &editor.parts.find;
    match history.of_replacement {
        true => finding.replacements.all(),
        false => finding.queries.all(),
    }
}

/// Opens the list of the field with the focus. Whether there is something in it.
pub fn open(editor: &mut Editor) -> bool {
    let Some(panel) = open_panel(editor) else {
        return false;
    };
    let history = History {
        of_replacement: panel.replacement.focused,
        selected: 0,
    };
    if texts(editor, history).is_empty() {
        return false;
    }
    if let Some(panel) = open_panel(editor) {
        panel.history = Some(history);
    }
    true
}

/// What a key does in an open list of texts.
pub(crate) enum Step {
    /// Another row is the one that Enter takes.
    To(usize),
    Take,
    Close,
    /// It is not a key of the list, which closes; the field gets the key.
    Other,
}

/// The key `event` in a list of `count` texts.
pub(crate) fn step(event: &KeyEvent, selected: usize, count: usize) -> Step {
    let is_plain = event.mods == Mods::NONE;
    match event.key {
        Key::Down if is_plain => Step::To((selected + 1) % count),
        Key::Up if is_plain => Step::To((selected + count - 1) % count),
        Key::Enter if is_plain => Step::Take,
        Key::Escape => Step::Close,
        Key::Modifier { .. } => Step::To(selected),
        _ => Step::Other,
    }
}

/// A key in a field of the panel while the list is open. Whether it was taken; one that is not of the list closes it.
pub fn key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let Some(mut history) = open_panel(editor).and_then(|panel| panel.history.take()) else {
        return false;
    };
    match step(event, history.selected, texts(editor, history).len()) {
        Step::To(selected) => history.selected = selected,
        Step::Take => {
            take(editor, history, history.selected);
            return true;
        }
        Step::Close => return true,
        Step::Other => return false,
    }
    if let Some(panel) = open_panel(editor) {
        panel.history = Some(history);
    }
    true
}

/// Puts a text of the list into its field.
fn take(editor: &mut Editor, history: History, at: usize) {
    let Some(new) = texts(editor, history).get(at).cloned() else {
        return;
    };
    let Some(panel) = open_panel(editor) else {
        return;
    };
    panel.history = None;
    let field = match history.of_replacement {
        true => &mut panel.replacement,
        false => &mut panel.query,
    };
    field.set_selection(0, field.text.len());
    field.insert(&new);
}

/// The list under its field.
pub fn overlay(s: &State) -> Option<El> {
    let tab = s.editor.front()?;
    let panel: &Panel = panel(tab)?;
    let history = panel.history?;
    let field = match history.of_replacement {
        true => view::REPLACEMENT,
        false => view::QUERY,
    };
    let texts = texts(&s.editor, history);
    let place = view::place(s, field, tab.id);
    let list = list(&s.look, texts, history.selected, place, move |s, at| {
        take(&mut s.editor, history, at);
    });
    Some(list)
}

/// A list of used texts under the element `place`; a press on one calls `take` with its number.
pub(crate) fn list(
    look: &Look,
    texts: &[String],
    selected: usize,
    place: String,
    take: impl Fn(&mut State, usize) + Copy + 'static,
) -> El {
    let seen = seen(selected, texts.len());
    let rows = seen.clone().zip(&texts[seen]).map(|(at, used)| {
        // The breaks of a text of several lines are seen as signs.
        let says = used.replace('\n', " ⏎ ");
        let is_on = at == selected;
        let line = row()
            .key(row_key(at))
            .role("option")
            .label(says.clone())
            .says_selected(is_on)
            .h(ROW)
            .px(8.)
            .center_y()
            .radius(ROW_RADIUS)
            .hover(look.hover())
            .keyboard_focus_only()
            .on_press(move |s: &mut State, _tx: &mut Tx| take(s, at))
            .child(
                text(says)
                    .font(TextStyle::new(UI_TEXT_SIZE, 420.))
                    .color(look.text())
                    .a11y_hidden(),
            );
        match is_on {
            true => line.fill(look.selected_row()),
            false => line,
        }
    });
    card(look.popup(), look)
        .key(LIST)
        .role("listbox")
        .preserve_focus_on_press(true)
        .label(t!("editor.find.history").into_owned())
        .min_w(view::FIELD_WIDTH)
        .max_w(480.)
        .px(LIST_PADDING)
        .py(LIST_PADDING)
        .children(rows)
        .anchored(place, Side::Bottom, Align::Start, 6.)
}
