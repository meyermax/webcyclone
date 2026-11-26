//! ED-2, ED-4: the actions of lines and comments, by their keys: each is one step of undo and keeps the
//! caret on its text.

use gpui_kit::TestAppContext;

use crate::{desk, nth, ranges, select, selected};

const SOURCE: &str = "\
function a() {
  let q = 1;
  function цена() {
    return \"🚀\";
  }
  q++;
}
";

/// Runs `keys` with the caret at `at`, gives the text, and checks that one undo brings the source back.
fn after(keys: &str, at: usize, cx: &mut TestAppContext) -> String {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    select(&desk, "main.ts", at..at, cx);
    desk.press(keys, cx);
    let text = desk.text("main.ts", cx);
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), SOURCE, "{keys}: one step of undo");
    text
}

#[gpui_kit::test]
fn ed2_lines_are_duplicated_deleted_moved_and_joined_by_keys(cx: &mut TestAppContext) {
    let q = nth(SOURCE, "let q", 0).start;
    assert_eq!(
        after("cmd-d", q, cx),
        SOURCE.replace("  let q = 1;\n", "  let q = 1;\n  let q = 1;\n")
    );
    // The caret is in the copy.
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    select(&desk, "main.ts", q..q, cx);
    desk.press("cmd-d", cx);
    desk.type_text("ж", cx);
    assert_eq!(
        desk.text("main.ts", cx),
        SOURCE.replace("  let q = 1;\n", "  let q = 1;\n  жlet q = 1;\n")
    );
    assert_eq!(
        after("cmd-backspace", q, cx),
        SOURCE.replace("  let q = 1;\n", "")
    );
    assert_eq!(
        after("alt-shift-up", q, cx),
        SOURCE.replace(
            "function a() {\n  let q = 1;\n",
            "  let q = 1;\nfunction a() {\n"
        )
    );
    assert_eq!(
        after("alt-shift-down", q, cx),
        SOURCE.replace(
            "  let q = 1;\n  function цена() {\n",
            "  function цена() {\n  let q = 1;\n"
        )
    );
    assert_eq!(
        after("ctrl-shift-j", q, cx),
        SOURCE.replace("  let q = 1;\n  function", "  let q = 1; function")
    );
}

/// The function `цена` moves as a whole, over the statement above it and the one below it.
#[gpui_kit::test]
fn ed2_statements_move_whole(cx: &mut TestAppContext) {
    let price = nth(SOURCE, "цена", 0).start + 2;
    let function = "  function цена() {\n    return \"🚀\";\n  }\n";
    assert_eq!(
        after("cmd-shift-up", price, cx),
        SOURCE.replace(
            &format!("  let q = 1;\n{function}"),
            &format!("{function}  let q = 1;\n")
        )
    );
    assert_eq!(
        after("cmd-shift-down", price, cx),
        SOURCE.replace(
            &format!("{function}  q++;\n"),
            &format!("  q++;\n{function}")
        )
    );
    // The first statement of a block has nothing above it.
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let q = nth(SOURCE, "let q", 0).start;
    select(&desk, "main.ts", q..q, cx);
    desk.press("cmd-shift-up", cx);
    assert_eq!(desk.text("main.ts", cx), SOURCE);
}

#[gpui_kit::test]
fn ed2_comments_case_and_new_lines_by_keys(cx: &mut TestAppContext) {
    let q = nth(SOURCE, "let q", 0).start;
    assert_eq!(
        after("cmd-/", q, cx),
        SOURCE.replace("  let q = 1;", "  // let q = 1;")
    );
    let price = nth(SOURCE, "цена", 0).start + 2;
    assert_eq!(
        after("ctrl-?", price, cx),
        SOURCE.replace("цена()", "ц/**/ена()"),
        "an empty comment at the caret"
    );
    assert_eq!(
        after("cmd-shift-u", price, cx),
        SOURCE.replace("цена", "ЦЕНА")
    );
    assert_eq!(
        after("alt-cmd-enter", price, cx),
        SOURCE.replace("  function цена", "  \n  function цена")
    );
    assert_eq!(
        after("cmd-enter", price, cx),
        SOURCE.replace("function цена() {", "function ц\n  ена() {")
    );
    // Shift+Enter of Start New Line types a line break: the keymap leaves it to typing (its action runs
    // from the menu, Find Action and a binding of the user, below).
    assert_eq!(
        after("shift-enter", price, cx),
        SOURCE.replace("function цена", "function ц\n  ена"),
    );
}

/// The menu and Find Action run the actions that have no keys by default; their results.
#[gpui_kit::test]
fn ed2_the_actions_without_keys_do_what_they_say(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let q = nth(SOURCE, "let q", 0).start;
    select(&desk, "main.ts", q..q, cx);
    desk.command(webcyclone_editor::INDENT, cx);
    assert!(
        desk.text("main.ts", cx).contains("\n      let q"),
        "a level of 4 spaces"
    );
    desk.command(webcyclone_editor::UNINDENT, cx);
    desk.command(webcyclone_editor::UNINDENT, cx);
    assert!(desk.text("main.ts", cx).contains("\nlet q"));
    desk.press("cmd-z cmd-z cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), SOURCE);
    desk.command(webcyclone_editor::START_NEW_LINE, cx);
    assert!(desk.text("main.ts", cx).contains("let q = 1;\n  \n"));
    desk.press("cmd-z", cx);
    // Clone Caret Above and Below.
    select(&desk, "main.ts", q + 2..q + 2, cx);
    desk.command(webcyclone_editor::CLONE_CARET_BELOW, cx);
    desk.command(webcyclone_editor::CLONE_CARET_ABOVE, cx);
    assert_eq!(ranges(&desk, "main.ts", cx).len(), 3);
    desk.type_text("ё", cx);
    assert_eq!(desk.text("main.ts", cx).matches('ё').count(), 3);
}

/// Move Caret to Matching Brace goes between the brackets of a pair and to the one around the caret.
#[gpui_kit::test]
fn ed2_the_caret_goes_to_the_matching_brace(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let open = nth(SOURCE, "{", 1).start;
    let close = nth(SOURCE, "}", 0).end;
    select(&desk, "main.ts", open..open, cx);
    desk.press("ctrl-m", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [close..close]);
    desk.press("ctrl-m", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [open..open]);
    let inside = nth(SOURCE, "🚀", 0).start;
    select(&desk, "main.ts", inside..inside, cx);
    desk.press("ctrl-m", cx);
    assert_eq!(
        ranges(&desk, "main.ts", cx),
        [open..open],
        "the block around the caret"
    );
    // Go to Line: line and column from 1, a column is a grapheme cluster.
    desk.press("cmd-l", cx);
    assert!(crate::state(&desk, "main.ts", cx).go_to_line);
    desk.press("backspace", cx);
    desk.type_text("4:13", cx);
    desk.press("enter", cx);
    assert!(!crate::state(&desk, "main.ts", cx).go_to_line);
    assert_eq!(ranges(&desk, "main.ts", cx), [inside..inside]);
    desk.type_text("ж", cx);
    assert_eq!(selected(&desk, "main.ts", cx), [""]);
    assert!(
        desk.text("main.ts", cx).contains("\"ж🚀\""),
        "the text has the focus again"
    );
}
