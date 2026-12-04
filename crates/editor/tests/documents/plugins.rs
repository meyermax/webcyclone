//! What the editor tells plugins about where the user is and what it shows of theirs (PL-6, PL-8,
//! docs/decisions/0075): the listeners of the selection hear the moves of the caret of the active editor,
//! after the edits of the same key; the decorations of sources are shown in the tab, move with the edits,
//! follow a late publication and go with their source; the column of the icons comes with the first source.

use std::sync::{Arc, Mutex};

use gpui_kit::{Focusable as _, TestAppContext, test::TestWindowExt as _};
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        decorations::{Decoration, DecorationKind, Decorations as _, GutterIcon, Underline},
        document_handler::DocumentHandler,
        documents::{ActiveEditor, DocumentEvent, Documents as _},
        errors::ApiError,
        icons::{ActionIcon, Icon},
        listeners::DocumentListener,
        manifest::StringResource,
        text::{Position, Range},
        texts::Message,
        themes::ColorRole,
    },
    testing,
};
use webcyclone_editor::{ICON_SLOT, PluginDecorations};

use crate::desk::{self, Desk};

/// A third-party plugin that listens to where the user is.
#[derive(Clone, Default)]
struct Where(Arc<Mutex<Vec<DocumentEvent>>>);

impl DocumentHandler for Where {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        self.0.lock().unwrap().push(event);
        Box::pin(std::future::ready(Ok(())))
    }
}

impl Where {
    fn register(desk: &Desk) -> Self {
        let heard = Self::default();
        let listener = DocumentListener {
            languages: Vec::new(),
            selections: true,
        };
        let plugin = Plugin {
            handlers: Handlers {
                document_handler: Some(Arc::new(heard.clone())),
                ..Handlers::default()
            },
            ..testing::plugin("acme.where", vec![listener.into()])
        };
        let registry = desk.calls.registry();
        registry.register(plugin, TrustLevel::ThirdParty).unwrap();
        heard
    }

    fn take(&self) -> Vec<DocumentEvent> {
        std::mem::take(&mut self.0.lock().unwrap())
    }

    /// The places it heard since the last look: path, version, selection, caret.
    fn places(&self) -> Vec<(String, u32, Range, Position)> {
        let heard = self.take().into_iter();
        let places = heard.filter_map(|event| match event {
            DocumentEvent::SelectionChanged(ActiveEditor {
                path,
                version,
                selection,
                caret,
            }) => Some((path, version, selection, caret)),
            _ => None,
        });
        places.collect()
    }
}

fn at(line: u32, character: u32) -> Position {
    Position::new(line, character)
}

const A: &str = "let 👋 = 1;\nlet b = 2;\n";

