//! The scenarios of stage 2 from end to end: a plugin that sees nothing but the API, the core and services
//! without a window (`docs/decisions/0021`, the section about sequences).
//!
//! On the executor of GPUI: its order of tasks is random, so every scenario runs with several seeds.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::TestAppContext;
use webcyclone_core::{
    Calls, ExtensionPoint, Limits, Registry, SearchRun, SearchUpdate, TrustLevel,
    api::{
        Plugin,
        commands::Command,
        diagnostics::Severity,
        documents::{Document, DocumentEdits, Documents as _},
        errors::ApiError,
        languages::{Location, Target},
        manifest::Manifest,
        positions,
        processes::{ProcessCommand, Processes as _},
        search::{Search as _, SearchKind, SearchOptions, SearchTarget},
        status_bar::StatusLevel,
        text::{Position, Range, Span, TextEdit},
        tool_windows::{ToolWindowEvent, TreeNode},
    },
    testing::{MemoryProcess, TestHost},
};

use crate::{gpui_runtime::GpuiRuntime, language};

const SERVER: &str = "node_modules/mini/server";
const MAIN: &str = "src/главная.ts";
const OTHER: &str = "src/other.ts";

/// Cyrillic and an emoji before everything that is looked for: no two units of positions agree.
const MAIN_TEXT: &str = "const 👋 = '👩‍👩‍👧'; let user = 1;\nuser.\n";
/// The line breaks of three systems.
const OTHER_TEXT: &str = "// 🎉 праздник\r\nuse(user);\rй user\n";

struct Contract {
    host: TestHost,
    server: Option<Server>,
}

impl Contract {
    /// A project with two files and, unless it says otherwise, with a server.
    fn new(cx: &mut TestAppContext) -> Self {
        let contract = Self::without_server(cx);
        contract.host.documents.add_file(SERVER, "");
        contract.host.processes.add_program(SERVER);
        contract
    }

    fn without_server(cx: &mut TestAppContext) -> Self {
        let host = TestHost::new(Arc::new(GpuiRuntime(cx.executor())));
        Self::with_host(host)
    }

    fn with_host(host: TestHost) -> Self {
        host.documents.add_file(MAIN, MAIN_TEXT);
        host.documents.add_file(OTHER, OTHER_TEXT);
        host.documents.add_file("README.md", "user\n");
        host.register(language::plugin);
        Self { host, server: None }
    }

    /// Opens the main file in a trusted project; the server says hello.
    fn started(cx: &mut TestAppContext) -> Self {
        let mut contract = Self::new(cx);
        contract.host.trust.set(true);
        contract.host.documents.open(MAIN);
        contract.hello(cx);
        contract
    }

    fn hello(&mut self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        let started = self.host.processes.started();
        let server = Server(started.into_iter().last().expect("a process"));
        assert_eq!(server.heard(), ["hello"]);
        server.say("hello 7.0.2\n");
        cx.run_until_parked();
        self.server = Some(server);
    }

    fn server(&self) -> &Server {
        self.server.as_ref().expect("the server runs")
    }

    fn document(&self, path: &str) -> Document {
        let open = self.host.documents.open_documents().into_iter();
        let document = open.into_iter().find(|document| document.path == path);
        document.expect("the document is open")
    }

    fn text(&self, path: &str) -> String {
        let text = self.host.documents.text(path.into());
        text.expect("the document is open").text
    }

    /// What a call made of it, which must have ended.
    fn result<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
        cx: &mut TestAppContext,
    ) -> T {
        let result = Arc::new(Mutex::new(None));
        let sent = result.clone();
        let task = cx.executor().spawn(async move {
            *sent.lock().unwrap() = Some(future.await);
        });
        cx.run_until_parked();
        drop(task);
        let result = result.lock().unwrap().take();
        result.expect("the call ended")
    }

    fn run(&self, command: &str, cx: &mut TestAppContext) -> Result<(), ApiError> {
        let call = self.host.calls.run_command(command, Vec::new()).unwrap();
        self.result(call, cx)
    }

    fn apply(&self, edits: Vec<DocumentEdits>, cx: &mut TestAppContext) -> Result<(), ApiError> {
        let documents = self.host.documents.clone();
        self.result(async move { documents.apply(edits).await }, cx)
    }

    fn status(&self) -> Vec<(String, StatusLevel)> {
        let items = self.host.services.status_items.items("en").into_iter();
        items.map(|item| (item.text, item.level)).collect()
    }

    fn stats(&self) -> (u64, Option<ApiError>) {
        let stats = self.host.registry.stats("mini").unwrap();
        (stats.errors, stats.last_error)
    }
}

