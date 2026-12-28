//! REL-1, AR-4: a server that fails, hangs, does not read or writes garbage does not stop typing, and it
//! is started again until it fails too often.

use std::time::Duration;

use serde_json::json;
use webcyclone_core::{
    api::{status_bar::StatusLevel, text::Position},
    testing::ManualRuntime,
};

use super::support::{Client, MAIN, describe};

/// The pauses before the starts after the failures, in milliseconds: 0.5 s and doubling.
const PAUSES: [u64; 5] = [500, 1_000, 2_000, 4_000, 8_000];

#[test]
fn rel1_a_server_that_fails_is_started_again_with_a_growing_pause_until_it_is_stopped() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server
        .process
        .write_error("panic: assignment to entry in nil map\n");
    server.process.exit(Some(2));
    runtime.run();
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
    for (failure, pause) in PAUSES.into_iter().enumerate() {
        assert_eq!(client.processes(), failure + 1);
        runtime.advance(Duration::from_millis(pause - 1));
        runtime.run();
        assert_eq!(client.processes(), failure + 1, "not before the pause");
        runtime.advance(Duration::from_millis(1));
        runtime.run();
        assert_eq!(client.processes(), failure + 2);
        // It says hello and gets the documents again, then fails.
        let server = client.hello(runtime);
        assert_eq!(server.methods(), ["initialized", "textDocument/didOpen"]);
        server.process.exit(Some(2));
        runtime.run();
    }
    runtime.advance(Duration::from_secs(60));
    runtime.run();
    assert_eq!(client.processes(), 6, "stopped for good");
    assert_eq!(
        client.status(),
        ("TypeScript: stopped".into(), StatusLevel::Error)
    );
    // The list of the services has the restart (L17).
    assert_eq!(client.status_command().as_deref(), Some("lsp.services"));
    let notifications = client.notifications();
    assert_eq!(notifications.len(), 1, "{notifications:?}");
    let (id, text) = &notifications[0];
    assert_eq!(id, "lsp.crashed");
    assert!(text.contains("stopped 6 times"), "{text}");
    assert!(text.contains("the code 2"), "{text}");

    // Typing goes on without it.
    let document = client.host.documents.type_after(MAIN, "user.", "и");
    let request = client
        .host
        .calls
        .hover(&document, Position::new(0, 0))
        .unwrap();
    assert_eq!(
        client.result(request, runtime).unwrap_err().code,
        "lsp.not-running"
    );

    // The user starts it again.
    client.run("lsp.restart", runtime).unwrap();
    runtime.run();
    assert_eq!(client.processes(), 7);
    let server = client.hello(runtime);
    assert_eq!(server.methods(), ["initialized", "textDocument/didOpen"]);
    assert_eq!(client.notifications(), Vec::<(String, String)>::new());
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
}

#[test]
fn rel1_requests_that_wait_when_the_server_fails_end_with_an_error() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    let document = client.document(MAIN);
    let request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    runtime.run();
    server.take_request("textDocument/hover");
    server.process.exit(None);
    let error = client.result(request, runtime).unwrap_err();
    assert_eq!(error.code, "lsp.not-running");
}

/// AR-4: a server that hangs answers nothing; the core gives the request up, typing goes on.
#[test]
fn ar4_a_server_that_hangs_does_not_hold_typing() {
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
    // Typing while it waits: every key is a message in the queue, nothing waits for the server.
    for (index, letter) in ["a", "b", "c"].into_iter().enumerate() {
        let marker = format!("user.{}", &"abc"[..index]);
        client.host.documents.type_after(MAIN, &marker, letter);
        runtime.run();
    }
    let heard = server.methods();
    assert_eq!(
        heard[1..],
        [
            "textDocument/hover",
            "textDocument/didChange",
            "textDocument/didChange",
            "textDocument/didChange"
        ]
    );
    for _ in 0..2 {
        runtime.advance(Duration::from_secs(1));
        runtime.run();
    }
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
    runtime.advance(Duration::from_secs(1));
    runtime.run();
    assert_eq!(
        client.status(),
        ("TypeScript: not responding".into(), StatusLevel::Warning)
    );
    runtime.advance(Duration::from_secs(2));
    // The limit of the core: 5 s while the user types.
    let error = client.result(request, runtime).unwrap_err();
    assert_eq!(error.code, "call.timeout", "{error}");
    let cancel = server.take_request("$/cancelRequest");
    assert_eq!(cancel["params"]["id"], 2);

    // It wakes up.
    server.notify("window/logMessage", json!({"type": 3, "message": "back"}));
    runtime.run();
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
}

