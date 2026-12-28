//! The tabs of classes and of text in Search Everywhere, the files of the libraries, the way to the tool window Find and
//! the code under the list (N34, NV-56 to NV-61, docs/decisions/0185).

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
use webcyclone_ui::{
    editor::language::windows::FIND_WINDOW,
    palettes::{extras, text_options},
    testing::click,
};

/// What a server would find for any query: names with their kinds, the best first.
const SYMBOLS: [(&str, SymbolKind); 6] = [
    ("cartTotal", SymbolKind::Function),
    ("Cart", SymbolKind::Class),
    ("CartProps", SymbolKind::Interface),
    ("cart", SymbolKind::Constant),
    ("CartId", SymbolKind::TypeAlias),
    ("CartState", SymbolKind::Enum),
];

/// A class of a library, given when the directory of the libraries is asked about, after the same names.
const OF_A_LIBRARY: (&str, &str) = ("CartLib", "node_modules/cart/index.d.ts");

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
            let mut results: Vec<_> = results.take(query.limit as usize).collect();
            if query.options.directory.as_deref() == Some("node_modules") {
                let mut other = results[1].clone();
                let path = OF_A_LIBRARY.1.to_owned();
                other.label = OF_A_LIBRARY.0.to_owned();
                other.target = SearchTarget::Location(Location {
                    path,
                    range: Range::new(Position::new(0, 0), Position::new(0, 0)),
                });
                results.push(other);
            }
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
    assert_eq!(icon, Some(Icon::Symbol(SymbolKind::Interface).into()));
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
/// setting turns them off, two letters are no text yet, and among many files nobody looks for it.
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
    let many = (0..9).fold(self::project(), |project, number| {
        project.file(&format!("docs/guide{number}.md"), "The guide.\n")
    });
    nothing_of_the_text(&many, "guide");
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
        assert_eq!(
            palette.rows[0].decor.icon,
            Some(Icon::Directory.into()),
            "{query}"
        );
    }
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the tree", |s| {
        s.tool_windows.selected_element(TREE).as_deref() == Some("src/shop/cart")
    });
    assert!(rt.state.palettes.open.is_none());
    let rows = rt.state.tool_windows.rows(TREE);
    assert!(rows.iter().any(|row| row.contains("cart")), "{rows:?}");
}

/// Runs a command of the palettes, as its keys do.
fn run_here(rt: &mut Runtime<State>, command: &str) {
    rt.update(|s, tx| {
        let did = palettes::run(s, command, Vec::new(), tx);
        assert!(matches!(did, webcyclone_ui::window::Done::Did(Ok(()))));
    });
    settle(rt, 2);
}

/// N34, NV-59: the checkbox lets the files of the libraries in, of the root and of each package, below the ones of the
/// project; the keys of the palette pressed again take them out. The libraries are read again when their list changed.
#[test]
fn n34_nv59_the_files_of_the_libraries_come_in_on_demand() {
    let project = project()
        .file(".gitignore", "node_modules/\n")
        .file("package.json", "{}\n")
        .file("src/a-lodash.ts", "let own;\n")
        .file("node_modules/lodash/lodash.js", "let lib;\n")
        .file("packages/shop/package.json", "{}\n")
        .file("packages/shop/node_modules/own/lodash.js", "let lib;\n");
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::Files));
    type_at_once(&mut rt, "lodash");
    let shows = |rt: &mut Runtime<State>, wanted: &[(&str, &str)]| {
        wait_until(rt, "the files", |s| {
            let rows = s.palettes.open.iter().flat_map(|palette| &palette.rows);
            let mut rows: Vec<(&str, &str)> = rows
                .map(|row| {
                    (
                        row.label.as_str(),
                        row.detail.as_deref().unwrap_or_default(),
                    )
                })
                .collect();
            if rows.len() > 1 {
                rows[1..].sort_unstable();
            }
            rows == wanted
        });
    };
    let own = ("a-lodash.ts", "src");
    shows(&mut rt, &[own]);
    click(&mut rt, extras::OUTSIDE_ID);
    let all = [
        own,
        ("lodash.js", "node_modules/lodash"),
        ("lodash.js", "packages/shop/node_modules/own"),
    ];
    shows(&mut rt, &all);
    let again = |rt: &mut Runtime<State>| run_here(rt, webcyclone_ui::plugin::GO_TO_FILE);
    again(&mut rt);
    shows(&mut rt, &[own]);
    assert!(palettes::is_open(&rt.state, Kind::Everywhere(Tab::Files)));

    let new = project.root().join("node_modules/lodash-es");
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join("lodash.js"), "let lib;\n").unwrap();
    std::fs::write(project.root().join("package.json"), "{ }\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    // The change of the list is heard a little later than it is written.
    while rows(&rt).len() < 4 {
        assert!(Instant::now() < deadline, "{:?}", rows(&rt));
        again(&mut rt);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(5));
            settle(&mut rt, 1);
        }
    }
    press(&mut rt, Key::Escape);
    open(&mut rt, Kind::Everywhere(Tab::Files));
    assert!(!rt.state.palettes.open.as_ref().unwrap().with_outside);
}

