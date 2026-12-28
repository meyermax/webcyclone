//! The conversation with a server that the test plays: what the client says and in what order (NAV-1,
//! NAV-2, AR-4).

use serde_json::{Value, json};
use webcyclone_core::{
    Limits,
    api::{
        documents::{DocumentChange, DocumentEvent, Documents as _, Indentation},
        languages::SignatureReason,
        project::{ChangeKind, FileChange, ProjectEvent},
        status_bar::StatusLevel,
        text::{Position, Range, TextEdit},
    },
    testing::ManualRuntime,
};

use super::support::{Client, MAIN, MAIN_TEXT, OTHER, describe, program_of_project, uri};

#[test]
fn nav1_the_first_document_starts_the_server_which_gets_what_is_open() {
    let runtime = &ManualRuntime::new();
    let client = Client::trusted(runtime);
    runtime.run();
    assert_eq!(client.processes(), 0, "nothing is open");

    client.host.documents.open(MAIN);
    runtime.run();
    assert_eq!(
        client.status(),
        ("TypeScript: starting".into(), StatusLevel::Busy)
    );
    let started = &client.host.processes.started()[0];
    assert_eq!(started.command.program, program_of_project());
    assert_eq!(started.command.arguments, ["--lsp", "--stdio"]);
    assert_eq!(started.command.directory, None, "the real root");

    // What happens before the hello waits for it.
    client.host.documents.open(OTHER);
    client.host.documents.type_after(MAIN, "user.", "и");
    let server = client.server();
    let initialize = server.take_request("initialize");
    let params = &initialize["params"];
    assert_eq!(params["rootUri"], "file:///project");
    assert_eq!(
        params["processId"],
        std::process::id(),
        "the server ends with the application"
    );
    let capabilities = &params["capabilities"];
    assert_eq!(
        capabilities["general"]["positionEncodings"],
        json!(["utf-16"])
    );
    let completion = &capabilities["textDocument"]["completion"]["completionItem"];
    assert_eq!(completion["insertReplaceSupport"], true);
    // Some servers complete only for clients that take them (PL-11).
    assert_eq!(completion["snippetSupport"], true);
    // Only what the client does (steps 6 and 7, docs/decisions/0194).
    let mut features: Vec<&String> = capabilities["textDocument"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    features.sort();
    assert_eq!(
        features,
        [
            "callHierarchy",
            "codeAction",
            "completion",
            "definition",
            "diagnostic",
            "documentHighlight",
            "documentSymbol",
            "formatting",
            "hover",
            "implementation",
            "inlayHint",
            "references",
            "rename",
            "signatureHelp",
            "synchronization",
            "typeDefinition",
            "typeHierarchy"
        ]
    );
    // The diagnostics come with their tags: unused, deprecated (NAV-5).
    let diagnostic = &capabilities["textDocument"]["diagnostic"];
    assert_eq!(diagnostic["tagSupport"], json!({"valueSet": [1, 2]}));
    assert_eq!(
        capabilities["textDocument"]["rename"]["prepareSupport"],
        true
    );
    assert_eq!(server.heard(), Vec::<Value>::new(), "nothing but the hello");

    server.answer(
        &initialize["id"],
        json!({
            "capabilities": {"textDocumentSync": {"change": 2, "save": true}},
            "serverInfo": {"name": "typescript-go", "version": "7.0.2"},
        }),
    );
    runtime.run();
    let heard = server.heard();
    let methods: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(
        methods,
        [
            "initialized",
            "textDocument/didOpen",
            "textDocument/didOpen"
        ]
    );
    let opened = |path: &str| {
        let opened = heard
            .iter()
            .find(|message| message["params"]["textDocument"]["uri"] == uri(path));
        opened.expect("opened")["params"]["textDocument"].clone()
    };
    let main = opened(MAIN);
    assert_eq!(main["languageId"], "typescript");
    assert_eq!(main["version"], client.document(MAIN).version);
    assert_eq!(main["text"], MAIN_TEXT.replace("user.\n", "user.и\n"));
    assert_eq!(opened(OTHER)["languageId"], "typescriptreact");
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
    assert_eq!(client.notifications(), Vec::<(String, String)>::new());
}

#[test]
fn nav1_edits_saves_and_closes_reach_the_server_in_order() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let documents = &client.host.documents;
    let first = documents.type_after(MAIN, "user.", "и");
    let second = documents.edit(
        MAIN,
        &[TextEdit::new(
            Range::new(Position::new(0, 6), Position::new(0, 8)),
            "привет".to_owned(),
        )],
    );
    documents.save(MAIN);
    documents.close(MAIN);
    runtime.run();
    let heard = server.heard();
    let methods: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(
        methods,
        [
            "textDocument/didChange",
            "textDocument/didChange",
            "textDocument/didSave",
            "textDocument/didClose"
        ]
    );
    // The positions are UTF-16: the emoji takes two units.
    let change = &heard[0]["params"];
    assert_eq!(change["textDocument"]["version"], first.version);
    assert_eq!(
        change["contentChanges"],
        json!([{"range": {"start": {"line": 2, "character": 5}, "end": {"line": 2, "character": 5}}, "text": "и"}])
    );
    assert_eq!(
        heard[1]["params"]["textDocument"]["version"],
        second.version
    );
    assert_eq!(heard[1]["params"]["contentChanges"][0]["text"], "привет");
    for message in &heard[2..] {
        assert_eq!(message["params"]["textDocument"]["uri"], uri(MAIN));
    }

    // Opened again, it is opened again.
    documents.open(MAIN);
    runtime.run();
    assert_eq!(server.methods(), ["textDocument/didOpen"]);
}

