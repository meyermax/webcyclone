//! The tabs of classes and of text in Search Everywhere (N34, NV-56, NV-57, docs/decisions/0185).

use std::sync::Arc;

use super::*;
use webcyclone_core::api::{
    BoxFuture, Handlers, Host,
    errors::ApiError,
    icons::Icon,
    languages::{Location, SymbolKind},
    search::{SearchQuery, SearchResult},
    search_handler::SearchHandler,
    text::{Position, Range},
};
use webcyclone_ui::palettes::text_options;

/// What a server would find for any query: names with their kinds, the best first.
const SYMBOLS: [(&str, SymbolKind); 6] = [
    ("cartTotal", SymbolKind::Function),
    ("Cart", SymbolKind::Class),
    ("CartProps", SymbolKind::Interface),
    ("cart", SymbolKind::Constant),
    ("CartId", SymbolKind::TypeAlias),
    ("CartState", SymbolKind::Enum),
];

struct Symbols(Host);

impl SearchHandler for Symbols {
    fn search(&self, _source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let results = SYMBOLS.iter().enumerate().map(|(at, (name, kind))| {
                let place = Position::new(at as u32, 0);
                SearchResult {
                    label: (*name).to_owned(),
                    matches: Vec::new(),
                    detail: Some("src/main.ts".into()),
                    icon: Some(Icon::Symbol(*kind)),
                    rank: -(at as i32),
                    target: SearchTarget::Location(Location {
                        path: "src/main.ts".into(),
                        range: Range::new(place, place),
                    }),
                }
            });
            let results = results.take(query.limit as usize).collect();
            self.0.search.add(query.run, results).map(|_| ())
        })
    }
}

/// A window whose only source of symbols is [`Symbols`].
fn with_symbols(project: &TestProject) -> Runtime<State> {
    let rt = window(project);
    let opened = rt.state.project.as_ref().unwrap();
    // The one of the language server, which no test starts.
    let _ = opened.registry.unregister("lsp");
    let mut plugin = webcyclone_core::testing::plugin(
        "types",
        vec![search_source("types.symbols", SearchKind::Symbols).into()],
    );
    let host = opened.registry.host_of(&opened.host, "types");
    plugin.handlers = Handlers {
        search_handler: Some(Arc::new(Symbols(host))),
        ..Handlers::default()
    };
    opened
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .unwrap();
    rt
}

/// The rows from the one with this title on, up to the next title.
fn group(s: &State, title: &str) -> Vec<String> {
    let rows = &s.palettes.open.as_ref().unwrap().rows;
    let from = rows
        .iter()
        .position(|row| row.group.as_deref() == Some(title));
    let Some(from) = from else {
        return Vec::new();
    };
    let more = rows[from + 1..]
        .iter()
        .take_while(|row| row.group.is_none());
    let labels = std::iter::once(&rows[from]).chain(more);
    labels.map(|row| row.label.clone()).collect()
}

/// NV-56: Go to Class lists the classes, the interfaces, the types and the enums of the source of symbols and nothing
/// else; on the tab of everything they stand apart from the other symbols.
#[test]
fn n34_nv56_the_classes_have_a_tab_of_their_own() {
    let project = project();
    let mut rt = with_symbols(&project);
    rt.update(|s, tx| {
        let did = palettes::run(s, webcyclone_ui::plugin::GO_TO_CLASS, Vec::new(), tx);
        assert!(matches!(did, webcyclone_ui::window::Done::Did(Ok(()))));
    });
    settle(&mut rt, 2);
    type_at_once(&mut rt, "cart");
    let classes = ["Cart", "CartProps", "CartId", "CartState"];
    wait_until(&mut rt, "the classes", |s| palettes::labels(s) == classes);
    let palette = rt.state.palettes.open.as_ref().unwrap();
    assert_eq!(palette.kind, Kind::Everywhere(Tab::Classes));
    let icon = palette.rows[1].decor.icon.clone();
    assert_eq!(icon, Some(Icon::Symbol(SymbolKind::Interface)));
    open(&mut rt, Kind::Everywhere(Tab::Symbols));
    wait_until(&mut rt, "every symbol", |s| palettes::labels(s).len() == 6);
    open(&mut rt, Kind::Everywhere(Tab::All));
    wait_until(&mut rt, "the groups", |s| group(s, "Classes") == classes);
    assert_eq!(group(&rt.state, "Symbols"), ["cartTotal", "cart"]);
}

fn texts(s: &State) -> Vec<String> {
    palettes::labels(s)
}

