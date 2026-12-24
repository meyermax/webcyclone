//! Several carets and what moves them (E10, E11, E12, E32, E33; docs/decisions/0179). Where the carets go is said by
//! functions of a text and its carets in the modules; here is what the commands and the keys do with the tab in front.

pub mod around;
pub mod chosen;
pub mod clones;
pub mod columns;
pub mod completion;
pub mod motion;
pub mod occurrences;
pub mod rectangle;

#[cfg(test)]
mod tests;

use std::ops::Range;

use rune::{Caret, Key, KeyEvent, Mods, Tx};
use webcyclone_core::api::{
    manifest::Contribution,
    settings::{Setting, Settings as _},
    values::{Value, ValueKind},
};

use self::{
    around::Grown,
    clones::Clones,
    occurrences::{Added, Carets},
    rectangle::Rectangle,
};
use super::{Editor, Tab, edits, plugin, sight, structure::Structure, tab};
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
pub const EXTEND: &str = "editor.extend-selection";
pub const SHRINK: &str = "editor.shrink-selection";
pub const MATCH_BRACE: &str = "editor.match-brace";
pub const BLOCK_START: &str = "editor.block-start";
pub const BLOCK_END: &str = "editor.block-end";
pub const SELECT_TO_BLOCK_START: &str = "editor.select-to-block-start";
pub const SELECT_TO_BLOCK_END: &str = "editor.select-to-block-end";

/// So many carets are put at most: each key is an edit at every one of them.
pub const MOST: usize = 1000;

/// The setting of the words of camel case: the keys that go over words and take them stop at each part of a name.
pub const CAMEL_HUMPS: &str = "editor.camel-humps";