/// AR-4: the handler of an event has 50 ms; with one event in its queue, the plugin loses the rest.
#[test]
fn nav1_after_lost_events_the_server_gets_everything_again() {
    let runtime = &ManualRuntime::new();
    let limits = Limits {
        waiting_events: 1,
        ..Limits::default()
    };
    let client = Client::with_limits(limits, runtime).with_typescript("7.0.2");
    client.host.trust.set(true);
    client.host.documents.open(MAIN);
    let server = client.hello(runtime);
    server.heard();
    let documents = &client.host.documents;
    documents.open(OTHER);
    documents.type_after(MAIN, "user.", "имя");
    documents.type_after(OTHER, "export ", "default ");
    documents.close(MAIN);
    let last = documents.type_after(OTHER, "<div", " a");
    runtime.run();

    let heard = server.heard();
    // Whatever was lost, the last thing the server hears about a file is its text.
    let other = heard
        .iter()
        .rev()
        .find(|message| message["params"]["textDocument"]["uri"] == uri(OTHER));
    let other = other.expect("the server hears about the other file");
    let text = other["params"]["textDocument"]["text"]
        .as_str()
        .or(other["params"]["contentChanges"][0]["text"].as_str());
    assert_eq!(
        text,
        Some(
            client
                .host
                .documents
                .text(OTHER.into())
                .unwrap()
                .text
                .as_str()
        ),
        "{heard:?}"
    );
    assert_eq!(other["params"]["textDocument"]["version"], last.version);
    let main = heard
        .iter()
        .rev()
        .find(|message| message["params"]["textDocument"]["uri"] == uri(MAIN));
    assert_eq!(
        main.map(describe).as_deref(),
        Some("textDocument/didClose"),
        "{heard:?}"
    );

    // And it goes on from there with edits.
    documents.type_after(OTHER, "<div a", "b");
    runtime.run();
    let heard = server.heard();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0]["params"]["contentChanges"][0]["text"], "b");
}

