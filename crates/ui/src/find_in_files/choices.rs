//! The two lists of Find in Files to choose from (N35): what of a text counts, and the sets of files. A button opens its
//! list; the arrows go through it, Enter or a press takes a row, Escape closes it.

use std::sync::Arc;

use rune::{El, KeyEvent};

use super::{
    FILE_SET, FILTER, history, search,
    within::{Context, FileSet},
};
use crate::{
    editor::find::history::{Step, list, step},
    scopes::file::Scope,
    window::State,
};

/// What is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Context,
    FileSet,
}

impl Choice {
    /// The scopes are after the sets of the program (U50).
    fn titles(self, scopes: &[Arc<Scope>]) -> Vec<String> {
        match self {
            Self::Context => Context::ALL.map(Context::title).into(),
            Self::FileSet => {
                let sets = FileSet::ALL.map(FileSet::title).into_iter();
                let scopes = scopes.iter().map(|scope| scope.name.clone());
                sets.chain(scopes).collect()
            }
        }
    }

    /// The key of the button, under which the list goes.
    fn key(self) -> &'static str {
        match self {
            Self::Context => FILTER,
            Self::FileSet => FILE_SET,
        }
    }
}

/// The open list, with the row that Enter takes.
#[derive(Clone, Copy, Debug)]
pub struct Open {
    of: Choice,
    selected: usize,
}

/// Opens a list with what is chosen now, or closes it when it is open. The keys come by the field with the focus.
pub fn toggle(s: &mut State, of: Choice) {
    let dialog = &mut s.find_in_files;
    let was_open = dialog.choosing.take();
    dialog.history = None;
    dialog.focus(history::focused(dialog));
    if was_open.is_none_or(|open| open.of != of) {
        let selected = match of {
            Choice::Context => Context::ALL.iter().position(|it| *it == dialog.context),
            Choice::FileSet if dialog.file_set == FileSet::Named => {
                let mut scopes = s.editor.parts.scopes.all().iter();
                let at = scopes.position(|scope| dialog.named.as_ref() == Some(&scope.name));
                at.map(|at| FileSet::ALL.len() + at)
            }
            Choice::FileSet => FileSet::ALL.iter().position(|it| *it == dialog.file_set),
        };
        let selected = selected.unwrap_or(0);
        dialog.choosing = Some(Open { of, selected });
    }
}

/// A key in a field while a list is open. Whether the list took it; another key closes it.
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    let Some(mut open) = s.find_in_files.choosing.take() else {
        return false;
    };
    let count = open.of.titles(s.editor.parts.scopes.all()).len();
    match step(event, open.selected, count) {
        Step::To(selected) => open.selected = selected,
        Step::Take => {
            take(s, open.of, open.selected);
            return true;
        }
        Step::Close => return true,
        Step::Other => return false,
    }
    s.find_in_files.choosing = Some(open);
    true
}

fn take(s: &mut State, of: Choice, at: usize) {
    let dialog = &mut s.find_in_files;
    dialog.choosing = None;
    match of {
        Choice::Context => dialog.context = Context::ALL.get(at).copied().unwrap_or_default(),
        Choice::FileSet => {
            let scopes = s.editor.parts.scopes.all();
            let of = at.checked_sub(FileSet::ALL.len());
            let scope = of.and_then(|at| scopes.get(at));
            dialog.named = scope.map(|scope| scope.name.clone());
            dialog.file_set = match scope {
                Some(_) => FileSet::Named,
                None => FileSet::ALL.get(at).copied().unwrap_or_default(),
            };
        }
    }
    search(s);
}

/// The open list under its button.
pub fn overlay(s: &State) -> Option<El> {
    let Open { of, selected } = s.find_in_files.choosing?;
    let take = move |s: &mut State, at: usize| take(s, of, at);
    Some(list(
        &s.look,
        &of.titles(s.editor.parts.scopes.all()),
        selected,
        of.key().to_owned(),
        take,
    ))
}
