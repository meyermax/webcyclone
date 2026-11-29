//! The questions of step 7 against a server that the test plays: places of names (NAV-3), renaming and
//! the code actions (NAV-4), the diagnostics it is asked for (NAV-5), formatting by the server and by
//! Prettier (ED-6), the symbols of a document and of the project (NAV-6). Positions in UTF-16 after the
//! emoji and the Cyrillic of the files.

use std::time::Duration;

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_core::{
    SearchUpdate,
    api::{
        diagnostics::{DiagnosticTag, Severity},
        documents::{DocumentEdits, Indentation},
        languages::{CodeActionKind, RenameAnswer, RenameCheck, SymbolKind, Target},
        search::{SearchKind, SearchOptions, SearchTarget},
        text::{Position, Range, TextEdit},
    },
};

use crate::support::{Client, MAIN, MAIN_TEXT, OTHER, Server, describe, uri};

fn range(start: (u32, u32), end: (u32, u32)) -> Range {
    Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1))
}

fn lsp_range(start: (u32, u32), end: (u32, u32)) -> Value {
    json!({"start": {"line": start.0, "character": start.1}, "end": {"line": end.0, "character": end.1}})
}

/// The main file of a trusted project with a `tsconfig.json`, and the server that said hello.
fn started(cx: &mut TestAppContext) -> (Client, Server) {
    let (client, server) = Client::started(cx);
    server.heard();
    (client, server)
}

#[gpui_kit::test]
fn nav3_a_declaration_is_the_place_of_its_name_also_outside_of_the_project(
    cx: &mut TestAppContext,
) {
    let (client, server) = started(cx);
    let document = client.document(MAIN);
    let caret = client.host.documents.after(MAIN, "let us");
    let asked = client
        .host
        .calls
        .locate(&document, caret, Target::Declaration)
        .unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/definition");
    assert_eq!(
        question["params"]["position"],
        json!({"line": 1, "character": 6})
    );
    let link = |path: &str, at: Value| {
        json!({
            "targetUri": path,
            "targetRange": lsp_range((0, 0), (3, 1)),
            "targetSelectionRange": at,
            "originSelectionRange": lsp_range((1, 4), (1, 8)),
        })
    };
    server.answer(
        &question["id"],
        json!([
            link(&uri(OTHER), lsp_range((1, 13), (1, 14))),
            link(
                "file:///downloads/typescript/package/lib/lib.es5.d.ts",
                lsp_range((7, 10), (7, 16))
            ),
        ]),
    );
    let answer = client.result(asked, cx).unwrap().unwrap();
    assert_eq!(answer.provider, "lsp.typescript");
    let found: Vec<(String, Range)> = answer
        .value
        .into_iter()
        .map(|at| (at.path, at.range))
        .collect();
    assert_eq!(
        found,
        [
            (OTHER.to_owned(), range((1, 13), (1, 14))),
            (
                "/downloads/typescript/package/lib/lib.es5.d.ts".to_owned(),
                range((7, 10), (7, 16))
            ),
        ]
    );

    // An implementation as a `Location`; a type the server does not know is nothing.
    let asked = client
        .host
        .calls
        .locate(&document, caret, Target::Implementation)
        .unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/implementation");
    server.answer(
        &question["id"],
        json!({"uri": uri(MAIN), "range": lsp_range((0, 6), (0, 8))}),
    );
    let answer = client.result(asked, cx).unwrap().unwrap();
    assert_eq!(answer.value[0].range, range((0, 6), (0, 8)));
    let asked = client
        .host
        .calls
        .locate(&document, caret, Target::TypeDefinition)
        .unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/typeDefinition");
    server.answer(&question["id"], Value::Null);
    assert!(
        client.result(asked, cx).unwrap().is_none(),
        "nothing to say"
    );
}

