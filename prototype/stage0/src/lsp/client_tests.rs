//! The client against a real child process: the scripted server of
//! `mock_server.rs`. No GPUI here; tasks run on plain threads.

use std::{
    path::PathBuf,
    str::FromStr as _,
    time::{Duration, Instant},
};

use futures_lite::future::block_on;
use lsp_types::{
    CompletionParams, CompletionResponse, DidChangeTextDocumentParams, DidOpenTextDocumentParams,
    GotoDefinitionParams, GotoDefinitionResponse, Position, TextDocumentContentChangeEvent,
    TextDocumentIdentifier, TextDocumentItem, TextDocumentPositionParams, Uri,
    VersionedTextDocumentIdentifier,
    notification::{DidChangeTextDocument, DidOpenTextDocument},
    request::{Completion, GotoDefinition},
};
use serde_json::{Value, json};

use super::{
    client::{ClientConfig, ClientEvent, LspClient, ServerState},
    rpc::RequestError,
    testing::{EventLog, MockState, mock_server, thread_spawner},
};

const STARTUP: Duration = Duration::from_secs(10);

fn start(scenario: &str) -> (LspClient, EventLog) {
    start_with(scenario, |_| {})
}

fn start_with(scenario: &str, configure: impl FnOnce(&mut ClientConfig)) -> (LspClient, EventLog) {
    let mut config = ClientConfig::new(mock_server(scenario), std::env::temp_dir());
    configure(&mut config);
    let (client, events) = LspClient::start(config, thread_spawner());
    (client, EventLog::new(events))
}

fn start_running(scenario: &str) -> (LspClient, EventLog) {
    let (client, mut events) = start(scenario);
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);
    (client, events)
}

fn document_uri() -> Uri {
    Uri::from_str("file:///project/src/main.ts").unwrap()
}

fn did_open(text: &str) -> DidOpenTextDocumentParams {
    DidOpenTextDocumentParams {
        text_document: TextDocumentItem {
            uri: document_uri(),
            language_id: "typescript".into(),
            version: 1,
            text: text.into(),
        },
    }
}

fn did_change(version: i32, at: Position, text: &str) -> DidChangeTextDocumentParams {
    DidChangeTextDocumentParams {
        text_document: VersionedTextDocumentIdentifier {
            uri: document_uri(),
            version,
        },
        content_changes: vec![TextDocumentContentChangeEvent {
            range: Some(lsp_types::Range::new(at, at)),
            range_length: None,
            text: text.into(),
        }],
    }
}

fn position_params(line: u32, character: u32) -> TextDocumentPositionParams {
    TextDocumentPositionParams {
        text_document: TextDocumentIdentifier {
            uri: document_uri(),
        },
        position: Position::new(line, character),
    }
}

fn completion_params(line: u32, character: u32) -> CompletionParams {
    CompletionParams {
        text_document_position: position_params(line, character),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    }
}

fn labels(response: Option<CompletionResponse>) -> Vec<String> {
    let items = match response {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    items.into_iter().map(|item| item.label).collect()
}

fn signal(pid: u32, signal: &str) {
    let status = std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .expect("run kill");
    assert!(status.success(), "kill {signal} {pid} failed");
}

/// Kills the server when the test ends, so a failed assertion cannot leave a
/// SIGSTOP-ed process behind.
struct KillOnDrop(LspClient);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        self.0.kill();
        block_on(self.0.wait_for_exit(Duration::from_secs(2)));
    }
}

