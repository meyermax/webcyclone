//! Opening and saving files: encodings, byte order marks, line breaks (ED-5, UI-7), the commands (ED-5),
//! the place of `editor.open-file` and the language of the document.

use gpui_kit::TestAppContext;
use webcyclone_core::{
    api::{
        commands::Argument,
        documents::{DocumentEvent, Documents as _},
        text::{Position, Range},
    },
    documents::text_file::{Encoding, LineBreak},
};
use webcyclone_editor::{SAVE, SAVE_ALL};

use crate::desk::{self, Heard};

const CRLF: &[u8] = b"// \xd0\xbf\xd1\x80\xd0\xb8\xd0\xb2\xd0\xb5\xd1\x82\r\nlet a = 1;\r\n";

fn utf16le(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().flat_map(u16::to_le_bytes);
    [0xFF, 0xFE].into_iter().chain(units).collect()
}

#[gpui_kit::test]
fn ed5_crlf_and_the_byte_order_mark_stay_as_they_were_when_a_document_is_saved(
    cx: &mut TestAppContext,
) {
    let with_bom = [b"\xef\xbb\xbf".as_slice(), CRLF].concat();
    let utf16 = utf16le("// 👋\r\nlet a = 1;\r\n");
    let desk = desk::open(
        &[
            ("crlf.ts", CRLF),
            ("bom.ts", &with_bom),
            ("utf16.ts", &utf16),
            ("mixed.ts", b"one\r\ntwo\nthree\r"),
        ],
        cx,
    );
    for (name, encoding, line_break) in [
        ("crlf.ts", Encoding::Utf8, LineBreak::CrLf),
        ("bom.ts", Encoding::Utf8WithBom, LineBreak::CrLf),
        ("utf16.ts", Encoding::Utf16Le, LineBreak::CrLf),
        ("mixed.ts", Encoding::Utf8, LineBreak::CrLf),
    ] {
        desk.open_file(name, cx);
        let document = desk.document(name, cx);
        let format = cx.read(|cx| document.read(cx).format());
        assert_eq!(
            (format.encoding, format.line_break),
            (encoding, line_break),
            "{name}"
        );
        assert!(!desk.text(name, cx).contains('\r'), "the editor has `\\n`");
        assert!(
            !desk.snapshot(name).starts_with('\u{feff}'),
            "the mark is not text"
        );
        assert!(!desk.is_modified(name, cx));
    }
    let mixed = desk.document("mixed.ts", cx);
    assert!(cx.read(|cx| mixed.read(cx).format().mixed_line_breaks));

    // Enter types `\n`: the file gets its own line break for it.
    desk.type_after("crlf.ts", "1;", "\nlet b;", cx);
    assert!(desk.is_modified("crlf.ts", cx));
    desk.command(SAVE, cx);
    assert!(!desk.is_modified("crlf.ts", cx));
    // Typed after `1;`, before its line break.
    let expected = [CRLF, b"let b;\r\n".as_slice()].concat();
    assert_eq!(desk.disk("crlf.ts"), expected);

    for (name, line) in [
        ("bom.ts", "привет\n"),
        ("utf16.ts", "👋\n"),
        ("mixed.ts", "one\n"),
    ] {
        desk.type_after(name, line, "x", cx);
    }
    desk.command(SAVE_ALL, cx);
    let bom = desk.disk("bom.ts");
    assert!(bom.starts_with(b"\xef\xbb\xbf// "), "{bom:?}");
    assert_eq!(bom.iter().filter(|byte| **byte == b'\n').count(), 2);
    assert_eq!(
        bom.windows(2).filter(|pair| pair == b"\r\n").count(),
        2,
        "{bom:?}"
    );
    assert_eq!(desk.disk("utf16.ts"), utf16le("// 👋\r\nxlet a = 1;\r\n"));
    assert_eq!(desk.disk("mixed.ts"), b"one\r\nxtwo\r\nthree\r\n");
    for name in ["bom.ts", "utf16.ts", "mixed.ts"] {
        assert!(!desk.is_modified(name, cx), "{name}");
    }
    // Plugins hear that it is saved, with the version that is on the disk.
    let saved = desk
        .take()
        .into_iter()
        .filter(|heard| matches!(heard, Heard::Document(DocumentEvent::Saved(_))));
    assert_eq!(saved.count(), 4);
}

#[gpui_kit::test]
fn ed5_a_file_that_is_not_a_text_is_not_opened_and_not_changed(cx: &mut TestAppContext) {
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    let latin1 = b"Gr\xfc\xdfe";
    let desk = desk::open(&[("image.png", png), ("latin1.txt", latin1)], cx);
    for (name, code) in [
        ("image.png", "documents.not-text"),
        ("latin1.txt", "documents.not-text"),
        ("missing.ts", "documents.not-found"),
        ("", "documents.not-text"),
    ] {
        let args = vec![Argument::new("path", name)];
        let error = desk
            .run(webcyclone_editor::OPEN_FILE, args, cx)
            .unwrap_err();
        assert_eq!(error.code, code, "{name}");
        assert!(desk.tab(name, cx).is_none());
    }
    assert_eq!(desk.disk("image.png"), png);
    assert_eq!(desk.disk("latin1.txt"), latin1);
    assert_eq!(desk.take(), []);
}