#[test]
fn nav2_a_completion_has_both_ranges_details_and_the_imports_it_adds() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let documents = &client.host.documents;
    // The caret in the middle of a word: `gre|et`.
    let document = documents.type_after(MAIN, "user.", "greet");
    let caret = documents.after(MAIN, "user.gre");
    let request = client.host.calls.complete(&document, caret, None).unwrap();
    runtime.run();
    let heard = server.heard();
    assert_eq!(
        heard.iter().map(describe).collect::<Vec<_>>(),
        [
            "textDocument/didChange",
            "workspace/didChangeConfiguration",
            "textDocument/completion"
        ],
        "the edit, how the file is indented, the question"
    );
    let asked = &heard[2];
    assert_eq!(
        asked["params"]["position"],
        json!({"line": 2, "character": 8})
    );
    assert_eq!(asked["params"]["context"], json!({"triggerKind": 1}));
    let item = json!({
        "label": "greeting",
        "labelDetails": {"description": "./привет"},
        "kind": 3,
        "sortText": "16",
        "data": {"autoImport": {"moduleSpecifier": "./привет"}},
    });
    let replaced = json!({
        "label": "greedy",
        "kind": 6,
        "tags": [1],
        "textEdit": {
            "newText": "greedy",
            "insert": {"start": {"line": 2, "character": 5}, "end": {"line": 2, "character": 8}},
            "replace": {"start": {"line": 2, "character": 5}, "end": {"line": 2, "character": 10}},
        },
    });
    server.answer(
        &asked["id"],
        json!({"isIncomplete": true, "items": [item, replaced]}),
    );
    let answer = client.result(request, runtime).unwrap().unwrap();
    assert_eq!(answer.provider, "lsp.typescript");
    let list = answer.value;
    assert!(list.incomplete);
    let [first, second] = &list.items[..] else {
        panic!("{list:?}");
    };
    let word = Range::new(Position::new(2, 5), Position::new(2, 10));
    let edit = first.edit.clone().unwrap();
    assert_eq!(
        (edit.insert, edit.replace),
        (Range::new(word.start, caret), word)
    );
    assert_eq!(first.origin.as_deref(), Some("./привет"));
    assert_eq!(first.sort_text.as_deref(), Some("16"));
    assert!(second.deprecated);
    let edit = second.edit.clone().unwrap();
    assert_eq!(
        (edit.insert, edit.replace),
        (Range::new(word.start, caret), word)
    );

    // The user goes on typing the same word: the list goes on.
    let document = documents.type_after(MAIN, "user.gre", "e");
    let caret = documents.after(MAIN, "user.gree");
    let request = client.host.calls.complete(&document, caret, None).unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/completion");
    assert_eq!(asked["params"]["context"], json!({"triggerKind": 3}));
    server.answer(&asked["id"], json!([]));
    assert!(
        client.result(request, runtime).unwrap().is_none(),
        "nothing to say"
    );

    // The details of an item: the server gets the item back as it gave it.
    let details = client
        .host
        .calls
        .resolve_completion(&answer.provider, &document, &first.data);
    let details = details.unwrap();
    runtime.run();
    let resolve = server.take_request("completionItem/resolve");
    let mut expected = item_back(&first.data);
    expected["data"]["autoImport"]["moduleSpecifier"] = json!("./привет");
    assert_eq!(resolve["params"], expected);
    server.answer(
        &resolve["id"],
        json!({
            "label": "greeting",
            "detail": "Add import from \"./привет\"",
            "documentation": {"kind": "markdown", "value": "**привет** 😀"},
            "additionalTextEdits": [{
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
                "newText": "import { greeting } from \"./привет\";\n\n",
            }],
        }),
    );
    let details = client.result(details, runtime).unwrap();
    assert_eq!(
        details.detail.as_deref(),
        Some("Add import from \"./привет\"")
    );
    assert_eq!(details.documentation.as_deref(), Some("**привет** 😀"));
    assert_eq!(
        details.additional_edits[0].new_text,
        "import { greeting } from \"./привет\";\n\n"
    );

    // A typed character.
    let document = documents.type_after(MAIN, "user.gree", ".");
    let caret = documents.after(MAIN, "user.gree.");
    let request = client
        .host
        .calls
        .complete(&document, caret, Some(".".into()))
        .unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/completion");
    assert_eq!(
        asked["params"]["context"],
        json!({"triggerKind": 2, "triggerCharacter": "."})
    );
    drop(request);
    assert_eq!(client.stats(), (0, None));
}

