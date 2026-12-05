//! The languages of plugins in the editor (PL-11, docs/decisions/0077): a document is in the language of a
//! plugin by the name of its file, comments and pairs as the contribution says; a document that is open when the
//! plugin comes takes the language, and loses it when the plugin goes; the listeners hear it as a rename.

use std::sync::{Arc, Mutex};

use gpui_kit::TestAppContext;
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        document_handler::DocumentHandler,
        documents::{DocumentEvent, Documents as _},
        errors::ApiError,
        languages::{Delimiters, Language},
        listeners::DocumentListener,
    },
    testing,
};
use webcyclone_editor::{COMMENT_BLOCK, COMMENT_LINE};

use crate::desk::{self, Desk};

/// What a listener of one language heard: the kind of each event and its path.
#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

impl DocumentHandler for Heard {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        let said = match event {
            DocumentEvent::Opened(document) => {
                format!("opened {} {}", document.path, document.language)
            }
            DocumentEvent::Closed(path) => format!("closed {path}"),
            DocumentEvent::Changed(change) => format!("changed {}", change.path),
            DocumentEvent::Saved(document) => format!("saved {}", document.path),
            _ => return Box::pin(std::future::ready(Ok(()))),
        };
        self.0.lock().unwrap().push(said);
        Box::pin(std::future::ready(Ok(())))
    }
}

impl Heard {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

fn pair(open: &str, close: &str) -> Delimiters {
    Delimiters {
        open: open.into(),
        close: close.into(),
    }
}

/// TOML of a third-party plugin: `#` comments, `[` and `"` close themselves, `(` does not.
fn toml() -> Language {
    Language {
        extensions: vec!["toml".into()],
        file_names: vec!["Cargo.lock".into()],
        comment: Some("#".into()),
        block_comment: Some(pair("#[", "]#")),
        brackets: vec![pair("[", "]")],
        auto_closing: vec![pair("[", "]"), pair("\"", "\"")],
        ..testing::language("toml")
    }
}

/// The plugin of the language with a listener of it.
fn toml_plugin() -> (Plugin, Heard) {
    let heard = Heard::default();
    let listener = DocumentListener {
        languages: vec!["toml".into()],
        selections: false,
    };
    let plugin = Plugin {
        handlers: Handlers {
            document_handler: Some(Arc::new(heard.clone())),
            ..Handlers::default()
        },
        ..testing::plugin("acme.toml", vec![toml().into(), listener.into()])
    };
    (plugin, heard)
}

const CARGO: &str = "[package]\nname = \"a\"\n";

fn language(desk: &Desk, name: &str, cx: &TestAppContext) -> String {
    let document = desk.document(name, cx);
    cx.read(|cx| document.read(cx).language().to_owned())
}

/// The language of the highlighter of the editor of a document, once it has one.
fn highlighter_of(desk: &Desk, name: &str, cx: &TestAppContext) -> Option<String> {
    let editor = desk.editor(name, cx);
    cx.read(|cx| {
        let editor = editor.read(cx);
        editor.read_highlighter(|highlighter| highlighter.language().to_string())
    })
}

/// What the listener of all languages of the desk heard: the kind of each event, its path and language.
fn heard_by_all(desk: &Desk) -> Vec<String> {
    let events = desk.take_documents().into_iter();
    let said = events.filter_map(|event| match event {
        DocumentEvent::Opened(document) => Some(format!(
            "opened {} {} {}",
            document.path, document.language, document.version
        )),
        DocumentEvent::Closed(path) => Some(format!("closed {path}")),
        _ => None,
    });
    said.collect()
}

/// PL-11: a document opened before the plugin of its language is plain text; when the plugin comes it is in
/// the language — the documents of the core, the listeners of the language, the version — and when the plugin
/// goes it is plain text again. The text and what is not saved stay.
#[gpui_kit::test]
fn pl11_an_open_document_takes_the_language_of_a_plugin_that_comes_and_loses_it_when_it_goes(
    cx: &mut TestAppContext,
) {
    let desk = desk::open(&[("Cargo.toml", CARGO.as_bytes()), ("a.ts", b"x\n")], cx);
    desk.open_file("Cargo.toml", cx);
    desk.open_file("a.ts", cx);
    assert_eq!(language(&desk, "Cargo.toml", cx), "plaintext");
    desk.type_after("Cargo.toml", "name = \"a\"", "\n", cx);
    let version = desk.documents.text("Cargo.toml".into()).unwrap().version;
    desk.take();

    let (plugin, heard) = toml_plugin();
    let registry = desk.calls.registry();
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
    desk.settle(cx);
    assert_eq!(language(&desk, "Cargo.toml", cx), "toml");
    assert_eq!(
        language(&desk, "a.ts", cx),
        "typescript",
        "a built-in one stays"
    );
    let open = desk.documents.open_documents();
    let cargo = open.iter().find(|document| document.path == "Cargo.toml");
    let cargo = cargo.expect("open");
    assert_eq!(cargo.language, "toml", "the documents of the core say it");
    assert!(
        cargo.version > version,
        "another version: closed and opened"
    );
    assert_eq!(
        heard_by_all(&desk),
        [
            "closed Cargo.toml".to_owned(),
            format!("opened Cargo.toml toml {}", cargo.version),
        ],
        "as after a rename"
    );
    assert_eq!(heard.take(), ["opened Cargo.toml toml"]);
    assert!(
        desk.is_modified("Cargo.toml", cx),
        "what is not saved stays"
    );
    assert_eq!(desk.text("Cargo.toml", cx), format!("{CARGO}\n"));

    desk.type_after("Cargo.toml", "[package]", " ", cx);
    assert_eq!(heard.take(), ["changed Cargo.toml"], "it hears the changes");
    assert_eq!(
        highlighter_of(&desk, "Cargo.toml", cx).as_deref(),
        Some("plugin-toml"),
        "the diagnostics are drawn over it"
    );

    registry.unregister("acme.toml").unwrap();
    desk.settle(cx);
    assert_eq!(language(&desk, "Cargo.toml", cx), "plaintext");
    let events = heard_by_all(&desk);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0], "closed Cargo.toml");
    assert!(
        events[1].starts_with("opened Cargo.toml plaintext "),
        "{events:?}"
    );
}

