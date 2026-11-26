//! What plugins hear when the user types (ED-7, PL-6): replacements in UTF-16 positions, one after another,
//! counted on the rope of the editor; the end of a composition of an input method is only what changed.

use gpui_kit::{ClipboardItem, EntityInputHandler as _, TestAppContext, component::input::Paste};
use webcyclone_core::api::{
    documents::{DocumentChange, DocumentEdits, DocumentEvent, Documents as _},
    positions,
    text::{Position, Range, TextEdit},
};

use crate::desk::{self, Desk, result};

const TEXT: &str = "const 👋 = '👩‍👩‍👧';\nlet пользователь = 1;\n";

/// Applies what the plugin heard to its own copy, as a plugin with a copy does.
fn follow(copy: &mut String, version: &mut u32, heard: Vec<DocumentEvent>) -> Vec<DocumentChange> {
    let mut changes = Vec::new();
    for event in heard {
        if let DocumentEvent::Changed(change) = event {
            assert_eq!(change.previous_version, *version, "nothing is missed");
            *copy = positions::apply_in_sequence(copy, change.edits.as_ref().unwrap());
            *version = change.version;
            changes.push(change);
        }
    }
    changes
}

fn opened(desk: &Desk, name: &str, cx: &mut TestAppContext) -> (String, u32) {
    desk.open_file(name, cx);
    desk.take();
    let text = desk.documents.text(name.into()).unwrap();
    (text.text, text.version)
}

#[gpui_kit::test]
fn ed7_typed_edits_are_told_in_utf16_positions_counted_on_the_rope(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    let (mut copy, mut version) = opened(&desk, "main.ts", cx);
    desk.type_after("main.ts", "👋", "🎉", cx);
    desk.type_after("main.ts", "👩‍👩‍👧", "й", cx);
    desk.type_after("main.ts", "пользователь", "\nновая строка", cx);
    desk.press("backspace backspace", cx);
    desk.edit(
        "main.ts",
        |editor, window, cx| {
            // A selection of the user replaced, across lines.
            let start = editor.text().to_string().find("= 1").unwrap();
            editor.set_selected_range(start..start + 3, cx);
            editor.replace_text_in_range(None, "= 'два'", window, cx);
        },
        cx,
    );
    let changes = follow(&mut copy, &mut version, desk.take_documents());
    assert!(changes.len() >= 5, "{changes:?}");
    assert_eq!(copy, desk.text("main.ts", cx));
    assert_eq!(copy, desk.snapshot("main.ts"));
    let first = &changes[0].edits.as_ref().unwrap()[0];
    assert_eq!(
        first.range,
        Range::at(Position::new(0, 8)),
        "after `const 👋`"
    );
    assert_eq!(first.new_text, "🎉");
}

/// The editor holds `\n`; a pasted text may bring `\r`, which ends a line for the contract.
#[gpui_kit::test]
fn ed7_positions_after_a_pasted_carriage_return_are_the_ones_of_the_contract(
    cx: &mut TestAppContext,
) {
    let desk = desk::open(&[("crlf.ts", b"one\r\ntwo\r\n")], cx);
    let (mut copy, mut version) = opened(&desk, "crlf.ts", cx);
    assert_eq!(copy, "one\ntwo\n");
    let at = desk.offset_after("crlf.ts", "one", cx);
    desk.edit(
        "crlf.ts",
        |editor, _, cx| editor.set_selected_range(at..at, cx),
        cx,
    );
    desk.update(cx, |window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("\r\n1\r2".into()));
        window.dispatch_action(Box::new(Paste), cx);
    });
    desk.settle(cx);
    assert_eq!(
        desk.text("crlf.ts", cx),
        "one\r\n1\r2\ntwo\n",
        "pasted as it was"
    );
    desk.type_after("crlf.ts", "two", "!", cx);
    let changes = follow(&mut copy, &mut version, desk.take_documents());
    assert_eq!(copy, desk.text("crlf.ts", cx));
    let last = changes.last().unwrap().edits.as_ref().unwrap();
    assert_eq!(last[0].range, Range::at(Position::new(3, 3)), "{changes:?}");
    let text = desk.snapshot("crlf.ts");
    assert_eq!(positions::position(&text, text.len()), Position::new(4, 0));
    // Saved, every line break is the one of the file.
    desk.command(webcyclone_editor::SAVE, cx);
    assert_eq!(desk.disk("crlf.ts"), b"one\r\n1\r\n2\r\ntwo!\r\n");
}

/// The editor tells the end of a composition as a replacement of the whole text.
#[gpui_kit::test]
fn ed7_the_end_of_a_composition_is_told_as_what_changed(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes())], cx);
    let (mut copy, mut version) = opened(&desk, "main.ts", cx);
    let at = desk.offset_after("main.ts", "let ", cx);
    desk.edit(
        "main.ts",
        |editor, window, cx| {
            editor.set_selected_range(at..at, cx);
            editor.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
            editor.replace_and_mark_text_in_range(None, "にほ", Some(2..2), window, cx);
        },
        cx,
    );
    assert_eq!(
        desk.take_documents(),
        [],
        "what is composed is not a text yet"
    );
    assert_eq!(desk.snapshot("main.ts"), TEXT);
    desk.edit(
        "main.ts",
        |editor, window, cx| editor.replace_text_in_range(None, "日本", window, cx),
        cx,
    );
    let changes = follow(&mut copy, &mut version, desk.take_documents());
    assert_eq!(copy, desk.text("main.ts", cx));
    let [change] = changes.as_slice() else {
        panic!("{changes:?}");
    };
    assert_eq!(
        change.edits.as_deref(),
        Some([TextEdit::new(Range::at(Position::new(1, 4)), "日本")].as_slice()),
        "not the whole text"
    );
}

/// PL-7: edits of a plugin would break a composition: they are refused, nothing is changed.
#[gpui_kit::test]
fn pl7_edits_are_refused_while_an_input_method_composes(cx: &mut TestAppContext) {
    let desk = desk::open(&[("main.ts", TEXT.as_bytes()), ("other.ts", b"other")], cx);
    desk.open_file("other.ts", cx);
    let (_, version) = opened(&desk, "main.ts", cx);
    let end = TEXT.len();
    desk.edit(
        "main.ts",
        |editor, window, cx| {
            editor.set_selected_range(end..end, cx);
            editor.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
        },
        cx,
    );
    let edits = vec![
        DocumentEdits {
            path: "other.ts".into(),
            version: None,
            edits: vec![TextEdit::new(Range::at(Position::new(0, 0)), "// ")],
        },
        DocumentEdits {
            path: "main.ts".into(),
            version: Some(version),
            edits: vec![TextEdit::new(Range::at(Position::new(0, 0)), "// ")],
        },
    ];
    let documents = desk.documents.clone();
    let refused = result(async move { documents.apply(edits).await }, cx);
    assert_eq!(refused.unwrap_err().code, "documents.busy");
    assert_eq!(desk.text("other.ts", cx), "other", "all or nothing");
    assert!(desk.text("main.ts", cx).starts_with("const"));
}
