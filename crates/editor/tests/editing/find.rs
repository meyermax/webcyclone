//! ED-3: the panel of search and replace in a file, with case, whole words, regular expressions and their
//! groups, in Cyrillic and with emoji; AR-4: a file of a hundred thousand lines is searched in the
//! background.

use std::time::Instant;

use gpui_kit::{Focusable as _, SharedString, TestAppContext, test::TestWindowExt as _};
use webcyclone_editor::{
    FIND_COUNTER_ID, FIND_NEXT_ID, FIND_PREVIOUS_ID, IN_SELECTION_ID, MATCH_CASE_ID, REGEX_ID,
    REPLACE_ALL_ID, REPLACE_FIELD_ID, REPLACE_MATCH_ID, WHOLE_WORDS_ID,
};

use crate::{desk, desk::Desk, find_state, nth, ranges, select, selected, state};

const TEXT: &str = "Привет привет ПРИВЕТ приветы\nlet a1 = 1; let бета2 = 22; // 🚀👩‍👩‍👧 🚀\n";

fn counter(desk: &Desk, cx: &mut TestAppContext) -> String {
    let counter = desk.update(cx, |window, _| {
        window.find(SharedString::from(FIND_COUNTER_ID))
    });
    counter.label().unwrap_or_default().to_owned()
}

fn opened(cx: &mut TestAppContext) -> Desk {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    desk
}

#[gpui_kit::test]
fn ed3_the_panel_finds_with_the_case_of_any_script_whole_words_and_regular_expressions(
    cx: &mut TestAppContext,
) {
    let desk = opened(cx);
    select(&desk, "main.ts", nth(TEXT, "привет", 0), cx);
    desk.press("cmd-f", cx);
    let find = find_state(&desk, "main.ts", cx);
    assert!(find.is_open && !find.replaces);
    assert_eq!(find.query.text, "привет");
    // Case folded in Cyrillic, the selection is the second match.
    assert_eq!(counter(&desk, cx), "2/4");
    desk.click(MATCH_CASE_ID, cx);
    assert_eq!(counter(&desk, cx), "1/2");
    desk.click(WHOLE_WORDS_ID, cx);
    assert_eq!(counter(&desk, cx), "1/1");
    desk.click(MATCH_CASE_ID, cx);
    desk.click(WHOLE_WORDS_ID, cx);
    // A new query, typed into the field that has the focus: emoji and a ZWJ sequence.
    desk.press("cmd-a", cx);
    desk.type_text("🚀", cx);
    assert_eq!(counter(&desk, cx), "2 results");
    desk.press("cmd-a", cx);
    desk.type_text("👩‍👩‍👧", cx);
    assert_eq!(counter(&desk, cx), "1 results");
    // A regular expression; a wrong one says so.
    desk.press("cmd-a", cx);
    desk.type_text(r"\w+(\d)\s", cx);
    assert_eq!(counter(&desk, cx), "0 results", "a text, not an expression");
    desk.click(REGEX_ID, cx);
    assert_eq!(counter(&desk, cx), "2 results");
    desk.press("cmd-a", cx);
    desk.type_text("(", cx);
    assert_eq!(counter(&desk, cx), "Bad regular expression");
    assert_eq!(desk.text("main.ts", cx), TEXT, "searching changes no text");
}

#[gpui_kit::test]
fn ed3_next_and_previous_go_round_by_keys_buttons_and_enter(cx: &mut TestAppContext) {
    let desk = opened(cx);
    select(&desk, "main.ts", 0..0, cx);
    desk.press("cmd-f", cx);
    desk.type_text("🚀", cx);
    let rockets = [nth(TEXT, "🚀", 0), nth(TEXT, "🚀", 1)];
    desk.press("enter", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[0].clone()]);
    assert_eq!(counter(&desk, cx), "1/2");
    desk.press("enter", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[1].clone()]);
    desk.press("enter", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[0].clone()], "round");
    desk.press("shift-enter", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[1].clone()]);
    desk.click(FIND_PREVIOUS_ID, cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[0].clone()]);
    desk.click(FIND_NEXT_ID, cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[1].clone()]);
    // Escape: the panel closes, the text has the focus, the query stays for Find Next.
    desk.press("escape", cx);
    assert!(!find_state(&desk, "main.ts", cx).is_open);
    let editor = desk.editor("main.ts", cx);
    let focused = desk.update(cx, |window, cx| editor.focus_handle(cx).is_focused(window));
    assert!(focused, "the text has the focus");
    desk.press("cmd-g", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[0].clone()]);
    desk.press("cmd-shift-g", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rockets[1].clone()]);
    desk.type_text("ж", cx);
    assert!(desk.text("main.ts", cx).contains("👩‍👩‍👧 ж\n"));
}

/// Find Next without a search takes the word at the caret.
#[gpui_kit::test]
fn ed3_find_next_without_a_query_searches_the_word_at_the_caret(cx: &mut TestAppContext) {
    let desk = opened(cx);
    let at = nth(TEXT, "привет", 0).start + 2;
    select(&desk, "main.ts", at..at, cx);
    desk.press("cmd-g", cx);
    // From the caret on, in any case: the word itself is behind.
    assert_eq!(ranges(&desk, "main.ts", cx), [nth(TEXT, "ПРИВЕТ", 0)]);
    assert_eq!(find_state(&desk, "main.ts", cx).query.text, "привет");
}

