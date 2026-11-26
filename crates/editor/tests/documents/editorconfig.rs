//! `.editorconfig` (ED-4): the indentation of a document, in the editor and for plugins, and its changes on
//! the disk without a restart.

use gpui_kit::TestAppContext;
use webcyclone_core::api::documents::{DocumentEvent, Documents as _, Indentation};

use crate::desk;

fn indentation(desk: &desk::Desk, name: &str) -> Indentation {
    let open = desk.documents.open_documents().into_iter();
    let document = open.into_iter().find(|document| document.path == name);
    document.expect("it is open").indentation
}

#[gpui_kit::test]
fn ed4_nested_editorconfig_files_say_how_a_document_is_indented(cx: &mut TestAppContext) {
    let desk = desk::open(
        &[
            (
                ".editorconfig",
                b"root = true\n[*]\nindent_style = space\nindent_size = 2\n",
            ),
            (
                "web/.editorconfig",
                b"[*.ts]\nindent_style = tab\ntab_width = 8\n",
            ),
            ("web/app.ts", b"let a;\n"),
            ("web/style.css", b"a {}\n"),
            ("main.ts", b"let b;\n"),
        ],
        cx,
    );
    let spaces = |size| Indentation { size, tabs: false };
    for (name, expected) in [
        ("main.ts", spaces(2)),
        ("web/style.css", spaces(2)),
        (
            "web/app.ts",
            Indentation {
                size: 8,
                tabs: true,
            },
        ),
    ] {
        desk.open_file(name, cx);
        assert_eq!(indentation(&desk, name), expected, "{name}");
    }
    // The editor indents so too: Tab types a tab character.
    desk.type_after("web/app.ts", "let a;\n", "", cx);
    desk.press("tab", cx);
    assert_eq!(desk.text("web/app.ts", cx), "let a;\n\t");
    desk.type_after("main.ts", "let b;\n", "", cx);
    desk.press("tab", cx);
    assert_eq!(desk.text("main.ts", cx), "let b;\n  ");

    // A change on the disk applies at once; plugins hear it.
    desk.take();
    desk.write("web/.editorconfig", b"[*.ts]\nindent_size = 3\n", cx);
    assert_eq!(indentation(&desk, "web/app.ts"), spaces(3));
    assert_eq!(indentation(&desk, "main.ts"), spaces(2));
    let heard = desk.take_documents();
    let changed: Vec<_> = heard
        .iter()
        .filter_map(|event| match event {
            DocumentEvent::IndentationChanged(document) => Some(document.path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(changed, ["web/app.ts"], "{heard:?}");
    desk.type_after("web/app.ts", "let a;", "", cx);
    desk.press("tab", cx);
    assert!(desk.text("web/app.ts", cx).starts_with("let a;   "));

    // Gone: what is above says it.
    std::fs::remove_file(desk.path("web/.editorconfig")).unwrap();
    desk.saw(&[("web/.editorconfig", false)], cx);
    assert_eq!(indentation(&desk, "web/app.ts"), spaces(2));
}
