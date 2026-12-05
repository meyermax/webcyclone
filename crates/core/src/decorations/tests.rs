use std::path::Path;

use super::*;
use crate::{
    api::{
        decorations::{GutterIcon, Underline},
        documents::{Document, Indentation},
        icons::{ActionIcon, Icon},
        manifest::StringResource,
        texts::Message,
        themes::ColorRole,
    },
    point::TrustLevel,
    testing::{ManualRuntime, decoration_source, plugin},
};

struct Decorated {
    runtime: Arc<ManualRuntime>,
    registry: Registry,
    store: DecorationsStore,
}

impl Decorated {
    /// The sources `acme.a.marks` and `acme.b.marks` of two third-party plugins, `acme.a` with the text
    /// `covered`.
    fn new() -> Self {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        for id in ["acme.a", "acme.b"] {
            let mut plugin = plugin(id, vec![decoration_source(&format!("{id}.marks")).into()]);
            plugin.manifest.strings = vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Title\"\ncovered = \"Covered by %{count} tests\"\n".into(),
            }];
            registry.register(plugin, TrustLevel::ThirdParty).unwrap();
        }
        let paths = Arc::new(ProjectPaths::new(Path::new("/project")).unwrap());
        Self {
            store: DecorationsStore::new(registry.clone(), paths, &*runtime),
            runtime,
            registry,
        }
    }

    fn set(&self, source: &str, path: &str, version: Option<u32>, lines: &[u32]) {
        let decorations = lines.iter().map(|line| underline(*line));
        self.store
            .set(source.into(), path.into(), version, decorations.collect())
            .unwrap();
    }

    /// Source, version and the first lines of what is kept for a file.
    fn kept(&self, path: &str) -> Vec<(String, Option<u32>, Vec<u32>)> {
        let sets = self.store.of(path).into_iter();
        let kept = sets.map(|set| {
            let lines = set
                .decorations
                .iter()
                .map(|decoration| decoration.range.start.line);
            (set.source, set.version, lines.collect())
        });
        kept.collect()
    }
}

fn underline(line: u32) -> Decoration {
    Decoration {
        range: Range::new(Position::new(line, 0), Position::new(line, 3)),
        kind: DecorationKind::Underline(Underline {
            wavy: true,
            color: ColorRole::Warning,
        }),
    }
}

fn icon(tooltip: &str) -> Decoration {
    Decoration {
        range: Range::at(Position::new(0, 0)),
        kind: DecorationKind::GutterIcon(GutterIcon {
            icon: Icon::Action(ActionIcon::Run),
            tooltip: Some(Message::new(tooltip).with("count", "3")),
            command: None,
        }),
    }
}

#[test]
fn pl8_a_source_replaces_what_it_set_and_an_older_version_is_ignored() {
    let decorated = Decorated::new();
    decorated.set("acme.b.marks", "src/a.ts", Some(2), &[4]);
    decorated.set("acme.a.marks", "/project/src/a.ts", Some(2), &[1, 2]);
    decorated.set("acme.a.marks", "src/b.ts", None, &[7]);
    assert_eq!(
        decorated.kept("src/a.ts"),
        [
            ("acme.a.marks".into(), Some(2), vec![1, 2]),
            ("acme.b.marks".into(), Some(2), vec![4]),
        ],
        "by the order of the sources, the absolute path is the one of the project"
    );
    assert_eq!(decorated.kept("src/b.ts").len(), 1);

    decorated.set("acme.a.marks", "src/a.ts", Some(1), &[9]);
    assert_eq!(
        decorated.kept("src/a.ts")[0],
        ("acme.a.marks".into(), Some(2), vec![1, 2])
    );
    decorated.set("acme.a.marks", "src/a.ts", Some(3), &[3]);
    assert_eq!(
        decorated.kept("src/a.ts")[0],
        ("acme.a.marks".into(), Some(3), vec![3])
    );
    // Nothing for a version is remembered: what was found for an older one does not come back.
    decorated.set("acme.a.marks", "src/a.ts", Some(4), &[]);
    decorated.set("acme.a.marks", "src/a.ts", Some(3), &[3]);
    assert_eq!(
        decorated.kept("src/a.ts")[0],
        ("acme.a.marks".into(), Some(4), vec![])
    );
    // Nothing without a version takes it all back.
    decorated.set("acme.a.marks", "src/a.ts", None, &[]);
    assert_eq!(decorated.kept("src/a.ts").len(), 1);

    let many: Vec<u32> = (0..MAX_OF_A_FILE as u32 + 5).collect();
    decorated.set("acme.b.marks", "src/c.ts", None, &many);
    assert_eq!(decorated.kept("src/c.ts")[0].2.len(), MAX_OF_A_FILE);
    assert_eq!(
        decorated.kept("src/c.ts")[0].2.last(),
        Some(&(MAX_OF_A_FILE as u32 - 1))
    );
}

