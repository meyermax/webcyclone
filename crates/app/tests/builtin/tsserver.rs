//! TypeScript 5 and 6 of the project (L2, docs/decisions/0217): from the core through the plugin `lsp` to a `tsserver` that
//! the test plays in its own protocol, and TypeScript 7 where it answers in its place. The project is in memory; a word for word
//! check of the translation is in the plugin (`tsserver/tests.rs`).

use std::{
    collections::HashMap,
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
        commands::Argument,
        diagnostics::Severity,
        documents::Document,
        languages::Target,
        project::ProjectEvent,
        settings::Setting,
        status_bar::StatusLevel,
        text::{Position, Range},
        values::{Value as SettingValue, ValueKind},
    },
    testing::{MemoryProcess, TestHost, eventually, wait},
};

use crate::lsp::{has_typescript, host, messages};

const A: &str = "src/a.ts";
const PATH_A: &str = "/project/src/a.ts";
const TEXT: &str = "const shape = 1;\nsend(shape);\n";
/// Where the pinned TypeScript 7 of WebCyclone is.
const DOWNLOADED: &str = "/downloads/typescript-7";

/// A project whose `tsserver` and whose TypeScript 7 of WebCyclone the test plays.
struct Played {
    host: TestHost,
    /// The commands of `tsserver` with their arguments.
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    is_over: Arc<AtomicBool>,
    servers: Option<JoinHandle<()>>,
}

