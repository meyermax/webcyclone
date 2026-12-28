//! The questions of `code-insight-handler` (docs/decisions/0194) from the core through the plugin `lsp` to a language server
//! that the test plays: what the server is asked, and what comes of its answers. The project is in memory.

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
    Calls, Limits, Registry, SearchRun, SearchUpdate, TrustLevel,
    api::{
        code_insight::{
            CallDirection, Hierarchy, HierarchyItem, InlayHintKind, Member, TypeDirection,
            Visibility,
        },
        documents::{Document, Documents as _},
        language_servers::{LanguageServer, ProgramPlace, ServerCommand, ServerProgram},
        languages::{Feature, LanguageProvider, SymbolKind, Target},
        search::{SearchKind, SearchOptions, SearchTarget},
        text::{Position, Range},
    },
    testing::{MemoryProcess, Pool, TestHost, eventually, wait},
};

const SHAPES: &str = "src/фигуры.ts";
/// A document of the server that a plugin describes.
const OF_ANOTHER: &str = "src/shapes.css";
const TEXT: &str = "\
interface Shape {}
class Circle implements Shape {}
class Small extends Circle {
  constructor() { super(); }
}
function area() {}
function all() { area(); new Small(); }
";

/// Answers a request by its method and its parameters.
type Script = fn(&str, &Value) -> Value;

/// The plugin with a server that answers by a script from a thread of its own.
struct Played {
    host: TestHost,
    /// What the server was asked and told: the method and the parameters.
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    is_over: Arc<AtomicBool>,
    server: Option<JoinHandle<()>>,
}

/// The services in memory. The calls have time on a machine with other work too.
pub(crate) fn host() -> TestHost {
    let long = Duration::from_secs(60);
    let limits = Limits {
        suggestion: long,
        answer: long,
        start: long,
        ..Limits::default()
    };
    let runtime = Pool::new(2);
    let calls = Calls::with_limits(Registry::new(), runtime.clone(), limits);
    TestHost::with_calls(calls, runtime)
}

/// The server `shapes-server` that a plugin describes for `languages`, without the ones that somebody else answers for.
fn of_a_plugin(languages: &[&str], left_out: &[&str]) -> lsp::Described {
    let named = |languages: &[&str]| languages.iter().map(|&it| it.to_owned()).collect();
    let server = LanguageServer {
        id: "acme.shapes.server".into(),
        title_key: "server".into(),
        languages: named(languages),
        program: ServerProgram::Command(ServerCommand {
            program: "shapes-server".into(),
            place: ProgramPlace::System,
            arguments: Vec::new(),
        }),
        initialization: None,
        settings: None,
        features: vec![Feature::Hover],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
    };
    lsp::Described {
        plugin: lsp::plugin_id(&server.id),
        title: "Shapes".into(),
        server,
        folder: Arc::new(|| None),
        permit: Arc::new(|_| Ok(())),
        environment: Vec::new(),
        owner: "acme.shapes".into(),
        left_out: named(left_out),
    }
}

impl Played {
    /// TypeScript 7 of a trusted project.
    fn typescript(script: Script) -> (Self, Document) {
        Self::typescript_of(TEXT, json!({}), script)
    }

    /// The same with another text of the document and with what the server says it can.
    fn typescript_of(text: &str, capabilities: Value, script: Script) -> (Self, Document) {
        let host = host();
        let platform = lsp::platform().expect("TypeScript has a package for this platform");
        let native = format!("node_modules/@typescript/typescript-{platform}");
        let program = format!("{native}/lib/{}", lsp::EXECUTABLE);
        let of_platform = format!("{native}/package.json");
        let package = r#"{"name": "typescript", "version": "7.0.2"}"#;
        for (path, text) in [
            (SHAPES, text),
            ("node_modules/typescript/package.json", package),
            (of_platform.as_str(), package),
            (program.as_str(), ""),
        ] {
            host.documents.add_file(path, text);
        }
        host.processes.add_program(&program);
        let plugin = lsp::plugin(host.host());
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        Self::with(host, SHAPES, script, capabilities)
    }

    /// A project with packages of its own: `files` with their texts, and the folders of the packages `typescript` with their
    /// versions, whose programs are there. The document is `path`.
    fn of_packages(path: &str, packages: &[(&str, &str)]) -> (Self, Document) {
        let host = host();
        host.documents.add_file(path, TEXT);
        for (folder, version) in packages {
            has_typescript(&host, folder, version);
        }
        let plugin = lsp::plugin(host.host());
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        Self::with(host, path, typescript, json!({}))
    }

    /// The program of the server that was started last.
    fn program(&self) -> String {
        let started = self.host.processes.started();
        started.last().unwrap().command.program.clone()
    }

    /// A server of CSS that a plugin describes, beside the plugin of TypeScript as in the program, with what it says it can.
    fn described(capabilities: Value, script: Script) -> (Self, Document) {
        let host = host();
        host.documents.add_file(OF_ANOTHER, TEXT);
        host.processes.add_program("shapes-server");
        let described = of_a_plugin(&["css"], &[]);
        let of_typescript = lsp::plugin(host.host());
        let plugin = lsp::described(host.host(), described).unwrap();
        for plugin in [of_typescript, plugin] {
            host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        }
        Self::with(host, OF_ANOTHER, script, capabilities)
    }

