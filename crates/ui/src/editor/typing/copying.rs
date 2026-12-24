//! Copy, Cut and Paste of the text in front (E6, docs/decisions/0178): what the clipboard gets and what comes from it. The
//! field, the commands and the menu of the program come here, so that a copied line is a line however it is pasted.

use rune::Tx;

use super::{
    clipboard::{self, LineGoes},
    commands::{self, Here},
};
use crate::{editor::Editor, window::State};

/// Whether Copy and Cut without a selection take the line of the caret.
pub const COPY_LINE: &str = "editor.copy-line-without-selection";
/// Whether the line that Copy took without a selection is selected.
pub const SELECT_COPIED_LINE: &str = "editor.select-copied-line";
/// Where such a line goes when it is pasted: one of [`LineGoes::CHOICES`].
pub const PASTE_COPIED_LINE: &str = "editor.paste-copied-line";

/// What the part knows of the clipboard.
#[derive(Default)]
pub struct Copied {
    /// The last text that was copied as whole lines, without a selection. Another program may have copied since: it is a
    /// line only while the clipboard has the same text.
    lines: Option<String>,
}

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
        tx.copy(selected);
        editor.parts.typing.copied.lines = None;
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
    tx.copy(lines.clone());
    editor.parts.typing.copied.lines = Some(lines);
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
    let is_lines = editor.parts.typing.copied.lines.as_deref() == Some(content.as_str());
    let Some(here) = Here::of(editor, id) else {
        return false;
    };
    let as_lines = is_lines.then(|| {
        let goes = LineGoes::of(&here.choice(PASTE_COPIED_LINE));
        clipboard::paste_lines(here.text, &here.carets, &content, goes)
    });
    let change = as_lines
        .flatten()
        .unwrap_or_else(|| clipboard::insert(here.text, &here.carets, &content));
    commands::make(editor, id, &change)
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
