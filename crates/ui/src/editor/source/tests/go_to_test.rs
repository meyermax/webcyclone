//! Go to Test in the window (N2).

use std::sync::Arc;

use rune::{Key, Runtime};
use webcyclone_core::{
    SearchResults, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        errors::ApiError,
        manifest::{Manifest, StringResource},
        search::{Search as _, SearchKind, SearchQuery, SearchResult, SearchSource, SearchTarget},
        search_handler::SearchHandler,
    },
};

use crate::{
    editor::language::{
        sample::Answers,
        tests::{answered, press, window_of},
    },
    testing::{TestProject, open_file, press_keys, settle, wait_until},
    window::State,
};

const FILE: &str = "src/a.ts";

/// The files of the project by a part of their names, as the plugin `search` finds them.
struct Files {
    names: Vec<String>,
    results: SearchResults,
}

const PLUGIN: &str = "sample-files";

impl SearchHandler for Files {
    fn search(&self, _source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let found = self.names.iter().filter(|name| name.contains(&query.text));
            let results = found.map(|name| SearchResult {
                label: name.clone(),
                matches: Vec::new(),
                detail: None,
                icon: None,
                rank: 0,
                target: SearchTarget::File(name.clone()),
            });
            let search = self.results.of(PLUGIN);
            search.add(query.run, results.collect()).map(drop)
        })
    }
}

/// A window with `src/a.ts` in front and these files in the project, which the search finds.
fn window(files: &[&str]) -> (TestProject, Runtime<State>) {
    let mut project = TestProject::new();
    for file in files {
        project = project.file(file, "");
    }
    let (project, rt, _) = window_of(project, "let a;\n", Answers::default());
    let opened = rt.state.project.as_ref().unwrap();
    let source = SearchSource {
        id: "sample-files.files".into(),
        kind: SearchKind::Files,
    };
    let plugin = Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "name".into(),
            version: "1.0.0".into(),
            api_version: webcyclone_core::api::VERSION.into(),
            contributions: vec![source.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "name = \"Sample Files\"\n".into(),
            }],
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            search_handler: Some(Arc::new(Files {
                names: files.iter().map(|file| (*file).to_owned()).collect(),
                results: opened.services.search.clone(),
            })),
            ..Handlers::default()
        },
    };
    opened
        .registry
        .register(plugin, TrustLevel::BuiltIn)
        .expect("the search");
    (project, rt)
}

fn go(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-shift-t");
    answered(rt);
}

fn front(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().unwrap().name
}

/// The rows of the list at the caret.
fn rows(rt: &Runtime<State>) -> Vec<(String, Option<String>)> {
    let pick = rt.state.editor.language.tools.pick();
    pick.map(|pick| pick.rows.clone()).unwrap_or_default()
}

fn row(name: &str, detail: &str) -> (String, Option<String>) {
    (name.to_owned(), Some(detail.to_owned()))
}

fn in_front(rt: &mut Runtime<State>, name: &str) {
    let expected = name.to_owned();
    wait_until(rt, name, move |s| {
        s.editor.front().is_some_and(|tab| tab.name == expected)
    });
    settle(rt, 2);
}

/// N2: the test beside a file opens, and the file from it; the one of another directory is not looked for then.
#[test]
fn n2_the_test_beside_the_file_opens_and_back() {
    let (_project, mut rt) = window(&["src/a.spec.ts", "test/a.spec.ts"]);
    go(&mut rt);
    in_front(&mut rt, "src/a.spec.ts");
    go(&mut rt);
    in_front(&mut rt, FILE);
}

/// N2: without one beside it the project is searched; several are a list with a new test at its end, the arrows and Return
/// choose.
#[test]
fn n2_several_tests_are_a_list() {
    let (_project, mut rt) = window(&["test/a.spec.ts", "test/src/a.test.ts", "test/b.spec.ts"]);
    go(&mut rt);
    let expected = [
        row("a.test.ts", "test/src"),
        row("a.spec.ts", "test"),
        row("Create New Test…", "src/a.spec.ts"),
    ];
    assert_eq!(rows(&rt), expected);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    in_front(&mut rt, "test/a.spec.ts");
    assert_eq!(rows(&rt), []);

    let (_project, mut rt) = window(&["test/a.spec.ts"]);
    go(&mut rt);
    in_front(&mut rt, "test/a.spec.ts");
}

/// N2: a file without a test offers one, and makes it only when a person chooses it; a test without a file and a file that
/// is no code say so.
#[test]
fn n2_a_file_without_a_test_gets_one() {
    let (project, mut rt) = window(&["src/lonely.spec.ts", "src/b.test.ts", "notes.md"]);
    let test = project.root().join("src/a.spec.ts");
    go(&mut rt);
    assert_eq!(rows(&rt), [row("Create New Test…", "src/a.spec.ts")]);
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!((rows(&rt), test.exists()), (Vec::new(), false));
    go(&mut rt);
    press(&mut rt, Key::Enter);
    in_front(&mut rt, "src/a.spec.ts");
    assert_eq!(std::fs::read_to_string(&test).unwrap(), "");

    let note = |rt: &Runtime<State>| rt.state.editor.language.tools.note().map(str::to_owned);
    for (file, said) in [
        (
            "src/lonely.spec.ts",
            "Go to Test: there is no file that lonely.spec.ts tests",
        ),
        (
            "notes.md",
            "Go to Test: notes.md is not a file of TypeScript or JavaScript",
        ),
    ] {
        open_file(&mut rt, file);
        go(&mut rt);
        assert_eq!(note(&rt).as_deref(), Some(said));
        assert_eq!(rows(&rt), []);
    }
}