/// The other side of the conversation.
struct Server(MemoryProcess);

impl Server {
    /// The lines since the last time.
    fn heard(&self) -> Vec<String> {
        let input = String::from_utf8(self.0.read_input()).unwrap();
        input.lines().map(str::to_owned).collect()
    }

    fn say(&self, text: &str) {
        self.0.write(text);
    }
}

fn options() -> SearchOptions {
    SearchOptions {
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    }
}

fn index(lines: &[String], start: &str) -> usize {
    let mut found = lines.iter().enumerate();
    let found = found.find(|(_, line)| line.starts_with(start));
    let (index, _) = found.unwrap_or_else(|| panic!("no `{start}` in {lines:?}"));
    index
}

/// Sequence 1: the user types on while the server thinks.
#[gpui_kit::test(iterations = 20)]
fn nav2_a_completion_whose_question_is_outdated_is_cancelled(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let TestHost {
        documents, calls, ..
    } = &contract.host;
    let length = positions::utf16_len(MAIN_TEXT);
    assert_eq!(contract.server().heard(), [format!("open {MAIN} {length}")]);

    let document = documents.type_after(MAIN, "user.", "n");
    let caret = documents.after(MAIN, "user.n");
    let first = calls.complete(&document, caret, None).unwrap();
    cx.run_until_parked();
    assert_eq!(
        contract.server().heard(),
        [
            format!("change {MAIN} 1:5-1:5 n"),
            format!("complete {MAIN} 1:6 1")
        ],
        "the change, then the question about it, in the units of the server"
    );

    // The next key: the old question is taken back before its answer comes.
    let document = documents.type_after(MAIN, "user.n", "a");
    drop(first);
    let caret = documents.after(MAIN, "user.na");
    let second = calls.complete(&document, caret, None).unwrap();
    cx.run_until_parked();
    let heard = contract.server().heard();
    assert_eq!(heard.len(), 3, "{heard:?}");
    index(&heard, "cancel 1");
    let change = index(&heard, &format!("change {MAIN} 1:6-1:6 a"));
    assert!(change < index(&heard, &format!("complete {MAIN} 1:7 2")));

    // The answer to the old question reaches nobody; the one to the new one comes in two parts, with a
    // character in the middle.
    contract.server().say("1 outdated\n");
    let (one, two) = "2 имя nation\n".as_bytes().split_at(5);
    contract.server().0.write(one);
    cx.run_until_parked();
    contract.server().0.write(two);
    let answer = contract.result(second, cx).unwrap().unwrap();
    assert_eq!(answer.provider, "mini.typescript");
    let labels = answer.value.items.iter().map(|item| item.label.as_str());
    assert_eq!(labels.collect::<Vec<_>>(), ["имя", "nation"]);

    // The user takes an item: what it imports is asked for now.
    let item = &answer.value.items[1];
    let details = calls.resolve_completion(&answer.provider, &document, &item.data);
    let details = contract.result(details.unwrap(), cx).unwrap();
    assert_eq!(details.documentation.as_deref(), Some("`import nation`"));
    let word = Range::new(documents.after(MAIN, "user."), caret);
    let mut edits = details.additional_edits;
    edits.push(TextEdit::new(word, item.label.clone()));
    let edits = DocumentEdits {
        path: MAIN.into(),
        version: Some(document.version),
        edits,
    };
    contract.apply(vec![edits], cx).unwrap();
    let expected = format!("import nation;\n{}", MAIN_TEXT.replace("r.", "r.nation"));
    assert_eq!(contract.text(MAIN), expected);
    let heard = contract.server().heard();
    assert_eq!(
        heard,
        [
            format!("change {MAIN} 1:5-1:7 nation"),
            format!("change {MAIN} 0:0-0:0 import nation;\\n"),
        ],
        "the edits of one change are in an order in which they can be made one after another"
    );

    // A cancelled question is no error of the plugin.
    assert_eq!(contract.stats(), (0, None));
}