/// NV-57: the switches of the tab of text — the case, whole words, a regular expression —, by their keys and by a click,
/// and the mask of the files; each looks again at once.
#[test]
fn n34_nv57_the_text_is_looked_for_as_the_switches_say() {
    let project = project().file("src/words.ts", "needles\nneedle.x\n");
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::Text));
    type_at_once(&mut rt, "needle");
    wait_until(&mut rt, "every line", |s| texts(s).len() == 6);
    let alt = |rt: &mut Runtime<State>, key: &str| {
        let mods = Mods {
            alt: true,
            ..Mods::NONE
        };
        let key = Key::Text(key.to_owned());
        rt.key(KeyEvent { key, mods });
        settle(rt, 1);
    };
    alt(&mut rt, "c");
    assert!(rt.state.palettes.text.match_case);
    let has = |s: &State, line: &str| texts(s).iter().any(|text| text.contains(line));
    wait_until(&mut rt, "the case", |s| {
        texts(s).len() == 5 && !has(s, "NEEDLE")
    });
    alt(&mut rt, "w");
    wait_until(&mut rt, "whole words", |s| {
        texts(s).len() == 4 && !has(s, "needles")
    });
    webcyclone_ui::testing::click(&mut rt, text_options::REGEX);
    assert!(rt.state.palettes.text.is_regex);
    let focused = webcyclone_ui::testing::focused(&mut rt);
    assert_eq!(focused.as_deref(), Some(palettes::QUERY_ID));
    type_at_once(&mut rt, "\\.x");
    wait_until(&mut rt, "the expression", |s| texts(s) == ["needle.x"]);
    alt(&mut rt, "x");
    wait_until(&mut rt, "the letters", |s| texts(s).is_empty());

    // The mask, with the other switches off again.
    alt(&mut rt, "c");
    alt(&mut rt, "w");
    rt.update(|s, tx| {
        s.palettes.open.as_mut().unwrap().query = rune::TextEdit::new("needle");
        tx.focus(text_options::MASK_ID, false);
    });
    settle(&mut rt, 2);
    type_at_once(&mut rt, "*.md, !words.*");
    wait_until(&mut rt, "the files of the mask", |s| texts(s).len() == 2);
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the place", |s| {
        place(s) == Some(("docs/guide.md".into(), 2))
    });
}

/// NV-57: on the tab of everything the lines with the text come last, after a pause, when little else was found; the
/// setting turns them off, two letters are no text yet.
#[test]
fn n34_nv57_the_text_is_at_the_end_of_everything() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::All));
    type_at_once(&mut rt, "guide");
    wait_until(&mut rt, "the file and its lines", |s| {
        group(s, "Text").len() == 2
    });
    assert_eq!(group(&rt.state, "Files"), ["guide.md"]);
    let rows = &rt.state.palettes.open.as_ref().unwrap().rows;
    let last = rows.iter().rposition(|row| row.group.is_some()).unwrap();
    assert_eq!(rows[last].group.as_deref(), Some("Text"));

    let nothing_of_the_text = |project: &TestProject, query: &str| {
        let mut rt = window(project);
        open(&mut rt, Kind::Everywhere(Tab::All));
        type_at_once(&mut rt, query);
        let ended = |s: &State| {
            let live = s.palettes.open.as_ref().unwrap().live.as_ref();
            live.is_some_and(palettes::search::Live::has_ended)
        };
        wait_until(&mut rt, "the end of the searches", ended);
        rt.frame(1.);
        settle(&mut rt, 2);
        assert!(ended(&rt.state), "nothing else is looked for");
        assert_eq!(group(&rt.state, "Text"), [""; 0], "{query}");
    };
    let off = "[ui]\ntext-in-search-everywhere = false\n";
    nothing_of_the_text(&self::project().settings(off), "guide");
    nothing_of_the_text(&project, "gu");
}

/// NV-63: a query with `/` at its end finds the directories, not the files in them, also when a file of one is among the
/// recent ones; choosing one selects it in the tree with the ones above it expanded. Without it, the query finds files
/// by the parts of their paths.
#[test]
fn n34_nv63_a_directory_is_found_and_shown_in_the_tree() {
    const TREE: &str = "project-tree.project";
    let project = project()
        .file("src/shop/cart/service.ts", "let s;\n")
        .file("src/shop/cart/item.ts", "let i;\n");
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::Files));
    type_at_once(&mut rt, "shop/cart/ser");
    wait_until(&mut rt, "the file", |s| {
        palettes::labels(s).first().map(String::as_str) == Some("service.ts")
    });
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the editor", |s| {
        place(s) == Some(("src/shop/cart/service.ts".into(), 0))
    });
    for query in ["cart/", "shop/cart/"] {
        press(&mut rt, Key::Escape);
        open(&mut rt, Kind::Everywhere(Tab::Files));
        type_at_once(&mut rt, query);
        wait_until(&mut rt, "the directory", |s| {
            palettes::labels(s) == ["cart"]
        });
        let palette = rt.state.palettes.open.as_ref().unwrap();
        assert_eq!(
            palette.rows[0].detail.as_deref(),
            Some("src/shop"),
            "{query}"
        );
        assert_eq!(palette.rows[0].decor.icon, Some(Icon::Directory), "{query}");
    }
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the tree", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("src/shop/cart")
    });
    assert!(rt.state.palettes.open.is_none());
    let rows = rt.state.tool_windows.rows(TREE);
    assert!(rows.iter().any(|row| row.contains("cart")), "{rows:?}");
}