/// The commands with the keys of their titles, and where they work.
pub const COMMANDS: [(&str, &str, &str); 14] = [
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
    (EXTEND, "editor.carets.extend", key_contexts::EDITOR),
    (SHRINK, "editor.carets.shrink", key_contexts::EDITOR),
    (
        MATCH_BRACE,
        "editor.carets.match_brace",
        key_contexts::EDITOR,
    ),
    (
        BLOCK_START,
        "editor.carets.block_start",
        key_contexts::EDITOR,
    ),
    (BLOCK_END, "editor.carets.block_end", key_contexts::EDITOR),
    (
        SELECT_TO_BLOCK_START,
        "editor.carets.select_to_block_start",
        key_contexts::EDITOR,
    ),
    (
        SELECT_TO_BLOCK_END,
        "editor.carets.select_to_block_end",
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
    grown: Grown,
}

pub fn settings() -> Vec<Contribution> {
    let camel_humps = Setting {
        key: CAMEL_HUMPS.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(false),
        description_key: "editor.carets.settings.camel_humps".into(),
        choices: Vec::new(),
        program: false,
    };
    vec![camel_humps.into()]
}

/// Whether the person types into the bar of Go to Line: its keys are not about the text behind it (ED-3).
pub fn is_going_to_a_line(editor: &Editor) -> bool {
    let bar = editor.go_to_line.as_ref();
    bar.is_some_and(|bar| bar.field.focused)
}

/// Runs a command on the tab in front; `None`: not one of the carets.
pub fn run(s: &mut State, command: &str, tx: &mut Tx) -> Option<bool> {
    let editor = &mut s.editor;
    if is_going_to_a_line(editor) {
        let is_mine = COMMANDS.iter().any(|(id, ..)| *id == command);
        return is_mine.then_some(false);
    }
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
        EXTEND => extend(editor),
        SHRINK => shrink(editor),
        MATCH_BRACE => go(editor, false, around::matching_brace),
        BLOCK_START => go(editor, false, around::block_start),
        BLOCK_END => go(editor, false, around::block_end),
        SELECT_TO_BLOCK_START => go(editor, true, around::block_start),
        SELECT_TO_BLOCK_END => go(editor, true, around::block_end),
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
    let others = others.iter().copied().take(MOST - 1);
    tab.edit.set_carets(*main, others);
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

/// The structure of the text in the field: it may be newer than what the documents have.
fn structure_of(tab: &Tab) -> Structure {
    Structure::of(&tab.language, &tab.edit.text)
}

/// Extend Selection (E10). The window stays: what is selected may be longer than it.
fn extend(editor: &mut Editor) -> bool {
    let parts = has_camel_humps(editor);
    let is_done = put(editor, false, |tab| {
        let (code, carets) = (structure_of(tab), tab.edit.carets());
        let revision = tab.edit.content_revision();
        let grown = &mut tab.parts.carets.grown;
        let carets = grown.extend(&tab.edit.text, &code, &carets, parts, revision)?;
        Some((carets, false))
    });
    remember_grown(editor, is_done)
}

fn shrink(editor: &mut Editor) -> bool {
    let is_done = put(editor, false, |tab| {
        let (carets, revision) = (tab.edit.carets(), tab.edit.content_revision());
        let carets = tab.parts.carets.grown.shrink(&carets, revision)?;
        Some((carets, false))
    });
    remember_grown(editor, is_done)
}

fn remember_grown(editor: &mut Editor, is_done: bool) -> bool {
    if let Some(tab) = editor.front_mut().filter(|_| is_done) {
        let (carets, revision) = (tab.edit.carets(), tab.edit.content_revision());
        tab.parts.carets.grown.left(carets, revision);
    }
    is_done
}

/// Moves every caret where the structure of the code says; one that has nowhere to go stays.
fn go(editor: &mut Editor, selects: bool, to: impl Fn(&Structure, usize) -> Option<usize>) -> bool {
    put(editor, true, |tab| {
        let code = structure_of(tab);
        let carets = tab.edit.carets();
        let moved = moved(&carets, selects, |at| to(&code, at).unwrap_or(at));
        (moved != carets).then_some((moved, false))
    })
}

fn moved(carets: &[Caret], selects: bool, to: impl Fn(usize) -> usize) -> Carets {
    let carets = carets.iter();
    carets
        .map(|caret| {
            let at = to(caret.focus);
            Caret::selection(if selects { caret.anchor } else { at }, at)
        })
        .collect()
}

fn has_camel_humps(editor: &Editor) -> bool {
    editor.link.as_ref().is_some_and(|link| {
        let value = link.settings.get(CAMEL_HUMPS.into());
        matches!(value, Ok(Value::Boolean(true)))
    })
}

/// Whether a key with these modifiers goes over a word on this system; Shift selects besides.
fn is_by_words(mods: Mods) -> bool {
    match cfg!(target_os = "macos") {
        true => mods.alt && !mods.ctrl && !mods.cmd && !mods.logo,
        false => mods.ctrl && !mods.alt && !mods.logo,
    }
}

/// Whether the key goes to the start of the line: Home, and Cmd+Left on macOS.
fn is_home(event: &KeyEvent) -> bool {
    let mods = event.mods;
    let is_cmd = mods.cmd || mods.logo;
    match event.key {
        Key::Home => !is_cmd && !mods.ctrl && !mods.alt,
        Key::Left => cfg!(target_os = "macos") && is_cmd && !mods.ctrl && !mods.alt,
        _ => false,
    }
}

/// The keys that move the caret by the code and not by its signs (E32). Whether the key was taken.
fn motion_key(editor: &mut Editor, event: &KeyEvent) -> bool {
    let selects = event.mods.shift;
    if is_home(event) {
        return put(editor, true, |tab| {
            let text = &tab.edit.text;
            let carets = moved(&tab.edit.carets(), selects, |at| motion::home(text, at));
            Some((carets, false))
        });
    }
    if event.key == Key::Backspace && event.mods == Mods::NONE {
        return take(editor, |tab, at| {
            motion::backspace(&tab.edit.text, at, tab.indentation)
        });
    }
    if !is_by_words(event.mods) || !has_camel_humps(editor) {
        return false;
    }
    let to: fn(&str, usize) -> usize = match event.key {
        Key::Left | Key::Backspace => motion::previous_part,
        Key::Right | Key::Delete => motion::next_part,
        _ => return false,
    };
    if matches!(event.key, Key::Left | Key::Right) {
        return put(editor, true, |tab| {
            let text = &tab.edit.text;
            let carets = moved(&tab.edit.carets(), selects, |at| to(text, at));
            Some((carets, false))
        });
    }
    !selects
        && take(editor, |tab, at| {
            let other = to(&tab.edit.text, at);
            Some((at.min(other)..at.max(other), String::new()))
        })
}

/// Makes the edit of each caret, when each one has an edit and none selects anything: the field does it otherwise.
fn take(editor: &mut Editor, edit: impl Fn(&Tab, usize) -> Option<(Range<usize>, String)>) -> bool {
    let Some(tab) = editor.front().filter(|tab| !tab.edit.has_any_selection()) else {
        return false;
    };
    let id = tab.id;
    let carets = tab.edit.carets().into_iter();
    let edits: Option<Vec<_>> = carets.map(|caret| edit(tab, caret.focus)).collect();
    let Some(edits) = edits else {
        return false;
    };
    let mut in_order = edits.clone();
    in_order.sort_by_key(|(range, _)| range.start);
    // Two carets among the same blanks.
    if in_order.windows(2).any(|two| two[0].0.end > two[1].0.start) {
        return false;
    }
    let carets = edits.iter();
    let after: Carets = carets
        .map(|(range, _)| Caret::caret(tab::moved(range.end, &in_order)))
        .collect();
    edits::make_with_carets(editor, id, &in_order, &after)
}

/// Copy and Cut with several carets: the selection of each, a line for each. `None` for one caret: the editors copy it.
fn copy(editor: &mut Editor, cuts: bool, tx: &mut Tx) -> Option<bool> {
    let tab = editor.front()?;
    if !tab.edit.has_extra_carets() || !tab.edit.has_any_selection() {
        return None;
    }
    tx.copy(tab.edit.selected_all());
    if cuts {
        let id = tab.id;
        let selected = tab.edit.carets().into_iter().map(|caret| caret.range());
        let selected = selected.filter(|(start, end)| start < end);
        let edits: Vec<_> = selected
            .map(|(start, end)| (start..end, String::new()))
            .collect();
        edits::make_with_carets(editor, id, &edits, &[]);
    }
    Some(true)
}

/// A key in the text, before the field and the keymap: an arrow while the modifier of the pair is held after a tap of it
/// clones the caret (E12); Shift and an arrow select a rectangle in the mode of the columns (E33).
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    rectangle::let_go(&mut s.editor);
    if rectangle::key(&mut s.editor, event) || motion_key(&mut s.editor, event) {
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