/// Typing while the plugin is slow: the events are joined, the question still comes after them.
#[gpui_kit::test(iterations = 20)]
fn ar4_fast_typing_costs_the_server_one_message_and_loses_nothing(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let documents = &contract.host.documents;
    contract.server().heard();
    let mut copy = contract.text(MAIN);
    let mut typed = String::from("user.");
    for _ in 0..50 {
        documents.type_after(MAIN, &typed, "й");
        typed.push('й');
    }
    let document = contract.document(MAIN);
    let request = contract
        .host
        .calls
        .complete(&document, documents.after(MAIN, &typed), None);
    cx.run_until_parked();
    let heard = contract.server().heard();
    let question = index(&heard, "complete");
    assert_eq!(question, heard.len() - 1);
    assert_eq!(heard[question], format!("complete {MAIN} 1:55 1"));
    // The server has the text of the editor.
    for line in &heard[..question] {
        let at = copy.find("user.").unwrap() + "user.".len();
        let typed = copy[at..].find('\n').unwrap();
        let column = 5 + typed / "й".len();
        assert_eq!(*line, format!("change {MAIN} 1:{column}-1:{column} й"));
        copy.insert(at + typed, 'й');
    }
    assert_eq!(copy, contract.text(MAIN));
    drop(request);
}

/// Sequence 2: one file is open and changed, the other one is on the disk with other line breaks.
#[gpui_kit::test(iterations = 5)]
fn nav4_a_name_is_changed_in_two_files_at_once(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let TestHost {
        documents, calls, ..
    } = &contract.host;
    let document = documents.type_after(MAIN, "user.", "имя");
    let caret = documents.after(MAIN, "let us");
    cx.run_until_parked();
    contract.server().heard();

    let target = calls.prepare_rename(&document, caret).unwrap();
    let target = contract.result(target, cx).unwrap().unwrap();
    assert_eq!(target.value.placeholder, "user");
    let start = documents.after(MAIN, "let ");
    assert_eq!(
        target.value.range,
        Range::new(start, documents.after(MAIN, "let user"))
    );

    let edits = calls.rename(&target.provider, &document, caret, "пользователь");
    let edits = contract.result(edits.unwrap(), cx).unwrap();
    let versions: Vec<_> = edits
        .iter()
        .map(|edits| (edits.path.as_str(), edits.version))
        .collect();
    assert_eq!(
        versions,
        [
            ("README.md", None),
            (OTHER, None),
            (MAIN, Some(document.version))
        ]
    );
    let before = (contract.text(MAIN), documents.file(OTHER).unwrap());
    contract.apply(edits.clone(), cx).unwrap();
    let renamed = |text: &str| text.replace("user", "пользователь");
    assert_eq!(contract.text(MAIN), renamed(&before.0));
    assert_eq!(documents.file(OTHER).unwrap(), renamed(OTHER_TEXT));
    assert_eq!(
        documents.file(MAIN).unwrap(),
        MAIN_TEXT,
        "an open document stays unsaved"
    );
    let heard = contract.server().heard();
    index(&heard, &format!("change {MAIN} 1:0-1:4 пользователь"));
    let changed = heard.iter().filter_map(|line| line.strip_prefix("files "));
    let changed: Vec<_> = changed.flat_map(|paths| paths.split(' ')).collect();
    assert_eq!(changed, ["README.md", OTHER], "in one event or in two");

    // One step of undo in all files.
    documents.undo();
    cx.run_until_parked();
    assert_eq!(contract.text(MAIN), before.0);
    assert_eq!(documents.file(OTHER).unwrap(), OTHER_TEXT);

    // The user typed on: the edits are about a text that is gone, and nothing is changed.
    let error = contract.apply(edits, cx).unwrap_err();
    assert_eq!(error.code, "documents.stale");
    assert_eq!(contract.text(MAIN), before.0);
    assert_eq!(documents.file(OTHER).unwrap(), OTHER_TEXT);
}

