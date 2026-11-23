//! The client against the real `tsc --lsp --stdio` (typescript@7.0.2) on
//! `tests/fixtures/ts-project`.
//!
//! Ignored by default: the server binary is downloaded separately.
//!
//! ```sh
//! sh scripts/fetch-ts-lsp.sh
//! cargo test tsc_ -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use futures_lite::future::block_on;
use gpui_kit::component::input::{InputEdit, Rope, RopeExt as _};
use lsp_types::{
    CompletionParams, CompletionResponse, GotoDefinitionParams, GotoDefinitionResponse, Position,
    TextDocumentIdentifier, TextDocumentPositionParams, Uri,
    notification::{DidChangeTextDocument, DidOpenTextDocument},
    request::{Completion, GotoDefinition},
};

use super::{
    client::{ClientConfig, LspClient, ServerState},
    position::{lsp_to_offset, offset_to_lsp},
    sync::DocumentSync,
    testing::{EventLog, fixture_project, thread_spawner},
    ts_server,
    uri::{path_to_uri, uri_to_path},
};

struct Session {
    client: LspClient,
    events: EventLog,
    uri: Uri,
    text: String,
    sync: DocumentSync,
}

/// Starts the real server on the fixture project and opens `src/main.ts`.
fn open_main() -> Session {
    let command = ts_server::command_from_env().expect("HOME is set");
    assert!(
        command.program.is_file(),
        "{} is missing: run `sh scripts/fetch-ts-lsp.sh` first",
        command.program.display()
    );
    let root = fixture_project();
    let started = Instant::now();
    let (client, events) =
        LspClient::start(ClientConfig::new(command, root.clone()), thread_spawner());
    let mut events = EventLog::new(events);
    events.wait_for_state(Duration::from_secs(20), |state| {
        *state == ServerState::Running
    });
    println!(
        "tsc --lsp: running after {} ms",
        started.elapsed().as_millis()
    );

    let path = root.join("src/main.ts");
    let text = std::fs::read_to_string(&path).unwrap();
    let uri = path_to_uri(&path).unwrap();
    let sync = DocumentSync::new(uri.clone(), "typescript", Rope::from(text.as_str()));
    client.notify_lazy::<DidOpenTextDocument, _>(sync.did_open());
    Session {
        client,
        events,
        uri,
        text,
        sync,
    }
}

impl Session {
    fn position_params(&self, offset: usize) -> TextDocumentPositionParams {
        TextDocumentPositionParams {
            text_document: TextDocumentIdentifier {
                uri: self.uri.clone(),
            },
            position: offset_to_lsp(&Rope::from(self.text.as_str()), offset),
        }
    }

    /// Definition of the symbol at byte `offset` of main.ts, as
    /// `(file name, line text at the target, target text)`.
    fn definition(&self, offset: usize) -> (String, String, String) {
        let started = Instant::now();
        let response = block_on(self.client.request::<GotoDefinition>(GotoDefinitionParams {
            text_document_position_params: self.position_params(offset),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        }))
        .expect("definition request");
        let elapsed = started.elapsed();

        let (form, target_uri, range) = match response {
            Some(GotoDefinitionResponse::Scalar(location)) => {
                ("Location", location.uri, location.range)
            }
            Some(GotoDefinitionResponse::Array(locations)) => {
                let location = locations.into_iter().next().expect("one location");
                ("Location[]", location.uri, location.range)
            }
            Some(GotoDefinitionResponse::Link(links)) => {
                let link = links.into_iter().next().expect("one link");
                (
                    "LocationLink[]",
                    link.target_uri,
                    link.target_selection_range,
                )
            }
            None => panic!("no definition"),
        };
        let path = uri_to_path(&target_uri).expect("file uri");
        let target_text = std::fs::read_to_string(&path).unwrap();
        let rope = Rope::from(target_text.as_str());
        // The server's UTF-16 range, resolved by our conversion.
        let start = lsp_to_offset(&rope, range.start);
        let end = lsp_to_offset(&rope, range.end);
        let line = target_text
            .lines()
            .nth(range.start.line as usize)
            .unwrap_or_default();
        println!(
            "definition ({form}) in {} ms: {} {}:{}-{}:{} -> {:?}",
            elapsed.as_millis(),
            path.file_name().unwrap().to_string_lossy(),
            range.start.line,
            range.start.character,
            range.end.line,
            range.end.character,
            &target_text[start..end]
        );
        (
            path.file_name().unwrap().to_string_lossy().into_owned(),
            line.to_string(),
            target_text[start..end].to_string(),
        )
    }