/// PL-6: a listener with `selections` hears where the user is: in which document, its version, the
/// selection and the caret in units of the contract; once for a move, nothing when nothing moved, the
/// version of the edit that moved it. A listener without `selections` hears none of it.
#[gpui_kit::test]
fn pl6_a_listener_of_the_selection_hears_where_the_user_is(cx: &mut TestAppContext) {
    let desk = desk::open(&[("a.ts", A.as_bytes()), ("b.ts", b"x\n")], cx);
    let heard = Where::register(&desk);
    desk.open_file("a.ts", cx);
    let version = desk.documents.text("a.ts".into()).unwrap().version;
    let origin = Range::at(at(0, 0));
    assert_eq!(
        heard.places(),
        [("a.ts".to_owned(), version, origin, at(0, 0))],
        "the editor that got the focus"
    );

    let after_hand = "let 👋".len();
    let select = |range: std::ops::Range<usize>, cx: &mut TestAppContext| {
        desk.edit(
            "a.ts",
            |editor, _, cx| editor.set_selected_range(range, cx),
            cx,
        );
    };
    select(after_hand..after_hand, cx);
    let place = heard.places();
    assert_eq!(
        place,
        [("a.ts".to_owned(), version, Range::at(at(0, 6)), at(0, 6))]
    );
    let line = A.find("let b").unwrap();
    select(line..line + "let b".len(), cx);
    let selected = Range::new(at(1, 0), at(1, 5));
    assert_eq!(
        heard.places(),
        [("a.ts".to_owned(), version, selected, at(1, 5))]
    );
    select(line..line + "let b".len(), cx);
    assert_eq!(heard.places(), [], "it did not move");

    // A key: the change of the text, then the caret in the new version.
    let end = A.len() - 1;
    select(end..end, cx);
    heard.take();
    desk.type_text("!", cx);
    let events = heard.take();
    let changed = events
        .iter()
        .position(|event| matches!(event, DocumentEvent::Changed(_)));
    let moved = events
        .iter()
        .position(|event| matches!(event, DocumentEvent::SelectionChanged(_)));
    let (Some(changed), Some(moved)) = (changed, moved) else {
        panic!("{events:?}");
    };
    assert!(changed < moved, "{events:?}");
    let (DocumentEvent::Changed(change), DocumentEvent::SelectionChanged(active)) =
        (&events[changed], &events[moved])
    else {
        unreachable!();
    };
    assert_eq!(active.version, change.version);
    assert_eq!(active.caret, at(1, 11));

    desk.open_file("b.ts", cx);
    let places = heard.places();
    assert_eq!(places.last().map(|place| place.0.as_str()), Some("b.ts"));
    let told = desk.take_documents().into_iter();
    let selections = told.filter(|event| matches!(event, DocumentEvent::SelectionChanged(_)));
    assert_eq!(selections.count(), 0, "a listener without `selections`");
}

const SOURCE: &str = "acme.marks.coverage";
const TEXT: &str = "let a = 1;\nconsole.log(a);\nexport { a };\n";

/// A third-party plugin with a decoration source; `id` is the plugin, its source `<id>.coverage`.
fn register_source(desk: &Desk, id: &str) {
    let source = testing::decoration_source(&format!("{id}.coverage"));
    let mut plugin = testing::plugin(id, vec![source.into()]);
    plugin.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: format!("title = \"Title\"\ncovered = \"Covered by {id}\"\n"),
    }];
    let registry = desk.calls.registry();
    registry.register(plugin, TrustLevel::ThirdParty).unwrap();
}

fn decorations(desk: &Desk, cx: &TestAppContext) -> gpui_kit::Entity<PluginDecorations> {
    let tab = desk.tab("a.ts", cx).expect("a tab");
    cx.read(|cx| tab.read(cx).plugin_decorations().clone())
}

/// The looks and the byte ranges that the tab shows.
fn shown(desk: &Desk, cx: &TestAppContext) -> Vec<(String, std::ops::Range<usize>)> {
    let decorations = decorations(desk, cx);
    let shown = cx.read(|cx| decorations.read(cx).shown(cx)).into_iter();
    shown.map(|shown| (shown.look, shown.range)).collect()
}

fn word(line: u32, start: u32, end: u32, kind: DecorationKind) -> Decoration {
    Decoration {
        range: Range::new(at(line, start), at(line, end)),
        kind,
    }
}

fn icon(line: u32) -> Decoration {
    word(
        line,
        0,
        0,
        DecorationKind::GutterIcon(GutterIcon {
            icon: Icon::Action(ActionIcon::Run),
            tooltip: Some(Message::new("covered")),
            command: None,
        }),
    )
}

fn every_kind() -> Vec<Decoration> {
    let underline = |wavy| {
        DecorationKind::Underline(Underline {
            wavy,
            color: ColorRole::Info,
        })
    };
    vec![
        word(0, 0, 3, underline(false)),
        word(0, 4, 5, underline(true)),
        word(1, 0, 7, DecorationKind::Strikethrough),
        word(1, 8, 11, DecorationKind::Faded),
        word(2, 0, 6, DecorationKind::TextColor(ColorRole::Success)),
        word(2, 9, 10, DecorationKind::Background(ColorRole::Warning)),
        icon(1),
        word(1, 0, 15, DecorationKind::Ruler(ColorRole::Error)),
    ]
}