#[test]
fn nav_2_client_initializes_and_answers_the_servers_own_requests() {
    let (client, mut events) = start_running("normal");

    let state = block_on(client.request::<MockState>(Value::Null)).unwrap();
    assert_eq!(
        state["received"],
        json!(["initialize", "initialized", "mock/state"])
    );

    // The server asked four things during `initialize`; it got four answers.
    let answers = &state["clientAnswers"];
    assert_eq!(answers["\"cfg-1\""]["result"], json!([null, null]));
    assert_eq!(answers["9001"]["result"], Value::Null);
    assert!(answers["9001"].get("error").is_none());
    assert_eq!(answers["9002"]["result"], Value::Null);
    assert_eq!(answers["9003"]["error"]["code"], json!(-32601));

    // Columns are negotiated as UTF-16 and the root is announced.
    let params = &state["initializeParams"];
    assert_eq!(
        params["capabilities"]["general"]["positionEncodings"],
        json!(["utf-16"])
    );
    assert_eq!(params["processId"], json!(std::process::id()));
    assert!(
        params["workspaceFolders"][0]["uri"]
            .as_str()
            .unwrap()
            .starts_with("file:///")
    );

    let capabilities = client.capabilities().expect("capabilities are kept");
    assert!(capabilities.completion_provider.is_some());
    assert!(client.pid().is_some());

    // stderr, warnings from `window/logMessage` and the refused request reach the log.
    events.drain();
    let log = events.log_lines().join("\n");
    assert!(log.contains("stderr: mock-lsp: scenario normal"), "{log}");
    assert!(log.contains("server warning: mock-lsp готов 👋"), "{log}");
    assert!(
        !log.contains("second line") && !log.contains("noisy trace"),
        "{log}"
    );
    assert!(log.contains("mock-lsp 0.0.1 initialized in"), "{log}");
    assert!(log.contains("`mock/unknownRequest` refused"), "{log}");

    block_on(client.shutdown());
}

#[test]
fn nav_2_messages_sent_before_the_handshake_arrive_after_it_in_order() {
    let (client, _events) = start("normal");
    assert_eq!(client.state(), ServerState::Starting);

    // Everything is queued while `initialize` is still in flight.
    let text = "const wave = '👋';\nconst привет = wave";
    client.notify_lazy::<DidOpenTextDocument, _>(move || did_open(text));
    // After `wave` on line 1: `const привет = wave` is 19 UTF-16 units.
    client.notify::<DidChangeTextDocument>(did_change(2, Position::new(1, 19), ".len"));
    // After the emoji on line 0: 14 units + 2 for 👋.
    client.notify::<DidChangeTextDocument>(did_change(3, Position::new(0, 16), "🎉"));
    let completion = client.request::<Completion>(completion_params(1, 23));

    let items = labels(block_on(completion).unwrap());
    // The server echoes the line up to the request column: both sides agree on UTF-16.
    assert!(
        items.contains(&"line-prefix:const привет = wave.len".to_string()),
        "{items:?}"
    );

    let state = block_on(client.request::<MockState>(Value::Null)).unwrap();
    assert_eq!(
        state["received"],
        json!([
            "initialize",
            "initialized",
            "textDocument/didOpen",
            "textDocument/didChange",
            "textDocument/didChange",
            "textDocument/completion",
            "mock/state"
        ])
    );
    let document = &state["documents"]["file:///project/src/main.ts"];
    assert_eq!(
        document["text"],
        json!("const wave = '👋🎉';\nconst привет = wave.len")
    );
    assert_eq!(document["version"], json!(3));

    block_on(client.shutdown());
}

#[test]
fn nav_3_definition_answers_are_decoded_into_typed_locations() {
    let (client, _events) = start_running("normal");

    let response = block_on(client.request::<GotoDefinition>(GotoDefinitionParams {
        text_document_position_params: position_params(0, 3),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    }))
    .unwrap();

    let Some(GotoDefinitionResponse::Array(locations)) = response else {
        panic!("expected a location array, got {response:?}");
    };
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].uri.as_str(), "file:///project/src/defs.ts");
    assert_eq!(
        locations[0].range,
        lsp_types::Range::new(Position::new(1, 15), Position::new(1, 21))
    );

    block_on(client.shutdown());
}

