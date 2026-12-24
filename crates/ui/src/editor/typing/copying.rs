//! Copy, Cut and Paste of the text in front (E6, docs/decisions/0178): what the clipboard gets and what comes from it. The
//! field, the commands and the menu of the program come here, so that a copied line is a line however it is pasted.

use rune::Tx;

use super::{
    change,
    clipboard::{self, LineGoes},
    commands::{self, Here},
    smart_keys::{self, Pasting},
};
use crate::{editor::Editor, window::State};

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

/// What the part knows of the clipboard.
#[derive(Default)]
pub struct Copied {
    /// The last text that was copied as whole lines, without a selection. Another program may have copied since: it is a
    /// line only while the clipboard has the same text.
    lines: Option<String>,
    /// The last text that was copied from the words of a string (E30), and has its backslashes.
    of_a_string: Option<String>,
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
        let main = here.carets.first();
        let is_of_a_string = main.is_some_and(|caret| {
            smart_keys::is_in_a_string(here.text, change::range_of(caret).start, here.language)
        });
        tx.copy(selected.clone());
        editor.parts.typing.copied = Copied {
            lines: None,
            of_a_string: is_of_a_string.then_some(selected),
        };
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
    editor.parts.typing.copied = Copied {
        lines: Some(lines),
        of_a_string: None,
    };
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
    let copied = &editor.parts.typing.copied;
    let is_lines = copied.lines.as_deref() == Some(content.as_str());
    let is_of_a_string = copied.of_a_string.as_deref() == Some(content.as_str());
    let Some(here) = Here::of(editor, id) else {
        return false;
    };
    let as_lines = is_lines.then(|| {
        let goes = LineGoes::of(&here.choice(PASTE_COPIED_LINE));
        clipboard::paste_lines(here.text, &here.carets, &content, goes)
    });
    let change = as_lines.flatten().unwrap_or_else(|| {
        let rules = Pasting {
            escapes: !is_of_a_string && here.is_on(PASTE_ESCAPES),
            stars: here.is_on(PASTE_STARS),
            jsx: here.is_on(PASTE_JSX),
        };
        let suited = match here.carets.as_slice() {
            [caret] => smart_keys::pasted(here.text, caret, here.language, &content, rules),
            _ => None,
        };
        clipboard::insert(here.text, &here.carets, suited.as_ref().unwrap_or(&content))
    });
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
