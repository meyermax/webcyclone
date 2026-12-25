//! The documents that are saved by themselves (ED-5, U48, docs/decisions/0193): `editor.autosave` writes a document when
//! its tab is left or closed (`front`, `closing`, `crate::leaving`), and all of them when the person goes to another
//! program or to the terminal, whose commands read the files. A pause in the typing writes one too, if the person wants
//! it: that is a setting of its own, off as in WebStorm.

use rune::Tx;
use webcyclone_core::api::{
    manifest::Contribution,
    settings::{Setting, Settings as _},
    values::{Value, ValueKind},
};

use super::{Editor, save, save_all_by_itself};
use crate::{shell::places::Focus, window::State};

/// The documents are saved when another program or the terminal gets the focus, with `editor.autosave`.
pub const ON_SWITCH: &str = "editor.autosave-on-switch";
/// A document is saved after so many seconds without an edit; 0: it is not.
pub const AFTER: &str = "editor.autosave-after";

const TERMINAL: &str = "terminal.window";

/// What is kept for the window.
#[derive(Default)]
pub struct InWindow {
    /// The focus was in the terminal in the last frame.
    is_in_the_terminal: bool,
}

/// What is kept for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// Edited in this frame: the pause begins again.
    is_edited: bool,
    /// The pause is over then, by the clock of the window.
    ends: Option<f64>,
}

impl InTab {
    pub fn edited(&mut self) {
        self.is_edited = true;
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let setting = |key: &str, kind, default, description_key: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind,
            default,
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    vec![
        setting(
            ON_SWITCH,
            ValueKind::Boolean,
            Value::Boolean(true),
            "editor.autosave.settings.on_switch",
        ),
        setting(
            AFTER,
            ValueKind::Integer,
            Value::Integer(0),
            "editor.autosave.settings.after",
        ),
    ]
}

fn setting(editor: &Editor, key: &str) -> Option<Value> {
    let link = editor.link.as_ref()?;
    link.settings.get(key.into()).ok()
}

/// Whether the documents are saved when the person goes to another program or to the terminal.
pub(super) fn on_switch(editor: &Editor) -> bool {
    setting(editor, ON_SWITCH) != Some(Value::Boolean(false))
}

/// How long the pause is; `None`: a pause saves nothing.
fn pause(editor: &Editor) -> Option<f64> {
    match setting(editor, AFTER) {
        Some(Value::Integer(seconds)) if seconds > 0 => Some(seconds as f64),
        _ => None,
    }
}

/// The start of a frame: the focus may have come to the terminal.
pub(super) fn poll(s: &mut State) {
    let is_there = matches!(s.shell.places.focus(), Focus::ToolWindow(id) if id == TERMINAL);
    let was_there = &mut s.editor.parts.autosave.is_in_the_terminal;
    if !std::mem::replace(was_there, is_there) && is_there {
        save_all_by_itself(&mut s.editor);
    }
}

/// After the edits of a frame: the documents whose pause is over are saved. One that is gone from the disk is not: the
/// branch that has no such file would get it back.
pub(super) fn tick(editor: &mut Editor, now: f64, tx: &mut Tx) {
    let waits =
        |tab: &super::Tab| tab.parts.autosave.is_edited || tab.parts.autosave.ends.is_some();
    if !editor.tabs.iter().any(waits) {
        return;
    }
    let pause = pause(editor);
    let (mut over, mut next) = (Vec::new(), None::<f64>);
    for tab in &mut editor.tabs {
        let is_deleted = tab.is_deleted();
        let own = &mut tab.parts.autosave;
        if std::mem::take(&mut own.is_edited) {
            own.ends = pause.map(|pause| now + pause);
        }
        match own.ends {
            Some(_) if pause.is_none() => own.ends = None,
            Some(ends) if ends <= now => {
                own.ends = None;
                if !is_deleted {
                    over.push(tab.id);
                }
            }
            Some(ends) => next = Some(next.map_or(ends, |next| next.min(ends))),
            None => {}
        }
    }
    let documents = over.iter().map(|id| editor.parts.splits.document_of(*id));
    let mut documents: Vec<u64> = documents.collect();
    documents.sort_unstable();
    documents.dedup();
    for id in documents {
        save(editor, id, None);
    }
    if let Some(next) = next {
        tx.wake_at(next);
    }
}