/// Replace and Replace All with the groups of a regular expression; each is one step of undo, and redo
/// makes it again.
#[gpui_kit::test]
fn ed3_replace_and_replace_all_are_one_step_of_undo_each(cx: &mut TestAppContext) {
    let desk = opened(cx);
    select(&desk, "main.ts", 0..0, cx);
    desk.press("cmd-r", cx);
    assert!(find_state(&desk, "main.ts", cx).replaces);
    desk.type_text(r"let (\w+?)(\d+) = (\d+);", cx);
    desk.click(REGEX_ID, cx);
    assert_eq!(counter(&desk, cx), "2 results");
    desk.click(REPLACE_FIELD_ID, cx);
    desk.type_text("const ${1}_$2 = $3 * 10;", cx);
    // The first Replace selects the first match, the second one replaces it and selects the next.
    desk.click(REPLACE_MATCH_ID, cx);
    assert_eq!(selected(&desk, "main.ts", cx), ["let a1 = 1;"]);
    desk.click(REPLACE_MATCH_ID, cx);
    let once = TEXT.replace("let a1 = 1;", "const a_1 = 1 * 10;");
    assert_eq!(desk.text("main.ts", cx), once);
    assert_eq!(selected(&desk, "main.ts", cx), ["let бета2 = 22;"]);
    // Undo in a field of the panel is the one of the field; in the text, of the text.
    desk.press("escape", cx);
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), TEXT);
    // The panel opens again with the same query and replacement.
    select(&desk, "main.ts", 0..0, cx);
    desk.press("cmd-r", cx);
    let find = find_state(&desk, "main.ts", cx);
    assert_eq!(find.replacement, "const ${1}_$2 = $3 * 10;");
    assert!(find.query.regex);
    desk.click(REPLACE_ALL_ID, cx);
    let all = once.replace("let бета2 = 22;", "const бета_2 = 22 * 10;");
    assert_eq!(desk.text("main.ts", cx), all);
    assert_eq!(counter(&desk, cx), "0 results");
    desk.press("escape", cx);
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), TEXT, "one step");
    desk.press("cmd-shift-z", cx);
    assert_eq!(desk.text("main.ts", cx), all, "redo");
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), TEXT);
    assert_eq!(desk.snapshot("main.ts"), TEXT, "the plugins have it too");
}

/// A selection of several lines is searched in.
#[gpui_kit::test]
fn ed3_the_search_stays_in_the_selection_of_several_lines(cx: &mut TestAppContext) {
    let text = "a 🚀\nb 🚀\nc 🚀\nd 🚀\n";
    let desk = desk::open(&[("main.ts", text.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    select(
        &desk,
        "main.ts",
        nth(text, "b", 0).start..nth(text, "d", 0).start,
        cx,
    );
    desk.press("cmd-r", cx);
    assert!(find_state(&desk, "main.ts", cx).in_selection);
    desk.type_text("🚀", cx);
    assert_eq!(counter(&desk, cx), "2 results");
    desk.click(REPLACE_ALL_ID, cx);
    assert_eq!(desk.text("main.ts", cx), "a 🚀\nb \nc \nd 🚀\n");
    desk.click(IN_SELECTION_ID, cx);
    assert!(!find_state(&desk, "main.ts", cx).in_selection);
    assert_eq!(counter(&desk, cx), "2 results", "the whole text");
}

/// AR-4: the text of a hundred thousand lines is searched in the background, a search that a newer one
/// replaces is cancelled, and Replace All of a thousand matches is one step.
#[gpui_kit::test]
fn ar4_a_file_of_a_hundred_thousand_lines_is_searched_in_the_background(cx: &mut TestAppContext) {
    let line = "export const цена_1 = f(\"🚀\", [1, 2]);\n";
    let rare = "export const ракета = f(\"🚀\", [1, 2]);\n";
    let lines = (0..100_000).map(|number| if number % 100 == 0 { rare } else { line });
    let text: String = lines.collect();
    let desk = desk::open(&[("big.ts", text.as_bytes())], cx);
    desk.open_file("big.ts", cx);
    desk.press("cmd-f", cx);
    let tab = crate::tab(&desk, "big.ts", cx);
    let panel = cx.read(|cx| tab.read(cx).find_panel().unwrap().clone());
    let mut slowest = std::time::Duration::ZERO;
    for character in ["ц", "е", "н", "а"] {
        let began = Instant::now();
        desk.update(cx, |window, cx| window.input(character, cx));
        slowest = slowest.max(began.elapsed());
        assert!(
            cx.read(|cx| panel.read(cx).is_searching()),
            "in the background"
        );
        assert_eq!(cx.read(|cx| panel.read(cx).matches()), None, "not yet");
    }
    // Typing did not wait for any search; the last one is the one that counts.
    assert!(slowest.as_millis() < 100, "{slowest:?}");
    desk.settle(cx);
    assert_eq!(counter(&desk, cx), "99000 results");
    assert_eq!(find_state(&desk, "big.ts", cx).query.text, "цена");
    desk.press("cmd-a", cx);
    desk.type_text("ракета", cx);
    assert_eq!(counter(&desk, cx), "1000 results");
    desk.press("cmd-r", cx);
    desk.click(REPLACE_FIELD_ID, cx);
    desk.type_text("ж", cx);
    desk.click(REPLACE_ALL_ID, cx);
    assert_eq!(desk.text("big.ts", cx), text.replace("ракета", "ж"));
    desk.press("escape cmd-z", cx);
    assert_eq!(desk.text("big.ts", cx), text, "one step");
    assert_eq!(state(&desk, "big.ts", cx).selections.len(), 1);
}
