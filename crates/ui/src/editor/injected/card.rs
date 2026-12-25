//! The card with the text of a string (LG-086): without the escapes and the quotes, in the colors of its language. ⌘⏎ and the
//! button put it back into the code with the escapes it needs there, as one step of undo.

use std::ops::Range;

use rune::{El, Key, KeyEvent, TextEdit, TextStyle, Transition, Tx, TxHandler, col, row, text};
use rune_kit::CodeEditor;
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::UI_TEXT_SIZE;

use super::{find::Injection, languages::Embedded};
use crate::{
    color_schemes, dialog,
    editor::{self, Editor, Tab, code, completion, regexp::unescaped},
    scroll_bars,
    surface::{self, CONTROL_RADIUS},
    window::State,
};

/// The keys of the card, for the tests and the scenarios.
pub const CARD: &str = "fragment-card";
const LAYER: &str = "fragment-layer";
pub const FIELD: &str = "fragment-field";
pub const SAVE: &str = "fragment-save";
pub const CANCEL: &str = "fragment-cancel";

const WIDTH: f32 = 760.;
const HEIGHT: f32 = 360.;

/// How a string is written in the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// Between these quotes, on one line.
    Quoted(char),
    Template,
    /// As it is in the code: what stands there could not be written back letter by letter.
    Raw,
}

pub struct Card {
    /// The tab with the string, and the version of its text.
    tab: u64,
    version: u32,
    /// What is between the quotes.
    inside: Range<usize>,
    form: Form,
    language: Option<&'static Embedded>,
    before: String,
    pub field: TextEdit,
}

