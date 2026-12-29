//! The translation in both directions: the test is the client on one side and `tsserver` on the other.

use serde_json::{Value, json};

use super::Bridge;

const A: &str = "file:///project/src/a.ts";
const PATH_A: &str = "/project/src/a.ts";
const TEXT: &str = "const 😀x = 1;\nsend(x);\n";

/// What `tsserver` got since it was looked at last: the number, the name and the arguments of each command.
fn commands(bridge: &mut Bridge) -> Vec<(u64, String, Value)> {
    let lines = bridge.for_the_server().into_iter();
    let commands = lines.map(|line| {
        let line = String::from_utf8(line).unwrap();
        assert_eq!(line.find('\n'), Some(line.len() - 1), "a line: {line}");
        let command: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(command["type"], "request");
        (
            command["seq"].as_u64().unwrap(),
            command["command"].as_str().unwrap().to_owned(),
            command["arguments"].clone(),
        )
    });
    commands.collect()
}

fn names(commands: &[(u64, String, Value)]) -> Vec<&str> {
    let names = commands.iter().map(|(_, name, _)| name.as_str());
    names.collect()
}

/// The only command, which has to be this one.
fn only(bridge: &mut Bridge, name: &str) -> (u64, Value) {
    let mut commands = commands(bridge);
    assert_eq!(names(&commands), [name]);
    let (seq, _, arguments) = commands.remove(0);
    (seq, arguments)
}

fn respond(bridge: &mut Bridge, seq: u64, body: Value) {
    bridge.hear_the_server(json!({
        "seq": 0, "type": "response", "command": "any", "request_seq": seq, "success": true, "body": body,
    }));
}

fn fail(bridge: &mut Bridge, seq: u64, message: &str) {
    bridge.hear_the_server(json!({
        "seq": 0, "type": "response", "command": "any", "request_seq": seq, "success": false, "message": message,
    }));
}

fn event(bridge: &mut Bridge, name: &str, body: Value) {
    bridge.hear_the_server(json!({"seq": 0, "type": "event", "event": name, "body": body}));
}

fn ask(bridge: &mut Bridge, id: u64, method: &str, params: Value) {
    bridge.hear_the_client(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
}

fn tell(bridge: &mut Bridge, method: &str, params: Value) {
    bridge.hear_the_client(json!({"jsonrpc": "2.0", "method": method, "params": params}));
}

fn open(bridge: &mut Bridge, uri: &str, version: u32, text: &str) {
    let document =
        json!({"uri": uri, "languageId": "typescript", "version": version, "text": text});
    tell(
        bridge,
        "textDocument/didOpen",
        json!({"textDocument": document}),
    );
}

/// A server with [`TEXT`] open in front of it.
fn with_a_document() -> Bridge {
    let mut bridge = Bridge::new("/project", "5.9.3");
    open(&mut bridge, A, 1, TEXT);
    let (seq, _) = only(&mut bridge, "updateOpen");
    respond(&mut bridge, seq, json!(true));
    assert!(bridge.for_the_client().is_empty());
    bridge
}

fn at(line: u32, character: u32) -> Value {
    json!({"textDocument": {"uri": A}, "position": {"line": line, "character": character}})
}

/// A span of `tsserver` in one line.
fn span(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "offset": start}, "end": {"line": line, "offset": end}})
}

/// The range of the client in one line.
fn range(line: u32, start: u32, end: u32) -> Value {
    json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}})
}

/// A span with more fields.
fn with(mut span: Value, more: Value) -> Value {
    let fields = more.as_object().unwrap().clone();
    span.as_object_mut().unwrap().extend(fields);
    span
}

/// Asks one question of one command: what `tsserver` was asked, and the answer to the client.
fn question(method: &str, params: Value, command: &str, body: Value) -> (Value, Value) {
    let mut bridge = with_a_document();
    ask(&mut bridge, 7, method, params);
    let (seq, asked) = only(&mut bridge, command);
    respond(&mut bridge, seq, body);
    (asked, answer(&mut bridge, 7))
}

/// The answer to a question, which is the only thing the client gets.
fn answer(bridge: &mut Bridge, id: u64) -> Value {
    let mut said = bridge.for_the_client();
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0]["id"], id);
    assert!(said[0].get("error").is_none(), "{said:?}");
    said.remove(0)["result"].take()
}

/// The client says hello, the server gets the settings before the first file, and its version comes back.
#[test]
fn l2_the_start_is_with_the_settings_of_the_client() {
    let mut bridge = Bridge::new("/project", "5.9.3");
    ask(
        &mut bridge,
        1,
        "initialize",
        json!({"rootUri": "file:///project"}),
    );
    assert!(commands(&mut bridge).is_empty(), "the settings come first");
    let asked = bridge.for_the_client();
    assert_eq!(asked[0]["method"], "workspace/configuration");
    assert_eq!(asked[0]["params"]["items"][0]["section"], "typescript");
    let settings = json!({
        "format": {"tabSize": 2, "indentSize": 2, "convertTabsToSpaces": true, "semicolons": "remove"},
        "preferences": {
            "quoteStyle": "single", "useAliasesForRenames": false, "importModuleSpecifier": "relative",
            "importModuleSpecifierEnding": "", "includeCompletionsForModuleExports": true,
            "organizeImports": {"caseSensitivity": "caseInsensitive", "typeOrder": "auto"},
        },
        "inlayHints": {"parameterNames": {"enabled": "all"}, "variableTypes": {"enabled": true}},
        "workspaceSymbols": {"excludeLibrarySymbols": true},
    });
    bridge.hear_the_client(json!({"jsonrpc": "2.0", "id": asked[0]["id"], "result": [settings]}));

    let (seq, told) = only(&mut bridge, "configure");
    assert_eq!(
        told["formatOptions"],
        json!({
            "tabSize": 2, "indentSize": 2, "convertTabsToSpaces": true, "semicolons": "remove",
        })
    );
    let told = &told["preferences"];
    for (name, value) in [
        ("quotePreference", json!("single")),
        ("providePrefixAndSuffixTextForRename", json!(false)),
        ("importModuleSpecifierPreference", json!("relative")),
        ("importModuleSpecifierEnding", Value::Null),
        ("includeCompletionsForModuleExports", json!(true)),
        ("organizeImportsIgnoreCase", json!(true)),
        ("organizeImportsTypeOrder", Value::Null),
        ("includeInlayParameterNameHints", json!("all")),
        ("includeInlayVariableTypeHints", json!(true)),
        ("excludeLibrarySymbolsInNavTo", json!(true)),
    ] {
        assert_eq!(told[name], value, "{name}");
    }
    respond(&mut bridge, seq, Value::Null);
    let (seq, loose) = only(&mut bridge, "compilerOptionsForInferredProjects");
    assert_eq!(loose["options"]["moduleResolution"], "Bundler");
    // One that does not know the command goes on.
    fail(&mut bridge, seq, "Unrecognized JSON command");
    let (seq, _) = only(&mut bridge, "status");
    respond(&mut bridge, seq, json!({"version": "5.9.3"}));
    let hello = answer(&mut bridge, 1);
    assert_eq!(hello["serverInfo"]["version"], "5.9.3");
    let sources = &hello["capabilities"]["experimental"]["customSourceDefinitionProvider"];
    assert_eq!(*sources, json!(true));

    // Another setting later is one command, and nobody waits for it.
    tell(
        &mut bridge,
        "workspace/didChangeConfiguration",
        json!({"settings": {"typescript": {
            "preferences": {"organizeImports": {"caseSensitivity": "caseSensitive", "typeOrder": "first"}},
        }}}),
    );
    let (seq, told) = only(&mut bridge, "configure");
    assert_eq!(
        told["preferences"]["organizeImportsIgnoreCase"],
        json!(false)
    );
    assert_eq!(told["preferences"]["organizeImportsTypeOrder"], "first");
    respond(&mut bridge, seq, Value::Null);
    assert!(bridge.for_the_client().is_empty());
}