/// What can go wrong with edits leaves everything as it was.
#[gpui_kit::test]
fn pl7_edits_of_several_files_are_all_made_or_none(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let version = contract.document(MAIN).version;
    let edit = |path: &str, version, edits: &[(u32, u32)]| DocumentEdits {
        path: path.into(),
        version,
        edits: edits
            .iter()
            .map(|&(start, end)| {
                let range = Range::new(Position::new(0, start), Position::new(0, end));
                TextEdit::new(range, "x")
            })
            .collect(),
    };
    let good = || edit(MAIN, Some(version), &[(0, 1)]);
    for (code, bad) in [
        (
            "documents.not-found",
            edit("src/absent.ts", None, &[(0, 1)]),
        ),
        ("documents.stale", edit(OTHER, Some(1), &[(0, 1)])),
        (
            "documents.overlapping-edits",
            edit(OTHER, None, &[(0, 3), (2, 4)]),
        ),
        ("project.outside-root", edit("../a.ts", None, &[(0, 1)])),
        (
            "documents.overlapping-edits",
            edit(&format!("/project/{MAIN}"), None, &[(5, 6)]),
        ),
    ] {
        let error = contract.apply(vec![good(), bad], cx).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(contract.text(MAIN), MAIN_TEXT);
        assert_eq!(contract.document(MAIN).version, version);
    }
    // A file of the project has another name too.
    let absolute = edit(&format!("/project/{OTHER}"), None, &[(0, 2)]);
    contract.apply(vec![good(), absolute], cx).unwrap();
    let other = contract.host.documents.file(OTHER).unwrap();
    assert!(other.starts_with("x 🎉"), "{other:?}");
    assert!(contract.text(MAIN).starts_with("xonst"));
}

/// Sequence 3.
#[gpui_kit::test(iterations = 5)]
fn nav5_diagnostics_are_published_and_read(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let TestHost {
        documents,
        services,
        registry,
        ..
    } = &contract.host;
    let mut updates = services.diagnostics.subscribe();
    let document = documents.type_after(MAIN, "'👩‍👩‍👧'", " /* TODO */");
    cx.run_until_parked();
    assert!(updates.try_next().contains(MAIN));
    let published = services.diagnostics.of(MAIN).remove(0);
    assert_eq!(published.provider, "mini.typescript");
    assert_eq!(published.version, Some(document.version));
    let found = &published.diagnostics[0];
    let start = documents.after(MAIN, "/* ");
    assert_eq!(found.range.start, start);
    assert_eq!(found.range.end, documents.after(MAIN, "TODO"));
    assert_eq!(found.severity, Severity::Warning);
    assert_eq!(services.diagnostics.files().len(), 1);

    let todo = Range::new(start, documents.after(MAIN, "TODO"));
    documents.edit(MAIN, &[TextEdit::new(todo, "done")]);
    cx.run_until_parked();
    assert!(updates.try_next().contains(MAIN));
    assert!(services.diagnostics.files().is_empty());

    documents.edit(MAIN, &[TextEdit::new(Range::at(start), "TODO ")]);
    cx.run_until_parked();
    updates.try_next();
    registry.unregister("mini").unwrap();
    cx.run_until_parked();
    assert!(updates.try_next().contains(MAIN));
    assert!(services.diagnostics.files().is_empty());
}