fn item_back(data: &str) -> Value {
    serde_json::from_str(data).unwrap()
}

#[test]
fn nav2_hover_and_signatures_with_the_reason_of_the_question() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let document = client.document(MAIN);
    let at = client.host.documents.after(MAIN, "let us");
    let request = client.host.calls.hover(&document, at).unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/hover");
    assert_eq!(
        asked["params"]["position"],
        json!({"line": 1, "character": 6})
    );
    server.answer(&asked["id"], json!({
        "contents": {"kind": "markdown", "value": "```typescript\nlet user: { имя: number }\n```"},
        "range": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 8}},
    }));
    let hover = client.result(request, runtime).unwrap().unwrap().value;
    assert!(hover.contents.contains("имя: number"), "{hover:?}");
    assert_eq!(
        hover.range,
        Some(Range::new(Position::new(1, 4), Position::new(1, 8)))
    );

    let help = json!({
        "signatures": [{"label": "f(a: string, b: number): void", "parameters": [{"label": "a: string"}, {"label": "b: number"}]}],
        "activeSignature": 0,
        "activeParameter": 0,
    });
    let request = client
        .host
        .calls
        .signatures(&document, at, SignatureReason::Typed("(".into()));
    runtime.run();
    let asked = server.take_request("textDocument/signatureHelp");
    let context = &asked["params"]["context"];
    assert_eq!(
        *context,
        json!({"triggerKind": 2, "triggerCharacter": "(", "isRetrigger": false})
    );
    server.answer(&asked["id"], help.clone());
    let shown = client
        .result(request.unwrap(), runtime)
        .unwrap()
        .unwrap()
        .value;
    assert_eq!(shown.signatures[0].parameters[1].label.start, 13);
    assert_eq!(shown.active_parameter, Some(0));

    // The caret moves while it is shown: the server keeps the overload.
    let request = client
        .host
        .calls
        .signatures(&document, at, SignatureReason::Moved);
    runtime.run();
    let asked = server.take_request("textDocument/signatureHelp");
    let context = &asked["params"]["context"];
    assert_eq!(context["triggerKind"], 3);
    assert_eq!(context["isRetrigger"], true);
    assert_eq!(context["activeSignatureHelp"], help);
    server.answer(&asked["id"], Value::Null);
    assert!(client.result(request.unwrap(), runtime).unwrap().is_none());
}

/// The core asks about a version the server does not have: it is not asked.
#[test]
fn nav2_a_question_about_another_version_is_not_asked() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let mut document = client.document(MAIN);
    document.version -= 1;
    let request = client
        .host
        .calls
        .hover(&document, Position::new(0, 0))
        .unwrap();
    let error = client.result(request, runtime).unwrap_err();
    assert_eq!(error.code, "documents.stale", "{error}");
    assert_eq!(server.heard(), Vec::<Value>::new());
}

#[test]
fn nav2_a_request_that_is_not_needed_any_more_is_cancelled() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let document = client.document(MAIN);
    let request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/hover");
    drop(request);
    runtime.run();
    let cancel = server.take_request("$/cancelRequest");
    assert_eq!(cancel["params"]["id"], asked["id"]);
    // The answer that comes anyway reaches nobody.
    server.answer(&asked["id"], json!({"contents": "late"}));
    runtime.run();
    let request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    runtime.run();
    let asked = server.take_request("textDocument/hover");
    server.answer(&asked["id"], json!({"contents": "now"}));
    assert_eq!(
        client
            .result(request, runtime)
            .unwrap()
            .unwrap()
            .value
            .contents,
        "now"
    );
    assert_eq!(client.stats(), (0, None), "a cancelled request is no error");
}