#[test]
fn pl8_a_source_that_is_not_there_or_a_file_outside_of_the_project_is_an_error() {
    let decorated = Decorated::new();
    let error = decorated
        .store
        .set(
            "acme.c.marks".into(),
            "a.ts".into(),
            None,
            vec![underline(0)],
        )
        .unwrap_err();
    assert_eq!(error.code, "contribution.unknown");
    assert_eq!(error.place, "decoration source acme.c.marks");
    let error = decorated
        .store
        .set(
            "acme.a.marks".into(),
            "../x.ts".into(),
            None,
            vec![underline(0)],
        )
        .unwrap_err();
    assert!(!error.code.is_empty(), "{error}");
    assert!(decorated.store.of("a.ts").is_empty());
}

#[test]
fn pl8_removing_the_source_or_its_plugin_takes_back_what_it_set() {
    let decorated = Decorated::new();
    let mut updates = decorated.store.subscribe();
    decorated.set("acme.a.marks", "a.ts", Some(1), &[1]);
    decorated.set("acme.b.marks", "a.ts", Some(1), &[2]);
    decorated.set("acme.b.marks", "b.ts", Some(1), &[2]);
    assert_eq!(
        updates.try_next(),
        ["a.ts".to_owned(), "b.ts".to_owned()].into()
    );

    decorated.registry.unregister("acme.b").unwrap();
    decorated.runtime.run();
    assert_eq!(
        decorated.kept("a.ts"),
        [("acme.a.marks".into(), Some(1), vec![1])]
    );
    assert!(decorated.kept("b.ts").is_empty());
    assert_eq!(
        updates.try_next(),
        ["a.ts".to_owned(), "b.ts".to_owned()].into()
    );

    let id = decorated.registry.all::<DecorationSource>()[0].id;
    decorated.registry.withdraw(id).unwrap();
    decorated.runtime.run();
    assert!(decorated.kept("a.ts").is_empty());
}

/// QA-4: what the pointer over an icon shows is a text of the plugin.
#[test]
fn qa4_the_tooltip_of_an_icon_is_a_text_of_the_plugin() {
    let decorated = Decorated::new();
    let set = |source: &str, tooltip: &str| {
        let store = &decorated.store;
        store.set(source.into(), "a.ts".into(), None, vec![icon(tooltip)])
    };
    set("acme.a.marks", "covered").unwrap();
    let error = set("acme.a.marks", "absent").unwrap_err();
    assert_eq!(error.code, "strings.missing-text");
    assert_eq!(error.place, "plugin acme.a, decoration source acme.a.marks");
    assert_eq!(decorated.store.of("a.ts").len(), 1, "the one before stays");
}

fn document(path: &str, version: u32) -> Document {
    Document {
        path: path.into(),
        language: "typescript".into(),
        version,
        indentation: Indentation {
            size: 2,
            tabs: false,
        },
    }
}

fn change(previous_version: u32, version: u32, edits: Option<Vec<TextEdit>>) -> DocumentEvent {
    DocumentEvent::Changed(DocumentChange {
        path: "a.ts".into(),
        previous_version,
        version,
        edits,
    })
}

/// The lines of the starts of what is kept for a version of the text.
fn lines_at(store: &DecorationsStore, version: u32) -> Vec<(Option<u32>, Vec<u32>)> {
    let sets = store.at("a.ts", version).into_iter();
    let lines = sets.map(|set| {
        let lines = set
            .decorations
            .iter()
            .map(|decoration| decoration.range.start.line);
        (set.version, lines.collect())
    });
    lines.collect()
}

/// PL-8: the plugin answers late, the user typed on: what it set for the text it saw is moved to the text of
/// now, as the editor moves what it shows.
#[test]
fn pl8_a_late_publication_is_moved_through_the_edits_since_its_version() {
    let decorated = Decorated::new();
    let store = &decorated.store;
    store.heard(&DocumentEvent::Opened(document("a.ts", 5)));
    let line_on_top = TextEdit::new(Range::at(Position::new(0, 0)), "// new\n");
    store.heard(&change(5, 6, Some(vec![line_on_top.clone()])));
    store.heard(&change(6, 7, Some(vec![line_on_top.clone(), line_on_top])));
    decorated.set("acme.a.marks", "a.ts", Some(5), &[1, 4]);
    let publication = store.of("a.ts")[0].publication;
    assert_eq!(lines_at(store, 7), [(Some(7), vec![4, 7])]);
    assert_eq!(
        store.at("a.ts", 7)[0].publication,
        publication,
        "the same publication"
    );
    assert_eq!(
        lines_at(store, 8),
        [(Some(5), vec![1, 4])],
        "not the version the store knows"
    );

    // A change it did not hear, or one without its edits: what came before cannot be moved.
    store.heard(&change(7, 8, None));
    assert_eq!(lines_at(store, 8), [(Some(5), vec![1, 4])]);
    decorated.set("acme.a.marks", "a.ts", Some(8), &[2]);
    store.heard(&change(9, 10, Some(Vec::new())));
    assert_eq!(lines_at(store, 10), [(Some(8), vec![2])]);
    store.heard(&DocumentEvent::Closed("a.ts".into()));
    assert_eq!(lines_at(store, 10), [(Some(8), vec![2])]);
}