impl Played {
    /// The packages `typescript` by their folders, with their versions.
    fn new(packages: &[(&str, &str)]) -> Self {
        let host = host();
        host.documents.add_file(A, TEXT);
        for (folder, version) in packages {
            let package = format!(r#"{{"name": "typescript", "version": "{version}"}}"#);
            host.documents
                .add_file(&format!("{folder}/package.json"), &package);
            host.documents
                .add_file(&format!("{folder}/lib/tsserver.js"), "");
        }
        let plugin = lsp::plugin(host.host());
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        let asked = Arc::<Mutex<Vec<(String, Value)>>>::default();
        let is_over = Arc::<AtomicBool>::default();
        let servers = thread::spawn({
            let (processes, asked, is_over) =
                (host.processes.clone(), asked.clone(), is_over.clone());
            move || {
                let mut unread: HashMap<u32, Vec<u8>> = HashMap::new();
                while !is_over.load(Ordering::SeqCst) {
                    for (number, process) in (1..).zip(processes.started()) {
                        let unread = unread.entry(number).or_default();
                        unread.extend(process.read_input());
                        match process.command.arguments.first().map(String::as_str) {
                            Some("--lsp") => seven(&process, unread),
                            _ => five(&process, unread, &asked),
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
            servers: Some(servers),
        }
    }

    /// The same with Node.js and with the trust of the person.
    fn trusted(packages: &[(&str, &str)]) -> Self {
        let played = Self::new(packages);
        played.host.processes.add_program("node");
        played.host.trust.set(true);
        played
    }

    /// TypeScript 7 of WebCyclone is there already.
    fn has_the_downloaded(&self) {
        let (url, sha512) = (lsp::package_url(), lsp::package_sha512());
        let (url, sha512) = url.zip(sha512).expect("a package for this platform");
        self.host.downloads.offer(&url, sha512, DOWNLOADED);
        let program = format!("{DOWNLOADED}/package/lib/{}", lsp::EXECUTABLE);
        self.host.processes.add_program(&program);
        wait(self.host.host().downloads.fetch("lsp.package".into())).unwrap();
    }

    /// The program and the arguments of each process.
    fn started(&self) -> Vec<Vec<String>> {
        let started = self.host.processes.started().into_iter();
        let started = started.map(|process| {
            let program = std::iter::once(process.command.program);
            program.chain(process.command.arguments).collect()
        });
        started.collect()
    }

    fn asked(&self, command: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let asked = asked.iter().filter(|(of, _)| of == command);
        asked.map(|(_, arguments)| arguments.clone()).collect()
    }

    /// The words of the item of the status bar.
    fn status(&self) -> String {
        self.item("lsp.status")
    }

    /// The same of the second TypeScript.
    fn second(&self) -> String {
        self.item("lsp.second-status")
    }

    fn item(&self, id: &str) -> String {
        let mut items = self.host.services.status_items.items("en").into_iter();
        let item = items.find(|item| item.id == id);
        item.map(|item| item.text).unwrap_or_default()
    }

    fn is_told(&self, notification: &str) -> bool {
        let shown = self.host.services.notifications.shown("en");
        shown.iter().any(|shown| shown.id == notification)
    }

    fn problems(&self, path: &str) -> Vec<(Severity, String)> {
        let published = self.host.services.diagnostics.of(path).into_iter();
        let found = published.flat_map(|published| published.diagnostics.to_vec());
        found.map(|found| (found.severity, found.message)).collect()
    }

    fn definition(&self, document: &Document) -> Range {
        let calls = &self.host.calls;
        let found = calls.locate(document, Position::new(1, 6), Target::Declaration);
        let found = wait(found.unwrap()).unwrap().expect("a place").value;
        assert_eq!(found[0].path, document.path);
        found[0].range
    }
}

impl Drop for Played {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        if let Some(servers) = self.servers.take() {
            let _ = servers.join();
        }
    }
}

fn span(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "offset": start}, "end": {"line": line, "offset": end}})
}

/// `tsserver`: a line of JSON for each command, answers and events in frames.
fn five(process: &MemoryProcess, unread: &mut Vec<u8>, asked: &Mutex<Vec<(String, Value)>>) {
    let say = |message: Value| {
        // Its length counts the line break after it.
        let message = format!("{message}\n");
        process.write(format!(
            "Content-Length: {}\r\n\r\n{message}",
            message.len()
        ));
    };
    while let Some(end) = unread.iter().position(|byte| *byte == b'\n') {
        let line: Vec<u8> = unread.drain(..=end).collect();
        let request: Value = serde_json::from_slice(&line).expect("a line of JSON");
        let command = request["command"].as_str().unwrap().to_owned();
        let arguments = request["arguments"].clone();
        let event = |event: &str, body: Value| {
            say(json!({"seq": 0, "type": "event", "event": event, "body": body}))
        };
        let file = arguments["file"].clone();
        let body = match command.as_str() {
            "status" => json!({"version": "5.9.3"}),
            "updateOpen" => {
                let project = json!({"projectName": "/project/tsconfig.json", "reason": "opened"});
                event("projectLoadingStart", project.clone());
                event("projectLoadingFinish", project);
                json!(true)
            }
            "definitionAndBoundSpan" => {
                let mut found = span(1, 7, 12);
                found["file"] = file;
                json!({"definitions": [found], "textSpan": span(2, 6, 11)})
            }
            "geterr" => {
                let file = &arguments["files"][0];
                let mut wrong = span(2, 6, 11);
                wrong["text"] = json!("It is a number.");
                wrong["code"] = json!(2345);
                wrong["category"] = json!("error");
                for (name, found) in [
                    ("syntaxDiag", json!([])),
                    ("semanticDiag", json!([wrong])),
                    ("suggestionDiag", json!([])),
                ] {
                    event(name, json!({"file": file, "diagnostics": found}));
                }
                event("requestCompleted", json!({"request_seq": request["seq"]}));
                Value::Null
            }
            _ => Value::Null,
        };
        asked.lock().unwrap().push((command.clone(), arguments));
        if ["change", "geterr"].contains(&command.as_str()) {
            continue; // no answer
        }
        say(json!({
            "seq": 0, "type": "response", "command": command, "request_seq": request["seq"],
            "success": true, "body": body,
        }));
    }
}

/// TypeScript 7: it says hello and finds nothing.
fn seven(process: &MemoryProcess, unread: &mut Vec<u8>) {
    for message in messages(unread) {
        let Some(id) = message.get("id").filter(|_| message["method"].is_string()) else {
            continue;
        };
        let result = match message["method"].as_str() {
            Some("initialize") => json!({"capabilities": {}}),
            _ => Value::Null,
        };
        let body = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
        process.write(format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    }
}

const FIVE: [(&str, &str); 1] = [("node_modules/typescript", "5.9.3")];

/// The arguments of `tsserver` of a package in a trusted project.
fn command_line(folder: &str) -> Vec<String> {
    let script = format!("/project/{folder}/lib/tsserver.js");
    let arguments = [
        "node",
        &script,
        "--disableAutomaticTypingAcquisition",
        "--noGetErrOnBackgroundUpdate",
        "--useInferredProjectPerProjectRoot",
        "--allowLocalPluginLoads",
    ];
    arguments.map(str::to_owned).to_vec()
}

/// A project with TypeScript 5 has its own version behind the editor: what is wrong, where a name is declared, an edit; and
/// nothing else runs.
#[test]
fn l2_typescript_5_of_the_project_answers() {
    let played = Played::trusted(&FIVE);
    let document = played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript 5.9.3");
    let wrong = [(Severity::Error, "It is a number.".to_owned())];
    eventually(|| played.problems(A) == wrong);
    assert_eq!(played.started(), [command_line("node_modules/typescript")]);
    let opened = &played.asked("updateOpen")[0]["openFiles"][0];
    assert_eq!(
        (&opened["file"], &opened["fileContent"]),
        (&json!(PATH_A), &json!(TEXT))
    );
    let shape = Range::new(Position::new(0, 6), Position::new(0, 11));
    assert_eq!(played.definition(&document), shape);
    // The settings of the person come before the first file.
    let commands: Vec<String> = {
        let asked = played.asked.lock().unwrap();
        asked.iter().map(|(command, _)| command.clone()).collect()
    };
    let first = |command: &str| commands.iter().position(|of| of == command);
    assert!(first("configure") < first("updateOpen"), "{commands:?}");

    played.host.documents.type_after(A, "send(shape", ", 2");
    eventually(|| !played.asked("change").is_empty());
    let change = json!({
        "file": PATH_A, "line": 2, "offset": 11, "endLine": 2, "endOffset": 11, "insertString": ", 2",
    });
    assert_eq!(played.asked("change")[0], change);
    // The person is asked for nothing.
    for notification in ["lsp.missing", "lsp.untrusted", "lsp.no-node"] {
        assert!(!played.is_told(notification), "{notification}");
    }
}

/// LG-008: the nearest package decides, whatever version the others have; one from before 4.7 is not asked.
#[test]
fn l2_lg008_the_nearest_package_decides() {
    let packages = [
        ("node_modules/typescript", "4.6.4"),
        ("packages/shop/node_modules/typescript", "6.0.3"),
    ];
    let played = Played::trusted(&packages);
    let path = "packages/shop/src/b.ts";
    played.host.documents.add_file(path, TEXT);
    played.host.documents.open(path);
    let line = command_line("packages/shop/node_modules/typescript");
    eventually(|| played.started() == [line.clone()]);

    let of_the_root = Played::trusted(&packages);
    of_the_root.has_the_downloaded();
    of_the_root.host.documents.open(A);
    eventually(|| of_the_root.status() == "TypeScript 7.0.2 (project: 4.6.4)");
    assert_eq!(of_the_root.started()[0][1], "--lsp");
}

/// SEC-2: `tsserver` and its plugins are code of the project. Until it is trusted TypeScript 7 of WebCyclone answers, and the
/// status bar says that it is another version; without one the person is asked.
#[test]
fn l2_sec2_nothing_of_a_project_runs_before_it_is_trusted() {
    let played = Played::new(&FIVE);
    played.host.processes.add_program("node");
    played.host.documents.open(A);
    eventually(|| played.is_told("lsp.untrusted"));
    assert!(played.started().is_empty());

    let played = Played::new(&FIVE);
    played.host.processes.add_program("node");
    played.has_the_downloaded();
    played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript 7.0.2 (project: 5.9.3)");
    let started = played.started();
    assert_eq!(started.len(), 1);
    assert!(started[0][0].starts_with(DOWNLOADED), "{started:?}");
    assert!(!played.is_told("lsp.no-node"));

    played.host.trust.set(true);
    eventually(|| played.status() == "TypeScript 5.9.3");
    assert_eq!(played.started()[1], command_line("node_modules/typescript"));
}

/// A word of the trust that comes after the start is no news: the server that reads the project goes on.
#[test]
fn l2_sec2_a_late_word_of_the_trust_starts_nothing_again() {
    let host = host();
    host.documents.add_file(A, TEXT);
    let package = r#"{"name": "typescript", "version": "5.9.3"}"#;
    let folder = FIVE[0].0;
    host.documents
        .add_file(&format!("{folder}/package.json"), package);
    host.documents
        .add_file(&format!("{folder}/lib/tsserver.js"), "");
    host.processes.add_program("node");
    let plugin = lsp::plugin(host.host());
    host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    host.trust.set(true);
    host.documents.open(A);
    // Nobody answers for it: it is starting all the time.
    eventually(|| host.processes.started().len() == 1);
    host.calls.project_event(ProjectEvent::TrustChanged(true));
    thread::sleep(Duration::from_millis(300));
    assert!(!host.processes.started()[0].has_exited());
    assert_eq!(host.processes.started().len(), 1);
    host.trust.set(false);
    eventually(|| host.processes.started()[0].has_exited());
}

/// Without Node.js the person hears why, and TypeScript 7 answers; Node.js that the person names later is taken at once.
#[test]
fn l2_without_node_typescript_7_answers() {
    let played = Played::new(&FIVE);
    let setting = Setting {
        key: "runs.node".into(),
        kind: ValueKind::Text,
        default: SettingValue::Text(String::new()),
        description_key: "title".into(),
        choices: Vec::new(),
        program: true,
    };
    let runs = webcyclone_core::testing::plugin("runs", vec![setting.into()]);
    played
        .host
        .registry
        .register(runs, TrustLevel::BuiltIn)
        .unwrap();
    played.has_the_downloaded();
    played.host.trust.set(true);
    played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript 7.0.2 (project: 5.9.3)");
    assert!(played.is_told("lsp.no-node"));
    assert_eq!(played.started().len(), 1);

    // Bun is no Node.js for `tsserver`: started anew, TypeScript 7 answers still.
    played.host.processes.add_program("/opt/bun");
    played.host.settings.set("runs.node", "/opt/bun");
    let restarted = played.host.calls.run_command("lsp.restart", Vec::new());
    wait(restarted.unwrap()).unwrap();
    eventually(|| played.started().len() == 2);
    assert_eq!(played.started()[1], played.started()[0]);
    eventually(|| played.status() == "TypeScript 7.0.2 (project: 5.9.3)");
    played.host.processes.add_program("/opt/node-24/bin/node");
    played
        .host
        .settings
        .set("runs.node", "/opt/node-24/bin/node");
    eventually(|| played.status() == "TypeScript 5.9.3");
    assert_eq!(played.started()[2][0], "/opt/node-24/bin/node");
    eventually(|| !played.is_told("lsp.no-node"));
    let items = played.host.services.status_items.items("en");
    let item = items.iter().find(|item| item.id == "lsp.status").unwrap();
    assert_eq!(item.level, StatusLevel::Normal);

    // The one for the tools is before the one for the runs.
    played.host.processes.add_program("/opt/tools/node");
    played.host.settings.set("lsp.node", "/opt/tools/node");
    eventually(|| played.started().last().unwrap()[0] == "/opt/tools/node");
}

/// LG-011: the limit of the memory is an argument of Node.js, before the script.
#[test]
fn l18_lg011_the_memory_of_node() {
    let played = Played::trusted(&FIVE);
    played.host.documents.open(A);
    eventually(|| played.started().len() == 1);
    played.host.settings.set(lsp::MEMORY, 2048_i64);
    eventually(|| played.started().len() == 2);
    let started = &played.started()[1];
    assert_eq!(started[1], "--max-old-space-size=2048");
    assert!(started[2].ends_with("/lib/tsserver.js"));
    let process = &played.host.processes.started()[1];
    let mut environment = process.command.environment.iter();
    assert!(environment.all(|variable| variable.name != "GOMEMLIMIT"));
}

/// N12: the whole project is checked by the compiler of the same version.
#[test]
fn l2_n12_the_project_is_checked_by_its_own_compiler() {
    let played = Played::trusted(&FIVE);
    played.host.documents.add_file("tsconfig.json", "{}");
    played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript 5.9.3");
    let checked = played
        .host
        .calls
        .run_command("lsp.check-project", Vec::new());
    let checker = || {
        let processes = played.host.processes.started().into_iter();
        let mut checkers =
            processes.filter(|process| process.command.arguments[0].ends_with("/tsc.js"));
        checkers.next()
    };
    wait(checked.unwrap()).unwrap();
    eventually(|| checker().is_some());
    let checker = checker().unwrap();
    assert_eq!(checker.command.program, "node");
    let arguments = &checker.command.arguments;
    assert_eq!(arguments[0], "/project/node_modules/typescript/lib/tsc.js");
    assert_eq!(arguments[1..4], ["-p", "tsconfig.json", "--noEmit"]);
    checker.write("src/closed.ts(1,2): error TS2304: Cannot find name 'x'.\n");
    checker.exit(Some(2));
    let wrong = [(Severity::Error, "Cannot find name 'x'.".to_owned())];
    eventually(|| played.problems("src/closed.ts") == wrong);
}

/// LG-008: a package with a version of its own has a server of it, beside the one of the others; each hears of its own
/// documents only, and each configuration is checked by the compiler of its package.
#[test]
fn l2_lg008_two_versions_in_one_project() {
    let old = "packages/old/node_modules/typescript";
    let played = Played::trusted(&[(old, "5.9.3")]);
    let seven = has_typescript(&played.host, "node_modules/typescript", "7.0.2");
    let path = "packages/old/src/b.ts";
    played.host.documents.add_file(path, TEXT);
    played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript 7.0.2");
    assert_eq!(played.second(), "");
    let document = played.host.documents.open(path);
    eventually(|| played.second() == "TypeScript 5.9.3");
    assert_eq!(played.started()[1], command_line(old));
    assert_eq!(played.status(), "TypeScript 7.0.2", "it goes on");
    let shape = Range::new(Position::new(0, 6), Position::new(0, 11));
    assert_eq!(played.definition(&document), shape);
    let wrong = [(Severity::Error, "It is a number.".to_owned())];
    eventually(|| played.problems(path) == wrong);
    assert!(played.problems(A).is_empty());
    let opened = played.asked("updateOpen").into_iter();
    let files = opened.flat_map(|asked| asked["openFiles"].as_array().unwrap().clone());
    let files: Vec<Value> = files.map(|file| file["file"].clone()).collect();
    assert_eq!(files, ["/project/packages/old/src/b.ts"]);
    // An edit goes to the server that has the document.
    played.host.documents.type_after(path, "send(shape", ", 2");
    eventually(|| played.asked("change").len() == 1);

    for config in ["tsconfig.json", "packages/old/tsconfig.json"] {
        played.host.documents.add_file(config, "{}");
    }
    let calls = &played.host.calls;
    let checked = calls.run_command("lsp.check-project", Vec::new());
    wait(checked.unwrap()).unwrap();
    let checkers = || {
        let started = played.host.processes.started().into_iter();
        let is_checker =
            |process: &MemoryProcess| process.command.arguments.contains(&"--noEmit".to_owned());
        started.filter(is_checker).collect::<Vec<_>>()
    };
    eventually(|| checkers().len() == 1);
    checkers()[0].exit(Some(0));
    eventually(|| checkers().len() == 2);
    checkers()[1].exit(Some(0));
    let programs = checkers().into_iter();
    let programs: Vec<String> = programs.map(|process| process.command.program).collect();
    assert_eq!(programs, [seven, "node".to_owned()]);

    // Without the trust one of WebCyclone answers for both.
    played.has_the_downloaded();
    played.host.trust.set(false);
    eventually(|| played.second().is_empty() && played.status().starts_with("TypeScript 7.0.2"));
    assert!(played.host.processes.started()[1].has_exited());
}

/// `tsserver` ends when nobody asked it anything for a while; the next question starts it, and gets its answer.
#[test]
fn l2_a_server_that_nobody_needs_gives_its_memory_back() {
    // Longer than the pause of the checks of the plugin itself, which ask once more.
    lsp::RESTS_AFTER.store(4, Ordering::SeqCst);
    let played = Played::trusted(&FIVE);
    let document = played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript: asleep");
    assert_eq!(played.started().len(), 1);
    assert!(played.host.processes.started()[0].has_exited());
    // What it found is still true.
    assert_eq!(played.problems(A).len(), 1);
    let shape = Range::new(Position::new(0, 6), Position::new(0, 11));
    assert_eq!(played.definition(&document), shape);
    assert_eq!(played.started().len(), 2);
    eventually(|| played.status() == "TypeScript 5.9.3");
}

/// A server whose documents are all closed gives its place to the version of the next one: the old process does not answer
/// for it.
#[test]
fn l2_lg008_the_place_of_a_closed_package_goes_to_the_next_one() {
    let (one, other) = (
        "packages/one/node_modules/typescript",
        "packages/other/node_modules/typescript",
    );
    let played = Played::trusted(&[(one, "5.9.3"), (other, "6.0.3")]);
    let paths = ["packages/one/a.ts", "packages/other/b.ts"];
    for path in paths {
        played.host.documents.add_file(path, TEXT);
    }
    played.host.documents.open(paths[0]);
    eventually(|| played.started() == [command_line(one)]);
    played.host.documents.close(paths[0]);
    played.host.documents.open(paths[1]);
    eventually(|| played.started() == [command_line(one), command_line(other)]);
    eventually(|| played.host.processes.started()[0].has_exited());
    assert_eq!(played.second(), "", "there is one server still");
    let wrong = [(Severity::Error, "It is a number.".to_owned())];
    eventually(|| played.problems(paths[1]) == wrong);
}

/// The person gives the files to the language server of a plugin: ours ends with what it found and answers nothing, so that the
/// other one is asked; taken back, it starts and says it again.
#[test]
fn l2_pl11_the_files_go_to_the_server_of_a_plugin_and_come_back() {
    let played = Played::trusted(&FIVE);
    let document = played.host.documents.open(A);
    let calls = &played.host.calls;
    eventually(|| played.problems(A).len() == 1);
    let answering = |instead: &str| {
        let args = vec![
            Argument::new(lsp::INSTEAD, instead),
            Argument::new(lsp::BESIDE, true),
        ];
        wait(calls.run_command(lsp::ANSWERING, args).unwrap()).unwrap();
    };
    // A server beside ours changes nothing, nor does the same word twice.
    answering("");
    assert_eq!(played.started().len(), 1);
    answering("Vue");
    answering("Vue");
    eventually(|| played.status().is_empty());
    eventually(|| played.host.processes.started()[0].has_exited());
    assert!(played.problems(A).is_empty());
    // Nothing to say is no failure: a failure would be shown where the other server has nothing to say either.
    let at = Position::new(1, 6);
    assert!(wait(calls.hover(&document, at).unwrap()).unwrap().is_none());
    let found = calls.locate(&document, at, Target::Declaration).unwrap();
    assert!(wait(found).unwrap().is_none());
    assert!(
        wait(calls.format(&document, None).unwrap())
            .unwrap()
            .is_none()
    );
    assert!(wait(calls.members(&document).unwrap()).unwrap().is_none());
    // Neither another file nor Restart starts it.
    played.host.documents.add_file("src/b.ts", TEXT);
    played.host.documents.open("src/b.ts");
    wait(calls.run_command("lsp.restart", Vec::new()).unwrap()).unwrap();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(played.started().len(), 1);
    assert_eq!(played.status(), "");

    answering("");
    eventually(|| played.status() == "TypeScript 5.9.3");
    eventually(|| played.problems(A).len() == 1 && played.problems("src/b.ts").len() == 1);
    assert_eq!(played.started().len(), 2);
}

/// Turned off, it does not stand in the way of another formatter, and takes back what it found.
#[test]
fn l2_a_server_that_is_off_leaves_the_format_to_others() {
    let played = Played::trusted(&FIVE);
    let document = played.host.documents.open(A);
    eventually(|| played.problems(A).len() == 1);
    played.host.settings.set(lsp::SWITCH, false);
    let restarted = played
        .host
        .calls
        .run_command("lsp.restart", Vec::new())
        .unwrap();
    wait(restarted).unwrap();
    eventually(|| played.status() == "TypeScript: off");
    assert!(played.problems(A).is_empty());
    let formatted = played.host.calls.format(&document, None).unwrap();
    assert!(wait(formatted).unwrap().is_none());
}

/// Both versions of a project give way together, and each comes back with its own documents, also when the trust went and came
/// meanwhile.
#[test]
fn l2_pl11_two_versions_give_way_and_come_back() {
    let old = "packages/old/node_modules/typescript";
    let played = Played::trusted(&[(old, "5.9.3")]);
    let seven = has_typescript(&played.host, "node_modules/typescript", "7.0.2");
    let path = "packages/old/src/b.ts";
    played.host.documents.add_file(path, TEXT);
    let calls = &played.host.calls;
    let answering = |instead: &str| {
        let args = vec![
            Argument::new(lsp::INSTEAD, instead),
            Argument::new(lsp::BESIDE, true),
        ];
        wait(calls.run_command(lsp::ANSWERING, args).unwrap()).unwrap();
    };
    let run = || {
        let processes = played.host.processes.started().into_iter();
        let run = processes.filter(|process| !process.has_exited());
        let mut run: Vec<String> = run.map(|process| process.command.program).collect();
        run.sort();
        run
    };
    let both = {
        let mut both = vec![seven, "node".to_owned()];
        both.sort();
        both
    };
    played.host.documents.open(A);
    eventually(|| played.status() == "TypeScript 7.0.2");
    played.host.documents.open(path);
    eventually(|| played.second() == "TypeScript 5.9.3" && played.problems(path).len() == 1);
    assert_eq!(run(), both);

    answering("Vue");
    eventually(|| run().is_empty());
    eventually(|| played.status().is_empty() && played.second().is_empty());
    assert!(played.problems(path).is_empty());
    // Neither the trust that goes and comes nor a file of the package starts anything.
    played.host.trust.set(false);
    played.host.trust.set(true);
    let other = "packages/old/src/c.ts";
    played.host.documents.add_file(other, TEXT);
    played.host.documents.open(other);
    thread::sleep(Duration::from_millis(300));
    assert!(run().is_empty());

    answering("");
    eventually(|| run() == both);
    eventually(|| played.status() == "TypeScript 7.0.2" && played.second() == "TypeScript 5.9.3");
    eventually(|| played.problems(path).len() == 1 && played.problems(other).len() == 1);
    assert!(played.problems(A).is_empty());
}
