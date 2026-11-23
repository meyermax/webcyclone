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
    testing::{
        EventLog, KillOnDrop, MockState, mock_server, process_alive, signal as send_signal,
        thread_spawner,
    },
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
    assert!(send_signal(pid, signal), "kill {signal} {pid} failed");
}

/// Guard for a running server: see [`KillOnDrop`].
fn kill_on_drop(client: &LspClient) -> KillOnDrop {
    KillOnDrop(client.pid().expect("the server process was started"))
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
    let _cleanup = kill_on_drop(&client);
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
    // The final text alone would not show a reordering that happens to
    // repair itself: every change is checked as it arrived.
    let changes = state["changeParams"].as_array().unwrap();
    assert_eq!(changes.len(), EDITS);
    for (index, change) in changes.iter().enumerate() {
        assert_eq!(change["textDocument"]["version"], json!(index as i64 + 2));
        assert_eq!(
            change["contentChanges"][0]["text"],
            json!(format!("строка {index} 👋\n")),
            "change number {index}"
        );
    }
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);

    block_on(client.shutdown());
}

#[test]
fn rel_1_a_server_that_stops_reading_is_failed_when_the_queue_overflows() {
    let (client, mut events) = start_with("normal", |config| {
        config.max_queued_messages = 100;
    });
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);
    let _cleanup = kill_on_drop(&client);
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

/// Review finding: the request that pushed the queue over its limit called
/// `fail` while `start_request` still held the client's lock. `request` is
/// called on the main thread, so the window froze for good.
#[test]
fn rel_1_a_request_that_overflows_the_queue_fails_instead_of_deadlocking() {
    let (client, mut events) = start_with("normal", |config| {
        config.max_queued_messages = 100;
    });
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);
    let _cleanup = kill_on_drop(&client);
    signal(client.pid().unwrap(), "-STOP");

    // Requests only, so the message that crosses the limit is a request.
    let (done, finished) = std::sync::mpsc::channel();
    let caller = client.clone();
    std::thread::spawn(move || {
        let payload = Value::String("x".repeat(4096));
        let requests: Vec<_> = (0..500)
            .map(|_| caller.request::<MockState>(payload.clone()))
            .collect();
        let _ = done.send(requests);
    });
    let requests = finished
        .recv_timeout(Duration::from_secs(10))
        .expect("`request` must return: it deadlocked on the client's own lock");

    let state = events.wait_for_state(STARTUP, ServerState::is_terminal);
    let ServerState::Failed { reason, .. } = state else {
        panic!("expected a failure, got {state:?}");
    };
    assert!(
        reason.contains("the server does not read its input"),
        "{reason}"
    );
    // Every request, the overflowing one included, gets its error.
    for request in requests {
        let answer = block_on(request);
        assert!(
            matches!(answer, Err(RequestError::ServerGone(_))),
            "{answer:?}"
        );
    }
    assert_eq!(client.pending_requests(), 0);
    assert!(block_on(client.wait_for_exit(Duration::from_secs(3))));
}