fn at(line: u32, character: u32) -> Position {
    Position::new(line, character)
}

fn moved(
    range: (Position, Position),
    edits: &[(Position, Position, &str)],
) -> (Position, Position) {
    let edits: Vec<_> = edits
        .iter()
        .map(|(start, end, text)| TextEdit::new(Range::new(*start, *end), *text))
        .collect();
    let range = moved_range(Range::new(range.0, range.1), &edits);
    (range.start, range.end)
}

/// PL-8: a range moves with the edits as the decorations of the editor do.
#[test]
fn pl8_a_range_moves_with_the_edits_as_in_the_editor() {
    let range = (at(2, 4), at(2, 9));
    // Before it, on its line and above.
    assert_eq!(
        moved(range, &[(at(2, 0), at(2, 0), "ab")]),
        (at(2, 6), at(2, 11))
    );
    assert_eq!(
        moved(range, &[(at(0, 0), at(1, 0), "")]),
        (at(1, 4), at(1, 9))
    );
    assert_eq!(
        moved(range, &[(at(2, 1), at(2, 1), "x\ny\n")]),
        (at(4, 3), at(4, 8))
    );
    // After it, at its ends, inside of it.
    assert_eq!(moved(range, &[(at(3, 0), at(3, 0), "x")]), range);
    assert_eq!(
        moved(range, &[(at(2, 4), at(2, 4), "x")]),
        (at(2, 5), at(2, 10))
    );
    assert_eq!(moved(range, &[(at(2, 9), at(2, 9), "x")]), range);
    assert_eq!(
        moved(range, &[(at(2, 6), at(2, 6), "xy")]),
        (at(2, 4), at(2, 11))
    );
    // Replaced in part and as a whole; UTF-16 units of what is inserted.
    assert_eq!(
        moved(range, &[(at(2, 2), at(2, 6), "👋")]),
        (at(2, 2), at(2, 7))
    );
    assert_eq!(
        moved(range, &[(at(2, 7), at(3, 1), "z")]),
        (at(2, 4), at(2, 8))
    );
    assert_eq!(
        moved(range, &[(at(1, 0), at(3, 0), "")]),
        (at(1, 0), at(1, 0))
    );
    // One after another: each in the text the one before left.
    assert_eq!(
        moved(
            range,
            &[(at(0, 0), at(0, 0), "\n"), (at(3, 0), at(3, 4), "")]
        ),
        (at(3, 0), at(3, 5))
    );
}

/// Review A, finding A-13 (PL-16): one source keeps decorations of at most `MAX_FILES_OF_A_SOURCE` files and
/// `MAX_OF_A_SOURCE` decorations in all (`decorations.too-many`); taking back what it set makes room; another source
/// has its own room.
#[test]
fn pl16_a_source_keeps_decorations_of_a_limited_number_of_files() {
    let decorated = Decorated::new();
    for file in 0..MAX_FILES_OF_A_SOURCE {
        decorated.set("acme.a.marks", &format!("fake/{file}.ts"), None, &[1]);
    }
    let one_more = decorated.store.set(
        "acme.a.marks".into(),
        "fake/more.ts".into(),
        None,
        vec![underline(1)],
    );
    assert_eq!(
        one_more.map_err(|error| error.code),
        Err("decorations.too-many".to_owned())
    );
    decorated.set("acme.b.marks", "fake/more.ts", None, &[1]);
    decorated.set("acme.a.marks", "fake/0.ts", None, &[]);
    decorated.set("acme.a.marks", "fake/more.ts", None, &[1]);
    let many = (0..MAX_OF_A_FILE as u32).map(underline).collect::<Vec<_>>();
    let mut refused = None;
    for file in 0..(MAX_OF_A_SOURCE / MAX_OF_A_FILE + 1) {
        let set = decorated.store.set(
            "acme.b.marks".into(),
            format!("many/{file}.ts"),
            None,
            many.clone(),
        );
        if let Err(error) = set {
            refused = Some(error.code);
            break;
        }
    }
    assert_eq!(refused.as_deref(), Some("decorations.too-many"));
}
