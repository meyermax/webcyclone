//! Which tabs there are, in what order, and which one is in front (UI-3, ED-5, docs/decisions/0158, 0175, 0177): the
//! splits have the order of each group ([`super::splits::layout`]); the tab in front of the group where the person works
//! is the one of the editors.

use webcyclone_core::api::documents::DocumentEvent;

use super::{Editor, autosaves, language, parts, save, splits};

impl Editor {
    /// The numbers of the tabs of the group where the person works, in the order of its bar.
    pub fn order(&self) -> Vec<u64> {
        self.parts.splits.layout().current().tabs().to_vec()
    }
}

/// The focus goes to the text of the document in front; whether there is one.
pub fn take_focus(editor: &mut Editor) -> bool {
    let tab = editor.front.and_then(|id| editor.tab_mut(id));
    match tab {
        Some(tab) => {
            tab.edit.focused = true;
            true
        }
        None => false,
    }
}

/// The tab of `id` in front of its group, where the person works from now on, its field with the focus; the tab it covers
/// is saved if the person wants it (ED-5).
pub fn bring_to_front(editor: &mut Editor, id: u64) {
    editor.dirty = true;
    splits::tabs::go_over(editor, id);
    editor.parts.splits.show(id);
    let previous = editor.front.replace(id);
    if previous != Some(id) {
        // What is at the caret is about the document that was in front.
        editor.language.close();
        language::tools::close(editor);
        language::problems::mark(editor);
        editor.go_to_line = None;
    }
    if previous != Some(id)
        && let Some(previous) = previous
    {
        if let Some(tab) = editor.tab_mut(previous) {
            tab.edit.focused = false;
            tab.changes.close_panel();
        }
        // A tab of another group is not covered.
        if !editor.parts.splits.is_seen(previous) && autosaves(editor) {
            let document = editor.parts.splits.document_of(previous);
            save(editor, document, None);
        }
    }
    let Some(link) = &editor.link else {
        return;
    };
    let store = link.store.clone();
    let told = link.told.clone();
    editor.focus_the_view = editor.front_view().is_some();
    if let Some(tab) = editor.tab_mut(id) {
        match previous == Some(id) {
            true => tab.edit.focused = true,
            false => tab.comes_to_the_front(),
        }
        if let Some(active) = tab.selection(&store) {
            told.document_event(&tab.language, DocumentEvent::SelectionChanged(active));
        }
    }
    if previous != Some(id) {
        parts::came_to_the_front(editor, previous);
    }
}

/// The next tab of the bar comes to the front, or the previous one with a step of -1; round.
pub(super) fn step(editor: &mut Editor, step: isize) {
    let order = editor.order();
    let at = editor
        .front
        .and_then(|front| order.iter().position(|id| *id == front));
    if let Some(at) = at {
        let next = (at as isize + step).rem_euclid(order.len() as isize) as usize;
        bring_to_front(editor, order[next]);
    }
}
