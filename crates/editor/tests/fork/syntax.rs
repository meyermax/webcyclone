//! Reading the syntax tree of the editor (`read_syntax_highlighter`), without a parse of our own.

use std::ops::Range;

use gpui_kit::{
    TestAppContext,
    component::{
        highlighter::{SyntaxHighlighter, read_syntax_highlighter},
        input::Rope,
    },
};

use crate::harness::{Probe, nth, open};

const SOURCE: &str =
    "function total(цена: number): number {\n  return цена + f(\"🚀\");\n}\nlog(цена);\n";

/// The text and the tree the highlighter has: the tree as an S-expression and whether it waits for a parse.
fn tree(probe: &Probe, cx: &TestAppContext) -> Option<(String, String, bool)> {
    probe.read(cx, |editor| {
        read_syntax_highlighter(editor, |highlighter| {
            let root = highlighter.tree()?.root_node();
            let text = highlighter.text().to_string();
            Some((text, root.to_sexp(), root.has_changes()))
        })?
    })
}

/// What a parse from scratch gives.
fn parsed(language: &str, text: &str) -> (String, String, bool) {
    let mut highlighter = SyntaxHighlighter::new(language);
    assert!(highlighter.update(None, &Rope::from(text), None));
    let root = highlighter.tree().expect("the text is parsed").root_node();
    (text.to_owned(), root.to_sexp(), false)
}

/// The smallest node around `range` that is larger, in the innermost tree that has one.
fn enclosing(highlighter: &SyntaxHighlighter, range: &Range<usize>) -> Option<Range<usize>> {
    let larger = |node: Range<usize>| node.start <= range.start && range.end <= node.end;
    let trees: Vec<_> = highlighter.trees_at(range.start).collect();
    trees.into_iter().rev().find_map(|tree| {
        let root = tree.root_node();
        let mut node = root.descendant_for_byte_range(range.start, range.end)?;
        while !larger(node.byte_range()) || node.byte_range() == *range {
            node = node.parent()?;
        }
        Some(node.byte_range())
    })
}

fn expand(probe: &Probe, cx: &TestAppContext) -> Vec<Range<usize>> {
    probe.read(cx, |editor| {
        let selected = editor.selected_ranges();
        let expand = |highlighter: &SyntaxHighlighter| {
            let larger = |(range, _): &(Range<usize>, bool)| {
                enclosing(highlighter, range).expect("there is a larger node")
            };
            selected.iter().map(larger).collect()
        };
        read_syntax_highlighter(editor, expand).expect("the language has a parser")
    })
}

#[gpui_kit::test]
async fn ed2_the_tree_of_the_editor_is_the_tree_of_its_text(cx: &mut TestAppContext) {
    let probe = open("typescript", SOURCE, cx);
    assert_eq!(tree(&probe, cx), Some(parsed("typescript", SOURCE)));
    let language = probe.read(cx, |editor| {
        read_syntax_highlighter(editor, |highlighter| highlighter.language().to_string())
    });
    assert_eq!(language.as_deref(), Some("typescript"));

    // After typing, undo, and a new text.
    let end = SOURCE.len();
    probe.edit(cx, |editor, _, cx| editor.set_selected_range(end..end, cx));
    probe.type_text("да", cx);
    probe.settle(cx);
    let typed = format!("{SOURCE}да");
    assert_eq!(tree(&probe, cx), Some(parsed("typescript", &typed)));
    probe.press("cmd-z", cx);
    probe.settle(cx);
    assert_eq!(tree(&probe, cx), Some(parsed("typescript", SOURCE)));
    probe.edit(cx, |editor, window, cx| {
        editor.set_value("нет();", window, cx)
    });
    probe.settle(cx);
    assert_eq!(tree(&probe, cx), Some(parsed("typescript", "нет();")));
}

