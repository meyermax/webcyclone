//! Next Occurrence and Previous Occurrence (N6, docs/decisions/0182): from place to place of a list of the tool windows —
//! Find, Problems — without leaving the editor. An occurrence is an element below the first level that nothing is under:
//! the first level has the summary and the files.

use super::{
    ToolWindows,
    elements::{Elements, RowView},
    panel::{Content, Panel},
};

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

    /// The id of the selected element of a window.
    pub fn selected_node(&self, id: &str) -> Option<String> {
        self.panel(id).and_then(Panel::selected_element)
    }
}