fn set(desk: &Desk, version: Option<u32>, decorations: Vec<Decoration>) {
    desk.decorations
        .set(SOURCE.into(), "a.ts".into(), version, decorations)
        .unwrap();
}

/// PL-8: every kind is shown in its place; the column of the icons comes with the source, not with the first
/// icon; the editor moves what it shows with the edits; a publication for a text the user typed past is moved
/// to the text of now; an older one is ignored; the source goes, and what it set goes with it.
#[gpui_kit::test]
fn pl8_the_decorations_of_a_source_are_shown_moved_and_taken_back(cx: &mut TestAppContext) {
    let desk = desk::open(&[("a.ts", TEXT.as_bytes())], cx);
    desk.set_autosave(false, cx);
    desk.open_file("a.ts", cx);
    let tab = desk.tab("a.ts", cx).unwrap();
    let strip = cx.read(|cx| tab.read(cx).strip_width());
    register_source(&desk, "acme.marks");
    desk.settle(cx);
    let with_column = cx.read(|cx| tab.read(cx).strip_width());
    assert_eq!(
        with_column,
        strip + ICON_SLOT,
        "the column comes with the source"
    );

    let version = desk.documents.text("a.ts".into()).unwrap().version;
    set(&desk, Some(version), every_kind());
    desk.settle(cx);
    let line = |n: usize| {
        TEXT.split_inclusive('\n')
            .take(n)
            .map(str::len)
            .sum::<usize>()
    };
    assert_eq!(
        shown(&desk, cx),
        [
            ("underline straight Info".to_owned(), 0..3),
            ("underline wavy Info".to_owned(), 4..5),
            ("strikethrough".to_owned(), line(1)..line(1) + 7),
            ("faded".to_owned(), line(1) + 8..line(1) + 11),
            ("text Success".to_owned(), line(2)..line(2) + 6),
            ("background Warning".to_owned(), line(2) + 9..line(2) + 10),
            ("ruler Error".to_owned(), line(1)..line(2) - 1),
        ]
    );
    let decorated = decorations(&desk, cx);
    let icons = cx.read(|cx| decorated.read(cx).icons(cx));
    assert_eq!(icons, [(1, Some("Covered by acme.marks".to_owned()))]);
    let drawn = cx.read(|cx| decorated.read(cx).drawn_icons());
    assert_eq!(drawn.iter().map(|drawn| drawn.row).collect::<Vec<_>>(), [1]);
    assert_eq!(
        cx.read(|cx| tab.read(cx).strip_width()),
        with_column,
        "no jump"
    );

    // A line on top: everything moves down by it until the next publication.
    desk.edit(
        "a.ts",
        |editor, _, cx| editor.set_selected_range(0..0, cx),
        cx,
    );
    desk.type_text("// top\n", cx);
    let moved = shown(&desk, cx);
    assert_eq!(moved[0], ("underline straight Info".to_owned(), 7..10));
    let icons = cx.read(|cx| decorated.read(cx).icons(cx));
    assert_eq!(icons[0].0, 2);

    // The plugin answers for the text before the line: what it set is moved to the text of now.
    let wavy = DecorationKind::Underline(Underline {
        wavy: true,
        color: ColorRole::Warning,
    });
    set(&desk, Some(version), vec![word(1, 0, 7, wavy.clone())]);
    desk.settle(cx);
    let start = "// top\n".len() + line(1);
    assert_eq!(
        shown(&desk, cx),
        [("underline wavy Warning".to_owned(), start..start + 7)]
    );
    // An older one than that comes later: it is not taken.
    set(&desk, Some(version - 1), every_kind());
    desk.settle(cx);
    assert_eq!(shown(&desk, cx).len(), 1);

    desk.calls.registry().unregister("acme.marks").unwrap();
    desk.settle(cx);
    assert!(shown(&desk, cx).is_empty());
    assert!(cx.read(|cx| decorated.read(cx).icons(cx)).is_empty());
    assert_eq!(
        cx.read(|cx| tab.read(cx).strip_width()),
        strip,
        "the column goes with the last source"
    );
}