/// The core keeps 16 MiB for a process that does not read; then the client kills it and starts another.
#[test]
fn rel1_a_server_that_does_not_read_is_started_again() {
    let runtime = &ManualRuntime::new();
    let client = Client::trusted(runtime);
    let big = format!("{}// конец\n", "// 😀 большой файл\n".repeat(800_000));
    assert!(big.len() > 16 * 1024 * 1024);
    client.host.documents.add_file("src/big.ts", &big);
    client.host.documents.open("src/big.ts");
    client.hello(runtime);
    // The server never reads its input again: the text of the file waits there.
    client.host.documents.type_after("src/big.ts", "конец", "!");
    runtime.run();
    assert!(client.server().process.has_exited(), "killed");
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
    runtime.advance(Duration::from_millis(500));
    runtime.run();
    assert_eq!(client.processes(), 2);
}

#[test]
fn rel1_a_server_that_does_not_say_hello_is_given_up() {
    let runtime = &ManualRuntime::new();
    let client = Client::trusted(runtime);
    client.host.documents.open(MAIN);
    runtime.run();
    let server = client.server();
    for _ in 0..59 {
        runtime.advance(Duration::from_secs(1));
        runtime.run();
    }
    assert!(!server.process.has_exited());
    runtime.advance(Duration::from_secs(1));
    runtime.run();
    assert!(server.process.has_exited());
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
}

#[test]
fn rel1_garbage_in_the_output_of_the_server_ends_it() {
    let runtime = &ManualRuntime::new();
    let (client, server) = Client::started(runtime);
    server.process.write("Listening on stdin\r\n\r\n");
    runtime.run();
    assert!(server.process.has_exited(), "the conversation cannot go on");
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
    runtime.advance(Duration::from_millis(500));
    runtime.run();
    assert_eq!(client.processes(), 2);
    client.hello(runtime);

    // A message that is not JSON in a right frame is only skipped.
    let server = client.server();
    server.process.write("Content-Length: 5\r\n\r\nnope!");
    runtime.run();
    assert!(!server.process.has_exited());
}

/// The parts of the output end anywhere, in the middle of a character too.
#[test]
fn nav2_a_message_that_comes_in_parts_is_put_together() {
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
    let body =
        json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"contents": "имя 😀"}}).to_string();
    let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes();
    let middle = body.find("имя").unwrap() + 1 + frame.len() - body.len();
    for part in [
        &frame[..10],
        &frame[10..middle],
        &frame[middle..middle + 2],
        &frame[middle + 2..],
    ] {
        server.process.write(part);
        runtime.run();
    }
    assert_eq!(
        client
            .result(request, runtime)
            .unwrap()
            .unwrap()
            .value
            .contents,
        "имя 😀"
    );
    // Two messages in one part.
    let two = [
        json!({"jsonrpc": "2.0", "method": "window/logMessage", "params": {"type": 4, "message": "a"}}),
        json!({"jsonrpc": "2.0", "id": "x", "method": "window/workDoneProgress/create", "params": {"token": 1}}),
    ];
    let mut bytes = Vec::new();
    for message in two {
        let body = message.to_string();
        bytes.extend(format!("Content-Length: {}\r\n\r\n{body}", body.len()).into_bytes());
    }
    server.process.write(bytes);
    runtime.run();
    let answers = server.heard();
    assert_eq!(
        answers.iter().map(describe).collect::<Vec<_>>(),
        ["answer \"x\""]
    );
}

#[test]
fn rel1_a_server_that_ran_long_before_it_failed_is_started_at_once_again() {
    let runtime = &ManualRuntime::new();
    // The count of failures belongs to a server that keeps failing; a restart by the user resets it.
    let (client, server) = Client::started(runtime);
    server.process.exit(Some(1));
    runtime.run();
    runtime.advance(Duration::from_millis(500));
    runtime.run();
    let server = client.hello(runtime);
    client.run("lsp.restart", runtime).unwrap();
    runtime.run();
    assert!(server.process.has_exited());
    assert_eq!(client.processes(), 3, "a restart on purpose comes at once");
    let server = client.hello(runtime);
    server.process.exit(Some(1));
    runtime.run();
    runtime.advance(Duration::from_millis(500));
    runtime.run();
    assert_eq!(
        client.processes(),
        4,
        "the count began again with the restart"
    );
}
