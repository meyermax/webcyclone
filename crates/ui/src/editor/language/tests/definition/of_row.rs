//! The code of the chosen row of the list of completion (N4, NV-21): the name is not in the text, the symbols of the file
//! and of the project say where it is declared.

use webcyclone_core::{
    SearchResults, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        errors::ApiError,
        languages::SymbolKind,
        search::{Search as _, SearchKind, SearchQuery, SearchResult, SearchSource, SearchTarget},
        search_handler::SearchHandler,
    },
};

use super::*;
use crate::editor::code_view::definition::NOTHING;

const TEXT: &str = "class A {\n  run() {}\n}\n\nru";

/// The symbols of the project: the name, what it is in, where it is.
struct Symbols {
    known: Vec<(&'static str, &'static str, Location)>,
    results: SearchResults,
}

const PLUGIN: &str = "sample-symbols";

impl SearchHandler for Symbols {
    fn search(&self, _source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        let found = self.known.iter();
        let found = found.filter(|(name, ..)| name.starts_with(&query.text));
        let results = found.map(|(name, owner, place)| SearchResult {
            label: (*name).to_owned(),
            matches: Vec::new(),
            detail: Some(match *owner {
                "" => place.path.clone(),
                owner => format!("{owner} · {}", place.path),
            }),
            icon: None,
            rank: 0,
            target: SearchTarget::Location(place.clone()),
        });
        let added = self
            .results
            .of(PLUGIN)
            .add(query.run, results.collect())
            .map(drop);
        Box::pin(std::future::ready(added))
    }
}

/// The list of completion for `ru` that a person asked for: `run` of the class `C` is chosen, `rush` is the next one, the
/// project has a `run` that is of nothing too.
fn listed() -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = TestProject::new()
        .file("src/b.ts", &declaring())
        .file("src/c.ts", "class C {\n  run() {}\n}\n");
    let of = |label: &str, kind| webcyclone_core::api::languages::CompletionItem {
        kind,
        ..item(label)
    };
    let said = |detail: &str| CompletionDetails {
        detail: Some(detail.to_owned()),
        documentation: Some("Runs.".to_owned()),
        additional_edits: Vec::new(),
    };
    let answers = Answers {
        completion: vec![
            of("run", SymbolKind::Method),
            of("rush", SymbolKind::Function),
        ],
        details: [
            ("run".to_owned(), said("(method) C.run(): void")),
            ("rush".to_owned(), said("function rush(): void")),
        ]
        .into(),
        ..Answers::default()
    };
    let (project, mut rt, language) = window_of(project, TEXT, answers);
    let opened = rt.state.project.as_ref().unwrap();
    let source = SearchSource {
        id: "sample-symbols.symbols".into(),
        kind: SearchKind::Symbols,
    };
    let symbols = Symbols {
        known: vec![("run", "", declared()), ("run", "C", implemented())],
        results: opened.services.search.clone(),
    };
    let plugin = Plugin {
        handlers: Handlers {
            search_handler: Some(Arc::new(symbols)),
            ..Handlers::default()
        },
        ..webcyclone_core::testing::plugin(PLUGIN, vec![source.into()])
    };
    opened
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the symbols");
    press_keys(&mut rt, "ctrl-shift-space");
    answered(&mut rt);
    assert_eq!(labels(&rt), ["run", "rush"]);
    (project, rt, language)
}

/// N4, NV-21: the keys show the code of the chosen item beside the list, in the place of its documentation, and type nothing;
/// what is chosen next has its own code, or the words that there is none.
#[test]
fn n4_nv21_the_code_of_the_chosen_item_is_beside_the_list() {
    let (_project, mut rt, _language) = listed();
    assert!(rt.presented(view::DOCUMENTATION).is_some());
    press_keys(&mut rt, "alt-space");
    answered(&mut rt);
    shows(&mut rt, "src/c.ts");
    assert_eq!(text(&rt), TEXT, "the keys neither type nor take the item");
    assert_eq!(labels(&rt), ["run", "rush"], "the list is there");
    let open = popup(&rt).unwrap();
    assert_eq!(open.places(), [implemented()], "of the class of the item");
    assert!(rt.presented(view::DOCUMENTATION).is_none());
    let (list, code) = (rect(&rt, view::LIST), rect(&rt, POPUP));
    assert!(code[0] >= list[0] + list[2], "{code:?} beside {list:?}");
    assert!((code[1] - list[1]).abs() < 1., "{code:?} beside {list:?}");

    press(&mut rt, Key::Down);
    answered(&mut rt);
    wait_until(&mut rt, "the next item", |s| {
        let open = s.editor.parts.code_view.definition.as_ref();
        open.is_some_and(|open| open.places().is_empty())
    });
    settle(&mut rt, 2);
    let words = element_text(&rt, NOTHING).expect("the words");
    assert!(words.contains("No declaration of rush found"), "{words}");
    assert!(rt.presented(EDIT_SOURCE).is_none());
    press(&mut rt, Key::Up);
    answered(&mut rt);
    shows(&mut rt, "src/c.ts");

    // Escape closes the code first, then the list.
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(popup(&rt).is_none());
    assert_eq!(labels(&rt), ["run", "rush"]);
    assert!(rt.presented(view::DOCUMENTATION).is_some());
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!(labels(&rt), [""; 0]);
}

/// N4, NV-21: F4 opens the place and both popups go; without the list the code goes too.
#[test]
fn n4_nv21_the_code_of_an_item_goes_with_the_list() {
    let (_project, mut rt, language) = listed();
    // In the file the name is of another class, which the item is not of.
    language.says(|answers| {
        let symbols = crate::editor::language::sample::outline(TEXT);
        answers.symbols.insert(FILE.into(), symbols);
    });
    press_keys(&mut rt, "alt-space");
    answered(&mut rt);
    shows(&mut rt, "src/c.ts");
    typed(&mut rt, "s");
    answered(&mut rt);
    wait_until(&mut rt, "the item that stays", |s| {
        let open = s.editor.parts.code_view.definition.as_ref();
        open.is_some_and(|open| open.places().is_empty())
    });
    assert_eq!(labels(&rt), ["rush"]);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert!(popup(&rt).is_none(), "the item is in the text");

    let (_project, mut rt, _language) = listed();
    press_keys(&mut rt, "alt-space");
    answered(&mut rt);
    shows(&mut rt, "src/c.ts");
    press_keys(&mut rt, "f4");
    wait_until(&mut rt, "the file of the place", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/c.ts")
    });
    settle(&mut rt, 2);
    assert!(popup(&rt).is_none());
    assert_eq!(labels(&rt), [""; 0]);

    // Escape closes the code first and leaves the list, which the next one closes.
    let (_project, mut rt, _language) = listed();
    let all: Vec<String> = labels(&rt).iter().map(ToString::to_string).collect();
    press_keys(&mut rt, "alt-space");
    answered(&mut rt);
    shows(&mut rt, "src/c.ts");
    press_keys(&mut rt, "escape");
    assert!(popup(&rt).is_none());
    assert!(!all.is_empty());
    assert_eq!(labels(&rt), all);
    press_keys(&mut rt, "escape");
    assert_eq!(labels(&rt), [""; 0]);
}