/// PL-8: where the decorations of two sources meet, the later source is drawn over the earlier one, whatever
/// the order of the publications: its decorations are later in the one collection of the tab; the icon of a
/// line is the one of the earlier source.
#[gpui_kit::test]
fn pl8_the_decorations_of_several_sources_are_in_the_order_of_the_sources(cx: &mut TestAppContext) {
    let desk = desk::open(&[("a.ts", TEXT.as_bytes())], cx);
    desk.open_file("a.ts", cx);
    register_source(&desk, "acme.first");
    register_source(&desk, "acme.second");
    let version = desk.documents.text("a.ts".into()).unwrap().version;
    let color = |role| vec![word(0, 0, 3, DecorationKind::TextColor(role)), icon(0)];
    let set = |plugin: &str, role| {
        let source = format!("{plugin}.coverage");
        let decorations = &desk.decorations;
        decorations
            .set(source, "a.ts".into(), Some(version), color(role))
            .unwrap();
    };
    set("acme.second", ColorRole::Error);
    desk.settle(cx);
    set("acme.first", ColorRole::Success);
    desk.settle(cx);
    assert_eq!(
        shown(&desk, cx),
        [
            ("text Success".to_owned(), 0..3),
            ("text Error".to_owned(), 0..3),
        ]
    );
    let decorated = decorations(&desk, cx);
    let icons = cx.read(|cx| decorated.read(cx).icons(cx));
    assert_eq!(
        icons,
        [
            (0, Some("Covered by acme.first".to_owned())),
            (0, Some("Covered by acme.second".to_owned())),
        ]
    );
    let drawn = cx.read(|cx| decorated.read(cx).drawn_icons());
    assert_eq!(drawn.len(), 1, "one icon a line");
}

/// PL-8, AR-4: the ranges become bytes in the background, also in a file with `\r\n`; a key typed before
/// the background is done makes them again for the text of now, moved by the change.
#[gpui_kit::test]
fn pl8_ar4_the_decorations_are_made_in_the_background_for_the_text_of_now(cx: &mut TestAppContext) {
    let text = "let a = 1;\r\nconsole.log(a);\r\n";
    let desk = desk::open(&[("a.ts", text.as_bytes())], cx);
    desk.set_autosave(false, cx);
    desk.open_file("a.ts", cx);
    register_source(&desk, "acme.marks");
    let version = desk.documents.text("a.ts".into()).unwrap().version;
    set(
        &desk,
        Some(version),
        vec![word(1, 0, 7, DecorationKind::Strikethrough)],
    );
    desk.settle(cx);
    // The editor keeps `\n`: the bytes are the ones of its text.
    let second = desk.text("a.ts", cx).find("console").unwrap();
    assert_eq!(
        shown(&desk, cx),
        [("strikethrough".to_owned(), second..second + 7)]
    );

    // Asked again with nothing new from the store (as when the theme changes), then a key before the
    // background is done: what it made belongs to the text before the key.
    set(
        &desk,
        Some(version),
        vec![word(1, 8, 11, DecorationKind::Faded)],
    );
    desk.settle(cx);
    let decorated = decorations(&desk, cx);
    let editor = desk.editor("a.ts", cx);
    desk.update(cx, |window, cx| {
        decorated.update(cx, |decorated, cx| decorated.refresh(true, cx));
        editor.update(cx, |editor, cx| editor.set_selected_range(0..0, cx));
        window.focus(&editor.read(cx).focus_handle(cx), cx);
        window.input("x", cx);
    });
    desk.settle(cx);
    let start = second + 1 + 8;
    assert_eq!(shown(&desk, cx), [("faded".to_owned(), start..start + 3)]);
}