/// The end of the code of `${…}` that starts at a byte of a text; `None`: it has none.
fn end_of_the_hole(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0_i32;
    for (at, letter) in text[start..].char_indices() {
        depth += match letter {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        if letter == '}' && depth == 0 {
            return Some(start + at + 1);
        }
    }
    None
}

/// A template by its pieces: the text, and `true` for what stays as it is — the code in it and `\${`.
fn pieces(text: &str, in_the_code: bool) -> Vec<(&str, bool)> {
    let mut pieces = Vec::new();
    let mut at = 0;
    let mut from = 0;
    while at < text.len() {
        let rest = &text[at..];
        let kept = if rest.starts_with("\\${") {
            Some(at + 3)
        } else if rest.starts_with("${") {
            end_of_the_hole(text, at)
        } else {
            None
        };
        if let Some(end) = kept {
            pieces.push((&text[from..at], false));
            pieces.push((&text[at..end], true));
            (at, from) = (end, end);
            continue;
        }
        let mut letters = rest.chars();
        let first = letters.next().map_or(1, char::len_utf8);
        // An escape is one piece: its second letter begins nothing.
        let second = letters
            .next()
            .filter(|_| in_the_code && rest.starts_with('\\'));
        at += first + second.map_or(0, char::len_utf8);
    }
    pieces.push((&text[from..], false));
    pieces
}

/// What stands between the quotes, as the person edits it.
pub(super) fn shown(code: &str, form: Form) -> String {
    match form {
        Form::Raw => code.to_owned(),
        Form::Quoted(_) => unescaped(code),
        Form::Template => pieces(code, true)
            .into_iter()
            .map(|(piece, is_kept)| match is_kept {
                true => piece.to_owned(),
                false => unescaped(piece),
            })
            .collect(),
    }
}

/// The text of the person as it stands between the quotes.
pub(super) fn written(text: &str, form: Form) -> String {
    let escaped = |piece: &str, quote: char| {
        let mut code = String::with_capacity(piece.len());
        for letter in piece.chars() {
            match letter {
                '\\' => code.push_str("\\\\"),
                '\n' if quote != '`' => code.push_str("\\n"),
                '\r' if quote != '`' => code.push_str("\\r"),
                '\t' if quote != '`' => code.push_str("\\t"),
                letter if letter == quote => {
                    code.push('\\');
                    code.push(letter);
                }
                letter => code.push(letter),
            }
        }
        code
    };
    match form {
        Form::Raw => text.to_owned(),
        Form::Quoted(quote) => escaped(text, quote),
        Form::Template => pieces(text, false)
            .into_iter()
            .map(|(piece, is_kept)| match is_kept {
                true => piece.to_owned(),
                false => escaped(piece, '`'),
            })
            .collect(),
    }
}

/// How a string is edited: without its escapes when they can be written back as they were.
pub(super) fn form_of(literal: &str, inside: &str) -> Form {
    let form = match literal.chars().next() {
        Some('`') => Form::Template,
        Some(quote) => Form::Quoted(quote),
        None => Form::Raw,
    };
    match written(&shown(inside, form), form) == inside {
        true => form,
        false => Form::Raw,
    }
}

/// Opens the card with the string of a range of the text in front.
pub(super) fn open(s: &mut State, range: Range<usize>, injection: Option<Injection>) {
    let Some(tab) = s.editor.front_mut() else {
        return;
    };
    let literal = &tab.snapshot[range.clone()];
    let mark = literal.chars().next().unwrap_or('`');
    // A string that has no end on its line is not finished.
    let Some(content) = literal
        .strip_prefix(mark)
        .and_then(|rest| rest.strip_suffix(mark))
    else {
        return;
    };
    let form = form_of(literal, content);
    let before = shown(content, form);
    let mut field = TextEdit::new(before.clone());
    field.set_return_inserts_newline(true);
    field.focused = true;
    tab.edit.focused = false;
    let card = Card {
        tab: tab.id,
        version: tab.version,
        inside: range.start + mark.len_utf8()..range.end - mark.len_utf8(),
        form,
        language: injection.map(|injection| injection.language),
        before,
        field,
    };
    s.editor.parts.injected.card = Some(card);
}

/// Closes the card; the focus goes back to the text.
pub fn close(editor: &mut Editor) {
    if editor.parts.injected.card.take().is_some() {
        editor::take_focus(editor);
    }
}

/// Puts the text of the card into the string and closes the card.
fn save(s: &mut State) {
    let editor = &mut s.editor;
    let Some(card) = &editor.parts.injected.card else {
        return;
    };
    let is_the_same = |tab: &Tab| tab.version == card.version;
    let fits = editor.tab(card.tab).is_some_and(is_the_same);
    let text = card.field.text.as_str();
    let is_another_one = text != card.before;
    let (tab, inside, code) = (card.tab, card.inside.clone(), written(text, card.form));
    close(editor);
    if fits && is_another_one {
        completion::put(
            editor,
            tab,
            inside,
            &completion::Put::Text(code),
            Vec::new(),
        );
    }
}

/// A key in the card, before its field takes it.
fn key(s: &mut State, event: &KeyEvent) -> bool {
    let mods = event.mods;
    match event.key {
        Key::Escape if !(mods.cmd || mods.ctrl || mods.alt || mods.shift) => {
            close(&mut s.editor);
        }
        Key::Enter if (mods.cmd || mods.ctrl) && !mods.alt && !mods.shift => save(s),
        _ => return false,
    }
    true
}

/// The card over the window, when it is open.
pub fn view(s: &State) -> Option<El> {
    let card = s.editor.parts.injected.card.as_ref()?;
    let look = &s.look;
    let title = match card.language {
        Some(language) => t!("editor.injected.title_of", language = language.name),
        None => t!("editor.injected.title"),
    }
    .into_owned();
    let on_code = color_schemes::on_code(look);
    let lexer = card.language.map(|language| language.lexer.to_owned());
    let field = CodeEditor::new(&card.field)
        .language_opt(lexer)
        .syntax_theme(code::syntax_theme(&on_code, "typescript"))
        .style(s.code_font.style())
        .plain()
        .line_numbers(false)
        .highlight_active_line(false)
        .internal_scroll(false)
        .padding(10., 8.)
        .key(FIELD)
        .label(title.clone())
        .caret_color(look.color(ColorRole::Caret))
        .selection_color(look.color(ColorRole::Selection))
        .on_edit_opt(|s: &mut State| {
            let card = s.editor.parts.injected.card.as_mut();
            card.map(|card| &mut card.field)
        })
        .on_key(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| key(s, event))
        .build(&code::kit(&on_code, "typescript"))
        .grow(1.)
        .min_w(0.)
        .min_h(HEIGHT - 2.)
        .autofocus();
    let place = col()
        .key("fragment-place")
        .w_full()
        .h(HEIGHT)
        .radius(CONTROL_RADIUS)
        .clip_rounded(CONTROL_RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .focus_within_ring(2., 0., look.color(ColorRole::FocusBorder).alpha(0.5))
        .scroll_xy()
        .child(field);
    let close_it = |s: &mut State, _tx: &mut Tx| close(&mut s.editor);
    let cross = surface::cross(
        &dialog::cross_key(CARD),
        t!("dialog.close").into_owned(),
        look,
        TxHandler::new(close_it),
    );
    let cancel = t!("editor.injected.cancel").into_owned();
    let words = t!("editor.injected.save").into_owned();
    let buttons = row()
        .justify_end()
        .gap(8.)
        .child(dialog::button(look, CANCEL, cancel, false, close_it))
        .child(dialog::button(look, SAVE, words, true, |s, _| save(s)));
    let note = (card.form == Form::Raw).then(|| {
        text(t!("editor.injected.raw").into_owned())
            .wrap()
            .font(TextStyle::new(UI_TEXT_SIZE, 420.))
            .color(look.muted())
    });
    let whole = surface::springs_in(
        surface::card(look.editor_card(), look),
        Transition::scale(0.94),
    )
    .key(CARD)
    .role("dialog")
    .label(title.clone())
    .w(WIDTH)
    .padding(16.)
    .gap(12.)
    .modal_tx(true, close_it)
    .child(
        text(title)
            .role("heading")
            .font(TextStyle::new(16., 600.))
            .color(look.text()),
    )
    .children(note)
    .child(scroll_bars::down(place, look))
    .child(buttons)
    .child(cross);
    Some(surface::over(LAYER, look, whole))
}
