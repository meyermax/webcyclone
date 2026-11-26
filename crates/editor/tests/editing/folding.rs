//! ED-4: folding by the syntax tree with the actions and their keys, line numbers, and Tab and Enter by the
//! indentation of `.editorconfig`.

use gpui_kit::TestAppContext;

use crate::{desk, nth, select, state};

const SOURCE: &str = "\
function a() {
  // ракета 🚀
  function b() {
    if (x) {
      y();
    }
  }
  if (z) {
    w();
  }
}
class C {
  m() {
    return 1;
  }
}
";

/// The first lines of the folded regions after `keys`, with the caret on `line`.
fn folded_after(keys: &str, line: &str, cx: &mut TestAppContext) -> Vec<usize> {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let at = nth(SOURCE, line, 0).start;
    select(&desk, "main.ts", at..at, cx);
    desk.press(keys, cx);
    assert_eq!(
        desk.text("main.ts", cx),
        SOURCE,
        "{keys}: folding changes no text"
    );
    state(&desk, "main.ts", cx).folded
}

#[gpui_kit::test]
fn ed4_collapse_and_expand_fold_the_regions_of_the_syntax_tree(cx: &mut TestAppContext) {
    // The innermost region around the caret, then the one around it.
    assert_eq!(folded_after("cmd--", "y();", cx), [3]);
    assert_eq!(folded_after("cmd-- cmd--", "y();", cx), [2, 3]);
    // Expand opens what is seen: the outer region; the inner one stays folded.
    assert_eq!(folded_after("cmd-- cmd-- cmd-=", "y();", cx), [3]);
    assert_eq!(
        folded_after("cmd-- cmd-- cmd-= cmd-=", "y();", cx),
        [0usize; 0]
    );
    // All of them, and none.
    assert_eq!(folded_after("cmd-_", "y();", cx), [0, 2, 3, 7, 11, 12]);
    assert_eq!(folded_after("cmd-_ cmd-+", "y();", cx), [0usize; 0]);
    // With the regions inside.
    assert_eq!(folded_after("alt-cmd--", "function b", cx), [2, 3]);
    assert_eq!(folded_after("cmd-_ alt-cmd-=", "class C", cx), [0, 2, 3, 7]);
    // Nothing to fold around the caret.
    let desk = desk::open(&[("main.ts", b"let a = 1;\n")], cx);
    desk.open_file("main.ts", cx);
    desk.press("cmd--", cx);
    assert_eq!(state(&desk, "main.ts", cx).folded, [0usize; 0]);
}

/// The editor of a tab has line numbers in a gutter, and the folded text is hidden from the lines.
#[gpui_kit::test]
fn ed4_line_numbers_take_a_gutter_and_folds_hide_lines(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let editor = desk.editor("main.ts", cx);
    let rows =
        |cx: &TestAppContext| cx.read(|cx| editor.read(cx).display_map().display_row_count());
    let gutter = cx.read(|cx| editor.read(cx).text_origin_offset());
    assert!(
        gutter.is_some_and(|gutter| f32::from(gutter) > 10.),
        "{gutter:?}"
    );
    let all = rows(cx);
    desk.press("cmd-_", cx);
    assert!(rows(cx) < all / 2, "{} of {all}", rows(cx));
}

/// Tab and Enter indent with a tab or with spaces, as `.editorconfig` says for the file.
#[gpui_kit::test]
fn ed4_tab_and_enter_indent_as_the_editorconfig_says(cx: &mut TestAppContext) {
    let config = "root = true\n[tabs/*.ts]\nindent_style = tab\ntab_width = 8\n[spaces/*.ts]\nindent_style = space\nindent_size = 2\n";
    let source = "function f() {\n}\n";
    let desk = desk::open(
        &[
            (".editorconfig", config.as_bytes()),
            ("tabs/a.ts", source.as_bytes()),
            ("spaces/a.ts", source.as_bytes()),
        ],
        cx,
    );
    for (name, level) in [("tabs/a.ts", "\t"), ("spaces/a.ts", "  ")] {
        desk.open_file(name, cx);
        let at = nth(source, "{", 0).end;
        select(&desk, name, at..at, cx);
        desk.press("enter", cx);
        desk.type_text("цена();", cx);
        assert_eq!(
            desk.text(name, cx),
            format!("function f() {{\n{level}цена();\n}}\n"),
            "{name}: Enter"
        );
        desk.press("enter tab", cx);
        desk.type_text("x", cx);
        assert_eq!(
            desk.text(name, cx),
            format!("function f() {{\n{level}цена();\n{level}{level}x\n}}\n"),
            "{name}: Tab"
        );
    }
}