/// The text goes with the document, an edit as one command in places counted from one, in UTF-16; the question after it is
/// about the new text.
#[test]
fn l2_a_document_and_its_edits() {
    let mut bridge = Bridge::new("/project", "5.9.3");
    open(&mut bridge, A, 1, TEXT);
    let (seq, opened) = only(&mut bridge, "updateOpen");
    let file = json!({
        "file": PATH_A, "fileContent": TEXT, "scriptKindName": "TS", "projectRootPath": "/project",
    });
    assert_eq!(opened["openFiles"], json!([file]));
    assert_eq!(opened["closedFiles"], json!([]));

    // Both wait for the project to be read, in their order.
    let edits = json!([
        {"range": range(0, 8, 9), "text": "name"},
        {"range": range(1, 5, 6), "text": "\n  name"},
    ]);
    tell(
        &mut bridge,
        "textDocument/didChange",
        json!({
            "textDocument": {"uri": A, "version": 2}, "contentChanges": edits,
        }),
    );
    ask(
        &mut bridge,
        2,
        "textDocument/formatting",
        json!({"textDocument": {"uri": A}}),
    );
    assert!(commands(&mut bridge).is_empty());
    respond(&mut bridge, seq, json!(true));
    let commands = commands(&mut bridge);
    assert_eq!(names(&commands), ["change", "change", "format"]);
    let first = json!({
        "file": PATH_A, "line": 1, "offset": 9, "endLine": 1, "endOffset": 10, "insertString": "name",
    });
    assert_eq!(commands[0].2, first);
    // Up to the end of the new text, which is the beginning of its last line. The rules are the ones that were told before.
    let whole = json!({"file": PATH_A, "line": 1, "offset": 1, "endLine": 4, "endOffset": 1});
    assert_eq!(commands[2].2, whole);
    let edit = with(span(2, 5, 5), json!({"newText": " "}));
    respond(&mut bridge, commands[2].0, json!([edit]));
    let expected = json!([{"range": range(1, 4, 4), "newText": " "}]);
    assert_eq!(answer(&mut bridge, 2), expected);

    // A new text without places is the document anew.
    tell(
        &mut bridge,
        "textDocument/didChange",
        json!({
            "textDocument": {"uri": A, "version": 3}, "contentChanges": [{"text": "let y;"}],
        }),
    );
    let (seq, opened) = only(&mut bridge, "updateOpen");
    assert_eq!(opened["openFiles"][0]["fileContent"], "let y;");
    respond(&mut bridge, seq, json!(true));
    tell(
        &mut bridge,
        "textDocument/didClose",
        json!({"textDocument": {"uri": A}}),
    );
    let (_, closed) = only(&mut bridge, "updateOpen");
    assert_eq!(
        closed,
        json!({"openFiles": [], "changedFiles": [], "closedFiles": [PATH_A]})
    );
}

/// The files given for a question are opened together with it and closed with the next one; one that comes back is not
/// closed in between.
#[test]
fn l2_the_files_of_a_question_go_together() {
    let mut bridge = with_a_document();
    let (b, c) = ("file:///project/b/b.ts", "file:///project/c/c.ts");
    let asked = |bridge: &mut Bridge, id: u64| {
        for uri in [b, c] {
            open(bridge, uri, 0, "export {};\n");
        }
        assert!(commands(bridge).is_empty(), "they wait for the question");
        ask(bridge, id, "textDocument/references", at(0, 7));
        let (seq, opened) = only(bridge, "updateOpen");
        respond(bridge, seq, json!(true));
        let (seq, _) = only(bridge, "references");
        respond(bridge, seq, json!({"refs": []}));
        assert_eq!(answer(bridge, id), json!([]));
        for uri in [b, c] {
            tell(
                bridge,
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri}}),
            );
        }
        assert!(commands(bridge).is_empty(), "nor are they closed yet");
        opened
    };
    let first = asked(&mut bridge, 2);
    assert_eq!(first["openFiles"].as_array().unwrap().len(), 2);
    let second = asked(&mut bridge, 3);
    assert_eq!(second["openFiles"].as_array().unwrap().len(), 2);
    assert_eq!(second["closedFiles"], json!([]));
    ask(&mut bridge, 4, "textDocument/hover", at(0, 7));
    let (seq, closed) = only(&mut bridge, "updateOpen");
    assert_eq!(
        closed["closedFiles"],
        json!(["/project/b/b.ts", "/project/c/c.ts"])
    );
    respond(&mut bridge, seq, json!(true));
    let (seq, _) = only(&mut bridge, "quickinfo");
    fail(&mut bridge, seq, "No content available.");
    assert_eq!(answer(&mut bridge, 4), Value::Null);

    // One that was closed and is given back before its turn was never opened anew: there is nothing to close.
    open(&mut bridge, b, 0, "export {};\n");
    tell(
        &mut bridge,
        "textDocument/didClose",
        json!({"textDocument": {"uri": b}}),
    );
    ask(&mut bridge, 5, "textDocument/hover", at(0, 7));
    only(&mut bridge, "quickinfo");
}

