//! The keys of Cyclic Expand Word (E43, docs/decisions/0181) in the text in front: the rules are in
//! `templates::expand_word`. A word after a word takes the place of the one before, so all of them are one step of
//! undo.

use crate::editor::{Editor, templates::expand_word::Expanding};

use super::Put;

pub const EXPAND_WORD: &str = "editor.expand-word";
pub const EXPAND_WORD_BACK: &str = "editor.expand-word-back";

/// The word that is in the text now, until the text or the caret is another one.
#[derive(Debug)]
pub struct Shown {
    words: Expanding,
    tab: u64,
    version: u32,
    caret: usize,
    /// Whether a word is there, not the letters alone: it is a step of undo.
    is_put: bool,
}

/// Puts the next word, or the one before.
pub fn expand(editor: &mut Editor, forward: bool) {
    super::super::follow_the_front(editor);
    let last = editor.parts.completion.word.take();
    let Some(tab) = editor.front() else {
        return;
    };
    if tab.edit.has_extra_carets() || tab.edit.anchor != tab.edit.focus || tab.is_composing() {
        return;
    }
    let id = tab.id;
    let is_here = |shown: &Shown| {
        (shown.tab, shown.version, shown.caret) == (id, tab.version, tab.edit.focus)
    };
    let words = match last.filter(is_here) {
        Some(shown) => {
            if shown.is_put
                && let Some(tab) = editor.tab_mut(id)
            {
                tab.edit.undo();
                super::heard(editor, id);
            }
            Some(shown.words)
        }
        None => {
            let others = editor.tabs.iter().filter(|tab| tab.id != id);
            let others = others.map(|tab| tab.snapshot.clone()).collect();
            Expanding::new(tab.snapshot.clone(), tab.edit.focus, others, forward)
        }
    };
    let Some(mut words) = words else {
        return;
    };
    let letters = words.letters.clone();
    let Some(word) = words.step(forward).map(str::to_owned) else {
        return;
    };
    let is_put = word.len() > letters.len()
        && super::put(editor, id, letters.clone(), &Put::Text(word), Vec::new());
    if !is_put && let Some(tab) = editor.tab_mut(id) {
        tab.edit.set_caret(letters.end);
        super::heard(editor, id);
        editor.touched();
    }
    editor.language.close();
    let shown = editor.front().map(|tab| Shown {
        words,
        tab: id,
        version: tab.version,
        caret: tab.edit.focus,
        is_put,
    });
    editor.parts.completion.word = shown;
}