#[test]
fn rel_1_server_dying_mid_request_fails_every_pending_request() {
    let (client, mut events) = start_running("die-on-completion");

    let started = Instant::now();
    let completion = client.request::<Completion>(completion_params(0, 0));
    let second = client.request::<MockState>(Value::Null);
    let third = client.request::<MockState>(Value::Null);
    assert_eq!(client.pending_requests(), 3);

    // The server exits with code 3 on the completion request; nobody gets an answer.
    for result in [
        block_on(completion).map(|_| ()),
        block_on(second).map(|_| ()),
        block_on(third).map(|_| ()),
    ] {
        let error = result.expect_err("no answer can arrive");
        assert!(
            matches!(&error, RequestError::ServerGone(reason) if reason.contains("exit status: 3")),
            "{error:?}"
        );
    }
    // The failure is reported at once, not after the 5 s request timeout.
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(client.pending_requests(), 0);

    let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
    assert_eq!(
        state,
        ServerState::Failed {
            reason: "server exited unexpectedly (exit status: 3)".into(),
            restartable: true,
        }
    );
    let log = events.log_lines().join("\n");
    assert!(log.contains("3 pending request(s) failed"), "{log}");

    // The dead client stays usable: requests fail fast, notifications are dropped.
    let after = block_on(client.request::<MockState>(Value::Null));
    assert!(
        matches!(after, Err(RequestError::ServerGone(_))),
        "{after:?}"
    );
    client.notify::<DidOpenTextDocument>(did_open("x"));
    block_on(client.shutdown());
    assert!(matches!(client.state(), ServerState::Failed { .. }));
}

#[test]
fn rel_1_a_server_that_crashes_on_start_is_a_restartable_failure() {
    let (client, mut events) = start("crash-on-start");
    let early = client.request::<MockState>(Value::Null);

    let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
    let ServerState::Failed {
        reason,
        restartable,
    } = state
    else {
        panic!("expected a failure, got {state:?}");
    };
    assert!(restartable);
    assert!(reason.contains("exit status: 7"), "{reason}");
    assert!(matches!(block_on(early), Err(RequestError::ServerGone(_))));
    assert!(block_on(client.wait_for_exit(Duration::from_secs(2))));
}

#[test]
fn rel_1_a_missing_server_binary_is_a_failure_that_is_not_retried() {
    let mut config = ClientConfig::new(mock_server("normal"), std::env::temp_dir());
    config.command.program = PathBuf::from("/nonexistent/webcyclone/tsc");
    config.command.args.clear();
    let (client, events) = LspClient::start(config, thread_spawner());
    let mut events = EventLog::new(events);

    let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
    let ServerState::Failed {
        reason,
        restartable,
    } = state
    else {
        panic!("expected a failure, got {state:?}");
    };
    assert!(!restartable, "starting again cannot help");
    assert!(
        reason.starts_with("cannot start /nonexistent/webcyclone/tsc"),
        "{reason}"
    );

    let result = block_on(client.request::<MockState>(Value::Null));
    assert!(
        matches!(result, Err(RequestError::ServerGone(_))),
        "{result:?}"
    );
    assert!(block_on(client.wait_for_exit(Duration::from_secs(1))));
}

#[test]
fn rel_1_a_broken_frame_fails_the_connection_and_kills_the_server() {
    for (scenario, expected) in [
        ("garbage-on-completion", "protocol error: broken frame"),
        (
            "bad-json-on-completion",
            "protocol error: invalid JSON-RPC message",
        ),
    ] {
        let (client, mut events) = start_running(scenario);
        let result = block_on(client.request::<Completion>(completion_params(0, 0)));
        assert!(
            matches!(result, Err(RequestError::ServerGone(_))),
            "{scenario}: {result:?}"
        );

        let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
        let ServerState::Failed {
            reason,
            restartable,
        } = state
        else {
            panic!("{scenario}: expected a failure, got {state:?}");
        };
        assert!(restartable, "{scenario}");
        assert!(reason.starts_with(expected), "{scenario}: {reason}");
        // The process is still alive after writing garbage: the client removes it.
        assert!(
            block_on(client.wait_for_exit(Duration::from_secs(3))),
            "{scenario}"
        );
    }
}

