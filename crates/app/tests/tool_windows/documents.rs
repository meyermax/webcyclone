//! The documents of the editor reach the language server (NAV-1, NAV-2): what a person types, saves, renames and takes from
//! the list, from the window to a program that plays the server of TypeScript 7 (`support/language_server.pl`). They are the
//! tests of `lsp/on_disk.rs` of `main`.

use std::time::{Duration, Instant};

use rune::Runtime;
use serde_json::{Value, json};
use webcyclone_core::api::{
    commands::Argument, documents::DocumentEvent, positions::offset, text::Position,
};
use webcyclone_ui::{
    State,
    editor::files::MOVE_FILE,
    testing::{TestProject, open_file, press_keys, select, settle, type_text, wait_until},
};

use super::{
    open,
    problems::{place, with_server},
};

const MAIN: &str = "src/main.ts";
const OTHER: &str = "src/other.tsx";
/// Cyrillic and an emoji before everything that is looked for: no two units of positions agree.
const TEXT: &str = "const 👋 = 'привет';\nlet user = { имя: 1 };\nuser.\n";
/// So long the server may take on a machine with other work.
const LONGEST: Duration = Duration::from_secs(20);
/// So long nothing is waited for.
const WHILE: Duration = Duration::from_millis(200);

/// What the server was told, in order.
fn everything(project: &TestProject) -> Vec<Value> {
    let told = std::fs::read_to_string(place(project).join("asked.told")).unwrap_or_default();
    // The last line may be half written.
    let whole = told
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'));
    whole
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect()
}

/// What it was told about the documents; the settings come when they are others, between them.
fn told(project: &TestProject) -> Vec<Value> {
    let mut told = everything(project);
    let is_about = |method: &str| method.starts_with("textDocument/did");
    told.retain(|message| message["method"].as_str().is_some_and(is_about));
    told
}

fn method(message: &Value) -> &str {
    let method = message["method"].as_str().unwrap();
    method.rsplit('/').next().unwrap()
}

/// The end of the address of the document of a message.
fn name(message: &Value) -> &str {
    let uri = message["params"]["textDocument"]["uri"].as_str();
    uri.and_then(|uri| uri.rsplit('/').next())
        .unwrap_or_default()
}