/// Review finding: a hung or stopped server outlived the application after
/// Cmd+Q, because the polite shutdown takes up to 4 s and GPUI gives quit
/// handlers 200 ms.
#[test]
fn rel_1_shutdown_before_exit_kills_an_unresponsive_server_within_the_grace() {
    // The values the application uses: `service::QUIT_GRACE` and GPUI's
    // `SHUTDOWN_TIMEOUT`, after which the application is gone.
    const GRACE: Duration = super::service::QUIT_GRACE;
    const QUIT_BUDGET: Duration = gpui_kit::SHUTDOWN_TIMEOUT;

    for case in ["stopped", "ignore-shutdown", "silent"] {
        let scenario = if case == "stopped" { "normal" } else { case };
        let (client, mut events) = start(scenario);
        if case != "silent" {
            events.wait_for_state(STARTUP, |state| *state == ServerState::Running);
        }
        let deadline = Instant::now() + STARTUP;
        while client.pid().is_none() {
            assert!(
                Instant::now() < deadline,
                "{case}: the server did not start"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let pid = client.pid().unwrap();
        let _cleanup = KillOnDrop(pid);
        if case == "stopped" {
            signal(pid, "-STOP");
        }
        assert!(process_alive(pid), "{case}");

        let started = Instant::now();
        block_on(client.shutdown_before_exit(GRACE));
        let elapsed = started.elapsed();

        assert!(
            !process_alive(pid),
            "{case}: the server survived the application"
        );
        assert!(elapsed < QUIT_BUDGET, "{case}: took {elapsed:?}");
        assert_eq!(client.state(), ServerState::Stopped, "{case}");
        events.drain();
        let log = events.log_lines().join("\n");
        assert!(log.contains("signal: 9"), "{case}: {log}");
    }
}

#[test]
fn nav_2_shutdown_before_exit_is_polite_to_a_healthy_server() {
    let (client, mut events) = start_running("normal");
    let pid = client.pid().unwrap();
    let _cleanup = KillOnDrop(pid);

    block_on(client.shutdown_before_exit(super::service::QUIT_GRACE));

    // `shutdown`, `exit` and the mock's own exit code: nobody was killed.
    assert!(!process_alive(pid));
    assert_eq!(client.state(), ServerState::Stopped);
    events.drain();
    let log = events.log_lines().join("\n");
    assert!(
        log.contains("server process exited (exit status: 1)"),
        "{log}"
    );
    assert!(!log.contains("signal: 9"), "{log}");

    // The watchdog fires later and finds nothing to kill.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(client.state(), ServerState::Stopped);
}

/// `kill_on_drop` on the child process: if the tasks that own it are
/// dropped while the application lives on, the server must not stay behind.
#[test]
fn rel_1_dropping_the_client_tasks_kills_the_server() {
    // A spawner whose tasks can all be dropped at once, like an executor being torn down.
    let (cancel, cancelled) = async_channel::bounded::<()>(1);
    let spawner: super::client::Spawner = std::sync::Arc::new(move |task| {
        let cancelled = cancelled.clone();
        std::thread::spawn(move || {
            block_on(futures_lite::future::or(task, async move {
                let _ = cancelled.recv().await;
            }));
        });
    });
    // This server ignores `shutdown`, `exit` and the end of its input: only a kill ends it.
    let config = ClientConfig::new(mock_server("ignore-shutdown"), std::env::temp_dir());
    let (client, events) = LspClient::start(config, spawner);
    let mut events = EventLog::new(events);
    events.wait_for_state(STARTUP, |state| *state == ServerState::Running);
    let pid = client.pid().unwrap();
    let _cleanup = KillOnDrop(pid);
    assert!(process_alive(pid));

    cancel.close();

    let deadline = Instant::now() + Duration::from_secs(5);
    while process_alive(pid) {
        assert!(
            Instant::now() < deadline,
            "the server outlived its owner task"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `shutdown` at any moment of the startup, against a real process: the
/// delay sweeps it across the spawn and the handshake.
///
/// This test found a second way to leave a server behind. On this machine
/// a SIGKILL sent 3 to 4 ms after the spawn blocks for 12 s, fails with
/// `EPERM` and leaves the process running (see `Inner::kill_blocking`). The
/// client now waits for the process to settle and repeats a refused kill,
/// so a round may take long but never leaves the server alive. The race
/// between the two reports that the review found (7 failures in 150 rounds)
/// is pinned separately, by
/// `rel_1_a_failure_after_our_own_shutdown_still_ends_in_stopped`.
#[test]
fn rel_1_shutdown_at_any_moment_of_startup_ends_in_stopped() {
    for round in 0..60u64 {
        let (client, mut events) = start("normal");
        std::thread::sleep(Duration::from_micros(round * 100));
        block_on(client.shutdown());
        // Long enough for a kill that the system held back.
        let exited = block_on(client.wait_for_exit(Duration::from_secs(30)));
        events.drain();
        let pid = client.pid();
        let _cleanup = pid.map(KillOnDrop);
        assert!(
            exited && !pid.is_some_and(process_alive),
            "round {round}: pid {pid:?}, events {:#?}",
            events.seen
        );
        assert_eq!(
            client.state(),
            ServerState::Stopped,
            "round {round}: {:?}",
            events.states()
        );
    }
}

/// Review findings: a stderr line without a newline was buffered without
/// limit, and 199 lines were shown where the report said 200.
#[test]
fn rel_1_a_flood_on_stderr_is_drained_and_shown_up_to_the_limit() {
    let (client, mut events) = start_running("noisy-stderr");
    // The server got past its 2 MiB line: stderr was drained, not left to block it.
    block_on(client.request::<MockState>(Value::Null)).unwrap();
    block_on(client.shutdown());
    events.drain();

    let lines = events.log_lines();
    let stderr: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("stderr: "))
        .collect();
    // The scenario line, 199 of the 300 noise lines, then the notice.
    assert_eq!(stderr.len(), 201, "{stderr:?}");
    assert_eq!(stderr[0], "stderr: mock-lsp: scenario noisy-stderr");
    assert_eq!(stderr[199], "stderr: mock-lsp: noise 198");
    assert_eq!(stderr[200], "stderr: further output is not shown");
    assert!(
        lines.iter().all(|line| line.chars().count() <= 401),
        "log lines are cut"
    );
}
