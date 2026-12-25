//! What was looked for before, under a field of Find in Files (N10): the queries and the replacements, which the search in
//! the file has too, the masks and the directories. Alt+Down or the button of the field opens the list; the arrows go through it, Enter or
//! a press takes a text, Escape closes it.

use rune::{El, KeyEvent};

use super::{DIRECTORY_FIELD, FindInFiles, MASK_FIELD, QUERY, REPLACEMENT, search};
use crate::{
    editor::find::{
        history::{Step, list, step},
        session::Used,
    },
    window::State,
};

/// A field that remembers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Query,
    Replacement,
    Mask,
    Directory,
}

impl Field {
    /// The key of the field, under which its list goes.
    fn key(self) -> &'static str {
        match self {
            Self::Query => QUERY,
            Self::Replacement => REPLACEMENT,
            Self::Mask => MASK_FIELD,
            Self::Directory => DIRECTORY_FIELD,
        }
    }
}

/// The open list: of which field, and the row that Enter takes.
#[derive(Clone, Copy, Debug)]
pub struct Open {
    pub field: Field,
    selected: usize,
}

/// The masks and the directories that were used; the queries and the replacements are the ones of the search in the file.
#[derive(Default)]
pub struct Kept {
    pub masks: Used,
    pub directories: Used,
}

fn texts(s: &State, field: Field) -> &[String] {
    let kept = &s.find_in_files.kept;
    match field {
        Field::Query => s.editor.parts.find.queries.all(),
        Field::Replacement => s.editor.parts.find.replacements.all(),
        Field::Mask => kept.masks.all(),
        Field::Directory => kept.directories.all(),
    }
}

/// The field with the focus.
pub fn focused(dialog: &FindInFiles) -> Field {
    let is_in = |field: Field| match field {
        Field::Query => dialog.query.focused,
        Field::Replacement => dialog.replacement.focused,
        Field::Mask => dialog.mask.focused,
        Field::Directory => dialog.directory.focused,
    };
    let fields = [Field::Replacement, Field::Mask, Field::Directory];
    let focused = fields.into_iter().find(|field| is_in(*field));
    focused.unwrap_or(Field::Query)
}

/// Opens the list of a field, or closes it when it is open; the field gets the focus. Nothing without a text. Who looks
/// for a mask wants one: the masks are used from then on.
pub fn toggle(s: &mut State, field: Field) {
    let was_open = s.find_in_files.history.take();
    s.find_in_files.choosing = None;
    let is_empty = texts(s, field).is_empty();
    let dialog = &mut s.find_in_files;
    dialog.focus(field);
    if !is_empty && was_open.is_none_or(|open| open.field != field) {
        dialog.history = Some(Open { field, selected: 0 });
        if field == Field::Mask && !std::mem::replace(&mut dialog.mask_on, true) {
            search(s);
        }
    }
}

/// A key in a field while its list is open. Whether the list took it; another key closes it.
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    let Some(mut open) = s.find_in_files.history.take() else {
        return false;
    };
    match step(event, open.selected, texts(s, open.field).len()) {
        Step::To(selected) => open.selected = selected,
        Step::Take => {
            take(s, open.field, open.selected);
            return true;
        }
        Step::Close => return true,
        Step::Other => return false,
    }
    s.find_in_files.history = Some(open);
    true
}

/// Puts a text of the list into its field and looks for it.
fn take(s: &mut State, field: Field, at: usize) {
    let new = texts(s, field).get(at).cloned();
    let dialog = &mut s.find_in_files;
    dialog.history = None;
    let edit = match field {
        Field::Query => &mut dialog.query,
        Field::Replacement => &mut dialog.replacement,
        Field::Mask => &mut dialog.mask,
        Field::Directory => &mut dialog.directory,
    };
    if let Some(new) = new {
        edit.set_selection(0, edit.text.len());
        edit.insert(&new);
        search(s);
    }
}

/// What the window looks for was used, not only typed: it goes into the lists.
pub fn remember(s: &mut State) {
    let dialog = &mut s.find_in_files;
    let Some(asked) = dialog.asked() else {
        return;
    };
    if !asked.options.files.is_empty() {
        dialog.kept.masks.add(dialog.mask.text.trim());
    }
    if let Some(directory) = &asked.options.directory {
        dialog.kept.directories.add(directory);
    }
    let new = dialog.replaces.then(|| dialog.replacement.text.clone());
    let used = &mut s.editor.parts.find;
    used.queries.add(&asked.query);
    if let Some(new) = new {
        used.replacements.add(&new);
    }
}

/// The open list under its field.
pub fn overlay(s: &State) -> Option<El> {
    let open = s.find_in_files.history?;
    let texts = texts(s, open.field);
    let place = open.field.key().to_owned();
    let field = open.field;
    Some(list(&s.look, texts, open.selected, place, move |s, at| {
        take(s, field, at);
    }))
}
