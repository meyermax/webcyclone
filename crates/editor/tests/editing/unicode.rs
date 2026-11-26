//! ED-7: an input method composes text with the functions of the editor: the marked text is not a text yet
//! for search and for the actions that edit, the committed one is.

use gpui_kit::{EntityInputHandler as _, SharedString, TestAppContext, test::TestWindowExt as _};
use webcyclone_editor::FIND_COUNTER_ID;

use crate::{desk, select};

const TEXT: &str = "let 日本 = 1;\n";

fn counter(desk: &desk::Desk, cx: &mut TestAppContext) -> String {
    let counter = desk.update(cx, |window, _| {
        window.find(SharedString::from(FIND_COUNTER_ID))
    });
    counter.label().unwrap_or_default().to_owned()
}

#[gpui_kit::test]
fn ed7_a_composition_counts_for_search_and_actions_when_it_is_committed(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    select(&desk, "main.ts", 4..10, cx);
    desk.press("cmd-f", cx);
    assert_eq!(counter(&desk, cx), "1/1");
    // The text has the focus again; a composition at its end.
    desk.press("escape", cx);
    let end = TEXT.len();
    let editor = desk.editor("main.ts", cx);
    desk.update(cx, |window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(end..end, cx);
            editor.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
            editor.replace_and_mark_text_in_range(None, "にほ", Some(2..2), window, cx);
        })
    });
    desk.settle(cx);
    // An action that edits waits for the end of the composition: it changes nothing meanwhile.
    desk.command(webcyclone_editor::DUPLICATE_LINE, cx);
    assert_eq!(desk.text("main.ts", cx), format!("{TEXT}にほ"));
    desk.update(cx, |window, cx| {
        editor.update(cx, |editor, cx| {
            editor.replace_text_in_range(None, "日本", window, cx)
        })
    });
    desk.settle(cx);
    assert_eq!(desk.text("main.ts", cx), format!("{TEXT}日本"));
    desk.press("cmd-f", cx);
    assert_eq!(
        counter(&desk, cx),
        "2 results",
        "the committed text is found"
    );
    desk.press("escape", cx);
    desk.command(webcyclone_editor::DUPLICATE_LINE, cx);
    assert_eq!(desk.text("main.ts", cx), format!("{TEXT}日本\n日本"));
    desk.press("cmd-z cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), TEXT);
}
