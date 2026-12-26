//! Copy, Cut and Paste of the text in front (E6, docs/decisions/0178): what the clipboard gets and what comes from it. The
//! field, the commands and the menu of the program come here, so that a copied line is a line however it is pasted.

use rune::Tx;

use super::{
    change,
    chooser::{self, Purpose},
    clipboard::{self, LineGoes},
    commands::{self, Here},
    copies::Kind,
    smart_keys::{self, Pasting},
};
use crate::{
    editor::{
        Editor, data, http,
        source::{aligning, imports::carried},
    },
    window::State,
};

/// Whether Copy and Cut without a selection take the line of the caret.
pub const COPY_LINE: &str = "editor.copy-line-without-selection";
/// Whether the line that Copy took without a selection is selected.
pub const SELECT_COPIED_LINE: &str = "editor.select-copied-line";
/// Where such a line goes when it is pasted: one of [`LineGoes::CHOICES`].
pub const PASTE_COPIED_LINE: &str = "editor.paste-copied-line";

/// Whether a text pasted into a string gets the backslashes it needs there.
pub const PASTE_ESCAPES: &str = "editor.paste-escapes-in-strings";
/// Whether the lines pasted into a documentation get their stars.
pub const PASTE_STARS: &str = "editor.paste-continues-comment";
/// Whether HTML pasted into JSX gets the names and the ends JSX wants.
pub const PASTE_JSX: &str = "editor.paste-html-as-jsx";

/// How many of the last copies Paste from History has.
pub const KEPT_COPIES: &str = "editor.kept-copies";

/// Copies what is selected in front, or its lines without a selection; `cut`: takes it out of the text. Whether there was
/// anything to copy.
pub fn copy(s: &mut State, cut: bool, tx: &mut Tx) -> bool {
    let editor = &mut s.editor;
    let Some(tab) = editor.front() else {
        return false;
    };
    if tab.is_composing() {
        return false;
    }
    let id = tab.id;
    let selected = tab.edit.selected_all();
    let Some(here) = Here::of(editor, id) else {
        return false;
    };
    if !selected.is_empty() {
        let change = cut.then(|| clipboard::insert(here.text, &here.carets, ""));
        let main = here.carets.first();
        let is_of_a_string = main.is_some_and(|caret| {
            smart_keys::is_in_a_string(here.text, change::range_of(caret).start, here.language)
        });
        let kind = match is_of_a_string {
            true => Kind::OfAString,
            false => Kind::Text,
        };
        let limit = here.kept_copies();
        editor.parts.typing.copies.add(&selected, kind, limit);
        carried::copied(editor, id, &selected);
        tx.copy(selected);
        if let Some(change) = change {
            commands::make(editor, id, &change);
        }
        return true;
    }
    if !here.is_on(COPY_LINE) {
        return false;
    }
    let Some(lines) = clipboard::lines(here.text, &here.carets) else {
        return false;
    };
    let change = match cut {
        true => Some(super::lines::delete(here.text, &here.carets)),
        false => here
            .is_on(SELECT_COPIED_LINE)
            .then(|| clipboard::select_lines(here.text, &here.carets)),
    };
    let limit = here.kept_copies();
    editor.parts.typing.copies.add(&lines, Kind::Lines, limit);
    carried::copied(editor, id, &lines);
    tx.copy(lines);
    if let Some(change) = change {
        commands::make(editor, id, &change);
    }
    true
}

/// Puts a text into the tab as Paste does. Whether the tab took it.
pub fn paste(editor: &mut Editor, id: u64, content: &str) -> bool {
    let content = content.replace("\r\n", "\n");
    if content.is_empty() {
        return false;
    }
    let kind = editor.parts.typing.copies.kind_of(&content);
    let Some(here) = Here::of(editor, id) else {
        return false;
    };
    let content = http::pasted(here.language, &content).into_owned();
    // A copied line goes to a line of its own, whatever stands at the caret.
    let suited = (kind != Some(Kind::Lines)).then(|| data::pasted(&here, &content));
    let content = suited.flatten().unwrap_or(content);
    let as_lines = (kind == Some(Kind::Lines)).then(|| {
        let goes = LineGoes::of(&here.choice(PASTE_COPIED_LINE));
        clipboard::paste_lines(here.text, &here.carets, &content, goes)
    });
    let change = as_lines.flatten().unwrap_or_else(|| {
        let rules = Pasting {
            escapes: kind != Some(Kind::OfAString) && here.is_on(PASTE_ESCAPES),
            stars: here.is_on(PASTE_STARS),
            jsx: here.is_on(PASTE_JSX),
        };
        let suited = match here.carets.as_slice() {
            [caret] => smart_keys::pasted(here.text, caret, here.language, &content, rules),
            _ => None,
        };
        clipboard::insert(here.text, &here.carets, suited.as_ref().unwrap_or(&content))
    });
    aligning::paste(editor, id, &content, change)
}

/// The command Paste: the clipboard answers later, and the text goes to the tab it was asked for.
pub fn ask_to_paste(editor: &Editor, tx: &mut Tx) {
    let Some(id) = editor.front().map(|tab| tab.id) else {
        return;
    };
    tx.read_clipboard(move |s: &mut State, content, _tx| {
        paste(&mut s.editor, id, content.text());
    });
}

/// Paste from History: the list of the last copies over the text in front, with what another program copied since.
pub fn ask_to_choose(editor: &mut Editor, tx: &mut Tx) {
    if !chooser::open(editor, Purpose::Copies, Vec::new()) {
        return;
    }
    tx.read_clipboard(|s: &mut State, content, _tx| {
        let editor = &mut s.editor;
        // It was closed before the clipboard answered.
        if !chooser::is_open(editor) {
            return;
        }
        let front = editor.front().map(|tab| tab.id);
        let limit = front.and_then(|id| Some(Here::of(editor, id)?.kept_copies()));
        if let Some(limit) = limit {
            let copies = &mut editor.parts.typing.copies;
            copies.found_in_the_clipboard(content.text(), limit);
            chooser::refresh(editor);
        }
    });
}

/// Pastes a copy of the history, which becomes the last one and what the clipboard has.
pub fn paste_again(editor: &mut Editor, id: u64, index: usize, tx: &mut Tx) {
    let Some(copy) = editor.parts.typing.copies.get(index).cloned() else {
        return;
    };
    let Some(limit) = Here::of(editor, id).map(|here| here.kept_copies()) else {
        return;
    };
    let copies = &mut editor.parts.typing.copies;
    copies.add(&copy.text, copy.kind, limit);
    tx.copy(copy.text.clone());
    paste(editor, id, &copy.text);
}