/// A jump right after the first file opened waits for the server to say hello instead of being told that
/// it does not run; the implementations, like the usages, see a package where nothing is open (NAV-3).
#[gpui_kit::test]
fn nav3_a_jump_waits_for_a_server_that_starts_and_the_implementations_see_every_package(
    cx: &mut TestAppContext,
) {
    let client = Client::trusted(cx);
    client.host.documents.open(MAIN);
    cx.run_until_parked();
    let server = client.server();
    let document = client.document(MAIN);
    let caret = client.host.documents.after(MAIN, "let us");
    let calls = &client.host.calls;
    let asked = client.spawn(
        calls.locate(&document, caret, Target::Declaration).unwrap(),
        cx,
    );
    let initialize = server.take_request("initialize");
    assert_eq!(server.methods(), Vec::<String>::new(), "it waits for hello");
    server.answer(
        &initialize["id"],
        json!({
            "capabilities": {"textDocumentSync": {"openClose": true, "change": 2, "save": true}},
            "serverInfo": {"name": "typescript-go", "version": "7.0.2"},
        }),
    );
    cx.run_until_parked();
    let question = server.take_request("textDocument/definition");
    server.answer(
        &question["id"],
        json!([{"uri": uri(OTHER), "range": lsp_range((1, 13), (1, 14))}]),
    );
    let answer = asked.take(cx).unwrap().unwrap();
    assert_eq!(answer.value[0].path, OTHER);

    let documents = &client.host.documents;
    documents.add_file("tsconfig.json", "{}");
    documents.add_file("packages/второй/tsconfig.json", "{}");
    documents.add_file(
        "packages/второй/src/глубокий.ts",
        "export class Глубокий {}\n",
    );
    // The configurations are looked for again when one changes (files-changed): here the first question
    // about the whole project looks for them.
    let asked = calls
        .locate(&document, caret, Target::Implementation)
        .unwrap();
    cx.run_until_parked();
    let heard = server.heard();
    let described: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(
        described,
        ["textDocument/didOpen", "textDocument/implementation"],
        "the package gets its file for the question"
    );
    assert_eq!(
        heard[0]["params"]["textDocument"]["uri"],
        uri("packages/второй/src/глубокий.ts")
    );
    server.answer(
        &heard[1]["id"],
        json!([{"uri": uri("packages/второй/src/глубокий.ts"), "range": lsp_range((0, 13), (0, 21))}]),
    );
    let answer = client.result(asked, cx).unwrap().unwrap();
    assert_eq!(answer.value[0].path, "packages/второй/src/глубокий.ts");
    let closed = server.take_request("textDocument/didClose");
    assert_eq!(
        closed["params"]["textDocument"]["uri"],
        uri("packages/второй/src/глубокий.ts")
    );
}

/// The usages and the renaming see a package where nothing is open: the plugin gives the server a file of
/// every `tsconfig.json` whose project has no open document for the question, and closes it when the
/// answer comes: TypeScript 7.0.2 keeps the project of an open file only (docs/decisions/0033).
#[gpui_kit::test]
fn nav3_usages_are_asked_while_every_project_has_an_open_file(cx: &mut TestAppContext) {
    let (client, server) = started(cx);
    let documents = &client.host.documents;
    documents.add_file("tsconfig.json", "{}");
    documents.add_file("packages/второй/tsconfig.json", "{}");
    documents.add_file(
        "packages/второй/src/глубокий.ts",
        "export const глубокий = 1;\n",
    );
    documents.add_file("packages/второй/src/z.d.ts", "declare const z: 1;\n");
    documents.add_file("node_modules/pkg/tsconfig.json", "{}");
    documents.add_file("node_modules/pkg/index.ts", "export {};\n");
    let document = client.document(MAIN);
    let caret = documents.after(MAIN, "let us");
    let asked = client
        .host
        .calls
        .locate(&document, caret, Target::Usages)
        .unwrap();
    cx.run_until_parked();
    let heard = server.heard();
    let described: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(
        described,
        [
            "textDocument/didOpen",
            "workspace/didChangeConfiguration",
            "textDocument/references"
        ],
        "the main file is open already: only the package gets its file"
    );
    assert_eq!(
        heard[0]["params"]["textDocument"]["uri"],
        uri("packages/второй/src/глубокий.ts")
    );
    assert_eq!(
        heard[0]["params"]["textDocument"]["text"],
        "export const глубокий = 1;\n"
    );
    assert_eq!(
        heard[2]["params"]["context"],
        json!({"includeDeclaration": true})
    );
    server.answer(
        &heard[2]["id"],
        json!([
            {"uri": uri(MAIN), "range": lsp_range((1, 4), (1, 8))},
            {"uri": uri("packages/второй/src/глубокий.ts"), "range": lsp_range((0, 13), (0, 21))},
        ]),
    );
    let answer = client.result(asked, cx).unwrap().unwrap();
    let paths: Vec<&str> = answer.value.iter().map(|at| at.path.as_str()).collect();
    assert_eq!(paths, [MAIN, "packages/второй/src/глубокий.ts"]);
    let closed = server.take_request("textDocument/didClose");
    assert_eq!(
        closed["params"]["textDocument"]["uri"],
        uri("packages/второй/src/глубокий.ts")
    );

    // Again for the next question; a question that is dropped closes it too.
    let asked = client
        .host
        .calls
        .locate(&document, caret, Target::Usages)
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        server.methods(),
        ["textDocument/didOpen", "textDocument/references"]
    );
    drop(asked);
    cx.run_until_parked();
    assert_eq!(
        server.methods(),
        ["$/cancelRequest", "textDocument/didClose"]
    );

    // The editor opens the file meanwhile: its copy takes the place of the one of the plugin.
    let asked = client
        .host
        .calls
        .locate(&document, caret, Target::Usages)
        .unwrap();
    cx.run_until_parked();
    server.heard();
    documents.open("packages/второй/src/глубокий.ts");
    cx.run_until_parked();
    assert_eq!(
        server.methods(),
        ["textDocument/didClose", "textDocument/didOpen"]
    );
    drop(asked);
    cx.run_until_parked();
    assert_eq!(
        server.methods(),
        ["$/cancelRequest"],
        "not closed: the editor has it"
    );
}

