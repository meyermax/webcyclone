//! The question before the first edit of a file that is not the person's own (E22, NV-15, docs/decisions/0177). The field
//! of such a file is read-only, so nothing goes around the question; the keys that would change the text ask it, and so
//! do the commands that change it (`edits::make`, Cut and Paste). What was asked for is done after the answer.
//!
//! The edits of agents and of plugins do not ask: they name the file themselves, nobody pressed a key by accident.

use std::{borrow::Cow, ops::Range, path::Path};

use rune::{Caret, El, Key, KeyEvent, Tx};
use rust_i18n::t;

use super::{foreign::Allow, lock};
use crate::{
    dialog::{self, Words},
    editor::{Editor, Tab, edits, plugin, take_focus},
    shell::title_bar::home_relative,
    window::State,
};

/// The question, and what it is about.
pub const QUESTION_ID: &str = "protection-question";
pub const DETAIL_ID: &str = "protection-detail";
/// The answers.
pub const FILE_ID: &str = "protection-file";
pub const DIRECTORY_ID: &str = "protection-directory";
pub const ANY_ID: &str = "protection-any";
pub const KEEP_ID: &str = "protection-cancel";
/// The read-only attribute goes (E57).
pub const CLEAR_ID: &str = "protection-clear";

/// What the person was doing when the question came.
#[derive(Debug)]
pub(in crate::editor) enum Wanted {
    /// A key that only the field can do: the person presses it again.
    Key,
    Typed(String),
    Command(&'static str),
    Edits {
        /// The text the places of the edits are of.
        text: String,
        edits: Vec<(Range<usize>, String)>,
        carets: Vec<Caret>,
    },
}

/// The question while it is asked.
#[derive(Debug)]
pub struct Asking {
    tab: u64,
    name: String,
    wanted: Wanted,
}

/// Whether the text of the document waits for the answer of the person.
pub(crate) fn is_protected(editor: &Editor, name: &str) -> bool {
    let kinds = &editor.parts.kinds;
    !kinds.allowed.may_edit(name) || kinds.locked.has(name)
}

/// The person asked for this very file (U23): its edits do not ask whether they are meant.
pub(crate) fn is_meant(editor: &mut Editor, name: &str) {
    editor.parts.kinds.allowed.allow(name, Allow::File);
}

/// Before a change of the text of a tab: whether the person is asked now instead of it.
pub(in crate::editor) fn asks(
    editor: &mut Editor,
    id: u64,
    wanted: impl FnOnce(&Tab) -> Wanted,
) -> bool {
    let Some(tab) = editor.tab(id) else {
        return false;
    };
    if !is_protected(editor, &tab.name) {
        return false;
    }
    // The answer is about what came first.
    if editor.parts.kinds.asking.is_none() {
        let asking = Asking {
            tab: id,
            name: tab.name.clone(),
            wanted: wanted(tab),
        };
        editor.parts.kinds.asking = Some(asking);
        editor.dirty = true;
    }
    true
}

/// A key in the text, before the field takes it: one that would change a protected text asks.
pub(in crate::editor) fn key(s: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    let Some(wanted) = wanted_by(event) else {
        return false;
    };
    let Some(front) = s.editor.front else {
        return false;
    };
    asks(&mut s.editor, front, |_| wanted)
}

/// What a key would change in the text; `None`: nothing.
fn wanted_by(event: &KeyEvent) -> Option<Wanted> {
    let mods = event.mods;
    // Ctrl and Alt together type on the keyboards that have AltGr.
    let is_command = mods.cmd || mods.ctrl && !mods.alt;
    match &event.key {
        Key::Text(text) if !is_command => {
            let types = !text.is_empty() && !text.chars().any(char::is_control);
            types.then(|| Wanted::Typed(text.to_string()))
        }
        Key::Command('v') if !(mods.alt || mods.shift) => Some(Wanted::Command(plugin::PASTE)),
        Key::Command('x') if !(mods.alt || mods.shift) => Some(Wanted::Command(plugin::CUT)),
        Key::Backspace | Key::Delete => Some(Wanted::Key),
        Key::Enter | Key::Tab if !(mods.cmd || mods.ctrl || mods.alt) => Some(Wanted::Key),
        _ => None,
    }
}

fn keep(s: &mut State) {
    s.editor.parts.kinds.asking = None;
    take_focus(&mut s.editor);
}

/// The person allowed the edit, which is done now; `None`: the read-only attribute goes.
fn allow(s: &mut State, what: Option<Allow>, tx: &mut Tx) {
    let Some(asking) = s.editor.parts.kinds.asking.take() else {
        return;
    };
    let Asking { tab, name, wanted } = asking;
    let kinds = &mut s.editor.parts.kinds;
    match what {
        Some(what) => kinds.allowed.allow(&name, what),
        None => lock::set(&mut s.editor, name.clone(), false),
    }
    take_focus(&mut s.editor);
    s.editor.dirty = true;
    if is_protected(&s.editor, &name) {
        // A file of a library that may not be written either: the other question.
        s.editor.parts.kinds.asking = Some(Asking { tab, name, wanted });
        return;
    }
    if s.editor.front != Some(tab) {
        return; // the person cannot see what it would change
    }
    match wanted {
        Wanted::Key => {}
        Wanted::Typed(text) => {
            if let Some(tab) = s.editor.tab_mut(tab) {
                tab.edit.insert(&text);
                s.editor.touched();
            }
        }
        Wanted::Command(command) => {
            // It cannot fail: the tab is in front.
            let _ = crate::window::run_command(s, command, Vec::new(), tx);
        }
        Wanted::Edits {
            text,
            edits,
            carets,
        } => {
            if s.editor.tab(tab).is_some_and(|tab| tab.edit.text == text) {
                edits::make_with_carets(&mut s.editor, tab, &edits, &carets);
            }
        }
    }
}

/// The question over the window.
pub(in crate::editor) fn overlay(s: &State) -> Option<El> {
    let asking = s.editor.parts.kinds.asking.as_ref()?;
    let look = &s.look;
    // First whether it is the person's own, then what the disk says (E57).
    let is_foreign = !s.editor.parts.kinds.allowed.may_edit(&asking.name);
    let name = &home_relative(Path::new(&asking.name));
    let (title, detail) = match is_foreign {
        true => (
            t!("editor.kinds.protection.title"),
            t!("editor.kinds.protection.detail", name = name),
        ),
        false => (
            t!("editor.kinds.protection.locked_title"),
            t!("editor.kinds.protection.locked_detail", name = name),
        ),
    };
    let (title, detail) = (title.into_owned(), detail.into_owned());
    let words = Words {
        key: "protection-dialog",
        title_key: QUESTION_ID,
        title: &title,
        detail_key: DETAIL_ID,
        detail: &detail,
        is_private: false,
    };
    let answer = |id: &str, label: Cow<str>, is_main: bool, what: Option<Allow>| {
        let label = label.into_owned();
        dialog::button(look, id, label, is_main, move |s, tx| allow(s, what, tx))
    };
    let cancel = t!("editor.kinds.protection.cancel").into_owned();
    let mut buttons = vec![dialog::button(look, KEEP_ID, cancel, false, |s, _| keep(s))];
    match is_foreign {
        true => buttons.extend([
            answer(
                ANY_ID,
                t!("editor.kinds.protection.any"),
                false,
                Some(Allow::Any),
            ),
            answer(
                DIRECTORY_ID,
                t!("editor.kinds.protection.directory"),
                false,
                Some(Allow::Directory),
            ),
            answer(
                FILE_ID,
                t!("editor.kinds.protection.file"),
                true,
                Some(Allow::File),
            ),
        ]),
        false => buttons.push(answer(
            CLEAR_ID,
            t!("editor.kinds.protection.clear"),
            true,
            None,
        )),
    }
    let card = dialog::card(look, words, keep, buttons);
    // Whoever types on presses Return without seeing the question.
    let card = dialog::return_closes(card, keep);
    Some(dialog::layer("protection-layer", look, card))
}