#[gpui_kit::test]
async fn ed2_the_selection_expands_by_the_tree_of_the_editor_for_every_cursor(
    cx: &mut TestAppContext,
) {
    let probe = open("typescript", SOURCE, cx);
    let in_word = |n: usize| {
        let start = nth(SOURCE, "цена", n).start + "це".len();
        start..start
    };
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(in_word(1), cx);
        editor.add_selection(in_word(2), cx);
    });
    for expected in [
        ["цена", "цена"],
        ["цена + f(\"🚀\")", "(цена)"],
        ["return цена + f(\"🚀\");", "log(цена)"],
    ] {
        let ranges = expand(&probe, cx);
        let texts: Vec<_> = ranges.iter().map(|range| &SOURCE[range.clone()]).collect();
        assert_eq!(texts, expected);
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(ranges[0].clone(), cx);
            editor.add_selection(ranges[1].clone(), cx);
        });
    }
}

/// A large text is parsed in the background: until then the tree says so, and it is not out of place.
#[gpui_kit::test]
async fn ed2_the_tree_of_a_large_text_says_that_it_waits_for_a_parse(cx: &mut TestAppContext) {
    let line = "const цена = \"🚀\";\n";
    let text = line.repeat(300 * 1024 / line.len());
    assert!(text.len() > 256 * 1024);
    let probe = open("typescript", &text, cx);
    let (_, _, waits) = tree(&probe, cx).expect("the text is parsed");
    assert!(!waits);

    let start = text.len() / 2 / line.len() * line.len();
    probe.edit(cx, |editor, window, cx| {
        editor.set_selected_range(start..start, cx);
        editor.insert("да(\"👩‍👩‍👧\");\n", window, cx);
    });
    let edited = probe.text(cx);
    let (text_of_tree, _, waits) = tree(&probe, cx).expect("the old tree is there");
    assert_eq!(text_of_tree, edited);
    assert!(waits, "the edit is not parsed yet");
    // The offsets behind the edit are moved.
    let last = edited.rfind("цена").unwrap();
    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(last..last, cx)
    });
    let ranges = expand(&probe, cx);
    assert_eq!(&edited[ranges[0].clone()], "цена");

    probe.settle(cx);
    assert_eq!(tree(&probe, cx), Some(parsed("typescript", &edited)));
}

#[gpui_kit::test]
async fn ed2_the_tree_of_an_embedded_language_is_readable(cx: &mut TestAppContext) {
    let source = "<p>привет</p>\n<script>\n  log(цена + \"🚀\");\n</script>\n";
    let probe = open("html", source, cx);
    let trees = |offset: usize, cx: &TestAppContext| {
        probe.read(cx, |editor| {
            read_syntax_highlighter(editor, |highlighter| {
                let trees = highlighter.trees_at(offset);
                let kinds = trees.map(|tree| tree.root_node().kind().to_owned());
                kinds.collect::<Vec<_>>()
            })
        })
    };
    let hello = nth(source, "привет", 0).start;
    let price = nth(source, "цена", 0).start;
    assert_eq!(trees(hello, cx).unwrap(), ["document"]);
    let end = nth(source, "</script>", 0).start;
    for embedded in [price, end] {
        assert_eq!(trees(embedded, cx).unwrap(), ["document", "program"]);
    }
    assert_eq!(trees(end + 1, cx).unwrap(), ["document"]);

    probe.edit(cx, |editor, _, cx| {
        editor.set_selected_range(price..price, cx)
    });
    for expected in ["цена", "цена + \"🚀\"", "(цена + \"🚀\")"] {
        let ranges = expand(&probe, cx);
        assert_eq!(&source[ranges[0].clone()], expected);
        probe.edit(cx, |editor, _, cx| {
            editor.set_selected_range(ranges[0].clone(), cx)
        });
    }
}

#[gpui_kit::test]
async fn ed2_a_text_without_a_parser_has_no_tree(cx: &mut TestAppContext) {
    let probe = open("text", SOURCE, cx);
    assert_eq!(tree(&probe, cx), None);
    assert_eq!(probe.text(cx), SOURCE);
}