#[test]
fn nav1_the_server_is_told_how_the_document_is_indented() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let two = Indentation {
        size: 2,
        tabs: false,
    };
    client.host.documents.set_indentation(MAIN, two);
    runtime.run();
    // The server asks: the indentation of the document the user is in.
    server.ask(
        "ts1",
        "workspace/configuration",
        json!({"items": [
            {"section": "js/ts"}, {"section": "typescript"}, {"section": "javascript"}, {"section": "editor"}, {"section": "files"},
        ]}),
    );
    runtime.run();
    let answer = server.heard().pop().unwrap();
    assert_eq!(answer["id"], "ts1");
    let sections = answer["result"].as_array().unwrap();
    assert_eq!(sections[3]["tabSize"], 2);
    assert_eq!(sections[3]["insertSpaces"], true);
    assert_eq!(sections[1]["format"]["indentSize"], 2);
    assert_eq!(sections[1]["format"]["convertTabsToSpaces"], true);
    assert_eq!(
        sections[1]["preferences"]["includeCompletionsForModuleExports"],
        true
    );
    assert_eq!(sections[4], Value::Null);

    // The question about it comes without a word about the indentation: the server knows it.
    let document = client.document(MAIN);
    let _request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    runtime.run();
    assert_eq!(server.methods(), ["textDocument/hover"]);

    // A document with tabs: before the question about it, the server learns.
    let tabs = Indentation {
        size: 2,
        tabs: true,
    };
    client.host.documents.set_indentation(MAIN, tabs);
    runtime.run();
    let document = client.document(MAIN);
    let _request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    runtime.run();
    let heard = server.heard();
    assert_eq!(
        heard.iter().map(describe).collect::<Vec<_>>(),
        ["workspace/didChangeConfiguration", "textDocument/hover"]
    );
    let settings = &heard[0]["params"]["settings"];
    assert_eq!(
        settings["editor"],
        json!({"tabSize": 2, "insertSpaces": false, "indentSize": 2, "detectIndentation": false})
    );
    assert_eq!(
        settings["typescript"]["format"]["convertTabsToSpaces"],
        false
    );
}

#[test]
fn nav1_what_the_server_asks_is_answered() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    server.ask("ts2", "client/registerCapability", json!({"registrations": [
        {"id": "w1", "method": "workspace/didChangeWatchedFiles", "registerOptions": {"watchers": [
            {"globPattern": "/project/**/*.{ts,tsx}", "kind": 7},
        ]}},
        {"id": "w2", "method": "workspace/didChangeWatchedFiles", "registerOptions": {"watchers": [
            {"globPattern": {"baseUri": "file:///project/node_modules", "pattern": "**/package.json"}, "kind": 2},
        ]}},
    ]}));
    server.ask(
        "ts3",
        "window/workDoneProgress/create",
        json!({"token": "p"}),
    );
    server.ask("ts4", "textDocument/inlayHint", json!({}));
    server.ask("ts5", "workspace/diagnostic/refresh", Value::Null);
    runtime.run();
    let answers = server.heard();
    let ids: Vec<&Value> = answers.iter().map(|answer| &answer["id"]).collect();
    assert_eq!(ids, ["ts2", "ts3", "ts4", "ts5"]);
    assert_eq!(answers[0]["result"], Value::Null);
    assert_eq!(answers[1]["result"], Value::Null);
    assert_eq!(
        answers[2]["error"]["code"], -32601,
        "not what the client said it does"
    );
    assert_eq!(answers[3]["result"], Value::Null);

    // The changes on the disk that a watcher is about.
    let change = |path: &str, kind| FileChange {
        path: path.into(),
        kind,
    };
    client
        .host
        .calls
        .project_event(ProjectEvent::FilesChanged(vec![
            change("src/новый.ts", ChangeKind::Created),
            change("README.md", ChangeKind::Changed),
            change("node_modules/a/package.json", ChangeKind::Changed),
            change("node_modules/b/package.json", ChangeKind::Deleted),
        ]));
    runtime.run();
    let watched = server.take_request("workspace/didChangeWatchedFiles");
    assert_eq!(
        watched["params"]["changes"],
        json!([
            {"uri": uri("src/новый.ts"), "type": 1},
            {"uri": "file:///project/node_modules/a/package.json", "type": 2},
        ])
    );
    server.ask(
        "ts6",
        "client/unregisterCapability",
        json!({"unregisterations": [{"id": "w1", "method": "workspace/didChangeWatchedFiles"}]}),
    );
    runtime.run();
    server.heard();
    client
        .host
        .calls
        .project_event(ProjectEvent::FilesChanged(vec![change(
            "src/b.ts",
            ChangeKind::Changed,
        )]));
    runtime.run();
    assert_eq!(server.heard(), Vec::<Value>::new());

    // The work it does and what it says.
    server.notify(
        "$/progress",
        json!({"token": "p", "value": {"kind": "begin", "title": "Загрузка проекта"}}),
    );
    runtime.run();
    assert_eq!(
        client.status(),
        ("TypeScript: Загрузка проекта".into(), StatusLevel::Busy)
    );
    server.notify(
        "$/progress",
        json!({"token": "p", "value": {"kind": "end"}}),
    );
    server.notify(
        "window/showMessage",
        json!({"type": 2, "message": "tsconfig.json is broken"}),
    );
    runtime.run();
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
    assert_eq!(
        client.notifications(),
        [(
            "lsp.message-warning".into(),
            "TypeScript: tsconfig.json is broken".into()
        )]
    );
}

