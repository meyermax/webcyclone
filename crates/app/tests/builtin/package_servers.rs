//! Biome and Oxlint of the project (L46, docs/decisions/0209) with a language server that the test plays: where it runs, what
//! it is told, and what comes of its problems, its corrections and its format. The project is in memory.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    TrustLevel,
    api::{
        Host, Plugin,
        documents::Document,
        languages::{CodeAction, CodeActionKind},
        project::{ChangeKind, FileChange, ProjectEvent},
        text::{Position, Range, TextEdit},
    },
    testing::{TestHost, eventually, wait},
};

use crate::lsp::{host, messages};

const A: &str = "src/a.ts";
const TEXT: &str = "var a = 1;\nvar b = 2;\n";
const URI: &str = "file:///project/src/a.ts";
/// The packages as npm puts them: the program is what `bin` says.
const BIOME: (&str, &str) = (
    "node_modules/@biomejs/biome/package.json",
    r#"{"name": "@biomejs/biome", "version": "2.6.12", "bin": {"biome": "bin/biome"}}"#,
);
const OXLINT: (&str, &str) = (
    "node_modules/oxlint/package.json",
    r#"{"name": "oxlint", "version": "1.99.0", "bin": {"oxlint": "./bin/oxlint"}}"#,
);
/// How long nothing happens when nothing is to happen.
const WHILE: Duration = Duration::from_millis(300);

struct Played {
    host: TestHost,
    /// What the server was asked and told: the method and the parameters.
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    is_over: Arc<AtomicBool>,
    server: Option<JoinHandle<()>>,
}

