//! Several carets and what moves them (E10, E11, E12, E32, E33; docs/decisions/0179). Where the carets go is said by
//! functions of a text and its carets in the modules; here is what the commands and the keys do with the tab in front.

pub mod clones;
pub mod columns;
pub mod motion;
pub mod occurrences;
pub mod rectangle;

#[cfg(test)]
mod tests;

use rune::{Caret, Key, KeyEvent, Tx};

use self::{
    clones::Clones,
    occurrences::{Added, Carets},
    rectangle::Rectangle,
};
use super::{Editor, Tab, plugin, sight};
use crate::{
    key_contexts,
    palettes::{self, double_tap::Modifier},
    window::State,
};

pub const NEXT_OCCURRENCE: &str = "editor.select-next-occurrence";
pub const UNSELECT_OCCURRENCE: &str = "editor.unselect-occurrence";
pub const ALL_OCCURRENCES: &str = "editor.select-all-occurrences";
pub const CLONE_ABOVE: &str = "editor.clone-caret-above";
pub const CLONE_BELOW: &str = "editor.clone-caret-below";
pub const ENDS_OF_LINES: &str = "editor.add-carets-to-line-ends";
pub const COLUMN_MODE: &str = "editor.toggle-column-selection";

/// The commands with the keys of their titles, and where they work.
pub const COMMANDS: [(&str, &str, &str); 7] = [
    (
        NEXT_OCCURRENCE,
        "editor.carets.next_occurrence",
        key_contexts::EDITOR,
    ),
    (
        UNSELECT_OCCURRENCE,
        "editor.carets.unselect_occurrence",
        key_contexts::EDITOR,
    ),
    (
        ALL_OCCURRENCES,
        "editor.carets.all_occurrences",
        key_contexts::EDITOR,
    ),
    (
        CLONE_ABOVE,
        "editor.carets.clone_above",
        key_contexts::EDITOR,
    ),
    (
        CLONE_BELOW,
        "editor.carets.clone_below",
        key_contexts::EDITOR,
    ),
    (
        ENDS_OF_LINES,
        "editor.carets.ends_of_lines",
        key_contexts::EDITOR,
    ),
    (
        COLUMN_MODE,
        "editor.carets.column_mode",
        key_contexts::EDITOR,
    ),
];

/// The modifier whose second press, held, makes an arrow clone the caret (E12).
const CLONES: Modifier = match cfg!(target_os = "macos") {
    true => Modifier::Alt,
    false => Modifier::Ctrl,
};

/// What the commands remember of a tab.
#[derive(Debug, Default)]
pub struct Memory {
    clones: Clones,
    /// The carets as Add Selection for Next Occurrence left them, when it began with the word at the caret: only whole
    /// words are its occurrences then.
    of_words: Carets,
    rectangle: Rectangle,
}

/// Runs a command on the tab in front; `None`: not one of the carets.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> Option<bool> {
    let editor = &mut s.editor;
    Some(match command {
        NEXT_OCCURRENCE => put(editor, true, next_occurrence),
        UNSELECT_OCCURRENCE => put(editor, true, |tab| {
            let carets = occurrences::remove_last(&tab.edit.carets());
            // The ones that are left are still words.
            let of_words = tab.edit.carets() == tab.parts.carets.of_words;
            Some((carets, of_words))
        }),
        // The window stays where it is: the caret does.
        ALL_OCCURRENCES => put(editor, false, |tab| {
            let of_words = tab.edit.carets() == tab.parts.carets.of_words;
            let all = occurrences::all(&tab.edit.text, tab.edit.carets().first()?, of_words)?;
            Some((all, false))
        }),
        CLONE_ABOVE => clone(editor, true),
        CLONE_BELOW => clone(editor, false),
        ENDS_OF_LINES => put(editor, true, |tab| {
            let carets = clones::ends_of_lines(&tab.edit.text, &tab.edit.carets());
            Some((carets, false))
        }),
        COLUMN_MODE => rectangle::turn(editor),
        plugin::COPY | plugin::CUT => return copy(editor, command == plugin::CUT, tx),
        _ => return None,
    })
}

fn next_occurrence(tab: &mut Tab) -> Option<(Carets, bool)> {
    let carets = tab.edit.carets();
    let of_words = carets == tab.parts.carets.of_words;
    match occurrences::add_next(&tab.edit.text, &carets, of_words) {
        Added::Words(carets) => Some((carets, true)),
        Added::Next(carets) => Some((carets, of_words)),
        Added::Nothing => None,
    }
}

/// Puts the carets of the tab in front where `to` says, with whether they are words from now on; `follows`: the window
/// scrolls to the main one. Whether they were put.
fn put(
    editor: &mut Editor,
    follows: bool,
    to: impl FnOnce(&mut Tab) -> Option<(Carets, bool)>,
) -> bool {
    let Some(tab) = editor.front_mut().filter(|tab| !tab.is_composing()) else {
        return false;
    };
    let id = tab.id;
    let Some((carets, of_words)) = to(tab) else {
        return false;
    };
    let Some((main, others)) = carets.split_first() else {
        return false;
    };
    tab.edit.set_carets(*main, others.iter().copied());
    tab.parts.carets.of_words = match of_words {
        true => tab.edit.carets(),
        false => Vec::new(),
    };
    if follows {
        sight::want(editor, id);
    }
    editor.touched();
    true
}

/// Clone Caret Above and Clone Caret Below.
fn clone(editor: &mut Editor, above: bool) -> bool {
    let is_done = put(editor, true, |tab| {
        let (carets, tab_size) = (tab.edit.carets(), tab.indentation.size as usize);
        let clones = &mut tab.parts.carets.clones;
        let carets = clones.press(&tab.edit.text, &carets, above, tab_size)?;
        Some((carets, false))
    });
    if let Some(tab) = editor.front_mut().filter(|_| is_done) {
        let carets: Vec<Caret> = tab.edit.carets();
        tab.parts.carets.clones.left(carets);
    }
    is_done
}

/// Copy and Cut with several carets: the selection of each, a line for each. `None` for one caret: the editors copy it.
fn copy(editor: &mut Editor, cuts: bool, tx: &mut Tx) -> Option<bool> {
    let tab = editor.front_mut()?;
    if !tab.edit.has_extra_carets() || !tab.edit.has_any_selection() {
        return None;
    }
    tx.copy(tab.edit.selected_all());
    if cuts && !tab.is_composing() {
        tab.edit.insert("");
        editor.touched();
    }
    Some(true)
}

/// A key in the text, before the field and the keymap: an arrow while the modifier of the pair is held after a tap of it
/// clones the caret (E12); Shift and an arrow select a rectangle in the mode of the columns (E33).
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    if rectangle::key(&mut s.editor, event) {
        return true;
    }
    let above = match event.key {
        Key::Up => true,
        Key::Down => false,
        _ => return false,
    };
    if palettes::modifier_of_the_pair(s) != Some(CLONES) {
        return false;
    }
    clone(&mut s.editor, above);
    true
}