/// One question at a time: what is taken back before its turn is not asked, and the answer to one that is taken back later
/// goes to nobody.
#[test]
fn l2_one_question_after_another() {
    let mut bridge = with_a_document();
    for id in 2..=4 {
        ask(&mut bridge, id, "textDocument/hover", at(0, 7));
    }
    let (seq, _) = only(&mut bridge, "quickinfo");
    tell(&mut bridge, "$/cancelRequest", json!({"id": 3}));
    tell(&mut bridge, "$/cancelRequest", json!({"id": 2}));
    assert!(commands(&mut bridge).is_empty());
    let body = with(
        span(1, 7, 9),
        json!({"displayString": "const x: 1", "documentation": "", "tags": []}),
    );
    respond(&mut bridge, seq, body.clone());
    assert!(
        bridge.for_the_client().is_empty(),
        "nobody waits for the first"
    );
    let (seq, _) = only(&mut bridge, "quickinfo");
    respond(&mut bridge, seq, body);
    let hover = answer(&mut bridge, 4);
    assert_eq!(hover["contents"]["value"], "```typescript\nconst x: 1\n```");
    assert_eq!(hover["range"], range(0, 6, 8));

    // No answer is not a failure; a failure has the first line of what the server said.
    ask(&mut bridge, 5, "textDocument/hover", at(0, 0));
    let (seq, _) = only(&mut bridge, "quickinfo");
    fail(&mut bridge, seq, "No content available.");
    assert_eq!(answer(&mut bridge, 5), Value::Null);
    ask(&mut bridge, 6, "textDocument/hover", at(0, 0));
    let (seq, _) = only(&mut bridge, "quickinfo");
    fail(
        &mut bridge,
        seq,
        "Error processing request. No Project.\nError: No Project.\n    at ThrowNoProject",
    );
    let said = bridge.for_the_client();
    assert_eq!(
        said[0]["error"],
        json!({"code": -32803, "message": "No Project."})
    );
    ask(&mut bridge, 7, "textDocument/unknown", at(0, 0));
    assert_eq!(bridge.for_the_client()[0]["error"]["code"], -32601);
    assert!(commands(&mut bridge).is_empty());
}

fn errors(name: &str, file: &str, found: Value) -> (String, Value) {
    (name.to_owned(), json!({"file": file, "diagnostics": found}))
}

/// What is wrong comes in three events; a check that a change stopped half way is asked again; other questions are answered
/// meanwhile.
#[test]
fn l2_what_is_wrong_in_a_document() {
    let mut bridge = with_a_document();
    ask(
        &mut bridge,
        2,
        "textDocument/diagnostic",
        json!({"textDocument": {"uri": A}}),
    );
    let (first, asked) = only(&mut bridge, "geterr");
    assert_eq!(asked, json!({"files": [PATH_A], "delay": 0}));
    ask(&mut bridge, 3, "textDocument/hover", at(0, 7));
    only(&mut bridge, "quickinfo");
    let (name, body) = errors("syntaxDiag", PATH_A, json!([]));
    event(&mut bridge, &name, body);
    event(
        &mut bridge,
        "requestCompleted",
        json!({"request_seq": first}),
    );
    let (second, _) = only(&mut bridge, "geterr");
    assert!(bridge.for_the_client().is_empty());

    let wrong = with(
        span(2, 6, 7),
        json!({
            "text": "Type 'number' is not 'string'.", "code": 2345, "category": "error", "source": "ts",
            "relatedInformation": [
                {"message": "Declared here.", "category": "message", "code": 1, "span": with(span(1, 7, 9), json!({"file": PATH_A}))},
                {"message": "Nowhere.", "category": "message", "code": 1},
            ],
        }),
    );
    let unused = with(
        span(1, 7, 9),
        json!({
            "text": "'x' is unused.", "code": 6133, "category": "suggestion", "reportsUnnecessary": {},
        }),
    );
    let old = with(
        span(2, 1, 5),
        json!({
            "text": "'send' is deprecated.", "code": 6385, "category": "suggestion", "reportsDeprecated": {},
        }),
    );
    for (name, body) in [
        errors("syntaxDiag", PATH_A, json!([])),
        errors("semanticDiag", PATH_A, json!([wrong])),
        errors("semanticDiag", "/project/src/other.ts", json!([unused])),
        errors("suggestionDiag", PATH_A, json!([unused, old])),
    ] {
        event(&mut bridge, &name, body);
    }
    event(
        &mut bridge,
        "requestCompleted",
        json!({"request_seq": first}),
    );
    assert!(bridge.for_the_client().is_empty(), "the end of the first");
    event(
        &mut bridge,
        "requestCompleted",
        json!({"request_seq": second}),
    );
    let found = answer(&mut bridge, 2);
    let items = found["items"].as_array().unwrap();
    let short: Vec<_> = items
        .iter()
        .map(|item| {
            (
                item["code"].as_u64().unwrap(),
                item["severity"].as_u64().unwrap(),
                item["tags"].clone(),
            )
        })
        .collect();
    let expected = [
        (2345, 1, json!([])),
        (6133, 4, json!([1])),
        (6385, 4, json!([2])),
    ];
    assert_eq!(short, expected);
    assert_eq!(items[0]["range"], range(1, 5, 6));
    let related =
        json!([{"location": {"uri": A, "range": range(0, 6, 8)}, "message": "Declared here."}]);
    assert_eq!(items[0]["relatedInformation"], related);
}