#[gpui_kit::test]
fn nav4_a_rename_is_checked_asked_and_made_for_the_versions_of_the_question(
    cx: &mut TestAppContext,
) {
    let (client, server) = started(cx);
    let documents = &client.host.documents;
    let calls = &client.host.calls;
    let document = client.document(MAIN);
    let caret = documents.after(MAIN, "let us");

    // What the field shows first.
    let asked = calls.prepare_rename(&document, caret).unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/prepareRename");
    server.answer(
        &question["id"],
        json!({"range": lsp_range((1, 4), (1, 8)), "placeholder": "user"}),
    );
    let answer = client.result(asked, cx).unwrap().unwrap();
    let RenameCheck::Possible(target) = answer.value else {
        panic!("{:?}", answer.value);
    };
    assert_eq!(
        (target.range, target.placeholder.as_str()),
        (range((1, 4), (1, 8)), "user")
    );

    // A range alone: the placeholder is the text there, after the emoji.
    let asked = calls.prepare_rename(&document, caret).unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/prepareRename");
    server.answer(&question["id"], lsp_range((0, 6), (0, 8)));
    let RenameCheck::Possible(target) = client.result(asked, cx).unwrap().unwrap().value else {
        panic!();
    };
    assert_eq!(target.placeholder, "👋");

    // The refusal of the server is a text of the plugin, with its reason.
    let asked = calls.prepare_rename(&document, caret).unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/prepareRename");
    server.say(json!({"jsonrpc": "2.0", "id": question["id"], "error": {"code": -32803, "message": "You cannot rename this element."}}));
    let RenameCheck::Refused(refused) = client.result(asked, cx).unwrap().unwrap().value else {
        panic!();
    };
    let text = calls.refusal("lsp.typescript", &refused, "en");
    assert_eq!(
        text,
        "This cannot be renamed: You cannot rename this element."
    );

    // Not a name: the server is not asked.
    let asked = calls
        .rename("lsp.typescript", &document, caret, "1 x")
        .unwrap();
    let RenameAnswer::Refused(refused) = client.result(asked, cx).unwrap() else {
        panic!();
    };
    assert_eq!(
        calls.refusal("lsp.typescript", &refused, "en"),
        "“1 x” is not a name"
    );
    let asked = calls
        .rename("lsp.typescript", &document, caret, "class")
        .unwrap();
    let RenameAnswer::Refused(refused) = client.result(asked, cx).unwrap() else {
        panic!();
    };
    assert_eq!(
        calls.refusal("lsp.typescript", &refused, "en"),
        "“class” is a reserved word"
    );
    assert_eq!(server.methods(), Vec::<String>::new());

    // The edits: the open file with the version the server had when asked, another file without one.
    let asked = calls
        .rename("lsp.typescript", &document, caret, "пользователь")
        .unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/rename");
    assert_eq!(question["params"]["newName"], "пользователь");
    let asked_version = client.document(MAIN).version;
    // The user types meanwhile: the edits stay for the text they were made for.
    documents.type_after(MAIN, "user.", "x");
    cx.run_until_parked();
    let edit = |at: Value| json!({"range": at, "newText": "пользователь"});
    server.answer(
        &question["id"],
        json!({"changes": {
            uri(MAIN): [edit(lsp_range((1, 4), (1, 8))), edit(lsp_range((2, 0), (2, 4)))],
            uri(OTHER): [edit(lsp_range((1, 0), (1, 4)))],
        }}),
    );
    let RenameAnswer::Edits(mut edits) = client.result(asked, cx).unwrap() else {
        panic!();
    };
    edits.sort_by(|a, b| a.path.cmp(&b.path));
    let made: Vec<(&str, Option<u32>, usize)> = edits
        .iter()
        .map(
            |DocumentEdits {
                 path,
                 version,
                 edits,
             }| (path.as_str(), *version, edits.len()),
        )
        .collect();
    assert_eq!(made, [(OTHER, None, 1), (MAIN, Some(asked_version), 2)]);
    // The core refuses them: the text is another one, nothing is changed.
    let documents = client.host.documents.clone();
    let applied = client.result(
        async move { webcyclone_core::api::documents::Documents::apply(&documents, edits).await },
        cx,
    );
    assert_eq!(applied.unwrap_err().code, "documents.stale");
    assert!(
        client
            .host
            .documents
            .file(OTHER)
            .unwrap()
            .contains("export const x")
    );
}

