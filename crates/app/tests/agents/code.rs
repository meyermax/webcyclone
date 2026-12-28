//! `code.*` and the search of the files, the symbols and the text of a project (L12, LG-145, docs/decisions/0212) against the
//! running application, by the socket, `webcyclone ctl` and the bridge of MCP. A provider of the test answers in the place
//! of a language server.

use std::{rc::Rc, sync::Arc};

use serde_json::{Value, json};
use webcyclone_core::api::{
    code_insight::{CallDirection, Hierarchy, HierarchyCall, HierarchyItem},
    languages::{HoverText, Location, SymbolKind, Target},
    text::{Position, Range},
};
use webcyclone_ui::editor::language::sample::{Answers, SampleLanguage};

use crate::agents::{
    control_calls::{Api, api},
    support::{Profile, Running},
};

const TOTAL: &str = "src/total.ts";
const CART: &str = "src/cart.ts";
const TOTAL_TEXT: &str = "// The sum.\nexport function total(items) {}\n";
const CART_TEXT: &str =
    "import { total } from './total';\n\nexport function checkout() {\n  return total([]);\n}\n";

fn place(path: &str, line: u32, start: u32, end: u32) -> Location {
    Location {
        path: path.into(),
        range: Range::new(Position::new(line, start), Position::new(line, end)),
    }
}