    fn finish(mut self) {
        block_on(self.client.shutdown());
        self.events.drain();
        assert_eq!(self.client.state(), ServerState::Stopped);
        for line in self.events.log_lines() {
            println!("log: {line}");
        }
        println!("states: {:?}", self.events.states());
    }
}

/// The edit the editor reports for replacing `range` of `before` with `new_text`.
fn replacement(before: &str, range: std::ops::Range<usize>, new_text: &str) -> (InputEdit, Rope) {
    let old = Rope::from(before);
    let mut after = before.to_string();
    after.replace_range(range.clone(), new_text);
    let new = Rope::from(after.as_str());
    let new_end = range.start + new_text.len();
    let edit = InputEdit {
        start_byte: range.start,
        old_end_byte: range.end,
        new_end_byte: new_end,
        start_position: old.offset_to_point(range.start),
        old_end_position: old.offset_to_point(range.end),
        new_end_position: new.offset_to_point(new_end),
    };
    (edit, new)
}

fn completion_labels(client: &LspClient, uri: &Uri, position: Position) -> Vec<String> {
    let started = Instant::now();
    let response = block_on(client.request::<Completion>(CompletionParams {
        text_document_position: TextDocumentPositionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            position,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    }))
    .expect("completion request");
    let elapsed = started.elapsed();

    let (form, items) = match response {
        Some(CompletionResponse::Array(items)) => ("CompletionItem[]", items),
        Some(CompletionResponse::List(list)) => ("CompletionList", list.items),
        None => ("null", Vec::new()),
    };
    let labels: Vec<String> = items.iter().map(|item| item.label.clone()).collect();
    println!(
        "completion ({form}) at {}:{} in {} ms: {} items: {:?}",
        position.line,
        position.character,
        elapsed.as_millis(),
        items.len(),
        &labels[..labels.len().min(8)]
    );
    if let Some(item) = items.first() {
        println!("first item: {}", serde_json::to_string(item).unwrap());
    }
    labels
}

#[test]
#[ignore = "needs the server binary: sh scripts/fetch-ts-lsp.sh"]
fn tsc_nav_2_completion_after_an_incremental_edit_lists_members() {
    let mut session = open_main();

    // Type ` admin.;` at the end of the line that starts with an emoji and
    // Cyrillic text. The range of the change is where the units differ:
    // UTF-16 column 52, character column 51, byte column 60. A client that
    // sent another unit would corrupt the server's copy of the line, and the
    // server would not see `admin.` there.
    let line_end = session.text.find("greet(admin);").unwrap() + "greet(admin);".len();
    let typed = " admin.;";
    let (edit, after) = replacement(&session.text, line_end..line_end, typed);
    assert_eq!(
        (edit.start_position.row, edit.start_position.column),
        (6, 60)
    );
    let change = session.sync.did_change(&[(edit, after.clone())]).unwrap();
    println!("didChange: {}", serde_json::to_string(&change).unwrap());
    let at = Position::new(6, 52);
    assert_eq!(
        change.content_changes[0].range,
        Some(lsp_types::Range::new(at, at))
    );
    session.client.notify::<DidChangeTextDocument>(change);
    session.text = after.to_string();

    // Between the dot and the semicolon.
    let after_dot = line_end + " admin.".len();
    let position = session.position_params(after_dot).position;
    assert_eq!(position, Position::new(6, 59));
    let labels = completion_labels(&session.client, &session.uri, position);
    // The members of `User`, and nothing global: the server saw `admin.`.
    for member in ["displayName", "greeting", "id"] {
        assert!(
            labels.iter().any(|label| label == member),
            "{member} is missing from {labels:?}"
        );
    }
    assert!(!labels.iter().any(|label| label == "console"), "{labels:?}");

    session.finish();
}