#[test]
fn rel_1_a_server_that_never_answers_initialize_fails_by_timeout() {
    let (client, mut events) = start_with("silent", |config| {
        config.initialize_timeout = Duration::from_millis(300);
    });
    let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
    assert_eq!(
        state,
        ServerState::Failed {
            reason: "initialize failed: initialize timed out after 300 ms".into(),
            restartable: true,
        }
    );
    assert!(block_on(client.wait_for_exit(Duration::from_secs(3))));
}

#[test]
fn ar_4_a_request_to_a_hanging_server_ends_by_timeout_and_is_cancelled() {
    let (client, mut events) = start_running("hang-on-completion");

    let started = Instant::now();
    let result =
        block_on(client.request_with_timeout::<Completion>(
            completion_params(0, 0),
            Duration::from_millis(250),
        ));
    let elapsed = started.elapsed();
    assert_eq!(
        result.err(),
        Some(RequestError::Timeout {
            method: "textDocument/completion".into(),
            after: Duration::from_millis(250),
        })
    );
    assert!(
        elapsed >= Duration::from_millis(250) && elapsed < Duration::from_secs(2),
        "{elapsed:?}"
    );
    assert_eq!(client.pending_requests(), 0);
    assert_eq!(client.state(), ServerState::NotResponding);

    // The server is told to stop working on it, and any answer proves it is alive again.
    let state = block_on(client.request::<MockState>(Value::Null)).unwrap();
    // Id 1 was `initialize`; the abandoned request was id 2.
    assert_eq!(state["cancelled"], json!([2]));
    assert_eq!(client.state(), ServerState::Running);

    events.drain();
    assert_eq!(
        events.states(),
        [
            ServerState::Running,
            ServerState::NotResponding,
            ServerState::Running
        ]
    );
    block_on(client.shutdown());
}

#[test]
fn ar_4_dropping_a_request_future_cancels_the_request() {
    let (client, _events) = start_running("hang-on-completion");

    // The editor drops the task of a completion request when the user types on.
    let abandoned = client.request::<Completion>(completion_params(0, 0));
    assert_eq!(client.pending_requests(), 1);
    drop(abandoned);
    assert_eq!(client.pending_requests(), 0);

    let state = block_on(client.request::<MockState>(Value::Null)).unwrap();
    // Id 1 was `initialize`; the abandoned request was id 2.
    assert_eq!(state["cancelled"], json!([2]));
    assert_eq!(
        state["received"],
        json!([
            "initialize",
            "initialized",
            "textDocument/completion",
            "$/cancelRequest",
            "mock/state"
        ])
    );
    block_on(client.shutdown());
}