/// Sequence 4: the window is a tree of the plugin, the place opens with a command of the core.
#[gpui_kit::test(iterations = 5)]
fn nav3_usages_are_found_and_opened(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let TestHost {
        documents, calls, ..
    } = &contract.host;
    documents.select(Range::at(documents.after(MAIN, "let us")));
    contract.run("mini.find-usages", cx).unwrap();
    assert_eq!(
        contract.host.take_log(),
        ["refresh mini.usages", "show mini.usages with focus"]
    );

    let children = |parent: Option<&str>, cx: &mut TestAppContext| -> Vec<TreeNode> {
        let call = calls.tree_children("mini.usages", parent).unwrap();
        contract.result(call, cx).unwrap()
    };
    let files = children(None, cx);
    let names: Vec<_> = files.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(names, ["README.md", OTHER, MAIN]);
    assert!(files.iter().all(|node| node.expandable && node.expanded));
    assert_eq!(files[1].detail.as_deref(), Some("2"));
    let places = children(Some(OTHER), cx);
    let labels: Vec<_> = places.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(labels, ["use(user);", "й user"]);
    assert_eq!(places[1].matches, [Span { start: 2, end: 6 }]);
    assert_eq!(places[1].detail.as_deref(), Some("3"));

    let activate = |node: &str, cx: &mut TestAppContext| {
        let event = ToolWindowEvent::Activated(node.into());
        let event = calls.tool_window_event("mini.usages", event).unwrap();
        contract.result(event, cx).unwrap();
        contract.host.take_log()
    };
    let opened = activate(&places[1].id, cx);
    assert_eq!(opened, [format!("open {OTHER} 2:2-2:6")]);
    let active = documents.active().unwrap();
    assert_eq!(active.path, OTHER);
    let at = positions::offset(OTHER_TEXT, active.caret);
    assert_eq!(&OTHER_TEXT[at..], "\n");
    assert_eq!(activate(MAIN, cx), [format!("open {MAIN}")]);

    // The core asks the provider too, for example for a popup at the caret.
    let document = contract.document(MAIN);
    let usages = calls.locate(&document, documents.after(MAIN, "let us"), Target::Usages);
    let usages = contract.result(usages.unwrap(), cx).unwrap().unwrap().value;
    assert_eq!(usages.len(), 5);
    let outside = Location {
        path: "/usr/lib/lib.d.ts".into(),
        range: usages[0].range,
    };
    documents.add_file(&outside.path, "declare const user: string;\n");
    let open = calls.run_command("editor.open-file", outside.open_arguments());
    contract.result(open.unwrap(), cx).unwrap();
    assert_eq!(documents.active().unwrap().path, "/usr/lib/lib.d.ts");
}

/// Sequence 5, and what the user is asked when there is no server to run.
#[gpui_kit::test(iterations = 5)]
fn ui7_the_status_bar_shows_the_state_of_the_server(cx: &mut TestAppContext) {
    let mut contract = Contract::new(cx);
    let services = contract.host.services.clone();
    contract.host.documents.open(MAIN);
    cx.run_until_parked();
    // SEC-2: the server of a project that is not trusted is not run.
    assert!(contract.host.processes.started().is_empty());
    assert_eq!(contract.status(), []);
    let asked = services.notifications.shown("en").remove(0);
    assert_eq!(asked.text, "The server of TypeScript is not installed");
    let titles: Vec<_> = asked
        .actions
        .iter()
        .map(|action| action.title.as_str())
        .collect();
    assert_eq!(titles, ["Install", "Trust Project…"]);
    let first = contract
        .host
        .registry
        .find::<Command>(&asked.actions[0].command);
    assert_eq!(first.unwrap().plugin.as_str(), "mini");

    // The user presses the second button.
    contract.run(&asked.actions[1].command.clone(), cx).unwrap();
    cx.run_until_parked();
    assert!(services.notifications.shown("en").is_empty());
    let starting = ("Mini: starting".to_owned(), StatusLevel::Busy);
    assert_eq!(contract.status(), [starting]);
    contract.hello(cx);
    let ready = ("Mini 7.0.2".to_owned(), StatusLevel::Normal);
    assert_eq!(contract.status(), [ready]);
    contract.server().0.exit(Some(1));
    cx.run_until_parked();
    let failed = ("Mini: not running".to_owned(), StatusLevel::Error);
    assert_eq!(contract.status(), [failed]);
    contract.host.registry.unregister("mini").unwrap();
    assert_eq!(contract.status(), []);
}

