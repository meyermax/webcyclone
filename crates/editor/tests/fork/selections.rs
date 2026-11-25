//! Reading every selection (`EditorState::selected_ranges`), not only the active one.

use std::ops::Range;

use gpui_kit::{TestAppContext, component::input::EditorState};

use crate::harness::{nth, open};

const SOURCE: &str = "цена 🚀 цена\nцена 👩‍👩‍👧 цена\n";

fn caret(offset: usize) -> (Range<usize>, bool) {
    (offset..offset, false)
}

#[gpui_kit::test]
async fn ed2_every_selection_is_readable_the_active_one_first(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    assert_eq!(probe.read(cx, EditorState::selected_ranges), [caret(0)]);

    let price = |n| nth(SOURCE, "цена", n);
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range_with_direction(price(2), true, cx);
        editor.add_selection(price(0), cx);
        editor.add_selection(price(3), cx);
    });
    let expected = [(price(2), true), (price(0), false), (price(3), false)];
    assert_eq!(probe.read(cx, EditorState::selected_ranges), expected);
    let active = probe.read(cx, |editor| {
        (editor.selected_range(), editor.is_selection_reversed())
    });
    assert_eq!(active, expected[0]);

    // What is read can be set again.
    let selected = probe.read(cx, EditorState::selected_ranges);
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(0..0, cx);
        editor.set_selected_range_with_direction(selected[0].0.clone(), selected[0].1, cx);
        for (range, _) in &selected[1..] {
            editor.add_selection(range.clone(), cx);
        }
    });
    assert_eq!(probe.read(cx, EditorState::selected_ranges), expected);
}

#[gpui_kit::test]
async fn ed2_cursors_made_with_the_keyboard_are_readable(cx: &mut TestAppContext) {
    let probe = open("typescript", "раз\nдва\nтри\n", cx);
    let line = "раз\n".len();
    let letter = "р".len();
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(letter..letter, cx)
    });
    probe.draw(cx);
    probe.press("cmd-alt-down", cx);
    probe.press("cmd-alt-down", cx);
    let sorted = |cx: &TestAppContext| {
        let mut ranges = probe.read(cx, EditorState::selected_ranges);
        ranges.sort_by_key(|(range, _)| range.start);
        ranges
    };
    assert_eq!(sorted(cx), [0, 1, 2].map(|n| caret(n * line + letter)));

    // Typing moves all of them, a selection with the keyboard has a direction.
    probe.type_text("🎉", cx);
    assert_eq!(probe.text(cx), "р🎉аз\nд🎉ва\nт🎉ри\n");
    let line = "р🎉аз\n".len();
    let letter = "р🎉".len();
    assert_eq!(sorted(cx), [0, 1, 2].map(|n| caret(n * line + letter)));
    probe.press("shift-left", cx);
    let emoji = |n: usize| (n * line + "р".len()..n * line + letter, true);
    assert_eq!(sorted(cx), [0, 1, 2].map(emoji));

    probe.press("escape", cx);
    assert_eq!(probe.read(cx, EditorState::selected_ranges).len(), 1);
}