/// A check that is stopped again and again ends with a failure, not with a document that has no errors.
#[test]
fn l2_a_check_that_never_ends_is_no_answer() {
    let mut bridge = with_a_document();
    ask(
        &mut bridge,
        2,
        "textDocument/diagnostic",
        json!({"textDocument": {"uri": A}}),
    );
    for _ in 0..super::MOST_ATTEMPTS {
        assert!(bridge.for_the_client().is_empty());
        let (seq, _) = only(&mut bridge, "geterr");
        event(&mut bridge, "requestCompleted", json!({"request_seq": seq}));
    }
    assert!(commands(&mut bridge).is_empty());
    assert!(bridge.for_the_client()[0]["error"]["message"].is_string());

    // One that is taken back is not asked again.
    ask(
        &mut bridge,
        3,
        "textDocument/diagnostic",
        json!({"textDocument": {"uri": A}}),
    );
    let (seq, _) = only(&mut bridge, "geterr");
    tell(&mut bridge, "$/cancelRequest", json!({"id": 3}));
    event(&mut bridge, "requestCompleted", json!({"request_seq": seq}));
    assert!(commands(&mut bridge).is_empty());
    assert!(bridge.for_the_client().is_empty());
}

/// A project that is read is a work the client shows; files that changed on the disk are a reason to ask again.
#[test]
fn l2_the_events_that_the_client_hears_of() {
    let mut bridge = with_a_document();
    let project = json!({"projectName": "/project/api/tsconfig.json", "reason": "opened"});
    event(&mut bridge, "projectLoadingStart", project.clone());
    assert!(bridge.is_loading());
    let said = bridge.for_the_client();
    assert_eq!(said[0]["method"], "$/progress");
    let begins = json!({"kind": "begin", "title": "Loading api/tsconfig.json"});
    assert_eq!(said[0]["params"]["value"], begins);
    event(&mut bridge, "projectLoadingFinish", project.clone());
    assert!(!bridge.is_loading());
    let ends = bridge.for_the_client();
    assert_eq!(ends[0]["params"]["value"], json!({"kind": "end"}));
    assert_eq!(ends[0]["params"]["token"], said[0]["params"]["token"]);
    event(&mut bridge, "projectLoadingFinish", project);
    event(&mut bridge, "telemetry", json!("anything"));
    assert!(bridge.for_the_client().is_empty());
    event(
        &mut bridge,
        "projectsUpdatedInBackground",
        json!({"openFiles": []}),
    );
    let asked = bridge.for_the_client();
    assert_eq!(asked[0]["method"], "workspace/diagnostic/refresh");
    bridge.hear_the_client(json!({"jsonrpc": "2.0", "id": asked[0]["id"], "result": null}));
    assert!(commands(&mut bridge).is_empty());
}

/// Completion: what is replaced, the words a person types, a snippet, a name with an import; then the details of that one.
#[test]
fn l2_the_completion_and_its_details() {
    let mut params = at(1, 6);
    params["context"] = json!({"triggerKind": 2, "triggerCharacter": "."});
    let import = json!({
        "name": "Shape", "kind": "class", "kindModifiers": "export", "sortText": "16", "hasAction": true,
        "source": "/project/src/shape", "sourceDisplay": [{"text": "./shape", "kind": "text"}],
        "data": {"exportName": "Shape"},
    });
    let body = json!({"isIncomplete": true, "optionalReplacementSpan": span(2, 6, 9), "entries": [
        {"name": "size", "kind": "property", "kindModifiers": "optional,deprecated", "sortText": "11"},
        {"name": "length", "kind": "property", "sortText": "11", "insertText": "?.length", "replacementSpan": span(2, 5, 6)},
        {"name": "class", "kind": "JSX attribute", "sortText": "11", "insertText": "class={$1}", "isSnippet": true},
        {"name": "x", "kind": "const", "sortText": "11", "isRecommended": true},
        import,
        {"kind": "warning"},
    ]});
    let (asked, list) = question("textDocument/completion", params, "completionInfo", body);
    assert_eq!((&asked["line"], &asked["offset"]), (&json!(2), &json!(7)));
    assert_eq!(asked["triggerCharacter"], ".");
    assert_eq!(asked["triggerKind"], 2);
    assert_eq!(list["isIncomplete"], true);
    let items = list["items"].as_array().unwrap();
    let labels: Vec<_> = items
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["size?", "length", "class", "x", "Shape"]);
    let size = &items[0];
    assert_eq!(
        (&size["filterText"], &size["tags"]),
        (&json!("size"), &json!([1]))
    );
    let edit = json!({"insert": range(1, 5, 6), "replace": range(1, 5, 8), "newText": "size"});
    assert_eq!(size["textEdit"], edit);
    let edit = json!({"range": range(1, 4, 5), "newText": "?.length"});
    assert_eq!(items[1]["textEdit"], edit);
    assert_eq!(items[1]["filterText"], Value::Null, "the label says it");
    assert_eq!(items[2]["insertTextFormat"], 2);
    assert_eq!(
        (&items[3]["preselect"], &items[3]["kind"]),
        (&json!(true), &json!(21))
    );
    assert_eq!(items[4]["labelDetails"], json!({"description": "./shape"}));

    let edit = with(
        span(1, 1, 1),
        json!({"newText": "import { Shape } from \"./shape\";\n"}),
    );
    let elsewhere = json!({"fileName": "/project/src/other.ts", "textChanges": [edit]});
    let here = json!({"fileName": PATH_A, "textChanges": [edit]});
    let details = json!([{
        "name": "Shape", "kind": "class", "displayParts": [{"text": "class", "kind": ""}, {"text": " Shape", "kind": ""}],
        "documentation": [{"text": "A shape.", "kind": "text"}],
        "tags": [{"name": "since", "text": "2.0"}, {"name": "deprecated"}],
        "codeActions": [{"description": "Add import from \"./shape\"", "changes": [elsewhere, here]}],
    }]);
    let item = items[4].clone();
    let (asked, item) = question(
        "completionItem/resolve",
        item,
        "completionEntryDetails",
        details,
    );
    let name =
        json!({"name": "Shape", "source": "/project/src/shape", "data": {"exportName": "Shape"}});
    assert_eq!(
        asked,
        json!({"file": PATH_A, "line": 2, "offset": 7, "entryNames": [name]})
    );
    assert_eq!(item["detail"], "Add import from \"./shape\"\n\nclass Shape");
    assert_eq!(
        item["documentation"]["value"],
        "A shape.\n\n*@since* — 2.0\n\n*@deprecated*"
    );
    let edits =
        json!([{"range": range(0, 0, 0), "newText": "import { Shape } from \"./shape\";\n"}]);
    assert_eq!(item["additionalTextEdits"], edits);
    let (asked, _) = question(
        "completionItem/resolve",
        items[0].clone(),
        "completionEntryDetails",
        json!([]),
    );
    assert_eq!(
        asked["entryNames"],
        json!([{"name": "size"}]),
        "nothing that is not known"
    );
}

