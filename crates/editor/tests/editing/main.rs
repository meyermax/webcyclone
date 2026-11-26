//! The functions of the editor in editor tabs (ED-1, ED-2, ED-3, ED-4, ED-7, PL-5, UI-4, AR-4,
//! docs/decisions/0029): the real highlighter, the keys of the keymap of the core, the layer of documents.

// The selections are ranges, often a single one.
#![allow(clippy::single_range_in_vec_init)]

// The window of the tests of the documents; not every one of its helpers is needed here.
#[allow(dead_code)]
#[path = "../documents/desk.rs"]
mod desk;

mod find;
mod folding;
mod highlighting;
mod lines;
mod menu;
mod selection;
mod unicode;

use std::ops::Range;

use gpui_kit::{Entity, TestAppContext};
use webcyclone_editor::{EditorTab, FindState, TabState};

use crate::desk::Desk;

/// The tab of an open document.
pub fn tab(desk: &Desk, name: &str, cx: &TestAppContext) -> Entity<EditorTab> {
    desk.tab(name, cx)
        .unwrap_or_else(|| panic!("{name} is open"))
}

pub fn state(desk: &Desk, name: &str, cx: &TestAppContext) -> TabState {
    let tab = tab(desk, name, cx);
    cx.read(|cx| tab.read(cx).state(cx))
}

/// The selected texts, the active one first, then in the order of the text.
pub fn selected(desk: &Desk, name: &str, cx: &TestAppContext) -> Vec<String> {
    let text = desk.text(name, cx);
    let ranges = ranges(desk, name, cx).into_iter();
    ranges.map(|range| text[range].to_owned()).collect()
}

/// The selections, the active one first, then in the order of the text.
pub fn ranges(desk: &Desk, name: &str, cx: &TestAppContext) -> Vec<Range<usize>> {
    let state = state(desk, name, cx);
    let mut ranges: Vec<_> = state
        .selections
        .into_iter()
        .map(|(range, _)| range)
        .collect();
    ranges[1..].sort_by_key(|range| range.start);
    ranges
}

pub fn select(desk: &Desk, name: &str, range: Range<usize>, cx: &mut TestAppContext) {
    desk.edit(
        name,
        |editor, _, cx| editor.set_selected_range(range, cx),
        cx,
    );
}

pub fn find_state(desk: &Desk, name: &str, cx: &TestAppContext) -> FindState {
    let tab = tab(desk, name, cx);
    cx.read(|cx| {
        let find = tab.read(cx).find_panel().expect("the panel was opened");
        find.read(cx).state(cx)
    })
}

/// The byte range of the `n`th occurrence, from 0.
pub fn nth(text: &str, part: &str, n: usize) -> Range<usize> {
    let (start, _) = text
        .match_indices(part)
        .nth(n)
        .unwrap_or_else(|| panic!("no {part:?} number {n} in {text:?}"));
    start..start + part.len()
}

/// Undo as the keys do it, until the text does not change.
pub fn undo_all(desk: &Desk, name: &str, cx: &mut TestAppContext) -> usize {
    let mut steps = 0;
    loop {
        let before = desk.text(name, cx);
        desk.press("cmd-z", cx);
        if desk.text(name, cx) == before {
            return steps;
        }
        steps += 1;
    }
}
