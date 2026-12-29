//! The pinned tabs and the limit (ED-08, ED-09, E24, docs/decisions/0176): a pinned tab stays at the left of its bar, or in
//! a row over the others, and outlives the commands that close several tabs. A bar with more tabs than the person wants
//! closes the ones that were not in front for the longest time, never one that is pinned or that would ask something.

use webcyclone_core::api::{settings::Settings as _, values::Value};

use crate::editor::{Editor, ask_to_close, closing::needs_an_answer};

/// Pins the tab in front, or takes its pin out.
pub const PIN: &str = "editor.pin-tab";
pub const CLOSE_ALL_BUT_PINNED: &str = "editor.close-all-but-pinned-tabs";

/// The pinned tabs have a row of their own.
pub const ROW_SETTING: &str = "editor.tabs-pinned-row";

/// How many tabs a bar has at most, without the pinned ones; 0: as many as there are.
pub const LIMIT_SETTING: &str = "editor.tabs-limit";
pub const LIMIT: i64 = 30;

impl Editor {
    pub fn is_pinned(&self, tab: u64) -> bool {
        self.parts.splits.is_pinned(tab)
    }

    /// A tab of the last run was pinned.
    pub fn pin(&mut self, tab: u64) {
        self.parts.splits.pin(tab, true);
    }
}

/// Pins a tab, or takes its pin out. It goes to another place of its bar: the row follows it when it is the one in front.
pub fn turn(editor: &mut Editor, id: u64) {
    let splits = &mut editor.parts.splits;
    let is_pinned = splits.is_pinned(id);
    splits.pin(id, !is_pinned);
    let groups = splits.layout().groups();
    if groups.iter().any(|group| group.front() == Some(id)) {
        editor.parts.tabs.room.reveal.insert(id);
    }
    editor.dirty = true;
}

/// Whether the pinned tabs of a bar are in a row of their own.
pub(in crate::editor) fn have_a_row(editor: &Editor) -> bool {
    setting(editor, ROW_SETTING) == Some(Value::Boolean(true))
}

fn setting(editor: &Editor, key: &str) -> Option<Value> {
    let link = editor.link.as_ref()?;
    link.settings.get(key.into()).ok()
}

fn limit(editor: &Editor) -> usize {
    match setting(editor, LIMIT_SETTING) {
        Some(Value::Integer(limit)) => usize::try_from(limit).unwrap_or(0),
        _ => 0,
    }
}

/// A file opened in the bar where the person works: its tabs over the limit close.
pub(in crate::editor) fn keep_the_limit(editor: &mut Editor) {
    let limit = limit(editor);
    let group = editor.parts.splits.layout().current();
    // A view, such as a difference, may have what the person did not finish, and nothing opens it again.
    let can_close = |id: u64| editor.tab(id).is_some() && !needs_an_answer(editor, id);
    for id in group.strip().over(limit, group.front(), can_close) {
        ask_to_close(editor, id);
    }
}