/// SEC-3: what is downloaded is what the manifest says.
#[gpui_kit::test(iterations = 5)]
fn sec3_a_server_is_downloaded_only_with_its_checksum(cx: &mut TestAppContext) {
    let mut contract = Contract::without_server(cx);
    let downloads = contract.host.downloads.clone();
    contract.host.processes.add_program("/cache/mini/server");
    contract.host.documents.open(MAIN);
    cx.run_until_parked();
    assert_eq!(contract.host.services.notifications.shown("en").len(), 1);

    let url = "https://registry.example.org/mini-server-7.0.2.tgz";
    for (offered, code) in [
        (None, "downloads.failed"),
        (Some("A".repeat(86) + "=="), "downloads.checksum"),
    ] {
        if let Some(sha512) = offered {
            downloads.offer(url, &sha512, "/cache/mini");
        }
        contract.run("mini.install", cx).unwrap();
        cx.run_until_parked();
        let (_, error) = contract.stats();
        assert_eq!(error.unwrap().code, code);
        assert!(contract.host.processes.started().is_empty());
    }
    downloads.offer(url, language::SHA512, "/cache/mini");
    contract.run("mini.install", cx).unwrap();
    // The project is not trusted, the server is not of the project.
    contract.hello(cx);
    let started = contract.host.processes.started().remove(0);
    assert_eq!(started.command.program, "/cache/mini/server");
    assert!(contract.host.services.notifications.shown("en").is_empty());
}

/// Sequence 6.
#[gpui_kit::test(iterations = 5)]
fn nav6_files_are_found_in_parts_until_the_next_key(cx: &mut TestAppContext) {
    let contract = Contract::without_server(cx);
    for path in ["user.ts", "nouser.ts", "z-user.ts", "lib/УЗЕР-user.ts"] {
        contract.host.documents.add_file(path, "");
    }
    let search = contract.host.services.search.clone();
    let updates = |run: &mut SearchRun| {
        let mut found = Vec::new();
        while let Some(update) = run.try_next() {
            match update {
                SearchUpdate::Results { results, .. } => found.push(results),
                SearchUpdate::Ended { result, .. } => {
                    result.unwrap();
                    found.push(Vec::new());
                }
            }
        }
        found
    };
    let mut run = search.start(SearchKind::Files, "USER", 10, &options());
    cx.run_until_parked();
    let first = updates(&mut run);
    assert_eq!(first.len(), 1, "the first part, before the search ends");
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(updates(&mut run).len(), 1);
    // The next key.
    let mut next = search.start(SearchKind::Files, "user.", 10, &options());
    drop(run);
    assert!(!search.add(1, Vec::new()).unwrap(), "the first run is over");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let mut results: Vec<_> = updates(&mut next).into_iter().flatten().collect();
    results.sort_by_key(|result| std::cmp::Reverse(result.rank));
    let labels: Vec<_> = results.iter().map(|result| result.label.as_str()).collect();
    assert_eq!(
        labels,
        ["user.ts", "nouser.ts", "z-user.ts", "УЗЕР-user.ts"]
    );
    let last = &results[3];
    assert_eq!(last.matches, [Span { start: 5, end: 10 }]);
    assert_eq!(last.target, SearchTarget::File("lib/УЗЕР-user.ts".into()));
    assert_eq!(last.detail.as_deref(), Some("lib"));
    assert_eq!(contract.stats(), (0, None));
}

/// Sequence 7: a server that talks, hangs, is flooded and dies.
#[gpui_kit::test(iterations = 5)]
fn nav1_a_process_is_talked_to(cx: &mut TestAppContext) {
    let mut contract = Contract::started(cx);
    let documents = contract.host.documents.clone();
    let command = &contract.server().0.command;
    assert_eq!(
        (command.program.as_str(), command.arguments.len()),
        (SERVER, 1)
    );

    // Noise on the error output, many answers in one part and one in many.
    let server = contract.server();
    server.0.write_error("x".repeat(200_000));
    let document = contract.document(MAIN);
    let ask = |contract: &Contract, column| {
        let position = Position::new(1, column);
        let request = contract.host.calls.complete(&document, position, None);
        request.unwrap()
    };
    let (one, two) = (ask(&contract, 1), ask(&contract, 2));
    cx.run_until_parked();
    let heard = server.heard();
    // Two questions at the same time: which is asked first, nobody promises.
    let id = |column: u32| {
        let question = format!("complete {MAIN} 1:{column} ");
        heard[index(&heard, &question)][question.len()..].to_owned()
    };
    let many = "имя ".repeat(50_000);
    server.say(&format!("{} a b\n{} {many}\n", id(1), id(2)));
    assert_eq!(
        contract.result(one, cx).unwrap().unwrap().value.items.len(),
        2
    );
    let items = contract.result(two, cx).unwrap().unwrap().value.items;
    assert_eq!(items.len(), 50_000);

    // It dies in the middle of a question.
    let pending = ask(&contract, 3);
    cx.run_until_parked();
    server.0.exit(Some(3));
    let error = contract.result(pending, cx).unwrap_err();
    assert_eq!(error.code, "mini.no-server");
    let read = {
        let processes = contract.host.processes.clone();
        let number = server.0.number;
        contract.result(async move { processes.read(number).await }, cx)
    };
    assert_eq!(read.unwrap_err().code, "processes.ended");
    let (errors, error) = contract.stats();
    assert_eq!(
        errors, 1,
        "the conversation ended, the question failed: {error:?}"
    );

    // The next document starts it again, and it gets everything that is open.
    documents.open(OTHER);
    contract.hello(cx);
    let heard = contract.server().heard();
    index(&heard, &format!("open {MAIN}"));
    index(&heard, &format!("open {OTHER}"));
    assert_eq!(heard.len(), 2);
}

