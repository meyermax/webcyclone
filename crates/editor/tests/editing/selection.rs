//! ED-2: selections by syntax, by columns and by occurrences, and typing at many carets with the layer of
//! documents.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use gpui_kit::{
    Modifiers, MouseButton, TestAppContext,
    component::highlighter::{LanguageRegistry, read_syntax_highlighter},
    test::TestEventExt as _,
};
use webcyclone_core::api::documents::DocumentEvent;

use crate::{desk, nth, ranges, select, selected, state};

const SOURCE: &str =
    "function total(цена: number) {\n  return f(\"🚀 ракета\", цена) + g([1, 22]);\n}\n";

#[gpui_kit::test]
fn ed2_the_selection_extends_and_shrinks_by_the_syntax_at_every_caret(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", SOURCE.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let rocket = nth(SOURCE, "ракета", 0).start + 2;
    let number = nth(SOURCE, "22", 0).start + 1;
    select(&desk, "main.ts", rocket..rocket, cx);
    desk.edit(
        "main.ts",
        |editor, _, cx| editor.add_selection(number..number, cx),
        cx,
    );
    let carets = ranges(&desk, "main.ts", cx);

    desk.press("alt-up", cx);
    assert_eq!(selected(&desk, "main.ts", cx), ["🚀 ракета", "22"]);
    desk.press("alt-up", cx);
    assert_eq!(selected(&desk, "main.ts", cx), ["\"🚀 ракета\"", "1, 22"]);
    desk.press("alt-up", cx);
    assert_eq!(
        selected(&desk, "main.ts", cx),
        ["\"🚀 ракета\", цена", "[1, 22]"]
    );
    // Back the same way, to the carets where it began.
    desk.press("alt-down", cx);
    assert_eq!(selected(&desk, "main.ts", cx), ["\"🚀 ракета\"", "1, 22"]);
    desk.press("alt-down alt-down", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), carets);
    // Nothing to go back to.
    desk.press("alt-down", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), carets);

    // Another selection forgets the way back.
    desk.press("alt-up", cx);
    select(&desk, "main.ts", rocket..rocket + 2, cx);
    desk.press("alt-down", cx);
    assert_eq!(ranges(&desk, "main.ts", cx), [rocket..rocket + 2]);
    assert_eq!(
        desk.text("main.ts", cx),
        SOURCE,
        "selecting changes no text"
    );
}

/// The script in HTML is selected by the syntax of JavaScript, with the tree of the editor.
#[gpui_kit::test]
fn ed2_the_selection_extends_by_the_syntax_of_an_embedded_language(cx: &mut TestAppContext) {
    let html = "<p>т</p>\n<script>\nconst x = [1, 22];\n</script>\n";
    let desk = desk::open(&[("index.html", html.as_bytes())], cx);
    desk.open_file("index.html", cx);
    let at = nth(html, "22", 0).start + 1;
    select(&desk, "index.html", at..at, cx);
    desk.press("alt-up alt-up alt-up", cx);
    assert_eq!(selected(&desk, "index.html", cx), ["[1, 22]"]);
}

/// AR-4: the selection of a file of a hundred thousand lines grows by the tree the editor has; nothing is
/// parsed again. Every parse of a highlighter takes a parser from the registry of gpui-kit: a factory that
/// counts them sees none while the selection grows and shrinks.
#[gpui_kit::test]
fn ar4_the_selection_of_a_large_file_extends_without_a_parse_of_its_own(cx: &mut TestAppContext) {
    static PARSERS: AtomicUsize = AtomicUsize::new(0);
    let registry = LanguageRegistry::singleton();
    let mut counted = registry.language("typescript").expect("bundled");
    counted.name = COUNTED.into();
    registry.register(COUNTED, &counted);
    let grammar = counted.language.clone().expect("a grammar");
    registry.register_parser_factory(
        COUNTED,
        Arc::new(move || {
            PARSERS.fetch_add(1, Ordering::SeqCst);
            Ok((tree_sitter::Parser::new(), grammar.clone()))
        }),
    );

    let line = "export const цена_1 = f(\"🚀\", [1, 2]);\n";
    let text = line.repeat(100_000);
    let desk = desk::open(&[("big.ts", text.as_bytes())], cx);
    desk.open_file("big.ts", cx);
    desk.edit(
        "big.ts",
        |editor, _, cx| editor.set_highlighter(COUNTED, cx),
        cx,
    );
    let at = text.len() - line.len() + line.find('2').unwrap();
    select(&desk, "big.ts", at..at, cx);
    let editor = desk.editor("big.ts", cx);
    let is_parsed = cx.read(|cx| {
        read_syntax_highlighter(editor.read(cx), |highlighter| {
            let tree = highlighter.tree();
            let is_whole = tree.is_some_and(|tree| !tree.root_node().has_changes());
            is_whole && highlighter.language() == COUNTED
        })
    });
    assert_eq!(is_parsed, Some(true), "the editor has the tree");
    let parsed = PARSERS.load(Ordering::SeqCst);
    assert!(parsed > 0, "the factory counts");

    desk.press("alt-up", cx);
    assert_eq!(selected(&desk, "big.ts", cx), ["2"]);
    desk.press("alt-up", cx);
    assert_eq!(selected(&desk, "big.ts", cx), ["1, 2"]);
    desk.press("alt-down alt-down", cx);
    assert_eq!(ranges(&desk, "big.ts", cx), [at..at]);
    assert_eq!(
        PARSERS.load(Ordering::SeqCst),
        parsed,
        "no parse of its own"
    );
}

/// The name of the grammar of TypeScript whose parses are counted.
const COUNTED: &str = "typescript-counted";

