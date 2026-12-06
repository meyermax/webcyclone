//! Question 2 of the probe: what a client may send, and the limit on each — no message stops, hangs or grows the
//! application (REL-1, AR-4); every error says what was expected and how to fix it (AG-6).

mod common;

use std::{
    io::{Read as _, Write as _},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

use common::{App, Conn, PROJECT_A, code};
use serde_json::{Value, json};
use webcyclone_stage5_control_probe::error::rpc;

fn short(options: &mut webcyclone_stage5_control_probe::server::Options) {
    options.limits.partial_timeout = Duration::from_millis(300);
    options.limits.write_timeout = Duration::from_millis(300);
}

#[test]
fn rel1_ag6_garbage_is_answered_with_what_was_expected_and_the_connection_goes_on() {
    let app = App::start(|_| {});
    let mut conn = app.connect();
    let cases = [
        ("not json", rpc::PARSE_ERROR),
        (r#"{"id":1,"method":"app.info"}"#, rpc::INVALID_REQUEST),
        (
            r#"{"jsonrpc":"2.0","id":null,"method":"app.info"}"#,
            rpc::INVALID_REQUEST,
        ),
        (r#"{"jsonrpc":"2.0","id":2}"#, rpc::INVALID_REQUEST),
        (
            r#"[{"jsonrpc":"2.0","id":3,"method":"app.info"}]"#,
            rpc::INVALID_REQUEST,
        ),
        ("42", rpc::INVALID_REQUEST),
    ];
    for (line, expected) in cases {
        conn.send(line);
        let answer = conn.answer();
        assert_eq!(answer["error"]["code"], json!(expected), "{line}: {answer}");
        for part in ["code", "place", "message", "expected", "fix"] {
            let text = answer["error"]["data"][part].as_str().unwrap_or("");
            assert!(!text.is_empty(), "{line}: no {part} in {answer}");
        }
    }
    let answer = conn.call(9, "app.info", json!({}));
    assert!(answer["result"].is_object(), "{answer}");
    app.quit();
}

#[test]
fn ag6_an_unknown_method_and_wrong_params_name_the_place_and_the_fix() {
    let app = App::start(|_| {});
    let mut conn = app.connect();
    let unknown = conn.call(1, "plugins.grant", json!({}));
    assert_eq!(
        unknown["error"]["code"],
        json!(rpc::METHOD_NOT_FOUND),
        "{unknown}"
    );
    assert_eq!(code(&unknown), "control.unknown-method");
    let wrong = conn.call(2, "commands.execute", json!({"comand": "x"}));
    assert_eq!(
        wrong["error"]["code"],
        json!(rpc::INVALID_PARAMS),
        "{wrong}"
    );
    let message = wrong["error"]["data"]["message"].as_str().unwrap_or("");
    assert!(message.contains("comand"), "{message}");
    let by_position = conn.call(3, "plugins.list", json!(["/project/a"]));
    assert_eq!(
        by_position["error"]["code"],
        json!(rpc::INVALID_PARAMS),
        "{by_position}"
    );
    app.quit();
}

#[test]
fn rel1_a_message_over_the_limit_is_skipped_answered_and_not_kept() {
    let app = App::start(|options| options.limits.max_line = 64 * 1024);
    let mut conn = app.connect();
    // 8 MiB without a line end, in pieces, then the end.
    let piece = vec![b'x'; 64 * 1024];
    for _ in 0..128 {
        conn.stream.write_all(&piece).expect("written");
    }
    conn.send("");
    let answer = conn.answer();
    assert_eq!(code(&answer), "control.too-large", "{answer}");
    assert_eq!(answer["id"], Value::Null);
    // A method has its own, smaller limit: app.info takes 4 KiB.
    let big = "y".repeat(10 * 1024);
    let answer = conn.call(1, "app.info", json!({"padding": big}));
    assert_eq!(code(&answer), "control.too-large", "{answer}");
    assert!(conn.call(2, "app.info", json!({}))["result"].is_object());
    app.quit();
}

#[test]
fn rel1_a_notification_is_not_answered_and_a_method_without_an_id_does_not_run() {
    let app = App::start(|_| {});
    let mut conn = app.connect();
    conn.send(r#"{"jsonrpc":"2.0","method":"commands.execute","params":{"command":"acme.hello.say-hello"}}"#);
    conn.send(r#"{"jsonrpc":"2.0","method":"anything"}"#);
    let answer = conn.call(1, "app.info", json!({}));
    assert!(
        answer["result"].is_object(),
        "the first answer is the one to the request: {answer}"
    );
    drop(conn);
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}

#[test]
fn rel1_a_cancelled_request_is_answered_once_with_the_error_of_cancelling() {
    let app = App::start(|_| {});
    let mut conn = app.connect();
    conn.request(7, "probe.wait", json!({"ms": 10_000}));
    let began = Instant::now();
    conn.send(r#"{"jsonrpc":"2.0","method":"rpc.cancel","params":{"id":7}}"#);
    let answer = conn.answer();
    assert_eq!(
        (answer["id"].clone(), answer["error"]["code"].clone()),
        (json!(7), json!(rpc::CANCELLED)),
        "{answer}"
    );
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "{:?}",
        began.elapsed()
    );
    let next = conn.call(8, "app.info", json!({}));
    assert!(next["result"].is_object(), "no second answer to 7: {next}");
    app.quit();
}

#[test]
fn rel1_requests_of_a_connection_run_at_once_up_to_the_limit() {
    let app = App::start(|options| options.limits.max_in_flight = 4);
    let mut conn = app.connect();
    for id in 1..=4 {
        conn.request(id, "probe.wait", json!({"ms": 300}));
    }
    conn.request(5, "probe.wait", json!({"ms": 300}));
    let refused = conn.answer();
    assert_eq!(
        (refused["id"].clone(), code(&refused)),
        (json!(5), "control.too-many".to_owned()),
        "{refused}"
    );
    let began = Instant::now();
    let mut ids: Vec<u64> = (0..4)
        .map(|_| conn.answer()["id"].as_u64().unwrap_or(0))
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2, 3, 4]);
    assert!(
        began.elapsed() < Duration::from_millis(600),
        "together, not one after another: {:?}",
        began.elapsed()
    );
    conn.request(6, "probe.wait", json!({"ms": 300}));
    conn.request(6, "app.info", json!({}));
    let mut answers = [conn.answer(), conn.answer()];
    answers.sort_by_key(|answer| answer.get("error").is_some());
    assert_eq!(code(&answers[1]), "control.duplicate-id", "{:?}", answers);
    app.quit();
}

#[test]
fn rel1_a_slow_client_is_closed_and_the_others_are_served() {
    let app = App::start(short);
    let mut slow = app.connect();
    slow.stream
        .write_all(br#"{"jsonrpc":"2.0","id":1,"#)
        .expect("written");
    let began = Instant::now();
    let answer = slow.answer();
    assert_eq!(code(&answer), "control.too-slow", "{answer}");
    assert!(slow.next().is_none(), "closed");
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "{:?}",
        began.elapsed()
    );
    // A silent connection with nothing begun is not slow: it stays.
    let mut silent = app.connect();
    std::thread::sleep(Duration::from_millis(800));
    assert!(silent.call(2, "app.info", json!({}))["result"].is_object());
    app.quit();
}

#[test]
fn rel1_a_client_that_does_not_read_is_closed_and_holds_little() {
    let app = App::start(short);
    let mut stream = UnixStream::connect(app.running().socket()).expect("connects");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("a timeout");
    // Each answer is the whole reference page; nothing is read.
    let request = r#"{"jsonrpc":"2.0","id":1,"method":"docs.get","params":{"path":"methods.md"}}"#;
    let began = Instant::now();
    let mut closed = false;
    for _ in 0..5000 {
        if stream.write_all(format!("{request}\n").as_bytes()).is_err() {
            closed = true;
            break;
        }
    }
    if !closed {
        // The server closes it: what is left to read ends.
        std::thread::sleep(Duration::from_millis(1500));
        // On a socket the server closed, macOS refuses even the timeout.
        closed = match stream.set_read_timeout(Some(Duration::from_secs(5))) {
            Err(_) => true,
            Ok(()) => stream.read_to_end(&mut Vec::new()).is_ok(),
        };
    }
    assert!(closed, "the connection was closed");
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "{:?}",
        began.elapsed()
    );
    let mut other = app.connect();
    assert!(other.call(2, "app.info", json!({}))["result"].is_object());
    app.quit();
}

#[test]
fn rel1_a_thousand_connections_get_a_refusal_beyond_the_limit_and_the_server_goes_on() {
    let app = App::start(|_| {});
    let socket = app.running().socket().to_path_buf();
    let mut open = Vec::new();
    let mut refused = 0;
    for _ in 0..1000 {
        let mut conn = Conn::to(&socket);
        // A refused connection may be closed before the request is written (EPIPE): its refusal is there to read.
        let request = r#"{"jsonrpc":"2.0","id":1,"method":"app.info"}"#;
        let _ = conn.stream.write_all(format!("{request}\n").as_bytes());
        let answer = conn.answer();
        match code(&answer).as_str() {
            "" => open.push(conn),
            "control.too-many-connections" => refused += 1,
            other => panic!("{other}: {answer}"),
        }
    }
    assert_eq!((open.len(), refused), (32, 968));
    open.clear();
    // The server sees the closes on its own time.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut conn = Conn::to(&socket);
        let answer = conn.call(1, "app.info", json!({}));
        if code(&answer).is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "{answer}");
        std::thread::sleep(Duration::from_millis(20));
    }
    app.quit();
}

#[test]
fn rel1_an_answer_over_the_limit_of_its_method_is_an_error_that_says_to_ask_for_less() {
    // app.info answers at most 256 KiB; 5000 open projects of 100 bytes do not fit.
    let projects = (0..5000)
        .map(|n| std::path::PathBuf::from(format!("/{n:0>99}")))
        .collect();
    let app = App::start_with(tempfile::tempdir().expect("a directory"), projects, |_| {});
    let mut conn = app.connect();
    let answer = conn.call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "control.answer-too-large", "{answer}");
    assert!(conn.call(2, "docs.get", json!({}))["result"].is_object());
    let _ = PROJECT_A;
    app.quit();
}