/// Review finding: `tsc --lsp` counts a lone `\r` as a line break, as the
/// protocol says; the editor's rope does not. This test holds the server to
/// that and our conversion to the server.
#[test]
#[ignore = "needs the server binary: sh scripts/fetch-ts-lsp.sh"]
fn tsc_nav_3_a_lone_carriage_return_is_a_line_break_for_the_server() {
    let session = open_main();
    let client = &session.client;

    // A document that exists only in the editor, with lone `\r` line breaks.
    let mut text = String::from(
        "const первый = { имя: 'a' }; // 👋\rconst второй = первый;\rexport const третий = второй;\n",
    );
    let uri = path_to_uri(&fixture_project().join("src/carriage.ts")).unwrap();
    let mut sync = DocumentSync::new(uri.clone(), "typescript", Rope::from(text.as_str()));
    client.notify_lazy::<DidOpenTextDocument, _>(sync.did_open());

    let definition_of = |text: &str, offset: usize| -> std::ops::Range<usize> {
        let rope = Rope::from(text);
        let position = offset_to_lsp(&rope, offset);
        let response = block_on(client.request::<GotoDefinition>(GotoDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        }))
        .expect("definition request");
        let Some(GotoDefinitionResponse::Link(links)) = response else {
            panic!("expected links, got {response:?}");
        };
        let link = links.first().expect("one definition");
        assert_eq!(link.target_uri, uri);
        let range = link.target_selection_range;
        println!(
            "definition from {}:{} -> {}:{}-{}:{}",
            position.line,
            position.character,
            range.start.line,
            range.start.character,
            range.end.line,
            range.end.character
        );
        lsp_to_offset(&rope, range.start)..lsp_to_offset(&rope, range.end)
    };

    // `второй` is used on the third line by the server's count; the editor
    // would call it row 0, since there is no `\n` before it.
    let usage = text.rfind("второй").unwrap();
    let rope = Rope::from(text.as_str());
    assert_eq!(rope.offset_to_point(usage).row, 0, "the editor's row");
    assert_eq!(offset_to_lsp(&rope, usage), Position::new(2, 22));
    let declaration = definition_of(&text, usage + 2);
    assert_eq!(declaration.start, text.find("второй").unwrap());
    assert_eq!(&text[declaration], "второй");

    // An incremental edit after both `\r`: the server's copy stays right
    // only if the range used the server's line numbers.
    let at = text.rfind(';').unwrap();
    let (edit, after) = replacement(&text, at..at, ".имя");
    let change = sync.did_change(&[(edit, after.clone())]).unwrap();
    println!("didChange: {}", serde_json::to_string(&change).unwrap());
    assert_eq!(
        change.content_changes[0].range.unwrap().start,
        Position::new(2, 28)
    );
    client.notify::<DidChangeTextDocument>(change);
    text = after.to_string();

    // `имя` now resolves to the property declared on the first line.
    let property = text.rfind("имя").unwrap();
    let declaration = definition_of(&text, property + 2);
    assert_eq!(declaration.start, text.find("имя").unwrap());
    assert_eq!(&text[declaration], "имя");

    session.finish();
}

#[test]
#[ignore = "needs the server binary: sh scripts/fetch-ts-lsp.sh"]
fn tsc_nav_3_definition_in_another_file_resolves_through_utf16_columns() {
    let session = open_main();

    // `greet(admin)` stands after an emoji and Cyrillic text on its line.
    let greet = session.text.find("greet(admin)").unwrap();
    assert_eq!(
        session.position_params(greet).position,
        // `const a = "😀 привет"; const message = ` is 39 UTF-16 units (41 bytes... in chars 38).
        Position::new(6, 39)
    );
    let (file, line, target) = session.definition(greet + 2);
    assert_eq!(file, "greeter.ts");
    assert_eq!(line, "export function greet(user: User): string {");
    assert_eq!(target, "greet");

    // A Cyrillic identifier after a ZWJ emoji; its declaration follows an emoji too.
    let call = session.text.find("приветствовать(гость").unwrap();
    let (file, line, target) = session.definition(call + "при".len());
    assert_eq!(file, "greeter.ts");
    assert!(
        line.starts_with("/* 🎉 праздник */ export function приветствовать("),
        "{line}"
    );
    assert_eq!(target, "приветствовать");

    // A symbol from the second imported file.
    let guest = session.text.find("гость.displayName").unwrap();
    let (file, _, target) = session.definition(guest);
    assert_eq!(file, "models.ts");
    assert_eq!(target, "гость");

    session.finish();
}