fn range(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

/// The project has the code of the test, and its language the answers.
fn start(answers: Answers) -> (Rc<Profile>, Running, Arc<SampleLanguage>) {
    let profile = Profile::new();
    let project = profile.project();
    std::fs::create_dir_all(project.join("src")).unwrap();
    for (path, text) in [
        (TOTAL, TOTAL_TEXT),
        (CART, CART_TEXT),
        (".env", "TOTAL_TOKEN=total\n"),
    ] {
        std::fs::write(project.join(path), text).unwrap();
    }
    let running = profile.start();
    let language = SampleLanguage::new(answers);
    language.register(&running.app.registry).unwrap();
    (profile, running, language)
}

fn declaration() -> Value {
    json!({"path": TOTAL, "range": range(1, 16, 21), "text": "export function total(items) {}"})
}

/// LG-145: a name in a file that no editor has: its type, its documentation and its declaration; the one in the library of
/// the language is counted. Nothing opens.
#[test]
fn l12_lg145_what_a_name_is() {
    let (profile, running, language) = start(Answers {
        hover: Some(HoverText {
            contents: "function total".into(),
            range: None,
        }),
        places: vec![(
            Target::Declaration,
            vec![place(TOTAL, 1, 16, 21), place("/usr/lib/lib.d.ts", 0, 0, 1)],
        )],
        ..Answers::default()
    });
    let api = api(&profile, &running);
    let asked = json!({"path": CART, "line": 3, "name": "total"});
    let said = api.faces("code.symbol", asked).unwrap();
    let expected = json!({
        "documentation": "function total", "declarations": [declaration()], "outside": 1,
    });
    assert_eq!(said, expected);
    let questions = language.asked();
    assert!(
        questions.contains(&format!("locate {CART} 3:9 Declaration")),
        "{questions:?}"
    );
    let versions = language.versions();
    assert!(versions.iter().all(|version| *version == 0), "{versions:?}");
    let is_open = running.update(|s| s.editor.named(CART).is_some());
    assert!(!is_open, "nothing opened");

    // Of an open file the text of the editor is meant.
    running.open_file(CART);
    running.select(0..0);
    running.type_text("\n");
    language.forget_the_questions();
    let by_place = json!({"path": CART, "line": 4, "character": 10});
    assert_eq!(api.faces("code.symbol", by_place).unwrap(), said);
    // The file on the disk has no such name in this line.
    let by_name = json!({"path": CART, "line": 4, "name": "total"});
    assert_eq!(api.faces("code.symbol", by_name).unwrap(), said);
    let questions = language.asked();
    assert!(
        questions.contains(&format!("locate {CART} 4:10 Declaration")),
        "{questions:?}"
    );
    // The server has the file already: a version of nothing would open it there once more.
    let versions = language.versions();
    let is_open = !versions.is_empty() && !versions.contains(&0);
    assert!(is_open, "{versions:?}");

    for (path, line, name, code) in [
        (CART, 0, "sum", "control.invalid-params"),
        (CART, 99, "total", "control.invalid-params"),
        ("../other.ts", 0, "a", "project.outside-root"),
        (".env", 0, "TOTAL_TOKEN", "project.outside-root"),
        ("notes.txt", 0, "a", "languages.no-provider"),
    ] {
        std::fs::write(profile.project().join("notes.txt"), "a\n").unwrap();
        let refused = api.refused(
            "code.symbol",
            json!({"path": path, "line": line, "name": name}),
        );
        assert_eq!(refused.code, code, "{path}: {refused:?}");
    }
}

/// LG-145: the uses of a name in the project, each once and in order, with their lines; not the ones outside of it nor in a
/// file with secrets.
#[test]
fn l12_lg145_where_a_name_is_used() {
    let uses = vec![
        place(TOTAL, 1, 16, 21),
        place(CART, 3, 9, 14),
        place(CART, 0, 9, 14),
        place(CART, 0, 9, 14),
        place(".env", 0, 12, 17),
        place("/elsewhere/a.ts", 0, 0, 1),
    ];
    let (profile, running, _language) = start(Answers {
        places: vec![(Target::Usages, uses)],
        ..Answers::default()
    });
    let api = api(&profile, &running);
    let asked = json!({"path": TOTAL, "line": 1, "name": "total"});
    let said = api.faces("code.usages", asked).unwrap();
    let import =
        json!({"path": CART, "range": range(0, 9, 14), "text": "import { total } from './total';"});
    let call = json!({"path": CART, "range": range(3, 9, 14), "text": "return total([]);"});
    assert_eq!(
        said,
        json!({"usages": [import, call, declaration()], "truncated": false})
    );
    let asked = json!({"path": TOTAL, "line": 1, "name": "total", "limit": 2});
    let said = api.faces("code.usages", asked).unwrap();
    assert_eq!(said, json!({"usages": [import, call], "truncated": true}));
    let asked = json!({"path": TOTAL, "line": 1, "name": "total", "limit": 0});
    assert_eq!(
        api.refused("code.usages", asked).code,
        "control.invalid-params"
    );
}

/// LG-145: one level of the tree of calls, in either direction.
#[test]
fn l12_lg145_who_calls_a_function() {
    let item = |name: &str, location: Location, data: &str| HierarchyItem {
        name: name.into(),
        kind: SymbolKind::Function,
        detail: None,
        location,
        data: data.into(),
    };
    let checkout = || item("checkout", place(CART, 2, 16, 24), "checkout");
    let total = || item("total", place(TOTAL, 1, 16, 21), "total");
    let of_the_library = item("map", place("/usr/lib/lib.d.ts", 0, 0, 3), "map");
    let call = |item: HierarchyItem| HierarchyCall {
        item,
        places: vec![place(CART, 3, 9, 14).range],
    };
    let incoming = vec![call(checkout()), call(of_the_library)];
    let (profile, running, _language) = start(Answers {
        roots: vec![(Hierarchy::Calls, total())],
        calls: [
            (("total".to_owned(), CallDirection::Incoming), incoming),
            (
                ("total".to_owned(), CallDirection::Outgoing),
                vec![call(total())],
            ),
        ]
        .into(),
        ..Answers::default()
    });
    let api = api(&profile, &running);
    let of = |more: Value| {
        let mut asked = json!({"path": TOTAL, "line": 1, "name": "total"});
        for (name, value) in more.as_object().unwrap() {
            asked[name] = value.clone();
        }
        api.faces("code.calls", asked).unwrap()
    };
    let caller = json!({
        "name": "checkout",
        "declaration": {
            "path": CART, "range": range(2, 16, 24), "text": "export function checkout() {",
        },
        "calls": [range(3, 9, 14)],
    });
    let expected = json!({"functions": [caller], "truncated": false});
    assert_eq!(of(json!({})), expected);
    assert_eq!(of(json!({"direction": "incoming"})), expected);
    let called = of(json!({"direction": "outgoing"}));
    assert_eq!(called["functions"][0]["name"], json!("total"));
    assert_eq!(called["functions"][0]["declaration"], declaration());
    let asked = json!({"path": TOTAL, "line": 1, "name": "total", "limit": 0});
    assert_eq!(
        api.refused("code.calls", asked).code,
        "control.invalid-params"
    );
}

/// Calls of every method of this file, for the guards of the table.
pub fn reads(api: &Api, running: &Running) -> Vec<(&'static str, Value)> {
    let project = &running.app.root;
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join(TOTAL), TOTAL_TEXT).unwrap();
    let total = HierarchyItem {
        name: "total".into(),
        kind: SymbolKind::Function,
        detail: None,
        location: place(TOTAL, 1, 16, 21),
        data: "total".into(),
    };
    let at = || vec![place(TOTAL, 1, 16, 21)];
    let call = HierarchyCall {
        item: total.clone(),
        places: vec![place(TOTAL, 1, 16, 21).range],
    };
    let language = SampleLanguage::new(Answers {
        places: vec![(Target::Declaration, at()), (Target::Usages, at())],
        roots: vec![(Hierarchy::Calls, total)],
        calls: [(("total".to_owned(), CallDirection::Incoming), vec![call])].into(),
        ..Answers::default()
    });
    language.register(&running.app.registry).unwrap();
    let methods = ["code.symbol", "code.usages", "code.calls"];
    let answers = methods.map(|method| {
        let asked = json!({"path": TOTAL, "line": 1, "name": "total"});
        (method, api.call(method, asked).unwrap())
    });
    answers.into()
}

/// LG-145: the search of the program is the agent's too: the files by their names and their text. A file with secrets is no
/// answer; the actions of the program are not looked for.
#[test]
fn l12_lg145_the_files_and_the_text_of_the_project() {
    let (profile, running, _language) = start(Answers::default());
    let api = api(&profile, &running);
    let paths = |source: &str, text: &str| {
        let asked = json!({"source": source, "text": text});
        let said = api.faces("search.results", asked).unwrap();
        assert_eq!(said["ended"], json!(true), "{said}");
        let results = said["results"].as_array().unwrap().iter();
        let paths = results.map(|result| result["target"]["path"].as_str().unwrap().to_owned());
        let mut paths: Vec<String> = paths.collect();
        paths.sort();
        paths.dedup();
        paths
    };
    assert_eq!(paths("search.files", "cart"), [CART]);
    assert_eq!(
        paths("search.text", "total"),
        [CART, TOTAL],
        "not the one of .env"
    );
    let asked = json!({"source": "git.log", "text": "a"});
    let refused = api.refused("search.results", asked);
    assert!(
        ["plugin.built-in", "search.unknown"].contains(&refused.code.as_str()),
        "{refused:?}"
    );
}