/// N34, NV-59: the checkbox lets the classes and the symbols of the libraries in as well, below the ones of the project,
/// which come once also from a source that knows nothing of the libraries.
#[test]
fn n34_nv59_the_symbols_of_the_libraries_come_in_on_demand() {
    let project = project();
    let mut rt = with_symbols(&project);
    open(&mut rt, Kind::Everywhere(Tab::Classes));
    type_at_once(&mut rt, "cart");
    let own = ["Cart", "CartProps", "CartId", "CartState"];
    let all = ["Cart", "CartProps", "CartId", "CartState", OF_A_LIBRARY.0];
    wait_until(&mut rt, "the classes", |s| palettes::labels(s) == own);
    click(&mut rt, extras::OUTSIDE_ID);
    wait_until(&mut rt, "the one of the library", |s| {
        palettes::labels(s) == all
    });
    // The keys of the tab do the same; the ones of another tab go there and leave the libraries as they are.
    run_here(&mut rt, webcyclone_ui::plugin::GO_TO_CLASS);
    wait_until(&mut rt, "the classes", |s| palettes::labels(s) == own);
    run_here(&mut rt, webcyclone_ui::plugin::GO_TO_CLASS);
    run_here(&mut rt, webcyclone_ui::plugin::GO_TO_SYMBOL);
    assert!(palettes::is_open(&rt.state, Kind::Everywhere(Tab::Symbols)));
    wait_until(&mut rt, "seven symbols", |s| palettes::labels(s).len() == 7);
    open(&mut rt, Kind::Everywhere(Tab::All));
    wait_until(&mut rt, "the group", |s| group(s, "Classes") == all);
    click(&mut rt, extras::OUTSIDE_ID);
    wait_until(&mut rt, "the project alone", |s| group(s, "Classes") == own);
    open(&mut rt, Kind::Everywhere(Tab::Actions));
    assert!(rt.find(extras::OUTSIDE_ID).is_none());
}

/// N34, NV-60: the button hands the text over to the tool window Find, with the switches, and the palette closes.
#[test]
fn n34_nv60_the_text_goes_to_the_find_window() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::Text));
    click(&mut rt, extras::FIND_WINDOW_ID);
    assert!(rt.state.palettes.open.is_some(), "nothing is looked for");
    type_at_once(&mut rt, "NEEDLE");
    click(&mut rt, text_options::MATCH_CASE);
    click(&mut rt, extras::FIND_WINDOW_ID);
    assert!(rt.state.palettes.open.is_none());
    wait_until(&mut rt, "the lines are in the window", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.iter().any(|row| row.contains("docs/guide.md"))
    });
    let rows = rt.state.tool_windows.rows(FIND_WINDOW);
    assert!(!rows.iter().any(|row| row.contains("main.ts")), "{rows:?}");
}

/// N34, NV-61: the code of the highlighted row stands under the list once the person wants it, and follows the row; the
/// setting keeps it.
#[test]
fn n34_nv61_the_code_of_the_highlighted_row_is_under_the_list() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, Kind::Everywhere(Tab::Text));
    type_at_once(&mut rt, "needle");
    wait_until(&mut rt, "the lines", |s| palettes::labels(s).len() == 4);
    let has_code = |rt: &Runtime<State>| rt.presented(extras::CODE_ID).is_some();
    assert!(!has_code(&rt));
    click(&mut rt, extras::PREVIEW_ID);
    let shown = |s: &State| extras::shown_code(s).map(|(path, line)| (path.to_owned(), line));
    let place = |s: &State, index: usize| {
        let row = &s.palettes.open.as_ref().unwrap().rows[index];
        match &row.target {
            Target::Found(SearchTarget::Location(found)) => {
                Some((found.path.clone(), found.range.start.line as usize))
            }
            _ => None,
        }
    };
    for index in 0..4 {
        wait_until(&mut rt, "the code", |s| {
            shown(s).is_some() && shown(s) == place(s, index)
        });
        press(&mut rt, Key::Down);
    }
    settle(&mut rt, 3);
    assert!(has_code(&rt));
    let text = std::fs::read_to_string(project.paths().settings()).unwrap();
    assert!(text.contains("search-everywhere-preview = true"), "{text}");
    click(&mut rt, extras::PREVIEW_ID);
    wait_until(&mut rt, "it is off", |s| extras::shown_code(s).is_none());
    settle(&mut rt, 30);
    assert!(!has_code(&rt));
}