/// The diagnostics are asked after a pause in typing, the active document first; the next change cancels
/// what was asked about the text before it. What is said goes to the store with its version.
#[gpui_kit::test]
fn nav5_the_diagnostics_are_asked_after_a_pause_and_published_with_their_version(
    cx: &mut TestAppContext,
) {
    let (client, server) = started(cx);
    let documents = &client.host.documents;
    documents.open(OTHER);
    documents.select(range((0, 0), (0, 0))); // OTHER is active: the last one opened
    cx.run_until_parked();
    server.heard();
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(server.methods(), Vec::<String>::new(), "typing may go on");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let first = server.take_request("textDocument/diagnostic");
    assert_eq!(
        first["params"]["textDocument"]["uri"],
        uri(OTHER),
        "the active one first"
    );

    // A change before the answer: the question is cancelled, and asked again after a pause.
    documents.type_after(MAIN, "user.", "и");
    cx.run_until_parked();
    let heard = server.heard();
    let described: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(described, ["textDocument/didChange", "$/cancelRequest"]);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let again = server.take_request("textDocument/diagnostic");
    server.answer(&again["id"], json!({"kind": "full", "items": []}));
    cx.run_until_parked();
    let main = server.take_request("textDocument/diagnostic");
    assert_eq!(main["params"]["textDocument"]["uri"], uri(MAIN));
    let version = client.document(MAIN).version;
    server.answer(&main["id"], json!({"kind": "full", "items": [
        {"range": lsp_range((1, 13), (1, 16)), "severity": 1, "code": 2322, "source": "ts", "message": "Тип 😀"},
        {"range": lsp_range((0, 6), (0, 8)), "severity": 2, "code": 6133, "message": "unused", "tags": [1]},
        {"range": lsp_range((2, 0), (2, 4)), "severity": 4, "message": "old", "tags": [2],
         "relatedInformation": [{"location": {"uri": uri(OTHER), "range": lsp_range((1, 0), (1, 6))}, "message": "here"}]},
    ]}));
    cx.run_until_parked();
    let published = client.host.services.diagnostics.of(MAIN);
    let [published] = &published[..] else {
        panic!("{published:?}");
    };
    assert_eq!(published.provider, "lsp.typescript");
    assert_eq!(published.version, Some(version));
    let seen: Vec<(Range, Severity, Option<&str>, &[DiagnosticTag])> = published
        .diagnostics
        .iter()
        .map(|found| {
            (
                found.range,
                found.severity,
                found.code.as_deref(),
                &found.tags[..],
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (
                range((1, 13), (1, 16)),
                Severity::Error,
                Some("2322"),
                &[][..]
            ),
            (
                range((0, 6), (0, 8)),
                Severity::Warning,
                Some("6133"),
                &[DiagnosticTag::Unnecessary][..]
            ),
            (
                range((2, 0), (2, 4)),
                Severity::Hint,
                None,
                &[DiagnosticTag::Deprecated][..]
            ),
        ]
    );
    let related = &published.diagnostics[2].related[0];
    assert_eq!(
        (related.location.path.as_str(), related.message.as_str()),
        (OTHER, "here")
    );

    // Closed: taken back.
    documents.close(MAIN);
    cx.run_until_parked();
    assert!(client.host.services.diagnostics.of(MAIN).is_empty());
}

/// Alt+Enter: the code actions of the place with what is wrong there; an action is made with the
/// versions of the question; a command of an action runs at the server.
#[gpui_kit::test]
fn nav4_the_code_actions_know_the_diagnostics_under_the_caret(cx: &mut TestAppContext) {
    let (client, server) = started(cx);
    let calls = &client.host.calls;
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let pull = server.take_request("textDocument/diagnostic");
    let unknown = json!({"range": lsp_range((2, 0), (2, 4)), "severity": 1, "code": 2304, "message": "Cannot find name 'user'."});
    let other = json!({"range": lsp_range((0, 6), (0, 8)), "severity": 1, "message": "other"});
    server.answer(
        &pull["id"],
        json!({"kind": "full", "items": [unknown, other]}),
    );
    cx.run_until_parked();

    let document = client.document(MAIN);
    let caret = client.host.documents.after(MAIN, "\nus");
    let asked = calls
        .code_actions(&document, Range::at(caret), None)
        .unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/codeAction");
    assert_eq!(
        question["params"]["context"]["diagnostics"],
        json!([unknown]),
        "the one under the caret"
    );
    assert!(question["params"]["context"].get("only").is_none());
    let import = json!({"changes": {uri(MAIN): [{"range": lsp_range((0, 0), (0, 0)), "newText": "import { user } from \"./u\";\n"}]}});
    server.answer(&question["id"], json!([
        {"title": "Add import from \"./u\"", "kind": "quickfix", "isPreferred": true, "edit": import},
        {"title": "Disabled", "kind": "refactor", "disabled": {"reason": "no"}},
        {"title": "Run a command", "command": "_typescript.applyFix", "arguments": [1]},
        {"title": "Organize Imports", "kind": "source.organizeImports", "edit": {"changes": {}}},
    ]));
    let answer = client.result(asked, cx).unwrap().unwrap();
    let actions: Vec<(&str, CodeActionKind, bool)> = answer
        .value
        .iter()
        .map(|action| (action.title.as_str(), action.kind, action.preferred))
        .collect();
    assert_eq!(
        actions,
        [
            ("Add import from \"./u\"", CodeActionKind::QuickFix, true),
            ("Run a command", CodeActionKind::QuickFix, false),
            ("Organize Imports", CodeActionKind::OrganizeImports, false),
        ]
    );
    let resolved = calls
        .resolve_code_action(&answer.provider, &document, &answer.value[0].data)
        .unwrap();
    let edits = client.result(resolved, cx).unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(
        (edits[0].path.as_str(), edits[0].version),
        (MAIN, Some(document.version))
    );
    assert_eq!(
        edits[0].edits,
        [TextEdit::new(
            range((0, 0), (0, 0)),
            "import { user } from \"./u\";\n".to_owned()
        )]
    );

    // A command: the server applies its edits itself.
    let resolved = calls
        .resolve_code_action(&answer.provider, &document, &answer.value[1].data)
        .unwrap();
    cx.run_until_parked();
    let command = server.take_request("workspace/executeCommand");
    assert_eq!(
        command["params"],
        json!({"command": "_typescript.applyFix", "arguments": [1]})
    );
    server.answer(&command["id"], Value::Null);
    assert!(client.result(resolved, cx).unwrap().is_empty());

    // Optimize Imports asks for its kind only; the actions of before are gone.
    let asked = calls
        .code_actions(
            &document,
            Range::at(Position::new(0, 0)),
            Some(CodeActionKind::OrganizeImports),
        )
        .unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/codeAction");
    assert_eq!(
        question["params"]["context"]["only"],
        json!(["source.organizeImports"])
    );
    let organize = json!({"changes": {uri(MAIN): [{"range": lsp_range((0, 0), (0, 0)), "newText": "// imports\n"}]}});
    server.answer(
        &question["id"],
        json!([{"title": "Organize Imports", "kind": "source.organizeImports", "edit": organize}]),
    );
    let organized = client.result(asked, cx).unwrap().unwrap();
    assert_eq!(organized.value[0].kind, CodeActionKind::OrganizeImports);
    let old = calls
        .resolve_code_action(&answer.provider, &document, &answer.value[0].data)
        .unwrap();
    assert!(
        client.result(old, cx).is_err(),
        "an action of an older answer"
    );
}

#[gpui_kit::test]
fn ed6_the_server_formats_the_whole_document_with_its_indentation(cx: &mut TestAppContext) {
    let (client, server) = started(cx);
    let documents = &client.host.documents;
    documents.set_indentation(
        MAIN,
        Indentation {
            size: 3,
            tabs: true,
        },
    );
    cx.run_until_parked();
    server.heard();
    let document = client.document(MAIN);
    let asked = client.spawn(client.host.calls.format(&document, None).unwrap(), cx);
    let question = server.take_request("textDocument/formatting");
    assert_eq!(
        question["params"]["options"],
        json!({"tabSize": 3, "insertSpaces": false})
    );
    server.answer(
        &question["id"],
        json!([{"range": lsp_range((1, 0), (1, 0)), "newText": "\t"}]),
    );
    let answer = asked.take(cx).unwrap().unwrap();
    assert_eq!(
        answer.provider, "lsp.typescript",
        "Prettier is not in the project"
    );
    assert_eq!(
        answer.value,
        [TextEdit::new(range((1, 0), (1, 0)), "\t".to_owned())]
    );

    // A range is not formatted at this stage.
    let asked = client
        .host
        .calls
        .format(&document, Some(range((0, 0), (1, 0))))
        .unwrap();
    assert!(client.result(asked, cx).unwrap().is_none());
    assert_eq!(server.methods(), Vec::<String>::new());
}

/// Prettier of a trusted project formats first, as a process of the plugin; its error is the answer.
#[gpui_kit::test]
fn ed6_prettier_of_a_trusted_project_formats_and_its_error_is_the_answer(cx: &mut TestAppContext) {
    let (client, server) = started(cx);
    let documents = &client.host.documents;
    documents.add_file(
        "node_modules/prettier/package.json",
        r#"{"name": "prettier", "bin": {"prettier": "./bin/prettier.cjs"}}"#,
    );
    client.host.processes.add_program("node");
    let document = client.document(MAIN);
    let asked = client.spawn(client.host.calls.format(&document, None).unwrap(), cx);
    let started = client.host.processes.started();
    let prettier = started.last().unwrap();
    assert_eq!(prettier.command.program, "node");
    assert_eq!(
        prettier.command.arguments,
        [
            "/project/node_modules/prettier/bin/prettier.cjs",
            "--stdin-filepath",
            "/project/src/главная.ts",
        ]
    );
    assert_eq!(String::from_utf8(prettier.read_input()).unwrap(), MAIN_TEXT);
    assert!(prettier.input_is_closed());
    prettier.write(MAIN_TEXT.replace("let user = { имя: 1 };", "let user = { имя: 1 }; // 😀"));
    prettier.exit(Some(0));
    let answer = asked.take(cx).unwrap().unwrap();
    assert_eq!(answer.provider, "lsp.prettier");
    assert_eq!(
        answer.value,
        [TextEdit::new(
            range((1, 0), (2, 0)),
            "let user = { имя: 1 }; // 😀\n".to_owned(),
        )]
    );
    assert_eq!(
        server.methods(),
        Vec::<String>::new(),
        "the server is not asked"
    );

    // An error of Prettier: the user is told, the server does not format instead.
    let asked = client.spawn(client.host.calls.format(&document, None).unwrap(), cx);
    let prettier = client.host.processes.started().last().unwrap().clone();
    prettier.write_error("[error] src/главная.ts: SyntaxError: 😀 (1:7)\n");
    prettier.exit(Some(2));
    let error = asked.take(cx).unwrap_err();
    assert_eq!(error.code, "lsp.prettier-failed");
    assert!(
        error.message.contains("SyntaxError: 😀 (1:7)"),
        "{}",
        error.message
    );
    assert_eq!(server.methods(), Vec::<String>::new());

    // Not trusted: Prettier of the project does not run (the server of the project stops too).
    client.host.trust.set(false);
    cx.run_until_parked();
    let nodes = |client: &Client| {
        let started = client.host.processes.started();
        started
            .iter()
            .filter(|process| process.command.program == "node")
            .count()
    };
    let before = nodes(&client);
    let asked = client.spawn(client.host.calls.format(&document, None).unwrap(), cx);
    assert_eq!(nodes(&client), before);
    drop(asked);
}

#[gpui_kit::test]
fn nav6_the_symbols_of_a_document_are_flat_with_their_depth(cx: &mut TestAppContext) {
    let (client, server) = started(cx);
    let document = client.document(MAIN);
    let asked = client.host.calls.document_symbols(&document).unwrap();
    cx.run_until_parked();
    let question = server.take_request("textDocument/documentSymbol");
    server.answer(&question["id"], json!([{
        "name": "Круг", "kind": 5, "detail": "", "range": lsp_range((0, 0), (2, 1)), "selectionRange": lsp_range((0, 6), (0, 10)),
        "children": [{"name": "площадь", "kind": 6, "range": lsp_range((1, 2), (1, 20)), "selectionRange": lsp_range((1, 2), (1, 9)), "children": []}],
    }, {"name": "👋", "kind": 13, "location": {"uri": uri(MAIN), "range": lsp_range((3, 0), (3, 5))}}]));
    let answer = client.result(asked, cx).unwrap().unwrap();
    let symbols: Vec<(&str, SymbolKind, u32, Range)> = answer
        .value
        .iter()
        .map(|symbol| {
            (
                symbol.name.as_str(),
                symbol.kind,
                symbol.depth,
                symbol.selection,
            )
        })
        .collect();
    assert_eq!(
        symbols,
        [
            ("Круг", SymbolKind::Class, 0, range((0, 6), (0, 10))),
            ("площадь", SymbolKind::Method, 1, range((1, 2), (1, 9))),
            ("👋", SymbolKind::Variable, 0, range((3, 0), (3, 5))),
        ]
    );
    assert_eq!(answer.value[0].detail, None, "an empty detail is none");
}

/// Search Everywhere asks the server for the symbols of the project, also when nothing is open: the
/// plugin starts the server and gives it the projects first.
#[gpui_kit::test]
fn nav6_the_symbols_of_the_project_are_found_before_a_file_is_open(cx: &mut TestAppContext) {
    let client = Client::trusted(cx);
    client.host.documents.add_file("tsconfig.json", "{}");
    let options = SearchOptions {
        directory: None,
        match_case: false,
        whole_word: false,
        regular_expression: false,
        files: Vec::new(),
    };
    let run = client
        .host
        .services
        .search
        .start(SearchKind::Symbols, "прв", 2, &options);
    let mut run = run.unwrap();
    let server = client.hello(cx);
    let heard = server.heard();
    let described: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(
        described,
        ["initialized", "textDocument/didOpen", "workspace/symbol"]
    );
    assert_eq!(
        heard[1]["params"]["textDocument"]["uri"],
        uri(OTHER),
        "the first source file"
    );
    assert_eq!(heard[2]["params"], json!({"query": "прв"}));
    let symbol = |name: &str, container: Option<&str>| {
        json!({
            "name": name, "kind": 12, "containerName": container,
            "location": {"uri": uri(MAIN), "range": lsp_range((1, 4), (1, 8))},
        })
    };
    server.answer(
        &heard[2]["id"],
        json!([
            symbol("приветствовать", None),
            symbol("привет", Some("😀")),
            symbol("третий", None),
        ]),
    );
    cx.run_until_parked();
    assert_eq!(
        server.methods(),
        ["textDocument/didClose"],
        "after the answer"
    );
    let mut results = Vec::new();
    while let Some(update) = run.try_next() {
        if let SearchUpdate::Results { results: found, .. } = update {
            results.extend(found);
        }
    }
    let seen: Vec<(&str, Option<&str>, i32)> = results
        .iter()
        .map(|result| (result.label.as_str(), result.detail.as_deref(), result.rank))
        .collect();
    assert_eq!(
        seen,
        [
            ("приветствовать", Some(MAIN), 0),
            ("привет", Some("😀 · src/главная.ts"), -1),
        ],
        "as many as needed, in the order of the server"
    );
    assert_eq!(results[0].matches.len(), 2, "п-р, в");
    let SearchTarget::Location(location) = &results[0].target else {
        panic!();
    };
    assert_eq!(
        (location.path.as_str(), location.range),
        (MAIN, range((1, 4), (1, 8)))
    );
}

/// NAV-8: the marks of the lines come from the symbols of the document, the implementations of its types
/// and the definitions of the names after `implements`; the same question again goes from the memory of
/// the plugin, a change of the document asks the server again, and a question that is dropped is
/// cancelled at the server.
#[gpui_kit::test]
fn nav8_the_marks_ask_the_server_once_for_a_text_and_again_after_a_change(cx: &mut TestAppContext) {
    const CIRCLE: &str = "src/круг.ts";
    const SHAPE: &str = "src/фигура.ts";
    let (client, server) = started(cx);
    let documents = &client.host.documents;
    documents.add_file(
        CIRCLE,
        "export class Круг implements Фигура {\n  площадь(): number { return 1; }\n}\n",
    );
    documents.add_file(
        SHAPE,
        "export interface Фигура {\n  площадь(): number;\n}\n",
    );
    documents.open(CIRCLE);
    cx.run_until_parked();
    server.heard();
    let calls = &client.host.calls;
    let lines = range((0, 0), (3, 0));
    let symbol = |name: &str, kind: u64, at: (u32, u32), children: Value| {
        let end = (at.0, at.1 + name.chars().count() as u32);
        json!({
            "name": name, "kind": kind,
            "range": lsp_range((at.0, 0), (at.0 + 1, 0)), "selectionRange": lsp_range(at, end),
            "children": children,
        })
    };
    let marks_of_circle = json!([symbol(
        "Круг",
        5,
        (0, 13),
        json!([symbol("площадь", 6, (1, 2), json!([]))])
    )]);
    let document = client.document(CIRCLE);
    let asked = client.spawn(calls.line_marks(&document, lines).unwrap(), cx);
    let question = server.take_request("textDocument/documentSymbol");
    assert_eq!(question["params"]["textDocument"]["uri"], uri(CIRCLE));
    server.answer(&question["id"], marks_of_circle.clone());
    cx.run_until_parked();
    // Below: the class is one of its own implementations, nothing else.
    let question = server.take_request("textDocument/implementation");
    assert_eq!(
        question["params"]["position"],
        json!({"line": 0, "character": 13})
    );
    server.answer(
        &question["id"],
        json!([{"uri": uri(CIRCLE), "range": lsp_range((0, 13), (0, 17))}]),
    );
    cx.run_until_parked();
    // Above: the name after `implements`, in UTF-16.
    let question = server.take_request("textDocument/definition");
    assert_eq!(
        question["params"]["position"],
        json!({"line": 0, "character": 29})
    );
    server.answer(
        &question["id"],
        json!([{
            "targetUri": uri(SHAPE), "targetRange": lsp_range((0, 0), (2, 1)),
            "targetSelectionRange": lsp_range((0, 17), (0, 23)),
        }]),
    );
    cx.run_until_parked();
    // The symbols of the file of the base, which is not open.
    let question = server.take_request("textDocument/documentSymbol");
    assert_eq!(question["params"]["textDocument"]["uri"], uri(SHAPE));
    server.answer(
        &question["id"],
        json!([symbol(
            "Фигура",
            11,
            (0, 17),
            json!([symbol("площадь", 6, (1, 2), json!([]))])
        )]),
    );
    let answer = asked.take(cx).unwrap().unwrap();
    assert_eq!(
        server.methods(),
        Vec::<String>::new(),
        "its head has no bases"
    );
    let marks: Vec<String> = answer
        .value
        .iter()
        .map(|mark| {
            let arguments: Vec<String> = mark
                .tooltip
                .arguments
                .iter()
                .map(|argument| argument.value.clone())
                .collect();
            let targets: Vec<String> = mark
                .targets
                .iter()
                .map(|target| format!("{} {}", target.path, target.range))
                .collect();
            format!(
                "{} {:?} {} {arguments:?} {targets:?}",
                mark.name, mark.kind, mark.tooltip.key
            )
        })
        .collect();
    assert_eq!(
        marks,
        [
            "1:2-1:9 Implements marks.implements [\"площадь\", \"Фигура\"] [\"src/фигура.ts 1:2-1:9\"]"
        ]
    );

    // The same question: from the memory of the plugin.
    let again = client.spawn(calls.line_marks(&document, lines).unwrap(), cx);
    assert_eq!(
        server.methods(),
        Vec::<String>::new(),
        "nothing goes to the server"
    );
    assert_eq!(again.take(cx).unwrap().unwrap().value, answer.value);

    // A change: the server is asked again; a question that is dropped is cancelled there.
    let document = documents.type_after(CIRCLE, "{ return 1;", " ");
    cx.run_until_parked();
    let asked = client.spawn(calls.line_marks(&document, lines).unwrap(), cx);
    let heard = server.heard();
    let described: Vec<String> = heard.iter().map(describe).collect();
    assert_eq!(
        described,
        ["textDocument/didChange", "textDocument/documentSymbol"]
    );
    server.answer(&heard[1]["id"], marks_of_circle);
    cx.run_until_parked();
    assert_eq!(
        server.methods(),
        ["textDocument/implementation"],
        "the types below are asked again"
    );
    drop(asked);
    cx.run_until_parked();
    assert_eq!(server.methods(), ["$/cancelRequest"]);
}