/// What was told after the first `known` messages, once the last of them is `last`.
fn until(rt: &mut Runtime<State>, project: &TestProject, known: usize, last: &str) -> Vec<Value> {
    let began = Instant::now();
    loop {
        settle(rt, 1);
        let news = told(project).split_off(known);
        if news.last().is_some_and(|message| method(message) == last) {
            return news;
        }
        assert!(began.elapsed() < LONGEST, "no {last}: {news:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The window with [`MAIN`] in front, and how much the server was told by then.
fn started(answers: &str) -> (TestProject, Runtime<State>, usize) {
    let project = with_server(answers)
        .file(MAIN, TEXT)
        .file(OTHER, "export const x = <div/>;\n");
    let mut rt = open(&project);
    open_file(&mut rt, MAIN);
    let news = until(&mut rt, &project, 0, "didOpen");
    let opened = &news.last().unwrap()["params"]["textDocument"];
    assert_eq!(opened["text"], TEXT);
    assert_eq!(opened["languageId"], "typescript");
    assert_eq!(opened["version"], version(&rt));
    let known = news.len();
    (project, rt, known)
}

fn version(rt: &Runtime<State>) -> u32 {
    rt.state.editor.front().expect("a tab in front").version
}

fn after(rt: &mut Runtime<State>, marker: &str) {
    let text = rt
        .state
        .editor
        .front()
        .expect("a tab in front")
        .edit
        .text
        .clone();
    let at = text.rfind(marker).expect("the marker") + marker.len();
    select(rt, at..at);
}

/// NAV-1: an edit in the units of the protocol, a save, another file, a close.
#[test]
fn nav1_the_documents_of_the_editor_reach_the_server() {
    let (project, mut rt, mut known) = started("{}");
    after(&mut rt, "user.");
    type_text(&mut rt, "и");
    let news = until(&mut rt, &project, known, "didChange");
    known += news.len();
    let change = &news.last().unwrap()["params"];
    assert_eq!(change["textDocument"]["version"], version(&rt));
    let caret = json!({"line": 2, "character": 5});
    assert_eq!(
        change["contentChanges"],
        json!([{"range": {"start": caret, "end": caret}, "text": "и"}])
    );

    press_keys(&mut rt, "cmd-s");
    let news = until(&mut rt, &project, known, "didSave");
    known += news.len();
    let saved = std::fs::read_to_string(project.root().join(MAIN)).unwrap();
    assert_eq!(saved, TEXT.replace("user.\n", "user.и\n"));
    open_file(&mut rt, OTHER);
    let news = until(&mut rt, &project, known, "didOpen");
    known += news.len();
    assert_eq!(name(news.last().unwrap()), "other.tsx");
    open_file(&mut rt, MAIN);
    press_keys(&mut rt, "cmd-w");
    let news = until(&mut rt, &project, known, "didClose");
    assert_eq!(name(news.last().unwrap()), "main.ts");
    assert_eq!(
        news.len(),
        1,
        "the file that came to the front was open: {news:?}"
    );
}

/// NAV-1: a file that the program renames is closed and opened with its new name; one that is deleted on the disk stays
/// open, and the server keeps it.
#[test]
fn nav1_a_renamed_file_is_closed_and_opened_with_its_name() {
    let (project, mut rt, known) = started("{}");
    let argument = |name: &str, value: &str| Argument::new(name, value);
    let arguments = vec![argument("path", MAIN), argument("to", "src/новое имя.ts")];
    let runner = &rt.state.project.as_ref().unwrap().runner;
    let ran = runner.execute_by_person(MOVE_FILE.into(), arguments);
    ran.expect("the command");
    let news = until(&mut rt, &project, known, "didOpen");
    let heard: Vec<_> = news.iter().map(|it| (method(it), name(it))).collect();
    let new = "%D0%BD%D0%BE%D0%B2%D0%BE%D0%B5%20%D0%B8%D0%BC%D1%8F.ts";
    assert_eq!(heard, [("didClose", "main.ts"), ("didOpen", new)]);

    std::fs::remove_file(project.root().join("src/новое имя.ts")).unwrap();
    wait_until(&mut rt, "the tab without its file", |s| {
        s.editor.front().is_some_and(|tab| tab.is_deleted())
    });
    std::thread::sleep(WHILE);
    settle(&mut rt, 2);
    let news = told(&project).split_off(known + news.len());
    let is_closed = news.iter().any(|message| method(message) == "didClose");
    assert!(!is_closed, "{news:?}");
}

/// NAV-1: the indentation that `.editorconfig` says for the file reaches the server before the next question about it.
#[test]
fn nav1_the_indentation_of_editorconfig_reaches_the_server() {
    let (project, mut rt, _) = started("{}");
    let is_of_tabs = |s: &State| s.editor.front().is_some_and(|tab| tab.indentation.tabs);
    assert!(!is_of_tabs(&rt.state));
    let config = "root = true\n[*.ts]\nindent_style = tab\nindent_size = 2\n";
    std::fs::write(project.root().join(".editorconfig"), config).unwrap();
    wait_until(&mut rt, "the tabs", is_of_tabs);
    after(&mut rt, "user.");
    type_text(&mut rt, "и");
    let began = Instant::now();
    let settings = loop {
        settle(&mut rt, 1);
        // A question of the editor itself may have told it before the letter did.
        let editor = |message: Value| message["params"]["settings"]["editor"].clone();
        let mut settings = everything(&project).into_iter().map(editor);
        if let Some(settings) = settings.rfind(|it| it["insertSpaces"] == false) {
            break settings;
        }
        assert!(began.elapsed() < LONGEST, "the server is not told");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(settings["tabSize"], 2);
}

/// NAV-2: an item that is taken with the import of its details reaches the server as one change.
#[test]
fn nav2_an_item_accepted_in_the_editor_reaches_the_server() {
    let start = json!({"line": 0, "character": 0});
    let import = json!({"range": {"start": start, "end": start}, "newText": "// 👋\n"});
    let answers = json!({
        "textDocument/completion main.ts": {
            "isIncomplete": false,
            "items": [{"label": "имя", "kind": 5, "sortText": "0"}],
        },
        "completionItem/resolve": {"label": "имя", "additionalTextEdits": [import]},
    });
    let (project, mut rt, known) = started(&answers.to_string());
    after(&mut rt, "user.");
    let runner = &rt.state.project.as_ref().unwrap().runner;
    let ran = runner.execute_by_person("editor.complete".into(), Vec::new());
    ran.expect("the command");
    wait_until(&mut rt, "the item with its import", |s| {
        let details = s.editor.language.chosen_details();
        details.is_some_and(|details| !details.additional_edits.is_empty())
    });
    press_keys(&mut rt, "enter");
    let expected = format!("// 👋\n{}", TEXT.replace("user.\n", "user.имя\n"));
    let front = rt.state.editor.front().unwrap();
    assert_eq!(front.edit.text, expected);
    until(&mut rt, &project, known, "didChange");
    std::thread::sleep(WHILE);
    settle(&mut rt, 2);
    let news = told(&project).split_off(known);
    let changes: Vec<&Value> = news.iter().filter(|it| method(it) == "didChange").collect();
    assert_eq!(changes.len(), 1, "{news:?}");
    let change = &changes[0]["params"];
    assert_eq!(change["textDocument"]["version"], version(&rt));
    // However many edits it is, the server comes to the text of the editor.
    let mut heard = TEXT.to_owned();
    for edit in change["contentChanges"].as_array().unwrap() {
        let at = |end: &str| {
            let number = |name: &str| edit["range"][end][name].as_u64().unwrap() as u32;
            offset(&heard, Position::new(number("line"), number("character")))
        };
        let range = at("start")..at("end");
        heard.replace_range(range, edit["text"].as_str().unwrap());
    }
    assert_eq!(heard, expected);
}

/// NAV-1: when events of the plugin were lost, it takes the documents again from the editor. What the server has is the same,
/// so nothing is sent twice, and the next edit goes on from it; a closed one is neither opened nor closed again.
#[test]
fn nav1_after_lost_the_documents_of_the_editor_are_taken_again() {
    let (project, mut rt, known) = started("{}");
    let lost = |rt: &mut Runtime<State>| {
        let calls = rt.state.project.as_ref().unwrap().calls.clone();
        calls.document_event("typescript", DocumentEvent::Lost);
        settle(rt, 2);
        std::thread::sleep(WHILE);
        settle(rt, 2);
    };
    lost(&mut rt);
    assert_eq!(told(&project).len(), known, "the server has the text");
    after(&mut rt, "user.");
    type_text(&mut rt, "x");
    let news = until(&mut rt, &project, known, "didChange");
    let change = &news.last().unwrap()["params"]["contentChanges"][0];
    assert!(change.get("range").is_some(), "an edit, not the text");
    press_keys(&mut rt, "cmd-s");
    until(&mut rt, &project, known, "didSave");
    press_keys(&mut rt, "cmd-w");
    let news = until(&mut rt, &project, known, "didClose");
    lost(&mut rt);
    assert_eq!(told(&project).len(), known + news.len(), "it stays closed");
}