/// PL-11: a document opened after the plugin is in its language from the start, by the extension and by the
/// whole name of the file.
#[gpui_kit::test]
fn pl11_a_file_opened_later_is_in_the_language_of_the_plugin(cx: &mut TestAppContext) {
    let desk = desk::open(
        &[
            ("Cargo.toml", CARGO.as_bytes()),
            ("Cargo.lock", b"# lock\n"),
            ("a.ini", b"a = 1\n"),
        ],
        cx,
    );
    let (plugin, heard) = toml_plugin();
    desk.calls
        .registry()
        .register(plugin, TrustLevel::ThirdParty)
        .unwrap();
    desk.open_file("Cargo.toml", cx);
    desk.open_file("Cargo.lock", cx);
    assert_eq!(language(&desk, "Cargo.toml", cx), "toml");
    assert_eq!(language(&desk, "Cargo.lock", cx), "toml");
    assert_eq!(
        heard.take(),
        ["opened Cargo.toml toml", "opened Cargo.lock toml"]
    );

    // A plugin with nothing but a language: the open document takes it all the same.
    desk.open_file("a.ini", cx);
    assert_eq!(language(&desk, "a.ini", cx), "plaintext");
    let ini = testing::plugin("acme.ini", vec![testing::language("ini").into()]);
    desk.calls
        .registry()
        .register(ini, TrustLevel::ThirdParty)
        .unwrap();
    desk.settle(cx);
    assert_eq!(language(&desk, "a.ini", cx), "ini");
}

/// PL-11, ED-2: Comment with Line Comment and with Block Comment write the comments of the contribution; the
/// pairs of the contribution close themselves, the others of gpui-kit do not; without the plugin the text is
/// plain text, which has no comments.
#[gpui_kit::test]
fn pl11_ed2_comments_and_pairs_are_the_ones_of_the_language_of_the_plugin(cx: &mut TestAppContext) {
    let desk = desk::open(&[("Cargo.toml", CARGO.as_bytes())], cx);
    let (plugin, _) = toml_plugin();
    let registry = desk.calls.registry();
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
    desk.type_after("Cargo.toml", "[package]", "", cx);
    // The editor has a highlighter of its own name that colours nothing: gpui-kit draws the diagnostics of a
    // text only over a highlighter.
    let editor = desk.editor("Cargo.toml", cx);
    let highlighter = cx.read(|cx| {
        let editor = editor.read(cx);
        let styles = |highlighter: &dyn gpui_kit::component::input::InputHighlighter| {
            (
                highlighter.language().to_string(),
                highlighter.fold_ranges(editor.text()).len(),
            )
        };
        editor.read_highlighter(styles)
    });
    assert_eq!(highlighter, Some(("plugin-toml".to_owned(), 0)));
    desk.command(COMMENT_LINE, cx);
    desk.settle(cx);
    assert_eq!(desk.text("Cargo.toml", cx), "# [package]\nname = \"a\"\n");
    desk.press("up", cx);
    desk.command(COMMENT_LINE, cx);
    desk.settle(cx);
    assert_eq!(desk.text("Cargo.toml", cx), CARGO, "and back");

    let start = desk.offset_after("Cargo.toml", "name = ", cx);
    let end = start + "\"a\"".len();
    desk.edit(
        "Cargo.toml",
        |editor, _, cx| editor.set_selected_range(start..end, cx),
        cx,
    );
    desk.command(COMMENT_BLOCK, cx);
    desk.settle(cx);
    assert_eq!(
        desk.text("Cargo.toml", cx),
        "[package]\nname = #[\"a\"]#\n",
        "the block comment of the contribution"
    );

    let end = desk.text("Cargo.toml", cx).len();
    desk.edit(
        "Cargo.toml",
        |editor, _, cx| editor.set_selected_range(end..end, cx),
        cx,
    );
    desk.type_text("[", cx);
    assert!(desk.text("Cargo.toml", cx).ends_with("[]"), "a pair of it");
    desk.press("right", cx);
    desk.type_text("(", cx);
    let text = desk.text("Cargo.toml", cx);
    assert!(text.ends_with("[]("), "not a pair of it: {text:?}");

    registry.unregister("acme.toml").unwrap();
    desk.settle(cx);
    let before = desk.text("Cargo.toml", cx);
    desk.command(COMMENT_LINE, cx);
    desk.settle(cx);
    assert_eq!(
        desk.text("Cargo.toml", cx),
        before,
        "plain text has no comments"
    );
}