/// The mark of a private name stays where it is.
#[test]
fn l2_the_completion_of_a_private_name() {
    let mut bridge = Bridge::new("/project", "5.9.3");
    open(&mut bridge, A, 1, "this.#si");
    let (seq, _) = only(&mut bridge, "updateOpen");
    respond(&mut bridge, seq, json!(true));
    ask(&mut bridge, 2, "textDocument/completion", at(0, 8));
    let (seq, _) = only(&mut bridge, "completionInfo");
    respond(
        &mut bridge,
        seq,
        json!({"entries": [{"name": "#size", "kind": "property", "sortText": "11"}]}),
    );
    let item = &answer(&mut bridge, 2)["items"][0];
    let said = ["label", "insertText", "filterText"].map(|key| item[key].as_str().unwrap());
    assert_eq!(said, ["#size", "size", "size"]);
}

/// A signature is put together from its parts, with the places of the parameters in UTF-16; the rest of the arguments are of
/// the last parameter when it takes them.
#[test]
fn l2_the_signature_of_a_call() {
    let parameter = |text: &str| {
        json!({
            "name": text, "displayParts": [{"text": text, "kind": ""}], "documentation": "", "isOptional": false,
        })
    };
    let mut first = parameter("😀a: string");
    first["documentation"] = json!("The first.");
    let body = json!({
        "items": [{
            "isVariadic": true, "prefixDisplayParts": [{"text": "send(", "kind": ""}],
            "suffixDisplayParts": [{"text": "): void", "kind": ""}], "separatorDisplayParts": [{"text": ", ", "kind": ""}],
            "parameters": [first, parameter("...rest: number[]")], "documentation": "Sends.",
            "tags": [{"name": "param", "text": "a The first."}],
        }],
        "applicableSpan": span(2, 6, 7), "selectedItemIndex": 0, "argumentIndex": 4, "argumentCount": 5,
    });
    let mut params = at(1, 6);
    params["context"] = json!({"triggerKind": 2, "triggerCharacter": ",", "isRetrigger": false});
    let (asked, help) = question(
        "textDocument/signatureHelp",
        params.clone(),
        "signatureHelp",
        body,
    );
    assert_eq!(
        asked["triggerReason"],
        json!({"kind": "characterTyped", "triggerCharacter": ","})
    );
    let signature = &help["signatures"][0];
    assert_eq!(
        signature["label"],
        "send(😀a: string, ...rest: number[]): void"
    );
    assert_eq!(signature["parameters"][0]["label"], json!([5, 16]));
    assert_eq!(signature["parameters"][1]["label"], json!([18, 35]));
    assert_eq!(
        signature["parameters"][0]["documentation"]["value"],
        "The first."
    );
    assert_eq!(signature["documentation"]["value"], "Sends.");
    assert_eq!(
        (&signature["activeParameter"], &help["activeSignature"]),
        (&json!(1), &json!(0))
    );

    for (context, reason) in [
        (
            json!({"triggerKind": 1, "isRetrigger": false}),
            json!({"kind": "invoked"}),
        ),
        (
            json!({"triggerKind": 3, "isRetrigger": true}),
            json!({"kind": "retrigger"}),
        ),
        (
            json!({"triggerKind": 2, "triggerCharacter": ")", "isRetrigger": true}),
            json!({"kind": "retrigger", "triggerCharacter": ")"}),
        ),
    ] {
        params["context"] = context;
        let (asked, help) = question(
            "textDocument/signatureHelp",
            params.clone(),
            "signatureHelp",
            Value::Null,
        );
        assert_eq!(asked["triggerReason"], reason);
        assert_eq!(help, Value::Null);
    }
}

/// Where a name is declared, implemented and used.
#[test]
fn l2_the_places_of_a_name() {
    let file = |span: Value| with(span, json!({"file": PATH_A}));
    let declared = with(
        file(span(1, 7, 9)),
        json!({
            "contextStart": {"line": 1, "offset": 1}, "contextEnd": {"line": 1, "offset": 14},
        }),
    );
    let link = json!({"targetUri": A, "targetRange": range(0, 0, 13), "targetSelectionRange": range(0, 6, 8)});
    let body = json!({"definitions": [declared], "textSpan": span(2, 6, 7)});
    let (asked, found) = question(
        "textDocument/definition",
        at(1, 5),
        "definitionAndBoundSpan",
        body,
    );
    assert_eq!(asked, json!({"file": PATH_A, "line": 2, "offset": 6}));
    assert_eq!(found, json!([link]));
    for (method, command) in [
        ("textDocument/typeDefinition", "typeDefinition"),
        ("textDocument/implementation", "implementation"),
        (
            "custom/textDocument/sourceDefinition",
            "findSourceDefinition",
        ),
    ] {
        let (_, found) = question(
            method,
            at(1, 5),
            command,
            json!([declared, {"file": PATH_A}]),
        );
        assert_eq!(found, json!([link]), "{method}");
    }
    let refs = json!({"symbolName": "x", "refs": [
        with(file(span(1, 7, 9)), json!({"isWriteAccess": true, "isDefinition": true})),
        with(file(span(2, 6, 7)), json!({"isWriteAccess": false, "isDefinition": false})),
    ]});
    let (first, second) = (
        json!({"uri": A, "range": range(0, 6, 8)}),
        json!({"uri": A, "range": range(1, 5, 6)}),
    );
    let mut params = at(1, 5);
    params["context"] = json!({"includeDeclaration": true});
    let (_, found) = question(
        "textDocument/references",
        params.clone(),
        "references",
        refs.clone(),
    );
    assert_eq!(found, json!([first, second]));
    params["context"] = json!({"includeDeclaration": false});
    let (_, found) = question("textDocument/references", params, "references", refs);
    assert_eq!(found, json!([second]));

    let spans = json!([
        with(span(1, 7, 9), json!({"kind": "writtenReference"})),
        with(span(2, 6, 7), json!({"kind": "reference"}))
    ]);
    let body = json!([{"file": "/project/src/b.ts", "highlightSpans": spans}, {"file": PATH_A, "highlightSpans": spans}]);
    let (asked, found) = question(
        "textDocument/documentHighlight",
        at(1, 5),
        "documentHighlights",
        body,
    );
    assert_eq!(asked["filesToSearch"], json!([PATH_A]));
    assert_eq!(
        found,
        json!([{"range": range(0, 6, 8), "kind": 3}, {"range": range(1, 5, 6), "kind": 2}])
    );
}

