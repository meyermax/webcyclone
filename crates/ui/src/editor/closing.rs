//! How the tabs close (ED-5, REL-3, docs/decisions/0158, 0175): the question about changes that are not saved, a tab that
//! closes when its write ends, and the window that leaves all of its documents.

use webcyclone_core::api::documents::DocumentEvent;

use super::{Editor, autosaves, bring_to_front, language, parts, save, splits, take_focus, views};

/// What was done about the tabs with changes before the window leaves its documents.
#[derive(Default)]
pub(super) struct Leaving {
    /// The ones whose writes began.
    written: Vec<u64>,
    /// The one the person is asked about.
    asked: Option<u64>,
    /// The ones whose changes the person lets go, at their versions: what is typed since is asked about.
    let_go: Vec<(u64, u32)>,
}

impl Leaving {
    /// The document of the tab `from` is the one of the tab `to` now (E26).
    pub(super) fn renumber(&mut self, from: u64, to: u64) {
        let let_go = self.let_go.iter_mut().map(|(tab, _)| tab);
        let tabs = self.written.iter_mut().chain(&mut self.asked).chain(let_go);
        for tab in tabs.filter(|tab| **tab == from) {
            *tab = to;
        }
    }
}

/// Whether the window may leave its documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaved {
    /// Every document is on the disk, or the person gave its changes up.
    Nothing,
    /// The disk writes, or the person is asked.
    Waits,
    /// The person answered Cancel, or Save did not work: the document stays.
    Kept,
}

/// Goes on with leaving the documents: writes the ones with changes when the person wants the documents saved by
/// themselves, and asks about the others one by one, in their tabs. `first`: the window was asked to leave just now.
pub fn unsaved(editor: &mut Editor, first: bool) -> Unsaved {
    if first {
        editor.leaving = Leaving::default();
    }
    if editor.closing.is_some() {
        return Unsaved::Waits;
    }
    let by_itself = autosaves(editor);
    let mut waits = false;
    let mut ask = None;
    for tab in editor.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>() {
        let Some(found) = editor.tab(tab) else {
            continue;
        };
        if found.saving {
            waits = true;
            continue;
        }
        if !found.is_modified() || editor.leaving.let_go.contains(&(tab, found.version)) {
            continue;
        }
        if editor.leaving.asked == Some(tab) {
            stay(editor);
            return Unsaved::Kept;
        }
        let can_be_written = found.conflict.is_none() && !found.is_deleted();
        // What was typed while the disk wrote is written after it; what the disk refused is asked about.
        let refused = found.unwritten.is_some() && editor.leaving.written.contains(&tab);
        if by_itself && can_be_written && !refused {
            editor.leaving.written.push(tab);
            save(editor, tab, None);
            waits = true;
        } else if ask.is_none() {
            ask = Some(tab);
        }
    }
    match ask {
        _ if waits => Unsaved::Waits,
        Some(tab) => {
            editor.leaving.asked = Some(tab);
            bring_to_front(editor, tab);
            // The question stands even if covering another tab saved something.
            editor.closing = Some(tab);
            Unsaved::Waits
        }
        None => Unsaved::Nothing,
    }
}

/// The window does not leave its documents after all: its tabs close as they did.
pub(crate) fn stay(editor: &mut Editor) {
    editor.leaving = Leaving::default();
}

/// Closes a tab, as its button does: a tab with changes is saved first when the person wants the documents saved by
/// themselves, otherwise asked about (ED-5). One of several tabs of a document just closes (E26).
pub fn ask_to_close(editor: &mut Editor, id: u64) {
    if splits::tabs::close_one(editor, id) {
        return;
    }
    let Some(tab) = editor.tab(id) else {
        views::close(editor, id);
        return;
    };
    if !tab.is_modified() {
        close(editor, id);
        return;
    }
    if autosaves(editor) && tab.conflict.is_none() && !tab.is_deleted() {
        save_and_close(editor, id);
        return;
    }
    editor.closing = Some(id);
    bring_to_front(editor, id);
}

/// The tab goes; the next one comes to the front.
pub fn close(editor: &mut Editor, id: u64) {
    if splits::tabs::close_one(editor, id) {
        return;
    }
    let Some(at) = editor.tabs.iter().position(|tab| tab.id == id) else {
        return;
    };
    let next = splits::tabs::left(editor, id);
    let tab = editor.tabs.remove(at);
    if editor.closing == Some(id) {
        editor.closing = None;
    }
    editor.closing_after_save.retain(|closing| *closing != id);
    if let Some(link) = &mut editor.link {
        link.store.remove(&tab.name);
        link.waiting.remove(&id);
        link.told
            .document_event(&tab.language, DocumentEvent::Closed(tab.name.clone()));
    }
    let was_in_front = editor.front == Some(id);
    if was_in_front {
        editor.front = next;
        editor.dirty = true;
        editor.language.close();
        language::tools::close(editor);
        language::problems::mark(editor);
        editor.go_to_line = None;
        editor.focus_the_view = editor.front_view().is_some();
        if let Some(front) = editor.front
            && let Some(tab) = editor.tab_mut(front)
        {
            tab.comes_to_the_front();
        }
    }
    parts::closed(editor, id);
    if was_in_front {
        parts::came_to_the_front(editor, None);
    }
}

/// Writes a tab and closes it when that worked; a tab in conflict with the disk stays, its bar says why.
fn save_and_close(editor: &mut Editor, id: u64) {
    save(editor, id, None);
    if editor.tab(id).is_some_and(|tab| tab.saving) {
        editor.closing_after_save.push(id);
    }
}

/// The answer to the question before a tab with changes closes: `save` — written, then closed; not — closed with the
/// changes lost; `None` — the person keeps working.
pub fn answer_close(editor: &mut Editor, save_it: Option<bool>) {
    let Some(id) = editor.closing.take() else {
        return;
    };
    if editor.leaving.asked == Some(id) {
        // The window leaves, not the tab: it stays for the next run (REL-3), or for the person when another document or
        // another window keeps the program.
        match save_it {
            Some(true) => save(editor, id, None),
            Some(false) => {
                let version = editor.tab(id).map(|tab| tab.version);
                editor
                    .leaving
                    .let_go
                    .extend(version.map(|version| (id, version)));
            }
            None => {}
        }
        // The button that was pressed goes with the question.
        take_focus(editor);
        return;
    }
    match save_it {
        Some(true) => {
            save_and_close(editor, id);
        }
        Some(false) => close(editor, id),
        None => {}
    }
}
