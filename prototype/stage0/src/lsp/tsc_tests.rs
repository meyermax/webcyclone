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
use gpui_kit::component::input::Rope;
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

#[test]
#[ignore = "needs the server binary: sh scripts/fetch-ts-lsp.sh"]
fn tsc_nav_2_completion_after_an_incremental_edit_lists_members() {
    let mut session = open_main();

    // Type `admin.` on a new line at the end, as an incremental change whose
    // range lies after lines with Cyrillic and emoji.
    let before = Rope::from(session.text.as_str());
    let insert_at = session.text.len();
    let typed = "admin.";
    let after_text = format!("{}{typed}", session.text);
    let after = Rope::from(after_text.as_str());
    let edit = gpui_kit::component::input::InputEdit {
        start_byte: insert_at,
        old_end_byte: insert_at,
        new_end_byte: insert_at + typed.len(),
        start_position: gpui_kit::component::input::RopeExt::offset_to_point(&before, insert_at),
        old_end_position: gpui_kit::component::input::RopeExt::offset_to_point(&before, insert_at),
        new_end_position: gpui_kit::component::input::RopeExt::offset_to_point(
            &after,
            after_text.len(),
        ),
    };
    let change = session.sync.did_change(&[(edit, after)]).unwrap();
    println!("didChange: {}", serde_json::to_string(&change).unwrap());
    session.client.notify::<DidChangeTextDocument>(change);
    session.text = after_text;

    let started = Instant::now();
    let response = block_on(session.client.request::<Completion>(CompletionParams {
        text_document_position: session.position_params(session.text.len()),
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
    let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
    println!(
        "completion ({form}) in {} ms: {} items: {labels:?}",
        elapsed.as_millis(),
        items.len()
    );
    if let Some(item) = items.first() {
        println!("first item: {}", serde_json::to_string(item).unwrap());
    }
    // The members of `User`, and nothing global: the server saw `admin.`.
    for member in ["displayName", "greeting", "id"] {
        assert!(
            labels.contains(&member),
            "{member} is missing from {labels:?}"
        );
    }
    assert!(!labels.contains(&"console"), "{labels:?}");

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