#[test]
fn ar_4_a_server_stopped_with_sigstop_blocks_no_caller_and_loses_nothing() {
    let (client, mut events) = start_running("normal");
    let _cleanup = KillOnDrop(client.clone());
    client.notify::<DidOpenTextDocument>(did_open(""));
    // Make sure the server has the document before it is frozen.
    block_on(client.request::<MockState>(Value::Null)).unwrap();

    let pid = client.pid().unwrap();
    signal(pid, "-STOP");

    // "Typing" against a frozen server: 3000 edits and a completion request.
    // Each call must return at once; the pipe fills up long before the end.
    const EDITS: usize = 3000;
    let mut slowest = Duration::ZERO;
    let typing_started = Instant::now();
    for index in 0..EDITS {
        let call_started = Instant::now();
        client.notify::<DidChangeTextDocument>(did_change(
            index as i32 + 2,
            Position::new(index as u32, 0),
            &format!("строка {index} 👋\n"),
        ));
        slowest = slowest.max(call_started.elapsed());
    }
    let call_started = Instant::now();
    let completion = client
        .request_with_timeout::<Completion>(completion_params(0, 0), Duration::from_millis(300));
    slowest = slowest.max(call_started.elapsed());
    let typing = typing_started.elapsed();

    assert!(
        slowest < Duration::from_millis(50),
        "a call waited for the stopped server: slowest {slowest:?}"
    );
    assert!(
        typing < Duration::from_secs(1),
        "{EDITS} edits took {typing:?}"
    );
    eprintln!("AR-4: {EDITS} didChange + 1 request queued in {typing:?}, slowest call {slowest:?}");

    // The request ends by timeout instead of hanging.
    let result = block_on(completion);
    assert!(
        matches!(result, Err(RequestError::Timeout { .. })),
        "{result:?}"
    );
    events.wait_for_state(STARTUP, |state| *state == ServerState::NotResponding);

    // After SIGCONT everything queued is delivered, in order.
    signal(pid, "-CONT");
    let state = block_on(client.request::<MockState>(Value::Null)).unwrap();
    let expected: String = (0..EDITS)
        .map(|index| format!("строка {index} 👋\n"))
        .collect();
    let document = &state["documents"]["file:///project/src/main.ts"];
    assert_eq!(document["text"].as_str().unwrap(), expected);
    assert_eq!(document["version"], json!(EDITS as i64 + 1));
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);

    block_on(client.shutdown());
}

#[test]
fn rel_1_a_server_that_stops_reading_is_failed_when_the_queue_overflows() {
    let (client, mut events) = start_with("normal", |config| {
        config.max_queued_messages = 100;
    });
    let _cleanup = KillOnDrop(client.clone());
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);
    signal(client.pid().unwrap(), "-STOP");

    // 500 messages of 4 KiB: the 64 KiB pipe takes a few, the queue the rest.
    let payload = "x".repeat(4096);
    for index in 0..500 {
        client.notify::<DidChangeTextDocument>(did_change(
            index + 2,
            Position::new(0, 0),
            &payload,
        ));
    }

    let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
    let ServerState::Failed {
        reason,
        restartable,
    } = state
    else {
        panic!("expected a failure, got {state:?}");
    };
    assert!(restartable);
    assert!(
        reason.contains("the server does not read its input"),
        "{reason}"
    );
    // SIGKILL also ends a stopped process.
    assert!(block_on(client.wait_for_exit(Duration::from_secs(3))));
}

#[test]
fn nav_2_shutdown_is_clean_although_the_server_exits_with_a_nonzero_code() {
    let (client, mut events) = start_running("normal");

    let started = Instant::now();
    block_on(client.shutdown());
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(client.state(), ServerState::Stopped);

    events.drain();
    assert_eq!(
        events.states(),
        [
            ServerState::Running,
            ServerState::Stopping,
            ServerState::Stopped
        ]
    );
    // Like `tsc --lsp`, the mock exits with 1 after `exit`: not a crash.
    let log = events.log_lines().join("\n");
    assert!(
        log.contains("server process exited (exit status: 1)"),
        "{log}"
    );
    assert!(
        !events
            .seen
            .iter()
            .any(|event| matches!(event, ClientEvent::State(ServerState::Failed { .. })))
    );

    // Shutting down twice is harmless.
    block_on(client.shutdown());
    assert_eq!(client.state(), ServerState::Stopped);
}

#[test]
fn rel_1_shutdown_kills_a_server_that_ignores_it() {
    let (client, mut events) = start_with("ignore-shutdown", |config| {
        config.shutdown_timeout = Duration::from_millis(300);
    });
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);

    let started = Instant::now();
    block_on(client.shutdown());
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(client.state(), ServerState::Stopped);

    events.drain();
    let log = events.log_lines().join("\n");
    assert!(log.contains("shutdown was not confirmed"), "{log}");
    assert!(log.contains("killing it"), "{log}");
    assert!(log.contains("signal: 9"), "{log}");
}