/// A new name with what goes around it, in every file; a name that cannot be changed says why.
#[test]
fn l2_a_new_name() {
    let info = json!({"canRename": true, "displayName": "x", "triggerSpan": span(1, 7, 9)});
    let locs = json!([
        {"file": PATH_A, "locs": [span(1, 7, 9), with(span(2, 6, 7), json!({"prefixText": "x: "}))]},
        {"file": "/project/src/b.ts", "locs": [with(span(1, 1, 2), json!({"suffixText": " as x"}))]},
    ]);
    let body = json!({"info": info, "locs": locs});
    let (_, prepared) = question(
        "textDocument/prepareRename",
        at(0, 7),
        "rename",
        body.clone(),
    );
    assert_eq!(prepared, json!({"range": range(0, 6, 8)}));
    let mut params = at(0, 7);
    params["newName"] = json!("y");
    let (asked, edits) = question("textDocument/rename", params, "rename", body);
    assert_eq!(
        (&asked["findInStrings"], &asked["findInComments"]),
        (&json!(false), &json!(false))
    );
    let expected = json!({"changes": {
        A: [{"range": range(0, 6, 8), "newText": "y"}, {"range": range(1, 5, 6), "newText": "x: y"}],
        "file:///project/src/b.ts": [{"range": range(0, 0, 1), "newText": "y as x"}],
    }});
    assert_eq!(edits, expected);

    let mut bridge = with_a_document();
    ask(&mut bridge, 2, "textDocument/prepareRename", at(0, 0));
    let (seq, _) = only(&mut bridge, "rename");
    let info =
        json!({"canRename": false, "localizedErrorMessage": "You cannot rename this element."});
    respond(&mut bridge, seq, json!({"info": info, "locs": []}));
    let said = bridge.for_the_client();
    assert_eq!(
        said[0]["error"]["message"],
        "You cannot rename this element."
    );
}

/// The fixes of every problem of the place, each once; not the ones that install a package or make a file.
#[test]
fn l2_the_fixes_of_a_problem() {
    let problem = |code: Value, line: u32| json!({"range": range(line, 0, 4), "code": code});
    let params = json!({
        "textDocument": {"uri": A}, "range": range(1, 0, 0),
        "context": {"diagnostics": [
            problem(json!(2304), 1), problem(json!(2304), 1), problem(json!("no-undef"), 1), problem(json!(6133), 0),
        ]},
    });
    let mut bridge = with_a_document();
    ask(&mut bridge, 2, "textDocument/codeAction", params.clone());
    let (seq, asked) = only(&mut bridge, "getCodeFixes");
    assert_eq!(
        asked,
        json!({
            "file": PATH_A, "startLine": 2, "startOffset": 1, "endLine": 2, "endOffset": 5, "errorCodes": [2304],
        })
    );
    let changes = |text: &str| json!([{"fileName": PATH_A, "textChanges": [with(span(1, 1, 1), json!({"newText": text}))]}]);
    let fix = |name: &str, title: &str, changes: Value| json!({"fixName": name, "description": title, "changes": changes});
    let mut installs = fix("fixCannotFindModule", "Install '@types/node'", json!([]));
    installs["commands"] = json!([{"type": "install package"}]);
    let in_a_new_file = json!([{"fileName": "/project/src/new.ts", "textChanges": [
        {"start": {"line": 0, "offset": 0}, "end": {"line": 0, "offset": 0}, "newText": "x"},
    ]}]);
    respond(
        &mut bridge,
        seq,
        json!([
            fix("import", "Add import from \"./b\"", changes("b")),
            fix("import", "Add import from \"./c\"", changes("c")),
            fix("spelling", "Change spelling to 'sent'", changes("d")),
            installs,
            fix("moveToNewFile", "Create a file", in_a_new_file),
        ]),
    );
    let (seq, asked) = only(&mut bridge, "getCodeFixes");
    assert_eq!(asked["errorCodes"], json!([6133]));
    respond(
        &mut bridge,
        seq,
        json!([
            fix("unusedIdentifier", "Remove unused declaration", changes("")),
            fix("import", "Add import from \"./b\"", changes("b")),
        ]),
    );
    let found = answer(&mut bridge, 2);
    let short: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|action| {
            (
                action["title"].as_str().unwrap(),
                action["isPreferred"] == true,
            )
        })
        .collect();
    let expected = [
        ("Add import from \"./b\"", false),
        ("Add import from \"./c\"", false),
        ("Change spelling to 'sent'", true),
        ("Remove unused declaration", false),
    ];
    assert_eq!(short, expected);
    let edit = json!({"changes": {A: [{"range": range(0, 0, 0), "newText": "b"}]}});
    assert_eq!(found[0]["edit"], edit);
}