/// NAV-3: a place, and a file outside of the project by its absolute path.
#[gpui_kit::test]
fn ed7_open_file_selects_a_place_and_takes_absolute_paths(cx: &mut TestAppContext) {
    let desk = desk::open(&[("src/a.ts", "// 👋 мир\nlet user = 1;\n".as_bytes())], cx);
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().canonicalize().unwrap().join("lib.d.ts");
    std::fs::write(&outside_file, "declare const x: 1;\n").unwrap();

    let number = |name: &str, value: i64| Argument::new(name, value);
    let absolute = desk.path("src/a.ts").to_string_lossy().into_owned();
    let args = vec![
        Argument::new("path", absolute.as_str()),
        number("line", 0),
        number("character", 3),
        number("end-line", 1),
        number("end-character", 4),
    ];
    desk.run(webcyclone_editor::OPEN_FILE, args, cx).unwrap();
    assert!(
        desk.tab("src/a.ts", cx).is_some(),
        "by the name of the project"
    );
    let editor = desk.editor("src/a.ts", cx);
    let selected = cx.read(|cx| editor.read(cx).selected_range());
    let text = desk.text("src/a.ts", cx);
    assert_eq!(&text[selected.clone()], "👋 мир\nlet ");
    let (path, selection, caret) = desk.active_selection().unwrap();
    assert_eq!(path, "src/a.ts");
    assert_eq!(
        selection,
        Range::new(Position::new(0, 3), Position::new(1, 4))
    );
    // The contract: the caret at the start of the place (`commands.wit`).
    assert_eq!(caret, Position::new(0, 3));
    let cursor = cx.read(|cx| editor.read(cx).cursor());
    assert_eq!(cursor, selected.start);

    // Open already: the place is selected.
    let args = vec![Argument::new("path", "src/a.ts"), number("line", 1)];
    desk.run(webcyclone_editor::OPEN_FILE, args, cx).unwrap();
    let (_, selection, _) = desk.active_selection().unwrap();
    assert_eq!(selection, Range::at(Position::new(1, 0)));

    let outside_name = outside_file.to_string_lossy().into_owned();
    let args = vec![Argument::new("path", outside_name.as_str())];
    desk.run(webcyclone_editor::OPEN_FILE, args, cx).unwrap();
    let open = desk.documents.open_documents();
    let names: Vec<_> = open.iter().map(|document| document.path.as_str()).collect();
    assert_eq!(names, [outside_name.as_str(), "src/a.ts"]);
    assert_eq!(open[0].language, "typescript");
    let (path, ..) = desk.active_selection().unwrap();
    assert_eq!(path, outside_name);
}

/// UI-1: conditions and key bindings ask about the language of the document in front.
#[gpui_kit::test]
fn ui1_the_key_context_of_an_editor_has_the_language_of_its_document(cx: &mut TestAppContext) {
    let desk = desk::open(&[("App.tsx", b"<a/>"), ("style.scss", b"a {}")], cx);
    for (name, language) in [("App.tsx", "typescriptreact"), ("style.scss", "scss")] {
        desk.open_file(name, cx);
        let context = desk.update(cx, |window, _| {
            webcyclone_ui::commands::context_keys(window)
        });
        assert!(context.contains("editor"), "{context:?}");
        assert!(
            context.has_value("editor-language", language),
            "{context:?}"
        );
        let condition = format!("editor-language == {language}");
        let condition = webcyclone_core::Condition::parse(&condition).unwrap();
        assert!(condition.holds(&context));
    }
}

/// UI-7: the status bar shows the encoding and the line breaks of the document in front.
#[gpui_kit::test]
fn ui7_the_encoding_and_the_line_breaks_of_the_active_document_are_known(cx: &mut TestAppContext) {
    let desk = desk::open(&[("crlf.ts", CRLF), ("lf.ts", b"let a;\n")], cx);
    assert!(cx.read(|cx| desk.tabs.read(cx).active_document()).is_none());
    for (name, line_break) in [("crlf.ts", "CRLF"), ("lf.ts", "LF"), ("crlf.ts", "CRLF")] {
        desk.open_file(name, cx);
        let active = cx.read(|cx| desk.tabs.read(cx).active_document()).unwrap();
        let (shown, format) = cx.read(|cx| {
            let document = active.read(cx);
            (document.name().to_owned(), document.format())
        });
        assert_eq!(shown, name);
        assert_eq!(format.line_break.name(), line_break);
        assert_eq!(format.encoding.name(), "UTF-8");
    }
}