/// Column Selection Mode: Shift and the arrows make a block, a column is a grapheme cluster, typing goes
/// into every line and undo takes it back at once.
#[gpui_kit::test]
fn ed2_the_column_selection_mode_makes_a_block_by_keys(cx: &mut TestAppContext) {
    let text = "abcdef\ne\u{301}👩‍👩‍👧xyz\nцена 🇺🇦\nok\n";
    let desk = desk::open(&[("main.ts", text.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    select(&desk, "main.ts", 1..1, cx);
    desk.press("cmd-*", cx);
    assert!(state(&desk, "main.ts", cx).column_mode);
    desk.press("shift-down shift-down shift-right shift-right", cx);
    assert_eq!(
        selected(&desk, "main.ts", cx),
        ["ен", "bc", "👩‍👩‍👧x"],
        "the line of the caret first"
    );
    desk.type_text("Ж", cx);
    assert_eq!(desk.text("main.ts", cx), "aЖdef\ne\u{301}Жyz\nцЖа 🇺🇦\nok\n");
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), text, "one step of undo");
    // From a line where a column is several characters: after the letter with its mark and the family.
    let at = nth(text, "xyz", 0).start;
    select(&desk, "main.ts", at..at, cx);
    desk.press("shift-down shift-right", cx);
    assert_eq!(selected(&desk, "main.ts", cx), ["н", "x"]);

    // Off again: Shift and an arrow select lines.
    desk.press("cmd-*", cx);
    assert!(!state(&desk, "main.ts", cx).column_mode);
    select(&desk, "main.ts", 0..0, cx);
    desk.press("shift-down", cx);
    assert_eq!(
        selected(&desk, "main.ts", cx),
        ["abcdef\n"],
        "a selection of lines again"
    );
}

/// The block of the mouse, which gpui-kit makes with Option and Shift, works in a tab too.
#[gpui_kit::test]
fn ed2_the_column_selection_by_the_mouse_selects_a_block(cx: &mut TestAppContext) {
    let text = "abcdef\nghijkl\nmnopqr\n";
    let desk = desk::open(&[("main.ts", text.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let editor = desk.editor("main.ts", cx);
    let corner = |range: std::ops::Range<usize>| {
        cx.read(|cx| editor.read(cx).range_to_bounds(&range).expect("laid out"))
    };
    let (from, to) = (corner(1..2), corner(18..19));
    desk.update(cx, |window, cx| {
        let modifiers = Modifiers {
            alt: true,
            shift: true,
            ..Modifiers::default()
        };
        window.change_modifiers(modifiers, cx);
        window.pointer_down(from.left_center(), MouseButton::Left, cx);
        window.pointer_move(to.left_center(), Some(MouseButton::Left), cx);
        window.pointer_up(to.left_center(), MouseButton::Left, cx);
        window.change_modifiers(Modifiers::default(), cx);
    });
    desk.settle(cx);
    let mut parts = selected(&desk, "main.ts", cx);
    parts.sort();
    assert_eq!(parts, ["bcd", "hij", "nop"]);
}

/// Add Selection for Next Occurrence, Select All Occurrences, Unselect Occurrence; typing changes all of
/// them as one step.
#[gpui_kit::test]
fn ed2_occurrences_are_added_one_by_one_or_all_at_once_and_taken_back(cx: &mut TestAppContext) {
    let text = "let цена = 1;\nf(цена, ценаX, цена);\n// цена\n";
    let desk = desk::open(&[("main.ts", text.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    let at = nth(text, "цена", 0).start + 2;
    select(&desk, "main.ts", at..at, cx);
    desk.press("ctrl-g", cx);
    assert_eq!(
        ranges(&desk, "main.ts", cx),
        [nth(text, "цена", 0)],
        "the word"
    );
    desk.press("ctrl-g ctrl-g", cx);
    assert_eq!(
        ranges(&desk, "main.ts", cx),
        [
            nth(text, "цена", 0),
            nth(text, "цена", 1),
            nth(text, "цена", 2)
        ]
    );
    desk.press("ctrl-shift-g", cx);
    assert_eq!(
        ranges(&desk, "main.ts", cx),
        [nth(text, "цена", 0), nth(text, "цена", 1)],
        "the last one added goes"
    );
    desk.press("ctrl-cmd-g", cx);
    assert_eq!(ranges(&desk, "main.ts", cx).len(), 5);
    desk.type_text("ж", cx);
    assert_eq!(desk.text("main.ts", cx), "let ж = 1;\nf(ж, жX, ж);\n// ж\n");
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), text);
}

/// Typing at three carets is one change for the plugins, with one version, and one step of undo.
#[gpui_kit::test]
fn ed2_typing_at_many_carets_is_one_change_of_the_document_and_one_step_of_undo(
    cx: &mut TestAppContext,
) {
    let text = "a\nb\nc\n";
    let desk = desk::open(&[("main.ts", text.as_bytes())], cx);
    desk.open_file("main.ts", cx);
    select(&desk, "main.ts", 0..0, cx);
    desk.press("alt-cmd-down alt-cmd-down", cx);
    assert_eq!(ranges(&desk, "main.ts", cx).len(), 3);
    desk.take();
    desk.type_text("ё", cx);
    assert_eq!(desk.text("main.ts", cx), "ёa\nёb\nёc\n");
    let events = desk.take_documents();
    let [DocumentEvent::Changed(typed)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(typed.edits.as_ref().map(Vec::len), Some(3));
    assert_eq!(desk.snapshot("main.ts"), "ёa\nёb\nёc\n");
    desk.press("cmd-z", cx);
    assert_eq!(desk.text("main.ts", cx), text);
    let events = desk.take_documents();
    let [DocumentEvent::Changed(undone)] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert!(undone.version > typed.version);
    assert_eq!(desk.snapshot("main.ts"), text);
}