    /// Opens the document, and the server has it.
    fn with(host: TestHost, path: &str, script: Script, capabilities: Value) -> (Self, Document) {
        host.trust.set(true);
        let document = host.documents.open(path);
        let asked = Arc::<Mutex<Vec<(String, Value)>>>::default();
        let is_over = Arc::<AtomicBool>::default();
        let server = thread::spawn({
            let (processes, asked, is_over) =
                (host.processes.clone(), asked.clone(), is_over.clone());
            move || {
                let mut unread = Vec::new();
                while !is_over.load(Ordering::SeqCst) {
                    if let Some(process) = processes.started().last() {
                        unread.extend(process.read_input());
                        for message in messages(&mut unread) {
                            let answer = |method: &str, params: &Value| match method {
                                "initialize" => json!({"capabilities": capabilities}),
                                _ => script(method, params),
                            };
                            hear(process, &message, &asked, answer);
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
        let played = Self {
            host,
            asked,
            is_over,
            server: Some(server),
        };
        eventually(|| !played.asked("textDocument/didOpen").is_empty());
        (played, document)
    }

    /// The parameters of the requests with a method, in order.
    fn asked(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let asked = asked.iter().filter(|(of, _)| of == method);
        asked.map(|(_, params)| params.clone()).collect()
    }

    /// What a tree starts with, and the provider that knows it.
    fn start(
        &self,
        document: &Document,
        at: Position,
        of: Hierarchy,
    ) -> (String, Vec<HierarchyItem>) {
        let start = self.host.calls.prepare_hierarchy(document, at, of).unwrap();
        match wait(start).unwrap() {
            Some(answer) => (answer.provider, answer.value),
            None => (String::new(), Vec::new()),
        }
    }

    fn types(
        &self,
        provider: &str,
        of: &HierarchyItem,
        direction: TypeDirection,
    ) -> Vec<HierarchyItem> {
        let level = self
            .host
            .calls
            .hierarchy_types(provider, &of.data, direction);
        wait(level.unwrap()).unwrap()
    }
}

/// A folder has the package `typescript` of a version, with the package of the platform in it; the path of the program.
pub(crate) fn has_typescript(host: &TestHost, folder: &str, version: &str) -> String {
    let platform = lsp::platform().expect("TypeScript has a package for this platform");
    let native = format!("{folder}/node_modules/@typescript/typescript-{platform}");
    let program = format!("{native}/lib/{}", lsp::EXECUTABLE);
    let package = format!(r#"{{"name": "typescript", "version": "{version}"}}"#);
    for (path, text) in [
        (format!("{folder}/package.json"), package.as_str()),
        (format!("{native}/package.json"), package.as_str()),
        (program.clone(), ""),
    ] {
        host.documents.add_file(&path, text);
    }
    host.processes.add_program(&program);
    program
}

/// LG-008: in a repository of several packages the TypeScript of the nearest one answers.
#[test]
fn l2_lg008_the_typescript_of_the_nearest_package() {
    let packages = [
        ("node_modules/typescript", "7.0.1"),
        ("packages/shop/node_modules/typescript", "7.1.0"),
        ("packages/other/node_modules/typescript", "7.2.0"),
    ];
    let (of_a_package, _) = Played::of_packages("packages/shop/src/a.ts", &packages);
    let program = of_a_package.program();
    assert!(
        program.starts_with("packages/shop/node_modules/typescript/"),
        "{program}"
    );
    let (of_the_root, _) = Played::of_packages("tools/a.ts", &packages);
    let program = of_the_root.program();
    assert!(program.starts_with("node_modules/typescript/"), "{program}");
}

/// LG-011: with a limit of the memory the server starts anew and gets it; a limit that is too small is the least one.
#[test]
fn l18_lg011_the_memory_of_the_server() {
    let packages = [("node_modules/typescript", "7.0.1")];
    let (played, _) = Played::of_packages("src/a.ts", &packages);
    let limit = || {
        let started = played.host.processes.started();
        let environment = &started.last().unwrap().command.environment;
        let mut environment = environment.iter();
        let limit = environment.find(|variable| variable.name == "GOMEMLIMIT");
        limit.and_then(|limit| limit.value.clone())
    };
    assert_eq!(limit(), None);
    played.host.settings.set(lsp::MEMORY, 2048_i64);
    eventually(|| limit().as_deref() == Some("2048MiB"));
    played.host.settings.set(lsp::MEMORY, 1_i64);
    eventually(|| limit().as_deref() == Some("256MiB"));
}

/// What a server says of a text: an error, a suggestion, and something that nothing uses.
fn with_suggestions(method: &str, _: &Value) -> Value {
    match method {
        "textDocument/diagnostic" => {
            let said = |severity: u32, message: &str, tags: Value| json!({"range": span(0, 0, 9), "severity": severity, "message": message, "tags": tags});
            json!({"kind": "full", "items": [
                said(1, "wrong", json!([])),
                said(4, "may be async", json!([])),
                said(4, "unused", json!([1])),
            ]})
        }
        _ => Value::Null,
    }
}

/// LG-010: the suggestions go without a question to the server when the person does not want them; what nothing uses stays.
#[test]
fn l18_lg010_the_suggestions_of_the_server() {
    let capabilities = json!({"diagnosticProvider": {}});
    let (played, document) = Played::typescript_of(TEXT, capabilities, with_suggestions);
    let said = || {
        let published = played.host.services.diagnostics.of(&document.path);
        let found = published
            .iter()
            .flat_map(|published| published.diagnostics.iter());
        let said = found.map(|found| found.message.clone());
        said.collect::<Vec<String>>()
    };
    eventually(|| said().len() == 3);
    let asked = played.asked("textDocument/diagnostic").len();
    played.host.settings.set(lsp::SUGGESTIONS, false);
    eventually(|| said() == ["wrong", "unused"]);
    assert_eq!(played.asked("textDocument/diagnostic").len(), asked);
    played.host.settings.set(lsp::SUGGESTIONS, true);
    eventually(|| said().len() == 3);
}

/// LG-007, NV-188: another TypeScript is chosen while one runs: it takes its place by itself. A folder without one says so,
/// and the one of WebCyclone is asked for.
#[test]
fn l2_lg007_the_person_chooses_the_typescript() {
    let packages = [("node_modules/typescript", "7.0.1")];
    let (played, _) = Played::of_packages("src/a.ts", &packages);
    let other = has_typescript(&played.host, "tools/typescript", "7.3.0");
    played
        .host
        .settings
        .set(lsp::PACKAGE_FOLDER, "tools/typescript/");
    eventually(|| played.program() == other);
    let notified = |id: &str| {
        let shown = played.host.services.notifications.shown("en");
        shown.iter().any(|notification| notification.id == id)
    };
    assert!(!notified("lsp.no-typescript-package"));
    played
        .host
        .settings
        .set(lsp::PACKAGE_FOLDER, "tools/nothing");
    eventually(|| notified("lsp.no-typescript-package") && notified("lsp.missing"));
    let count = played.host.processes.started().len();
    assert_eq!(count, 2, "nothing of the project runs instead");
}

impl Drop for Played {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn hear(
    process: &MemoryProcess,
    message: &Value,
    asked: &Mutex<Vec<(String, Value)>>,
    answer: impl Fn(&str, &Value) -> Value,
) {
    let params = &message["params"];
    // An answer to the server has no method, a notification no id.
    let Some(method) = message["method"].as_str() else {
        return;
    };
    asked
        .lock()
        .unwrap()
        .push((method.to_owned(), params.clone()));
    let Some(id) = message.get("id") else {
        return;
    };
    let body = json!({"jsonrpc": "2.0", "id": id, "result": answer(method, params)}).to_string();
    process.write(format!("Content-Length: {}\r\n\r\n{body}", body.len()));
}

/// Takes the whole messages from what was read.
pub(crate) fn messages(unread: &mut Vec<u8>) -> Vec<Value> {
    let mut messages = Vec::new();
    while let Some(end) = unread.windows(4).position(|window| window == b"\r\n\r\n") {
        let header = std::str::from_utf8(&unread[..end]).unwrap();
        let length = header.strip_prefix("Content-Length: ").expect("only it");
        let (start, length) = (end + 4, length.parse::<usize>().unwrap());
        if unread.len() < start + length {
            break;
        }
        messages.push(serde_json::from_slice(&unread[start..start + length]).expect("JSON"));
        unread.drain(..start + length);
    }
    messages
}

/// The URI of [`SHAPES`] as the client writes it.
const URI: &str = "file:///project/src/%D1%84%D0%B8%D0%B3%D1%83%D1%80%D1%8B.ts";

fn span(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

fn place(line: u32, start: u32, end: u32) -> Value {
    json!({"uri": URI, "range": span(line, start, end)})
}

/// `Small src/фигуры.ts 2:6`.
fn described(item: &HierarchyItem) -> String {
    let start = item.location.range.start;
    format!(
        "{} {} {}:{}",
        item.name, item.location.path, start.line, start.character
    )
}

fn all(items: &[HierarchyItem]) -> Vec<String> {
    items.iter().map(described).collect()
}

/// TypeScript 7: it knows the symbols, the definitions and the implementations at any depth, and no tree of types.
fn typescript(method: &str, params: &Value) -> Value {
    let (shape, circle, small) = (place(0, 10, 15), place(1, 6, 12), place(2, 6, 11));
    let at = &params["position"];
    let at = (at["line"].as_u64(), at["character"].as_u64());
    match method {
        "textDocument/documentSymbol" => {
            let symbol = |name: &str,
                          kind: u32,
                          lines: (u32, u32),
                          name_at: Value,
                          children: Value| {
                json!({"name": name, "kind": kind, "selectionRange": name_at, "children": children, "range": {
                    "start": {"line": lines.0, "character": 0}, "end": {"line": lines.1, "character": 1},
                }})
            };
            let constructor = symbol("constructor", 9, (3, 3), span(3, 2, 13), json!([]));
            json!([
                symbol("Shape", 11, (0, 0), span(0, 10, 15), json!([])),
                symbol("Circle", 5, (1, 1), span(1, 6, 12), json!([])),
                symbol("Small", 5, (2, 4), span(2, 6, 11), json!([constructor])),
                symbol("area", 12, (5, 5), span(5, 9, 13), json!([])),
                symbol("all", 12, (6, 6), span(6, 9, 12), json!([])),
            ])
        }
        "textDocument/definition" => match at {
            (Some(1), Some(24)) => json!([shape]),
            (Some(2), Some(20)) => json!([circle]),
            // From `new Small()` to the constructor.
            (Some(6), Some(30)) => json!([place(3, 2, 13)]),
            (Some(6), Some(18)) => json!([place(5, 9, 13)]),
            _ => Value::Null,
        },
        "textDocument/implementation" => match at.0 {
            Some(0) => json!([circle, small]),
            Some(1) => json!([circle, small]),
            Some(2) => json!([small]),
            _ => Value::Null,
        },
        _ => Value::Null,
    }
}

/// N28: TypeScript 7 has no tree of types, so the client finds what is directly above and below. A place of `new Name()`
/// is of the class though the server leads to its constructor; at a function there is no type.
#[test]
fn api_n28_the_types_directly_above_and_below_a_class() {
    let (played, document) = Played::typescript(typescript);
    let (provider, start) = played.start(&document, Position::new(6, 30), Hierarchy::Types);
    assert_eq!(all(&start), ["Small src/фигуры.ts 2:6"]);
    assert_eq!(start[0].kind, SymbolKind::Class);
    let name = Range::new(Position::new(2, 6), Position::new(2, 11));
    assert_eq!(start[0].location.range, name);

    let (above, below) = (TypeDirection::Supertypes, TypeDirection::Subtypes);
    let circle = played.types(&provider, &start[0], above);
    assert_eq!(all(&circle), ["Circle src/фигуры.ts 1:6"]);
    let shape = played.types(&provider, &circle[0], above);
    assert_eq!(all(&shape), ["Shape src/фигуры.ts 0:10"]);
    assert_eq!(shape[0].kind, SymbolKind::Interface);
    assert!(played.types(&provider, &shape[0], above).is_empty());

    // The server says every class under `Shape`; `Small` is under `Circle`.
    let under = played.types(&provider, &shape[0], below);
    assert_eq!(all(&under), ["Circle src/фигуры.ts 1:6"]);
    let under = played.types(&provider, &under[0], below);
    assert_eq!(all(&under), ["Small src/фигуры.ts 2:6"]);
    assert!(played.types(&provider, &under[0], below).is_empty());

    let (_, start) = played.start(&document, Position::new(6, 18), Hierarchy::Types);
    assert!(start.is_empty(), "{start:?}");
}

fn function(name: &str, line: u32, more: Value) -> Value {
    json!({
        "name": name, "kind": 12, "uri": URI, "data": more, "detail": "",
        "range": span(line, 0, 18), "selectionRange": span(line, 9, 13),
    })
}

/// A server with trees of calls and of types.
fn with_trees(method: &str, params: &Value) -> Value {
    match method {
        "textDocument/prepareCallHierarchy" => json!([function("area", 5, json!({"id": 7}))]),
        "callHierarchy/incomingCalls" => json!([
            {"from": function("all", 6, Value::Null), "fromRanges": [span(6, 17, 21), span(6, 25, 28)]},
            // A place that is no file of the disk.
            {"from": {"name": "virtual", "kind": 12, "uri": "zip:/a.ts", "selectionRange": span(0, 0, 1)}, "fromRanges": []},
        ]),
        "callHierarchy/outgoingCalls" => {
            json!([{"to": function("deeper", 0, Value::Null), "fromRanges": [span(5, 15, 16)]}])
        }
        "textDocument/prepareTypeHierarchy" => json!([function("Of the server", 1, json!("data"))]),
        "typeHierarchy/supertypes" => json!([function("Above", 0, params["item"]["data"].clone())]),
        "typeHierarchy/subtypes" => json!([function("Below", 2, Value::Null)]),
        _ => Value::Null,
    }
}

/// N28: the calls are the ones of the server, which gets its item back as it was.
#[test]
fn api_n28_the_calls_of_a_function() {
    let (played, document) = Played::typescript(with_trees);
    let (provider, start) = played.start(&document, Position::new(5, 10), Hierarchy::Calls);
    assert_eq!(all(&start), ["area src/фигуры.ts 5:9"]);
    assert_eq!(start[0].kind, SymbolKind::Function);
    assert_eq!(start[0].detail, None, "an empty one says nothing");
    let prepared = played.asked("textDocument/prepareCallHierarchy");
    assert_eq!(prepared[0]["position"], json!({"line": 5, "character": 10}));

    let level = |direction| {
        let calls = &played.host.calls;
        let level = calls.hierarchy_calls(&provider, &start[0].data, direction);
        wait(level.unwrap()).unwrap()
    };
    let callers = level(CallDirection::Incoming);
    assert_eq!(callers.len(), 1, "{callers:?}");
    assert_eq!(described(&callers[0].item), "all src/фигуры.ts 6:9");
    let starts: Vec<_> = callers[0].places.iter().map(|place| place.start).collect();
    assert_eq!(starts, [Position::new(6, 17), Position::new(6, 25)]);
    let called = level(CallDirection::Outgoing);
    assert_eq!(described(&called[0].item), "deeper src/фигуры.ts 0:9");
    assert_eq!(called[0].places[0].start, Position::new(5, 15));
    for method in ["callHierarchy/incomingCalls", "callHierarchy/outgoingCalls"] {
        let item = &played.asked(method)[0]["item"];
        assert_eq!(*item, function("area", 5, json!({"id": 7})));
    }
}

/// L12: an agent asks about a file that no editor has: the server gets its text for the question and forgets it after the
/// answer; a file that is open is not given again.
#[test]
fn l12_a_question_about_a_file_that_is_not_open() {
    fn script(method: &str, _params: &Value) -> Value {
        match method {
            "textDocument/definition" => json!([{"uri": URI, "range": span(1, 6, 12)}]),
            _ => Value::Null,
        }
    }
    let (played, open) = Played::typescript(script);
    let closed = "src/closed.ts";
    played.host.documents.add_file(closed, "new Circle();\n");
    let ask = |document: &Document| {
        let place = Position::new(0, 4);
        let calls = &played.host.calls;
        let found = calls.locate(document, place, Target::Declaration).unwrap();
        wait(found).unwrap().unwrap().value
    };
    let opened = |path: &str| {
        let opened = played.asked("textDocument/didOpen").into_iter();
        let texts = opened.map(|params| params["textDocument"].clone());
        let of = texts.filter(|text| text["uri"].as_str().unwrap().ends_with(path));
        of.collect::<Vec<Value>>()
    };
    let document = Document {
        path: closed.into(),
        version: 0,
        ..open.clone()
    };
    for times in 1..=2 {
        assert_eq!(ask(&document)[0].path, SHAPES);
        let given = opened("closed.ts");
        assert_eq!(given.len(), times, "again for each question");
        assert_eq!(given[0]["text"], "new Circle();\n");
        eventually(|| played.asked("textDocument/didClose").len() == times);
    }
    ask(&open);
    assert_eq!(played.asked("textDocument/didOpen").len(), 3);
    let missing = Document {
        path: "src/missing.ts".into(),
        ..document
    };
    let calls = &played.host.calls;
    let found = calls.locate(&missing, Position::new(0, 0), Target::Declaration);
    assert!(wait(found.unwrap()).is_err());
}

/// N28: a server that a plugin describes is asked for the trees it says it has, and for no others.
#[test]
fn api_n28_a_described_server_says_its_types() {
    let (played, document) = Played::described(json!({"typeHierarchyProvider": true}), with_trees);
    let at = Position::new(1, 7);
    let (provider, start) = played.start(&document, at, Hierarchy::Types);
    assert_eq!(all(&start), ["Of the server src/фигуры.ts 1:9"]);
    let above = played.types(&provider, &start[0], TypeDirection::Supertypes);
    assert_eq!(all(&above), ["Above src/фигуры.ts 0:9"]);
    let asked = &played.asked("typeHierarchy/supertypes")[0]["item"]["data"];
    assert_eq!(*asked, json!("data"));
    let below = played.types(&provider, &start[0], TypeDirection::Subtypes);
    assert_eq!(all(&below), ["Below src/фигуры.ts 2:9"]);

    let (_, start) = played.start(&document, at, Hierarchy::Calls);
    assert!(start.is_empty(), "{start:?}");
    assert!(played.asked("textDocument/prepareCallHierarchy").is_empty());
}

/// PL-11, L2: a server that the person left out of a language has no process for its files and is asked by nobody; the status
/// bar says so while one of them is open. The other language is its own as before.
#[test]
fn pl11_l2_a_server_that_is_left_out_is_not_asked() {
    let host = host();
    host.trust.set(true);
    host.processes.add_program("shapes-server");
    let of_its_own = "src/shapes.json";
    host.documents.add_file(OF_ANOTHER, TEXT);
    host.documents.add_file(of_its_own, "{}");
    let served = |host: &TestHost| {
        let all = host.registry.all::<LanguageProvider>().into_iter();
        let served = all.map(|provider| provider.value.languages.clone());
        served.collect::<Vec<_>>()
    };
    let register = |host: &TestHost, left_out: &[&str]| {
        let described = of_a_plugin(&["css", "json"], left_out);
        let plugin = lsp::described(host.host(), described).unwrap();
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    };
    let shown = || {
        let items = host.services.status_items.items("en").into_iter();
        items.map(|item| item.text).collect::<Vec<_>>()
    };
    host.documents.open(OF_ANOTHER);
    register(&host, &["css"]);
    assert_eq!(served(&host), [["json"]]);
    eventually(|| shown() == ["Shapes: not used"]);
    host.documents.close(OF_ANOTHER);
    eventually(|| shown().is_empty());
    host.documents.open(OF_ANOTHER);
    eventually(|| shown() == ["Shapes: not used"]);
    assert!(host.processes.started().is_empty());
    host.documents.open(of_its_own);
    eventually(|| host.processes.started().len() == 1);

    // Left out of everything it is a provider of nothing, not of every language.
    let host = self::host();
    register(&host, &["css", "json"]);
    assert!(served(&host).is_empty());
}

/// N30: the server is asked for the lines, up to the end of the text and no further, and a hint of another line is left out.
#[test]
fn api_n30_the_hints_are_of_the_lines_that_were_asked_for() {
    let (played, document) = Played::typescript(|method, _| match method {
        "textDocument/inlayHint" => json!([
            {"position": {"line": 5, "character": 15}, "label": ": void", "kind": 1},
            {"position": {"line": 2, "character": 0}, "label": "above", "kind": 2},
        ]),
        _ => Value::Null,
    });
    let lines = Range::new(Position::new(5, 0), Position::new(99, 0));
    let hints = played.host.calls.inlay_hints(&document, lines).unwrap();
    let hints = wait(hints).unwrap().expect("a provider").value;
    let labels: Vec<_> = hints.iter().map(|hint| hint.label.as_str()).collect();
    assert_eq!(labels, [": void"]);
    let asked = &played.asked("textDocument/inlayHint")[0]["range"];
    let expected =
        json!({"start": {"line": 5, "character": 0}, "end": {"line": 7, "character": 0}});
    assert_eq!(*asked, expected);
}

/// E16, E21: the uses of a name with their kinds; the text of a snippet without its marks, and its places.
#[test]
fn api_e16_e21_the_uses_of_a_name_and_the_places_of_a_snippet() {
    let (played, document) = Played::typescript(|method, _| match method {
        "textDocument/documentHighlight" => {
            json!([{"range": span(5, 9, 13), "kind": 3}, {"range": span(6, 17, 21), "kind": 2}])
        }
        "textDocument/completion" => json!([
            {"label": "forEach", "insertText": "forEach(${1:item})$0", "insertTextFormat": 2},
        ]),
        _ => Value::Null,
    });
    let calls = &played.host.calls;
    let at = Position::new(5, 10);
    let uses = wait(calls.highlights(&document, at).unwrap()).unwrap();
    let uses = uses.expect("a provider").value;
    let starts: Vec<_> = uses.iter().map(|one| one.range.start).collect();
    assert_eq!(starts, [Position::new(5, 9), Position::new(6, 17)]);

    let answer = wait(calls.complete(&document, at, None).unwrap()).unwrap();
    let answer = answer.expect("a provider");
    let item = &answer.value.items[0];
    let stops = calls.tab_stops(&answer.provider, &document, &item.data);
    let stops = wait(stops.unwrap()).unwrap();
    let places: Vec<_> = stops
        .iter()
        .map(|stop| (stop.number, stop.place.start, stop.place.end))
        .collect();
    assert_eq!(places, [(1, 8, 12), (0, 13, 13)]);
}

/// N14: an action says what it changes before it is chosen, also when the server tells its edits only when it is asked for
/// them. One with a command says nothing, since its edits come only when it runs, and it does not run.
#[test]
fn api_n14_an_action_says_its_edits_and_does_nothing() {
    fn edit(text: &str) -> Value {
        json!({"changes": {URI: [{"range": span(0, 0, 9), "newText": text}]}})
    }
    let (played, document) = Played::typescript(|method, params| match method {
        "textDocument/codeAction" => {
            let command = json!({"title": "Run", "command": "server.run", "arguments": []});
            json!([
                {"title": "Known", "edit": edit("known")},
                {"title": "Told later", "data": 7},
                {"title": "Command", "command": command},
                {"title": "Both", "edit": edit("both"), "command": command},
            ])
        }
        "codeAction/resolve" => {
            assert_eq!(params["data"], 7, "only the one without edits");
            json!({"title": "Told later", "data": 7, "edit": edit("later")})
        }
        _ => Value::Null,
    });
    let calls = &played.host.calls;
    let line = Range::new(Position::new(0, 0), Position::new(0, 9));
    let actions = wait(calls.code_actions(&document, line, None).unwrap()).unwrap();
    assert_eq!(actions.len(), 4);
    let previews = actions.iter().map(|action| {
        let preview = calls.preview_code_action(&action.provider, &document, &action.value.data);
        let edits = wait(preview.unwrap()).unwrap()?;
        assert_eq!(edits[0].path, SHAPES);
        Some(edits[0].edits[0].new_text.clone())
    });
    let expected = [
        Some("known".to_owned()),
        Some("later".to_owned()),
        None,
        None,
    ];
    assert_eq!(previews.collect::<Vec<_>>(), expected);
    assert!(played.asked("workspace/executeCommand").is_empty());
    let text = played.host.documents.text(SHAPES.into());
    assert_eq!(text.expect("it is open").text, TEXT);
}

/// Opened by the test: until then the server does not answer a search for `slow`.
static GATE: AtomicBool = AtomicBool::new(false);

/// The symbols of the project, of a package and of the language, whatever was asked.
fn with_libraries(method: &str, params: &Value) -> Value {
    if method != "workspace/symbol" {
        return Value::Null;
    }
    let since = std::time::Instant::now();
    while params["query"] == "slow"
        && !GATE.load(Ordering::SeqCst)
        && since.elapsed() < Duration::from_secs(20)
    {
        thread::sleep(Duration::from_millis(1));
    }
    let symbol = |name: &str, uri: &str| {
        let location = json!({"uri": uri, "range": span(0, 0, 1)});
        json!({"name": name, "kind": 5, "location": location})
    };
    json!([
        symbol("Shape", URI),
        symbol(
            "ShapeOfPackage",
            "file:///project/node_modules/shapes/index.d.ts"
        ),
        symbol("ShapeOfLanguage", "file:///opt/typescript/lib.dom.d.ts"),
    ])
}

/// The names and the paths that a search for symbols finds.
fn symbols(run: SearchRun) -> Vec<(String, String)> {
    let all = async move {
        let mut run = run;
        let mut found = Vec::new();
        while let Some(update) = run.next().await {
            match update {
                SearchUpdate::Results { results, .. } => found.extend(results),
                SearchUpdate::Ended { result, .. } => result.unwrap(),
            }
        }
        found
    };
    let found = wait(all).into_iter();
    let found = found.map(|result| match result.target {
        SearchTarget::Location(location) => (result.label, location.path),
        other => panic!("{other:?}"),
    });
    found.collect()
}

/// N34, NV-59: with the directory of the libraries in the question the server is told to look in them too, and what it
/// gives of the project again is left out; the next search of the project has the setting back. One search waits for
/// another: the server takes the setting when it answers.
#[test]
fn n34_nv59_the_symbols_of_the_libraries() {
    let (played, _document) = Played::typescript(with_libraries);
    let start = |text: &str, directory: Option<&str>, limit: u32| {
        let options = SearchOptions {
            directory: directory.map(str::to_owned),
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        let search = &played.host.services.search;
        let run = search.start(SearchKind::Symbols, text, limit, &options);
        run.unwrap()
    };
    // What the server was told of the libraries, one word for each time.
    let told = || {
        let told = played.asked("workspace/didChangeConfiguration");
        let told = told.iter().map(|params| {
            let of = |section: &str| {
                params["settings"][section]["workspaceSymbols"]["excludeLibrarySymbols"].as_bool()
            };
            let all = ["js/ts", "typescript", "javascript"].map(of);
            assert!(all.iter().all(|one| *one == all[0]), "{all:?}");
            all[0].unwrap()
        });
        told.collect::<Vec<bool>>()
    };
    let pair = |name: &str, path: &str| (name.to_owned(), path.to_owned());
    let of_libraries = [
        pair("ShapeOfPackage", "node_modules/shapes/index.d.ts"),
        pair("ShapeOfLanguage", "/opt/typescript/lib.dom.d.ts"),
    ];
    let libraries = Some("node_modules");
    assert_eq!(symbols(start("shape", None, 1)), [pair("Shape", SHAPES)]);
    assert!(told().iter().all(|excludes| *excludes), "{:?}", told());
    let before = told().len();
    assert_eq!(symbols(start("shape", libraries, 50)), of_libraries);
    assert_eq!(symbols(start("shape", libraries, 1)), of_libraries[..1]);
    assert_eq!(told()[before..], [false], "once");
    assert_eq!(symbols(start("shape", None, 50)).len(), 3);
    assert_eq!(told()[before..], [false, true]);

    // The second search asks nothing and changes nothing until the first one has its answer.
    let slow = start("slow", None, 50);
    eventually(|| played.asked("workspace/symbol").len() == 5);
    let quick = start("quick", libraries, 50);
    thread::sleep(Duration::from_millis(150));
    let unread = played.host.processes.started().last().unwrap().read_input();
    let unread = String::from_utf8_lossy(&unread);
    let is_early = ["didChangeConfiguration", "workspace/symbol"].map(|of| unread.contains(of));
    assert_eq!(is_early, [false, false], "{unread}");
    GATE.store(true, Ordering::SeqCst);
    assert_eq!(symbols(slow).len(), 3);
    assert_eq!(symbols(quick), of_libraries);
    assert_eq!(told()[before..], [false, true, false]);
}

/// Types with members, for [`with_members`].
const MEMBERS: &str = "\
interface Shape {
  area(): number;
  title: string;
  size: number;
}
abstract class Base implements Shape {
  title = \"base\";
  protected draw(a: string): void;
  protected draw(a: unknown) {}
  private secret() { class Inner { one = 1 } }
  static make() {}
  abstract area(): number;
}
class Circle extends Base {
  area() { return 1; }
}
";

fn with_members(method: &str, params: &Value) -> Value {
    let symbol = |name: &str, kind: u32, first: u32, last: u32, children: Value| {
        let line = MEMBERS.lines().nth(first as usize).unwrap();
        let (at, blanks) = (
            line.find(name).unwrap(),
            line.len() - line.trim_start().len(),
        );
        let end = MEMBERS.lines().nth(last as usize).unwrap().len();
        json!({
            "name": name, "kind": kind, "children": children,
            "selectionRange": span(first, at as u32, (at + name.len()) as u32),
            "range": {"start": {"line": first, "character": blanks}, "end": {"line": last, "character": end}},
        })
    };
    let method_at = |name: &str, line: u32| symbol(name, 6, line, line, json!([]));
    let property_at = |name: &str, line: u32| symbol(name, 7, line, line, json!([]));
    let line = params["position"]["line"].as_u64();
    match method {
        "textDocument/documentSymbol" => {
            let inner = symbol("Inner", 5, 9, 9, json!([property_at("one", 9)]));
            let of_shape = [
                method_at("area", 1),
                property_at("title", 2),
                property_at("size", 3),
            ];
            let of_base = [
                property_at("title", 6),
                method_at("draw", 7),
                method_at("draw", 8),
                symbol("secret", 6, 9, 9, json!([inner])),
                method_at("make", 10),
                method_at("area", 11),
            ];
            json!([
                symbol("Shape", 11, 0, 4, json!(of_shape)),
                symbol("Base", 5, 5, 12, json!(of_base)),
                symbol("Circle", 5, 13, 15, json!([method_at("area", 14)])),
            ])
        }
        // The names after `implements`, after `extends` and the one of the class itself.
        "textDocument/definition" => match (line, params["position"]["character"].as_u64()) {
            (Some(5), Some(31)) => json!([place(0, 10, 15)]),
            (Some(13), Some(21)) => json!([place(5, 15, 19)]),
            (Some(13), Some(6)) => json!([place(13, 6, 12)]),
            _ => Value::Null,
        },
        _ => Value::Null,
    }
}

/// `Base.draw 8`.
fn of(member: &Member) -> String {
    let line = member.location.range.start.line;
    format!("{}.{} {line}", member.of_type, member.name)
}

/// N37: the members of the types of a document, and the ones a class has from above: the nearest declaration of each, the
/// last of its signatures, no private one.
#[test]
fn api2_n37_the_members_of_a_class_and_the_inherited_ones() {
    let (played, document) = Played::typescript_of(MEMBERS, json!({}), with_members);
    let calls = &played.host.calls;
    let members = wait(calls.members(&document).unwrap()).unwrap();
    let members = members.expect("a provider").value;
    let expected = [
        "Shape.area 1",
        "Shape.title 2",
        "Shape.size 3",
        "Base.title 6",
        "Base.draw 7",
        "Base.draw 8",
        "Base.secret 9",
        "Inner.one 9",
        "Base.make 10",
        "Base.area 11",
        "Circle.area 14",
    ];
    assert_eq!(members.iter().map(of).collect::<Vec<_>>(), expected);
    assert_eq!(members[5].visibility, Visibility::Protected);
    assert_eq!(members[5].signature, "protected draw(a: unknown)");
    assert_eq!(members[5].location.path, SHAPES);

    let inherited = |line, character| {
        let place = Position::new(line, character);
        let found = calls.inherited_members(&document, place).unwrap();
        let found = wait(found).unwrap().map(|answer| answer.value);
        let found = found.unwrap_or_default();
        found.iter().map(of).collect::<Vec<_>>()
    };
    let of_circle = [
        "Base.title 6",
        "Base.draw 8",
        "Base.make 10",
        "Shape.size 3",
    ];
    assert_eq!(inherited(13, 8), of_circle);
    assert_eq!(inherited(5, 15), ["Shape.size 3"]);
    assert!(inherited(14, 3).is_empty(), "a method has none");
}

/// N28, NV-40: a type of a tree says what it does with a method.
#[test]
fn api2_n28_a_type_of_a_tree_says_what_it_does_with_a_method() {
    let (played, document) = Played::typescript_of(MEMBERS, json!({}), with_members);
    let (provider, circle) = played.start(&document, Position::new(13, 6), Hierarchy::Types);
    let base = played.types(&provider, &circle[0], TypeDirection::Supertypes);
    let said = |item: &HierarchyItem, name: &str| {
        let calls = &played.host.calls;
        let method = calls.hierarchy_method(&provider, &item.data, name).unwrap();
        let method = wait(method).unwrap();
        let line = method.location.map(|location| location.range.start.line);
        (line, method.has_body, method.is_concrete)
    };
    assert_eq!(said(&circle[0], "area"), (Some(14), true, true));
    assert_eq!(said(&circle[0], "draw"), (None, false, true));
    assert_eq!(said(&base[0], "area"), (Some(11), false, false));
    assert_eq!(said(&base[0], "draw"), (Some(8), true, false));
}

/// N26: the code behind a name is asked of a server that says it knows it, and of no other.
#[test]
fn api2_n26_the_code_behind_a_name() {
    let script: Script = |method, _| match method {
        "custom/textDocument/sourceDefinition" => {
            let uri = "file:///project/node_modules/shapes/src/index.js";
            let link = json!({
                "targetUri": uri, "targetRange": span(3, 0, 40), "targetSelectionRange": span(3, 16, 20),
            });
            json!([link])
        }
        _ => Value::Null,
    };
    let at = Position::new(6, 18);
    let knows = json!({"experimental": {"customSourceDefinitionProvider": true}});
    let (played, document) = Played::typescript_of(TEXT, knows, script);
    let found = wait(played.host.calls.sources(&document, at).unwrap()).unwrap();
    let found = found.expect("a provider").value;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, "node_modules/shapes/src/index.js");
    assert_eq!(found[0].range.start, Position::new(3, 16));
    let asked = &played.asked("custom/textDocument/sourceDefinition")[0];
    assert_eq!(asked["position"], json!({"line": 6, "character": 18}));

    let (played, document) = Played::typescript(script);
    let found = wait(played.host.calls.sources(&document, at).unwrap()).unwrap();
    assert!(found.is_none(), "{found:?}");
    assert!(
        played
            .asked("custom/textDocument/sourceDefinition")
            .is_empty()
    );
}

/// N30: the names of parameters come for every argument, and the kind says which of them says nothing itself.
#[test]
fn api2_n30_a_hint_says_what_kind_of_an_argument_it_is_for() {
    let text = "send(user, 1);\nenum Size { Small }\n";
    let (played, document) = Played::typescript_of(text, json!({}), |method, _| match method {
        "textDocument/inlayHint" => json!([
            {"position": {"line": 0, "character": 5}, "label": "to:", "kind": 2},
            {"position": {"line": 0, "character": 11}, "label": "times:", "kind": 2},
            {"position": {"line": 1, "character": 17}, "label": "= 0"},
        ]),
        _ => Value::Null,
    });
    let lines = Range::new(Position::new(0, 0), Position::new(9, 0));
    let hints = played.host.calls.inlay_hints(&document, lines).unwrap();
    let hints = wait(hints).unwrap().expect("a provider").value;
    let kinds: Vec<_> = hints.iter().map(|hint| hint.kind).collect();
    let expected = [
        InlayHintKind::ParameterOfExpression,
        InlayHintKind::Parameter,
        InlayHintKind::EnumValue,
    ];
    assert_eq!(kinds, expected);
    let told = played.asked("workspace/didChangeConfiguration");
    let wanted = &told.last().expect("the settings")["settings"]["typescript"]["inlayHints"];
    assert_eq!(wanted["parameterNames"]["enabled"], "all");
    assert_eq!(wanted["enumMemberValues"]["enabled"], true);
}