/// What waits for a server that does not read does not grow for ever.
#[gpui_kit::test]
fn rel1_a_server_that_does_not_read_is_given_up(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    let start = Position::new(0, 0);
    let length = 200_000;
    let part = "я".repeat(length as usize);
    let mut edited = Range::at(start);
    for _ in 0..45 {
        let edit = TextEdit::new(edited, part.clone());
        contract.host.documents.edit(MAIN, &[edit]);
        edited.end = Position::new(0, length);
        cx.run_until_parked();
    }
    assert!(contract.server().0.has_exited());
    let (errors, error) = contract.stats();
    assert_eq!(error.unwrap().code, "processes.queue-full");
    assert_eq!(errors, 1, "the events go on");
    assert_eq!(contract.status()[0].1, StatusLevel::Error);
}

/// A server that says nothing is given up, and the core waits for nothing meanwhile.
#[gpui_kit::test(iterations = 5)]
fn rel1_a_server_that_hangs_is_given_up(cx: &mut TestAppContext) {
    let contract = Contract::new(cx);
    contract.host.trust.set(true);
    let document = contract.host.documents.open(MAIN);
    cx.run_until_parked();
    let process = contract.host.processes.started().remove(0);
    let request = contract
        .host
        .calls
        .complete(&document, Position::new(1, 5), None);
    let error = contract.result(request.unwrap(), cx).unwrap_err();
    assert_eq!(error.code, "mini.no-server");
    cx.executor().advance_clock(Duration::from_millis(1_999));
    assert!(!process.has_exited());
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(process.has_exited());
    assert_eq!(contract.status()[0].1, StatusLevel::Error);
}

/// Processes and tasks end with their plugin.
#[gpui_kit::test(iterations = 5)]
fn rel1_the_process_of_a_removed_plugin_is_killed(cx: &mut TestAppContext) {
    let contract = Contract::started(cx);
    contract.host.registry.unregister("mini").unwrap();
    cx.run_until_parked();
    assert!(contract.server().0.has_exited());
    let start = contract
        .host
        .processes
        .start("mini.server".into(), contract.server().0.command.clone());
    let error = futures_result(start);
    assert_eq!(error.unwrap_err().code, "processes.unknown");
}

/// SEC-2 is not left to the plugin.
#[gpui_kit::test]
fn sec2_the_core_does_not_start_a_program_of_a_project_that_is_not_trusted(
    cx: &mut TestAppContext,
) {
    let contract = Contract::started(cx);
    let command = contract.server().0.command.clone();
    contract.host.trust.set(false);
    for program in [SERVER.to_owned(), format!("/project/{SERVER}")] {
        let command = ProcessCommand {
            program,
            ..command.clone()
        };
        let start = contract.host.processes.start("mini.server".into(), command);
        assert_eq!(
            futures_result(start).unwrap_err().code,
            "processes.untrusted"
        );
    }
}

/// The result of a future that does not wait for anything.
fn futures_result<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(result) => result,
        std::task::Poll::Pending => panic!("the future waits for something"),
    }
}