#[test]
fn nav1_edits_the_server_asks_for_are_made_by_the_core() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let version = client.document(MAIN).version;
    let edit = |line: u32, text: &str| {
        json!({
            "range": {"start": {"line": line, "character": 0}, "end": {"line": line, "character": 0}},
            "newText": text,
        })
    };
    server.ask(
        "ts7",
        "workspace/applyEdit",
        json!({"edit": {"changes": {
            uri(MAIN): [edit(0, "// один\n")],
            "file:///project/README.md": [edit(0, "# два\n")],
        }}}),
    );
    runtime.run();
    let answer = server
        .heard()
        .into_iter()
        .find(|message| message["id"] == "ts7")
        .unwrap();
    assert_eq!(answer["result"], json!({"applied": true}));
    let text = client.host.documents.text(MAIN.into()).unwrap();
    assert_eq!(text.text, format!("// один\n{MAIN_TEXT}"));
    assert!(text.version > version);
    assert_eq!(
        client.host.documents.file("README.md").as_deref(),
        Some("# два\nuser\n")
    );

    // Edits of a version that is gone are refused, and nothing changes.
    server.ask("ts8", "workspace/applyEdit", json!({"edit": {"documentChanges": [
        {"textDocument": {"uri": uri(MAIN), "version": version}, "edits": [edit(0, "// три\n")]},
    ]}}));
    runtime.run();
    let answer = server
        .heard()
        .into_iter()
        .find(|message| message["id"] == "ts8")
        .unwrap();
    assert_eq!(answer["result"]["applied"], false);
    assert!(
        !client
            .host
            .documents
            .text(MAIN.into())
            .unwrap()
            .text
            .contains("три")
    );
}

/// The protocol has no «look again at the disk»: a new server does.
#[test]
fn nav1_a_rescan_of_the_project_starts_a_new_server() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    client
        .host
        .calls
        .project_event(ProjectEvent::Rescan(Vec::new()));
    runtime.run();
    assert!(server.process.has_exited());
    assert_eq!(client.processes(), 2, "at once, without a pause");
    let server = client.hello(runtime);
    assert_eq!(server.methods(), ["initialized", "textDocument/didOpen"]);
}

