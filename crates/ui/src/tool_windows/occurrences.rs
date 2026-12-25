//! Next Occurrence and Previous Occurrence (N6, docs/decisions/0182): from place to place of a list of the tool windows —
//! Find, Problems — without leaving the editor, and Expand All (N33). An occurrence is an element below the first level that nothing is under:
//! the first level has the summary and the files.

use super::{
    ToolWindows,
    elements::{Elements, RowView},
    panel::{Content, Panel},
};
use crate::key_contexts::ProjectElement;

/// The next occurrence after the row `from`, or before it; without a row the first one, or the last one.
fn next(elements: &Elements, from: Option<usize>, forward: bool) -> Option<usize> {
    let is_one = |row: &usize| {
        matches!(
            elements.row(*row),
            Some(RowView::Element { element, depth, .. }) if depth > 0 && !element.expandable
        )
    };
    let count = elements.row_count();
    match (forward, from) {
        (true, from) => (from.map_or(0, |from| from + 1)..count).find(is_one),
        (false, from) => (0..from.unwrap_or(count)).rev().find(is_one),
    }
}

impl ToolWindows {
    /// The occurrence after the selected one, or before it, is selected and opened as Enter does it. Whether there is
    /// one: at the ends of the list nothing happens.
    pub fn go_to_occurrence(&mut self, id: &str, forward: bool) -> bool {
        let (Some(panel), Some(requester)) = (self.panels.get_mut(id), &self.requester) else {
            return false;
        };
        let Content::Elements(elements) = &panel.content else {
            return false;
        };
        let Some(row) = next(elements, elements.selected_row(), forward) else {
            return false;
        };
        panel.act(requester, |elements| elements.select(row));
        panel.activate(row, requester);
        true
    }

    /// Selects an element of a window in this frame: the one after it may be asked for in the next one, before the core
    /// passes the selection on.
    pub fn select_node(&mut self, id: &str, node: &str) {
        if let (Some(panel), Some(requester)) = (self.panels.get_mut(id), &self.requester) {
            panel.select(node, requester);
        }
    }

    /// The row after the selected one, or before it, is selected; at the ends nothing happens.
    pub fn step_row(&mut self, id: &str, by: isize) {
        if let (Some(panel), Some(requester)) = (self.panels.get_mut(id), &self.requester) {
            panel.act(requester, |elements| elements.select_by(by));
        }
    }

    /// Every element of a window that was collapsed is expanded, and what is below it as it was.
    pub fn expand_all(&mut self, id: &str) {
        let (Some(panel), Some(requester)) = (self.panels.get_mut(id), &self.requester) else {
            return;
        };
        let mut row = 0;
        loop {
            let Content::Elements(elements) = &panel.content else {
                return;
            };
            if row >= elements.row_count() {
                return;
            }
            let is_collapsed = matches!(
                elements.row(row),
                Some(RowView::Element { element, expanded: false, .. }) if element.expandable
            );
            if is_collapsed {
                panel.act(requester, |elements| elements.toggle(row));
            }
            row += 1;
        }
    }

    /// The id of the selected element of a window.
    pub fn selected_node(&self, id: &str) -> Option<String> {
        self.panel(id).and_then(Panel::selected_element)
    }

    /// What it is in the project, when the window is a tree of files.
    pub fn selected_kind(&self, id: &str) -> Option<ProjectElement> {
        // The row that was selected last is the first one.
        self.panel(id)?.selected_kinds().into_iter().next()
    }
}