/// A plugin that missed events takes the state anew (`document-event.lost`).
#[gpui_kit::test(iterations = 20)]
fn rel1_a_plugin_that_lost_events_catches_up(cx: &mut TestAppContext) {
    let runtime = Arc::new(GpuiRuntime(cx.executor()));
    let limits = Limits {
        waiting_events: 1,
        ..Limits::default()
    };
    let calls = Calls::with_limits(Registry::new(), runtime.clone(), limits);
    let mut contract = Contract::with_host(TestHost::with_calls(calls, runtime));
    contract.host.documents.add_file(SERVER, "");
    contract.host.processes.add_program(SERVER);
    contract.host.trust.set(true);
    contract.host.documents.open(MAIN);
    contract.hello(cx);
    contract.server().heard();

    let documents = &contract.host.documents;
    documents.open(OTHER);
    documents.type_after(MAIN, "user.", "name");
    documents.type_after(OTHER, "use(", "name.");
    documents.close(MAIN);
    let version = documents.type_after(OTHER, "й ", "!").version;
    cx.run_until_parked();
    let heard = contract.server().heard();
    // Whatever was lost, the last thing the server hears about a file is its text.
    let length = positions::utf16_len(&contract.text(OTHER));
    let open = heard
        .iter()
        .rposition(|line| line.starts_with(&format!("open {OTHER}")));
    assert_eq!(
        heard[open.unwrap()],
        format!("open {OTHER} {length}"),
        "{heard:?}"
    );
    assert_eq!(contract.document(OTHER).version, version);
    index(&heard, &format!("close {MAIN}"));

    // And it goes on from there.
    contract.host.documents.type_after(OTHER, "й !", "?");
    cx.run_until_parked();
    assert_eq!(
        contract.server().heard(),
        [format!("change {OTHER} 2:3-2:3 ?")]
    );
}

/// Sequence 8: what is for built-in plugins only.
#[gpui_kit::test]
fn ar5_a_third_party_plugin_cannot_contribute_to_the_closed_points(cx: &mut TestAppContext) {
    let contract = Contract::without_server(cx);
    let registry = &contract.host.registry;
    registry.unregister("mini").unwrap();
    let Plugin { manifest, handlers } = language::plugin(contract.host.host());
    let closed = [
        ExtensionPoint::LanguageProviders,
        ExtensionPoint::BackgroundTasks,
        ExtensionPoint::Processes,
        ExtensionPoint::Downloads,
    ];
    let mut refused = Vec::new();
    for contribution in manifest.contributions.clone() {
        let point = ExtensionPoint::of(&contribution);
        let plugin = Plugin {
            manifest: Manifest {
                contributions: vec![contribution],
                ..manifest.clone()
            },
            handlers: handlers.clone(),
        };
        match registry.register(plugin, TrustLevel::ThirdParty) {
            Ok(_) => registry.unregister("mini").unwrap(),
            Err(error) => {
                assert_eq!(error.code, "contribution.trust");
                assert_eq!(error.expected, "a built-in plugin");
                refused.push(point);
            }
        }
    }
    refused.dedup();
    assert_eq!(refused, closed);

    // Not at all, rather than without what is closed.
    let whole = Plugin { manifest, handlers };
    let error = registry
        .register(whole, TrustLevel::ThirdParty)
        .unwrap_err();
    assert_eq!(error.code, "contribution.trust");
    assert!(registry.plugin("mini").is_none());
    // And without the contribution the services do nothing.
    let host = contract.host.host();
    for error in [
        host.background
            .start("mini.conversation".into())
            .unwrap_err(),
        host.diagnostics
            .publish("mini.typescript".into(), MAIN.into(), None, Vec::new())
            .unwrap_err(),
        futures_result(host.downloads.fetch("mini.package".into())).unwrap_err(),
        futures_result(host.processes.start(
            "mini.server".into(),
            ProcessCommand {
                program: "server".into(),
                arguments: Vec::new(),
                directory: None,
                environment: Vec::new(),
            },
        ))
        .unwrap_err(),
    ] {
        assert!(error.code.ends_with(".unknown") || error.code.ends_with(".unknown-provider"));
    }
}
