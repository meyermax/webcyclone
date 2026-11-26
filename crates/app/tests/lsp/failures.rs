//! REL-1, AR-4: a server that fails, hangs, does not read or writes garbage does not stop typing, and it
//! is started again until it fails too often.

use std::time::Duration;

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_core::api::{status_bar::StatusLevel, text::Position};

use crate::support::{Client, MAIN, describe};

/// The pauses before the starts after the failures, in milliseconds: 0.5 s and doubling.
const PAUSES: [u64; 5] = [500, 1_000, 2_000, 4_000, 8_000];

#[gpui_kit::test]
fn rel1_a_server_that_fails_is_started_again_with_a_growing_pause_until_it_is_stopped(
    cx: &mut TestAppContext,
) {
    let (client, server) = Client::started(cx);
    server
        .process
        .write_error("panic: assignment to entry in nil map\n");
    server.process.exit(Some(2));
    cx.run_until_parked();
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
    for (failure, pause) in PAUSES.into_iter().enumerate() {
        assert_eq!(client.processes(), failure + 1);
        cx.executor()
            .advance_clock(Duration::from_millis(pause - 1));
        cx.run_until_parked();
        assert_eq!(client.processes(), failure + 1, "not before the pause");
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert_eq!(client.processes(), failure + 2);
        // It says hello and gets the documents again, then fails.
        let server = client.hello(cx);
        assert_eq!(server.methods(), ["initialized", "textDocument/didOpen"]);
        server.process.exit(Some(2));
        cx.run_until_parked();
    }
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(client.processes(), 6, "stopped for good");
    assert_eq!(
        client.status(),
        ("TypeScript: stopped".into(), StatusLevel::Error)
    );
    assert_eq!(client.status_command().as_deref(), Some("lsp.restart"));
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
        client.result(request, cx).unwrap_err().code,
        "lsp.not-running"
    );

    // The user starts it again.
    client.run("lsp.restart", cx).unwrap();
    cx.run_until_parked();
    assert_eq!(client.processes(), 7);
    let server = client.hello(cx);
    assert_eq!(server.methods(), ["initialized", "textDocument/didOpen"]);
    assert_eq!(client.notifications(), Vec::<(String, String)>::new());
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
}

#[gpui_kit::test]
fn rel1_requests_that_wait_when_the_server_fails_end_with_an_error(cx: &mut TestAppContext) {
    let (client, server) = Client::started(cx);
    let document = client.document(MAIN);
    let request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    cx.run_until_parked();
    server.take_request("textDocument/hover");
    server.process.exit(None);
    let error = client.result(request, cx).unwrap_err();
    assert_eq!(error.code, "lsp.not-running");
}

/// AR-4: a server that hangs answers nothing; the core gives the request up, typing goes on.
#[gpui_kit::test]
fn ar4_a_server_that_hangs_does_not_hold_typing(cx: &mut TestAppContext) {
    let (client, server) = Client::started(cx);
    server.heard();
    let document = client.document(MAIN);
    let request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    cx.run_until_parked();
    // Typing while it waits: every key is a message in the queue, nothing waits for the server.
    for (index, letter) in ["a", "b", "c"].into_iter().enumerate() {
        let marker = format!("user.{}", &"abc"[..index]);
        client.host.documents.type_after(MAIN, &marker, letter);
        cx.run_until_parked();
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
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        client.status(),
        ("TypeScript: not responding".into(), StatusLevel::Warning)
    );
    cx.executor().advance_clock(Duration::from_secs(2));
    // The limit of the core: 5 s while the user types.
    let error = client.result(request, cx).unwrap_err();
    assert_eq!(error.code, "call.timeout", "{error}");
    let cancel = server.take_request("$/cancelRequest");
    assert_eq!(cancel["params"]["id"], 2);

    // It wakes up.
    server.notify("window/logMessage", json!({"type": 3, "message": "back"}));
    cx.run_until_parked();
    assert_eq!(
        client.status(),
        ("TypeScript 7.0.2".into(), StatusLevel::Normal)
    );
}

/// The core keeps 16 MiB for a process that does not read; then the client kills it and starts another.
#[gpui_kit::test]
fn rel1_a_server_that_does_not_read_is_started_again(cx: &mut TestAppContext) {
    let client = Client::trusted(cx);
    let big = format!("{}// конец\n", "// 😀 большой файл\n".repeat(800_000));
    assert!(big.len() > 16 * 1024 * 1024);
    client.host.documents.add_file("src/big.ts", &big);
    client.host.documents.open("src/big.ts");
    client.hello(cx);
    // The server never reads its input again: the text of the file waits there.
    client.host.documents.type_after("src/big.ts", "конец", "!");
    cx.run_until_parked();
    assert!(client.server().process.has_exited(), "killed");
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(client.processes(), 2);
}

#[gpui_kit::test]
fn rel1_a_server_that_does_not_say_hello_is_given_up(cx: &mut TestAppContext) {
    let client = Client::trusted(cx);
    client.host.documents.open(MAIN);
    cx.run_until_parked();
    let server = client.server();
    for _ in 0..59 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
    assert!(!server.process.has_exited());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(server.process.has_exited());
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
}

#[gpui_kit::test]
fn rel1_garbage_in_the_output_of_the_server_ends_it(cx: &mut TestAppContext) {
    let (client, server) = Client::started(cx);
    server.process.write("Listening on stdin\r\n\r\n");
    cx.run_until_parked();
    assert!(server.process.has_exited(), "the conversation cannot go on");
    assert_eq!(
        client.status(),
        ("TypeScript: restarting".into(), StatusLevel::Warning)
    );
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(client.processes(), 2);
    client.hello(cx);

    // A message that is not JSON in a right frame is only skipped.
    let server = client.server();
    server.process.write("Content-Length: 5\r\n\r\nnope!");
    cx.run_until_parked();
    assert!(!server.process.has_exited());
}

/// The parts of the output end anywhere, in the middle of a character too.
#[gpui_kit::test(iterations = 5)]
fn nav2_a_message_that_comes_in_parts_is_put_together(cx: &mut TestAppContext) {
    let (client, server) = Client::started(cx);
    server.heard();
    let document = client.document(MAIN);
    let request = client
        .host
        .calls
        .hover(&document, Position::new(1, 5))
        .unwrap();
    cx.run_until_parked();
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
        cx.run_until_parked();
    }
    assert_eq!(
        client.result(request, cx).unwrap().unwrap().value.contents,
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
    cx.run_until_parked();
    let answers = server.heard();
    assert_eq!(
        answers.iter().map(describe).collect::<Vec<_>>(),
        ["answer \"x\""]
    );
}

#[gpui_kit::test]
fn rel1_a_server_that_ran_long_before_it_failed_is_started_at_once_again(cx: &mut TestAppContext) {
    // The count of failures belongs to a server that keeps failing; a restart by the user resets it.
    let (client, server) = Client::started(cx);
    server.process.exit(Some(1));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    let server = client.hello(cx);
    client.run("lsp.restart", cx).unwrap();
    cx.run_until_parked();
    assert!(server.process.has_exited());
    assert_eq!(client.processes(), 3, "a restart on purpose comes at once");
    let server = client.hello(cx);
    server.process.exit(Some(1));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(
        client.processes(),
        4,
        "the count began again with the restart"
    );
}