/// The versions decide: an event the server's copy has already, or one that does not go on from it, is not
/// sent as it is.
#[test]
fn nav1_an_event_that_does_not_go_on_from_the_copy_of_the_server_is_not_sent_as_edits() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.heard();
    let document = client.document(MAIN);
    let edit = TextEdit::new(Range::at(Position::new(0, 0)), "// x\n".to_owned());
    let change = |previous_version, version| {
        DocumentEvent::Changed(DocumentChange {
            path: MAIN.into(),
            previous_version,
            version,
            edits: Some(vec![edit.clone()]),
        })
    };
    // Old news: the server has this version.
    let calls = &client.host.calls;
    calls.document_event("typescript", change(document.version - 1, document.version));
    // Opened again after the server got everything.
    calls.document_event("typescript", DocumentEvent::Opened(document.clone()));
    runtime.run();
    assert_eq!(server.heard(), Vec::<Value>::new());

    // Something between was missed: the text, not the edits; here the text is the one it has.
    calls.document_event(
        "typescript",
        change(document.version + 5, document.version + 6),
    );
    runtime.run();
    assert_eq!(
        server.heard(),
        Vec::<Value>::new(),
        "the edit is not in the text"
    );
    // A real one goes on from the copy.
    let typed = client.host.documents.type_after(MAIN, "user.", "и");
    runtime.run();
    let heard = server.heard();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0]["params"]["textDocument"]["version"], typed.version);
}

/// UI-10: the start of the server and the work it says it does (`$/progress`: its title, its message, its percentage)
/// are operations of the conversation, drawn by the core; they go when the server answers and when it says the work
/// ended.
#[test]
fn ui10_the_start_and_the_work_of_the_server_are_operations() {
    let runtime = &ManualRuntime::new();
    use std::path::Path;
    use webcyclone_core::{SHOWN_AFTER, SHOWN_AT_LEAST, ShownOperation, TOLD_EVERY};
    let shown = |client: &Client| -> Vec<ShownOperation> {
        client.operations.shown("en", Some(Path::new("/project")))
    };
    let text = |text: &webcyclone_core::ShownText| match text {
        webcyclone_core::ShownText::Text(text) => text.clone(),
        other => format!("{other:?}"),
    };
    let client = Client::trusted(runtime);
    client.host.documents.open(MAIN);
    runtime.run();
    runtime.advance(SHOWN_AFTER + TOLD_EVERY);
    runtime.run();
    let starting = shown(&client);
    assert_eq!(
        starting
            .iter()
            .map(|shown| text(&shown.title))
            .collect::<Vec<_>>(),
        ["TypeScript: starting"]
    );
    assert!(
        !starting[0].can_stop,
        "the conversation is not stopped by the button"
    );
    let server = client.hello(runtime);
    runtime.advance(SHOWN_AT_LEAST + TOLD_EVERY);
    runtime.run();
    assert_eq!(
        shown(&client),
        Vec::new(),
        "the server answered: the start is over"
    );

    server.notify(
        "$/progress",
        json!({"token": "p", "value": {"kind": "begin", "title": "Загрузка проекта", "message": "tsconfig.json", "percentage": 10}}),
    );
    runtime.run();
    runtime.advance(SHOWN_AFTER + TOLD_EVERY);
    runtime.run();
    let working = shown(&client);
    assert_eq!(working.len(), 1, "{working:?}");
    assert_eq!(text(&working[0].title), "TypeScript: Загрузка проекта");
    assert_eq!(
        working[0].detail.as_ref().map(text).as_deref(),
        Some("tsconfig.json")
    );
    assert_eq!(working[0].fraction, Some(0.1));
    server.notify(
        "$/progress",
        json!({"token": "p", "value": {"kind": "report", "message": "src/main.ts", "percentage": 60}}),
    );
    runtime.run();
    runtime.advance(TOLD_EVERY);
    runtime.run();
    let working = shown(&client);
    assert_eq!(
        working[0].detail.as_ref().map(text).as_deref(),
        Some("src/main.ts")
    );
    assert_eq!(working[0].fraction, Some(0.6));
    server.notify(
        "$/progress",
        json!({"token": "p", "value": {"kind": "end"}}),
    );
    runtime.run();
    runtime.advance(SHOWN_AT_LEAST + TOLD_EVERY);
    runtime.run();
    assert_eq!(shown(&client), Vec::new(), "the server said the work ended");
}