/// N16: the refactorings that the editor has none of its own for; what one changes is asked for when it is chosen.
#[test]
fn n16_the_refactorings_of_tsserver() {
    let selected =
        json!({"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 4}});
    let params = json!({
        "textDocument": {"uri": A}, "range": selected,
        "context": {"diagnostics": [{"range": range(1, 0, 4), "code": 2304}], "only": ["refactor"]},
    });
    let action = |name: &str, title: &str, kind: &str| json!({"name": name, "description": title, "kind": kind});
    let mut impossible = action("late", "Late", "refactor.rewrite.function.returnType");
    impossible["notApplicableReason"] = json!("no");
    let body = json!([
        {"name": "Extract Symbol", "description": "Extract function", "actions": [
            action("function_scope_0", "Extract to function in module scope", "refactor.extract.function"),
        ]},
        {"name": "Infer function return type", "description": "Infer function return type", "actions": [
            action("Infer function return type", "Infer function return type", "refactor.rewrite.function.returnType"),
            impossible,
        ]},
        {"name": "Old", "description": "Without a kind", "actions": [{"name": "old", "description": "Old"}]},
    ]);
    let part =
        json!({"file": PATH_A, "startLine": 2, "startOffset": 1, "endLine": 2, "endOffset": 5});
    let method = "textDocument/codeAction";
    let (asked, found) = question(method, params, "getApplicableRefactors", body);
    assert_eq!(
        asked,
        with(part.clone(), json!({"triggerReason": "invoked"}))
    );
    let name = "Infer function return type";
    let kind = "refactor.rewrite.function.returnType";
    let data = json!({"refactor": name, "action": name, "at": part});
    assert_eq!(found, json!([{"title": name, "kind": kind, "data": data}]));

    let changes = json!([{"fileName": PATH_A, "textChanges": [with(span(2, 5, 5), json!({"newText": ": void"}))]}]);
    let resolve = "codeAction/resolve";
    let body = json!({"edits": changes, "renameLocation": {"line": 1, "offset": 1}});
    let (asked, chosen) = question(resolve, found[0].clone(), "getEditsForRefactor", body);
    assert_eq!(asked, with(part, json!({"refactor": name, "action": name})));
    let edit = json!({"changes": {A: [{"range": range(1, 4, 4), "newText": ": void"}]}});
    assert_eq!((&chosen["edit"], &chosen["title"]), (&edit, &json!(name)));

    let mut bridge = with_a_document();
    for (id, body, why) in [
        (
            2,
            json!({"edits": [], "notApplicableReason": "Not here"}),
            "Not here",
        ),
        (
            3,
            json!({"edits": [{"fileName": "/project/new.ts", "textChanges": [
                {"start": {"line": 0, "offset": 0}, "end": {"line": 0, "offset": 0}, "newText": "x"},
            ]}]}),
            "The refactoring creates a file",
        ),
    ] {
        ask(&mut bridge, id, resolve, found[0].clone());
        let (seq, _) = only(&mut bridge, "getEditsForRefactor");
        respond(&mut bridge, seq, body);
        assert_eq!(bridge.for_the_client()[0]["error"]["message"], why);
    }
}

/// The corrections of the whole file are named at once and made when one is chosen.
#[test]
fn l2_the_order_of_the_imports() {
    let of = |version: &str, only: &str| {
        let mut bridge = Bridge::new("/project", version);
        let params = json!({"textDocument": {"uri": A}, "range": range(0, 0, 0), "context": {"only": [only]}});
        ask(&mut bridge, 2, "textDocument/codeAction", params);
        assert!(commands(&mut bridge).is_empty());
        answer(&mut bridge, 2)
    };
    let titles = |actions: &Value| {
        let titles = actions.as_array().unwrap().iter();
        titles
            .map(|action| action["title"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let all = of("5.9.3", "source");
    assert_eq!(
        titles(&all),
        ["Organize Imports", "Sort Imports", "Remove Unused Imports"]
    );
    assert_eq!(
        titles(&of("5.9.3", "source.organizeImports")),
        ["Organize Imports"]
    );
    assert_eq!(titles(&of("4.8.4", "source")), ["Organize Imports"]);

    let body =
        json!([{"fileName": PATH_A, "textChanges": [with(span(1, 1, 5), json!({"newText": ""}))]}]);
    let (asked, action) = question(
        "codeAction/resolve",
        all[1].clone(),
        "organizeImports",
        body,
    );
    let scope = json!({"type": "file", "args": {"file": PATH_A}});
    assert_eq!(asked, json!({"scope": scope, "mode": "SortAndCombine"}));
    assert_eq!(action["edit"]["changes"][A][0]["range"], range(0, 0, 4));
    let (_, action) = question(
        "codeAction/resolve",
        all[0].clone(),
        "organizeImports",
        json!([]),
    );
    assert_eq!(action["edit"], json!({"changes": {}}), "in order already");
}

/// A declaration as `tsserver` says it.
fn item(name: &str, kind: &str, spans: Value, named: Value, children: Value) -> Value {
    json!({
        "text": name, "kind": kind, "kindModifiers": "", "spans": spans, "nameSpan": named, "childItems": children,
    })
}

/// The symbols of a file in which `tsserver` found these declarations.
fn declared(text: &str, declarations: Value) -> Value {
    let mut bridge = Bridge::new("/project", "5.9.3");
    open(&mut bridge, A, 1, text);
    let (seq, _) = only(&mut bridge, "updateOpen");
    respond(&mut bridge, seq, json!(true));
    ask(
        &mut bridge,
        2,
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": A}}),
    );
    let (seq, asked) = only(&mut bridge, "navtree");
    assert_eq!(asked, json!({"file": PATH_A}));
    let file = json!([span(1, 1, 2)]);
    let file = item("\"a\"", "module", file, Value::Null, declarations);
    respond(&mut bridge, seq, file);
    answer(&mut bridge, 2)
}

/// The name, the kind and the place of each symbol.
fn short(symbols: &Value) -> Vec<String> {
    let symbols = symbols.as_array().unwrap().iter();
    let of = symbols.map(|symbol| {
        let start = &symbol["selectionRange"]["start"];
        format!(
            "{} {} {}:{}",
            symbol["name"].as_str().unwrap(),
            symbol["kind"],
            start["line"],
            start["character"]
        )
    });
    of.collect()
}

/// `tsserver` joins the namespaces of one name with what is in them, so an interface in both has a place in each: every
/// part has its own, as the text does.
#[test]
fn l2_what_is_in_a_declaration_is_where_its_text_is() {
    let text = "namespace N { interface I { a: 1 } }\nnamespace N { interface I { b: 1 } }\n";
    let in_both = |start, end| json!([span(1, start, end), span(2, start, end)]);
    let member = |name, line| {
        let named = span(line, 29, 30);
        item(
            name,
            "property",
            json!([span(line, 29, 33)]),
            named,
            json!([]),
        )
    };
    let members = json!([member("a", 1), member("b", 2)]);
    let inner = item("I", "interface", in_both(15, 35), span(1, 25, 26), members);
    let outer = item(
        "N",
        "module",
        in_both(1, 37),
        span(1, 11, 12),
        json!([inner]),
    );
    let found = declared(text, json!([outer]));
    assert_eq!(short(&found), ["N 2 0:10", "N 2 1:10"]);
    for (line, member) in ["a 7 0:28", "b 7 1:28"].into_iter().enumerate() {
        let inner = &found[line]["children"];
        assert_eq!(short(inner), [format!("I 11 {line}:24")]);
        assert_eq!(short(&inner[0]["children"]), [member]);
    }
}

/// The declarations of a file: an interface in two places is two of them, each with its members; an import and a function
/// without a name are none.
#[test]
fn l2_the_declarations_of_a_file() {
    let text = "interface A { a: 1 }\ninterface A { b: 1 }\nrun(() => { function in_it() {} });\nclass B { private constructor() {} }\n";
    let none = || json!([]);
    let members = json!([
        item(
            "a",
            "property",
            json!([span(1, 15, 19)]),
            span(1, 15, 16),
            none()
        ),
        item(
            "b",
            "property",
            json!([span(2, 15, 19)]),
            span(2, 15, 16),
            none()
        ),
    ]);
    let in_it = item(
        "in_it",
        "function",
        json!([span(3, 13, 32)]),
        span(3, 22, 27),
        none(),
    );
    let constructor = item(
        "constructor",
        "constructor",
        json!([span(4, 11, 35)]),
        Value::Null,
        none(),
    );
    let children = json!([
        item("fs", "alias", json!([span(1, 1, 2)]), span(1, 1, 2), none()),
        item(
            "A",
            "interface",
            json!([span(1, 1, 21), span(2, 1, 21)]),
            span(1, 11, 12),
            members
        ),
        item(
            "<function>",
            "function",
            json!([span(3, 5, 34)]),
            Value::Null,
            json!([in_it])
        ),
        item(
            "<function>",
            "function",
            json!([span(3, 5, 34)]),
            Value::Null,
            none()
        ),
        item(
            "B",
            "class",
            json!([span(4, 1, 37)]),
            span(4, 7, 8),
            json!([constructor])
        ),
    ]);
    let found = declared(text, children);
    assert_eq!(
        short(&found),
        ["A 11 0:10", "A 11 1:10", "<function> 12 2:4", "B 5 3:6"]
    );
    assert_eq!(short(&found[0]["children"]), ["a 7 0:14"]);
    assert_eq!(short(&found[1]["children"]), ["b 7 1:14"]);
    assert_eq!(short(&found[2]["children"]), ["in_it 12 2:21"]);
    assert_eq!(short(&found[3]["children"]), ["constructor 9 3:18"]);
    assert_eq!(
        found[3]["children"][0]["range"],
        range(3, 10, 34),
        "with its modifiers"
    );
}

/// The names of the project, the hints by an offset and a length, the calls of a function.
#[test]
fn l2_the_rest_of_the_questions() {
    let item = with(
        span(1, 7, 9),
        json!({"file": PATH_A, "name": "x", "kind": "const", "containerName": "a", "matchKind": "exact"}),
    );
    let imported = with(
        span(1, 7, 9),
        json!({"file": PATH_A, "name": "y", "kind": "alias"}),
    );
    let (asked, found) = question(
        "workspace/symbol",
        json!({"query": "x"}),
        "navto",
        json!([item, imported]),
    );
    assert_eq!(asked, json!({"searchValue": "x", "maxResultCount": 1000}));
    let location = json!({"uri": A, "range": range(0, 6, 8)});
    assert_eq!(
        found,
        json!([{"name": "x", "kind": 14, "containerName": "a", "location": location}])
    );

    let params = json!({"textDocument": {"uri": A}, "range": {
        "start": {"line": 1, "character": 0}, "end": {"line": 2, "character": 0},
    }});
    let body = json!([
        {"text": "to:", "position": {"line": 2, "offset": 6}, "kind": "Parameter", "whitespaceAfter": true},
        {"text": "", "displayParts": [{"text": ": "}, {"text": "string"}], "position": {"line": 2, "offset": 7}, "kind": "Type", "whitespaceBefore": true},
        {"text": "= 0", "position": {"line": 2, "offset": 8}, "kind": "Enum"},
    ]);
    let (asked, hints) = question("textDocument/inlayHint", params, "provideInlayHints", body);
    // The emoji of the first line is two units.
    assert_eq!(asked, json!({"file": PATH_A, "start": 15, "length": 9}));
    let short: Vec<_> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|hint| {
            (
                hint["label"].as_str().unwrap(),
                hint["kind"].as_u64(),
                hint["position"]["character"].as_u64(),
            )
        })
        .collect();
    assert_eq!(
        short,
        [
            ("to:", Some(2), Some(5)),
            (": string", Some(1), Some(6)),
            ("= 0", None, Some(7))
        ]
    );

    let function = |name: &str| {
        json!({
            "name": name, "kind": "function", "file": PATH_A, "span": span(2, 1, 9), "selectionSpan": span(2, 1, 5), "containerName": "a",
        })
    };
    let (_, start) = question(
        "textDocument/prepareCallHierarchy",
        at(1, 1),
        "prepareCallHierarchy",
        function("send"),
    );
    let expected = json!([{
        "name": "send", "kind": 12, "detail": "a", "uri": A, "range": range(1, 0, 8), "selectionRange": range(1, 0, 4),
    }]);
    assert_eq!(start, expected);
    let (_, start) = question(
        "textDocument/prepareCallHierarchy",
        at(1, 1),
        "prepareCallHierarchy",
        json!([function("send")]),
    );
    assert_eq!(start, expected);
    for (method, command, end) in [
        (
            "callHierarchy/incomingCalls",
            "provideCallHierarchyIncomingCalls",
            "from",
        ),
        (
            "callHierarchy/outgoingCalls",
            "provideCallHierarchyOutgoingCalls",
            "to",
        ),
    ] {
        let body = json!([{end: function("other"), "fromSpans": [span(2, 1, 5)]}]);
        let (asked, calls) = question(method, json!({"item": start[0]}), command, body);
        assert_eq!(asked, json!({"file": PATH_A, "line": 2, "offset": 1}));
        assert_eq!(calls[0][end]["name"], "other");
        assert_eq!(calls[0]["fromRanges"], json!([range(1, 0, 4)]));
    }
}

/// What is not the protocol does no harm.
#[test]
fn l2_messages_that_say_nothing() {
    let mut bridge = with_a_document();
    for message in [
        json!(null),
        json!([]),
        json!("text"),
        json!({"type": "event", "event": "semanticDiag", "body": "text"}),
        json!({"type": "event", "event": "projectLoadingFinish"}),
        json!({"type": "response"}),
    ] {
        bridge.hear_the_server(message);
    }
    assert!(commands(&mut bridge).is_empty());
    assert_eq!(super::numbers("5.9.3"), [5, 9]);
    assert_eq!(super::numbers("6.0-beta"), [6, 0]);
    assert_eq!(super::numbers("next"), [0, 0]);
}