impl Played {
    /// A trusted project with the files; the server says that each `var` is wrong.
    fn new(plugin: fn(Host) -> Plugin, files: &[(&str, &str)]) -> Self {
        let host = host();
        host.documents.add_file(A, TEXT);
        for (path, text) in files {
            host.documents.add_file(path, text);
        }
        host.processes.add_program("node");
        for plugin in [plugin(host.host()), lsp::plugin(host.host())] {
            host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        }
        // TypeScript and ESLint of the project are not what is looked at here.
        host.settings.set(lsp::SWITCH, false);
        host.trust.set(true);
        let asked = Arc::<Mutex<Vec<(String, Value)>>>::default();
        let is_over = Arc::<AtomicBool>::default();
        let server = thread::spawn({
            let (processes, asked, is_over) =
                (host.processes.clone(), asked.clone(), is_over.clone());
            move || {
                let mut unread = Vec::new();
                let mut text = String::new();
                while !is_over.load(Ordering::SeqCst) {
                    if let Some(process) = processes.started().last() {
                        unread.extend(process.read_input());
                        for message in messages(&mut unread) {
                            for said in answers(&message, &mut text) {
                                let said = said.to_string();
                                let length = said.len();
                                process.write(format!("Content-Length: {length}\r\n\r\n{said}"));
                            }
                            let method = message["method"].as_str().unwrap_or_default();
                            let what = (method.to_owned(), message["params"].clone());
                            asked.lock().unwrap().push(what);
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
        Self {
            host,
            asked,
            is_over,
            server: Some(server),
        }
    }

    fn asked(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let asked = asked.iter().filter(|(of, _)| of == method);
        asked.map(|(_, params)| params.clone()).collect()
    }

    /// The arguments of the processes that were started.
    fn started(&self) -> Vec<Vec<String>> {
        let started = self.host.processes.started().into_iter();
        started.map(|process| process.command.arguments).collect()
    }

    fn problems(&self) -> Vec<String> {
        let all = self.host.services.diagnostics.of(A).into_iter();
        let all = all.flat_map(|published| published.diagnostics.to_vec());
        all.map(|problem| {
            let rule = problem.code.unwrap_or_default();
            format!("{}:{rule}", problem.range.start.line + 1)
        })
        .collect()
    }

    /// The words of its item of the status bar.
    fn item(&self, plugin: &str) -> Option<String> {
        let id = format!("{plugin}.status");
        let mut items = self.host.services.status_items.items("en").into_iter();
        items.find(|item| item.id == id).map(|item| item.text)
    }

    fn document(&self) -> Document {
        self.host.host().documents.open_documents().remove(0)
    }

    fn actions(&self, provider: &str, kind: Option<CodeActionKind>) -> Vec<CodeAction> {
        let start = Range::at(Position::new(0, 0));
        let asked = self.host.calls.code_actions(&self.document(), start, kind);
        let answers = wait(asked.unwrap()).unwrap().into_iter();
        let answers = answers.filter(|answer| answer.provider == provider);
        answers.map(|answer| answer.value).collect()
    }

    /// The edits of an action.
    fn edits(&self, provider: &str, action: &CodeAction) -> Vec<TextEdit> {
        let calls = &self.host.calls;
        let edits = calls.resolve_code_action(provider, &self.document(), &action.data);
        let files = wait(edits.unwrap()).unwrap().into_iter();
        files.flat_map(|file| file.edits).collect()
    }

    fn formatted(&self) -> Option<(String, Vec<TextEdit>)> {
        let asked = self.host.calls.format(&self.document(), None).unwrap();
        // TypeScript is off and says so.
        let answer = wait(asked).ok().flatten();
        answer.map(|answer| (answer.provider, answer.value))
    }
}

impl Drop for Played {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn span(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

/// What the server says to a message. It corrects the whole file and sorts the imports only when it is asked for that by
/// name, as both of them do; it formats a file that does not say `off`.
fn answers(message: &Value, text: &mut String) -> Vec<Value> {
    let params = &message["params"];
    let method = message["method"].as_str().unwrap_or_default();
    let file = &params["textDocument"];
    if let Some(now) = file["text"]
        .as_str()
        .or(params["contentChanges"][0]["text"].as_str())
    {
        *text = now.to_owned();
    }
    if matches!(method, "textDocument/didOpen" | "textDocument/didChange") {
        let lines = text.lines().enumerate();
        let wrong = lines.filter(|(_, line)| line.starts_with("var"));
        let wrong = wrong.map(|(line, _)| {
            json!({"range": span(line as u32, 0, 3), "severity": 1, "code": "lint/noVar",
                "source": "biome", "message": "Use let."})
        });
        let params = json!({"uri": file["uri"], "version": file["version"],
            "diagnostics": wrong.collect::<Vec<_>>()});
        let method = "textDocument/publishDiagnostics";
        return vec![json!({"jsonrpc": "2.0", "method": method, "params": params})];
    }
    let Some(id) = message.get("id").filter(|_| !method.is_empty()) else {
        return Vec::new();
    };
    let action = |title: &str, kind: &str, edits: Value| json!({"title": title, "kind": kind, "edit": {"changes": {URI: edits}}});
    let result = match method {
        "initialize" => json!({"capabilities": {
            "textDocumentSync": 1, "codeActionProvider": true, "documentFormattingProvider": true,
        }}),
        "textDocument/codeAction" => {
            let only = params["context"]["only"][0].as_str().unwrap_or("quickfix");
            let first = json!([{"range": span(0, 0, 3), "newText": "let"}]);
            let both = json!([{"range": span(0, 0, 3), "newText": "let"},
                {"range": span(1, 0, 3), "newText": "let"}]);
            match only {
                "quickfix" => json!([action("Use let", "quickfix.biome", first)]),
                "source.fixAll.biome" | "source.fixAll.oxc" => {
                    json!([action("Fix all", only, both)])
                }
                _ => json!([]),
            }
        }
        "textDocument/formatting" if text.contains("off") => Value::Null,
        "textDocument/formatting" => json!([{"range": span(0, 3, 4), "newText": "  "}]),
        _ => Value::Null,
    };
    vec![json!({"jsonrpc": "2.0", "id": id, "result": result})]
}

/// L46, LG-101: Biome of the nearest `node_modules` runs where a configuration of it is above an open file; elsewhere nothing
/// starts and nobody hears of it. A configuration that comes later is seen, and the setting turns it off with its problems.
#[test]
fn l46_lg101_biome_runs_where_the_project_uses_it() {
    let played = Played::new(lsp::biome, &[BIOME]);
    played.host.documents.open(A);
    thread::sleep(WHILE);
    assert!(played.started().is_empty(), "no configuration");
    assert_eq!(played.item("biome"), None);

    played.host.documents.add_file("biome.json", "{}");
    let written = FileChange {
        path: "biome.json".into(),
        kind: ChangeKind::Created,
    };
    let event = ProjectEvent::FilesChanged(vec![written]);
    played.host.calls.project_event(event);
    eventually(|| played.problems() == ["1:lint/noVar", "2:lint/noVar"]);
    let program = "/project/node_modules/@biomejs/biome/bin/biome";
    assert_eq!(played.started(), [[program, "lsp-proxy"]]);
    assert_eq!(played.item("biome").as_deref(), Some("Biome 2.6.12"));
    let told = played.asked("workspace/didChangeConfiguration");
    let settings = json!({"biome": {"requireConfiguration": true}});
    assert_eq!(told, [json!({"settings": settings})]);

    // What is typed goes to the server.
    played
        .host
        .documents
        .type_after(A, "var b = 2;\n", "var c = 3;\n");
    eventually(|| !played.asked("textDocument/didChange").is_empty());

    played.host.settings.set(lsp::BIOME, "off");
    eventually(|| played.problems().is_empty() && played.item("biome").is_none());
    eventually(|| played.host.processes.started()[0].has_exited());
    played.host.settings.set(lsp::BIOME, "automatic");
    eventually(|| played.started().len() == 2 && !played.problems().is_empty());
}

/// SEC-2, L46: a program of a project runs only when the project is trusted, and ends when it is not any more.
#[test]
fn l46_sec2_the_package_of_a_trusted_project() {
    let played = Played::new(lsp::biome, &[BIOME, ("biome.jsonc", "{}")]);
    played.host.trust.set(false);
    played.host.documents.open(A);
    thread::sleep(WHILE);
    assert!(played.started().is_empty());
    let trusts = |is_trusted: bool| {
        played.host.trust.set(is_trusted);
        let event = ProjectEvent::TrustChanged(is_trusted);
        played.host.calls.project_event(event);
    };
    trusts(true);
    eventually(|| played.problems().len() == 2);
    trusts(false);
    eventually(|| played.problems().is_empty() && played.item("biome").is_none());
    assert_eq!(played.started().len(), 1);
}

/// L46: the fixes of the server at a place, and the correction of the whole file, which a save makes too. Biome says that the
/// imports are in order, so nobody sorts them in another way; its configuration may leave them to TypeScript.
#[test]
fn l46_what_biome_corrects() {
    let files = [BIOME, ("biome.json", "{}")];
    let played = Played::new(lsp::biome, &files);
    played.host.documents.open(A);
    eventually(|| played.problems().len() == 2);
    let provider = "biome.server";
    let titles = |kind| -> Vec<String> {
        let actions = played.actions(provider, kind).into_iter();
        actions.map(|action| action.title).collect()
    };
    assert_eq!(titles(None), ["Use let", "Biome: Fix current file"]);
    let of_a_save = played.actions(provider, Some(CodeActionKind::Source));
    assert!(of_a_save.len() == 1 && of_a_save[0].preferred);
    let lines = |edits: Vec<TextEdit>| -> Vec<u32> {
        edits.iter().map(|edit| edit.range.start.line).collect()
    };
    assert_eq!(lines(played.edits(provider, &of_a_save[0])), [0, 1]);
    let imports = played.actions(provider, Some(CodeActionKind::OrganizeImports));
    assert_eq!(imports[0].title, "Biome: The imports are in order");
    assert!(played.edits(provider, &imports[0]).is_empty());
    let asked = played.asked("textDocument/codeAction");
    let asked = asked.iter().map(|asked| asked["context"]["only"].clone());
    let asked: Vec<Value> = asked.collect();
    let expected = [
        Value::Null,
        json!(["source.fixAll.biome"]),
        json!(["source.organizeImports"]),
    ];
    assert_eq!(asked, expected);

    let without = r#"{"assist": {"enabled": false}}"#;
    let played = Played::new(lsp::biome, &[BIOME, ("biome.json", without)]);
    played.host.documents.open(A);
    eventually(|| played.problems().len() == 2);
    let imports = played.actions(provider, Some(CodeActionKind::OrganizeImports));
    assert!(imports.is_empty());
}

/// L46, LG-101: Biome formats before the others, unless its configuration turns its format off, which the server says; in a
/// project without Biome the others are asked.
#[test]
fn l46_lg101_biome_formats() {
    let played = Played::new(lsp::biome, &[BIOME, ("biome.json", "{}")]);
    let document = played.host.documents.open(A);
    // Not a moment is waited for: it is asked while it starts.
    eventually(|| played.item("biome").is_some());
    let (provider, edits) = played.formatted().expect("a formatter");
    assert_eq!((provider.as_str(), edits.len()), ("biome.server", 1));
    let whole = Range::new(Position::new(0, 0), Position::new(2, 0));
    let off = TextEdit::new(whole, "// off\n".into());
    played.host.documents.edit(&document.path, &[off]);
    let of_another = played.formatted().map(|(provider, _)| provider);
    assert_ne!(of_another.as_deref(), Some("biome.server"));

    let played = Played::new(lsp::biome, &[]);
    played.host.documents.open(A);
    let of_another = played.formatted().map(|(provider, _)| provider);
    assert_ne!(of_another.as_deref(), Some("biome.server"));
}

/// L46, LG-102: Oxlint needs no configuration, a `package.json` that names it is enough; it gets its options with the root.
/// One before 1.29 has no server: the person is told once, and nothing starts.
#[test]
fn l46_lg102_oxlint_of_the_project() {
    let named = ("package.json", r#"{"devDependencies": {"oxlint": "1"}}"#);
    let played = Played::new(lsp::oxlint, &[OXLINT, named]);
    played.host.documents.open(A);
    eventually(|| played.problems().len() == 2);
    let program = "/project/node_modules/oxlint/bin/oxlint";
    assert_eq!(played.started(), [[program, "--lsp"]]);
    let hello = played.asked("initialize").remove(0);
    let options = json!([{"workspaceUri": "file:///project", "options": {"run": "onType"}}]);
    assert_eq!(hello["initializationOptions"], options);
    let fixes = played.actions("oxlint.server", Some(CodeActionKind::Source));
    assert_eq!(fixes[0].title, "Oxlint: Fix current file");
    assert_eq!(played.edits("oxlint.server", &fixes[0]).len(), 2);

    let old = r#"{"name": "oxlint", "version": "1.12.0"}"#;
    let played = Played::new(lsp::oxlint, &[(OXLINT.0, old), (".oxlintrc.json", "{}")]);
    played.host.documents.open(A);
    let told = || {
        let shown = played.host.services.notifications.shown("en").into_iter();
        let shown = shown.filter(|shown| shown.id == "oxlint.cannot-start");
        shown.map(|shown| shown.text).collect::<Vec<_>>()
    };
    eventually(|| told().len() == 1);
    assert!(told()[0].contains("Oxlint 1.12.0"), "{:?}", told());
    assert!(played.started().is_empty());
}
