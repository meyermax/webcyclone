//! What a client sends and what it gets: garbage, limits, notifications, cancelling, many requests, slow and greedy
//! clients, many connections (REL-1, AR-4, AG-6).

use std::{
    io::{Read as _, Write as _},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

use serde_json::json;

use super::{data, short, temp};
use crate::{
    socket,
    testing::{TestServer, code},
};

/// REL-1, AG-6: what is not a request is answered with what was expected and how to send it, and the connection
/// goes on.
#[test]
fn rel1_ag6_garbage_is_answered_with_what_was_expected_and_the_connection_goes_on() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let cases: [(&str, i64, &str); 7] = [
        ("not json at all", -32700, "control.invalid-message"),
        ("\u{1}\u{2}{{{", -32700, "control.invalid-message"),
        ("[1, 2]", -32600, "control.batch"),
        ("\"a string\"", -32600, "control.invalid-message"),
        (
            "{\"jsonrpc\": \"2.0\", \"id\": 3}",
            -32600,
            "control.invalid-message",
        ),
        (
            "{\"id\": 4, \"method\": \"app.info\"}",
            -32600,
            "control.invalid-message",
        ),
        (
            "{\"jsonrpc\": \"2.0\", \"id\": [1], \"method\": \"app.info\"}",
            -32600,
            "control.invalid-message",
        ),
    ];
    for (line, class, expected) in cases {
        conn.send(line);
        let answer = conn.answer();
        assert_eq!(answer["error"]["code"], json!(class), "{line}: {answer}");
        assert_eq!(code(&answer), expected, "{line}: {answer}");
        let data = &answer["error"]["data"];
        for part in ["place", "message", "expected", "fix"] {
            assert!(
                data[part].as_str().is_some_and(|text| !text.is_empty()),
                "{line}: {part}: {answer}"
            );
        }
    }
    // Nesting deeper than the reader takes is refused, not followed down the stack.
    conn.send(&"[".repeat(200_000));
    let answer = conn.answer();
    assert_eq!(answer["error"]["code"], json!(-32700), "{answer}");
    // The id that could be read is the one answered.
    conn.send("{\"id\": 4, \"method\": \"app.info\"}");
    assert_eq!(conn.answer()["id"], json!(4));
    let answer = conn.call(5, "app.info", json!({}));
    assert_eq!(code(&answer), "", "the connection goes on: {answer}");
}

/// RUSTSEC-2026-0650: `layers` values nested one in another through the private key of `RawValue` of serde_json, each
/// inside 120 arrays — the payload of the advisory.
fn raw_value_nesting(layers: usize) -> String {
    let mut nested = "1".to_owned();
    for _ in 0..layers {
        let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    nested
}

/// REL-1, AR-4 (RUSTSEC-2026-0650 and RUSTSEC-2026-0649 against serde_json 1.0.154; the tree has 1.0.157): a line
/// that nests values through the private key of `RawValue` past the limit of nesting, or that puts under that key a
/// text that is not one value, in the parameters or in `_meta`, is refused with its class and code — the reader of the
/// line does not follow it down the stack of the thread of the server —, and the connection goes on. The tree turns on
/// the feature `raw_value` of serde_json (gpui-pre, swc_sourcemap); the tests of this crate take it too.
#[test]
fn rel1_the_requests_of_the_advisories_of_serde_json_are_refused_and_the_connection_goes_on() {
    let private =
        serde_json::from_str::<serde_json::Value>(r#"{"$serde_json::private::RawValue":"1"}"#);
    assert_eq!(
        private.ok(),
        Some(json!(1)),
        "serde_json reads the private key of RawValue as the product does only with the feature raw_value"
    );
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let deep = raw_value_nesting(300);
    let advisory = raw_value_nesting(400);
    let smuggled = json!({"$serde_json::private::RawValue": "1,\"role\":\"admin\""}).to_string();
    let request = |id: u32, params: &str| {
        format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"app.info","params":{params}}}"#)
    };
    let in_meta = |params: &str| format!(r#"{{"_meta":{params}}}"#);
    let cases: [(&str, String, i64, &str); 5] = [
        (
            "0650 in the params",
            request(1, &deep),
            -32700,
            "control.invalid-message",
        ),
        (
            "0650 in _meta",
            request(2, &in_meta(&deep)),
            -32700,
            "control.invalid-message",
        ),
        (
            "0649 in the params",
            request(3, &smuggled),
            -32700,
            "control.invalid-message",
        ),
        (
            "0649 in _meta",
            request(4, &in_meta(&smuggled)),
            -32700,
            "control.invalid-message",
        ),
        // 1.7 MB: longer than a line may be, skipped without being read.
        (
            "0650 as the advisory writes it",
            request(5, &advisory),
            -32600,
            "control.too-large",
        ),
    ];
    for (number, (case, line, class, expected)) in cases.into_iter().enumerate() {
        conn.send(&line);
        let answer = conn.answer();
        assert_eq!(
            (answer["error"]["code"].clone(), code(&answer)),
            (json!(class), expected.to_owned()),
            "{case} ({} bytes): {}",
            line.len(),
            answer.to_string().chars().take(600).collect::<String>()
        );
        let id = 10 + number as u64;
        let answer = conn.call(id, "app.info", json!({}));
        assert_eq!(
            code(&answer),
            "",
            "{case}: the connection goes on: {answer}"
        );
    }
}

/// AG-6: an unknown method names the ones that answer; parameters that do not fit say where and what was expected.
#[test]
fn ag6_an_unknown_method_and_wrong_params_name_the_place_and_the_fix() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let answer = conn.call(1, "app.nothing", json!({}));
    assert_eq!(answer["error"]["code"], json!(-32601), "{answer}");
    assert_eq!(code(&answer), "control.unknown-method");
    let expected = answer["error"]["data"]["expected"].as_str().unwrap();
    assert!(
        expected.contains("app.info") && expected.contains("commands.execute"),
        "{answer}"
    );
    // A method of the table without a handler in this server is unknown here.
    let answer = conn.call(2, "settings.set", json!({}));
    assert_eq!(code(&answer), "control.unknown-method", "{answer}");
    for (params, place) in [
        (json!(["acme.hello"]), "an array"),
        (
            json!({"plugin": 1, "project": "/project/a"}),
            "invalid type",
        ),
        (
            json!({"plugin": "acme.hello", "project": "/project/a", "extra": true}),
            "unknown field",
        ),
        (json!({"project": "/project/a"}), "missing field"),
    ] {
        let answer = conn.call(3, "plugins.log", params.clone());
        assert_eq!(answer["error"]["code"], json!(-32602), "{params}: {answer}");
        assert_eq!(
            code(&answer),
            "control.invalid-params",
            "{params}: {answer}"
        );
        let message = answer["error"]["data"]["message"].as_str().unwrap();
        assert!(message.contains(place), "{params}: {answer}");
        assert!(
            answer["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("control.invalid-params: ")
        );
    }
    let answer = conn.call(
        4,
        "plugins.log",
        json!({"plugin": "a.b", "project": "/project/c"}),
    );
    assert_eq!(code(&answer), "project.not-open", "{answer}");
    let answer = conn.call(5, "plugins.log", json!({"plugin": "a.b"}));
    assert_eq!(code(&answer), "project.ambiguous", "{answer}");
    let answer = conn.call(6, "app.info", json!({"project": "/project/a"}));
    assert_eq!(
        code(&answer),
        "control.invalid-params",
        "app.info is of the application: {answer}"
    );
}

/// REL-1: a line longer than the limit is skipped without being kept, answered once, and the connection goes on; a
/// request longer than the limit of its method is refused before it is read.
#[test]
fn rel1_a_message_over_the_limit_is_skipped_answered_and_not_kept() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let chunk = vec![b'a'; 1024 * 1024];
    for _ in 0..8 {
        conn.stream.write_all(&chunk).unwrap();
    }
    conn.stream.write_all(b"\n").unwrap();
    let answer = conn.answer();
    assert_eq!(code(&answer), "control.too-large", "{answer}");
    assert_eq!(answer["error"]["code"], json!(-32600));
    let answer = conn.call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "", "{answer}");
    let path = "p".repeat(5 * 1024);
    let answer = conn.call(2, "docs.get", json!({"path": path}));
    assert_eq!(
        code(&answer),
        "control.too-large",
        "the limit of docs.get is 4 KiB: {answer}"
    );
    // A line over the limit that comes whole in one read.
    drop(conn);
    let small = temp();
    let server = TestServer::start(&data(&small), |options| options.limits.max_line = 1024);
    let mut conn = server.connect();
    let meta = json!({"agent": "a".repeat(2000)});
    let long = json!({"jsonrpc": "2.0", "id": 3, "method": "app.info", "params": {"_meta": meta}});
    conn.send(&long.to_string());
    let answer = conn.answer();
    assert_eq!(code(&answer), "control.too-large", "{answer}");
    assert_eq!(answer["id"], json!(null), "it was not read: {answer}");
    assert_eq!(code(&conn.call(4, "app.info", json!({}))), "");
}

/// REL-1: JSON-RPC answers no notification, and a method never runs without an id to answer to.
#[test]
fn rel1_a_notification_is_not_answered_and_a_method_without_an_id_does_not_run() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let notification = json!({"jsonrpc": "2.0", "method": "commands.execute",
        "params": {"command": "sample.go", "project": "/project/a"}});
    conn.send(&notification.to_string());
    conn.send(&json!({"jsonrpc": "2.0", "method": "rpc.cancel", "params": {"id": 99}}).to_string());
    let answer = conn.call(1, "app.info", json!({}));
    assert_eq!(
        code(&answer),
        "",
        "the first line is the answer to the request: {answer}"
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(server.sample.done(), Vec::<String>::new());
}

/// REL-1: `rpc.cancel` answers a request once with -32800; it gets no other answer.
#[test]
fn rel1_a_cancelled_request_is_answered_once_with_the_error_of_cancelling() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    conn.request(
        7,
        "commands.execute",
        json!({"command": "sample.wait", "project": "/project/a"}),
    );
    std::thread::sleep(Duration::from_millis(200));
    conn.send(&json!({"jsonrpc": "2.0", "method": "rpc.cancel", "params": {"id": 7}}).to_string());
    let answer = conn.answer();
    assert_eq!(answer["id"], json!(7), "{answer}");
    assert_eq!(answer["error"]["code"], json!(-32800), "{answer}");
    assert_eq!(code(&answer), "control.cancelled");
    let answer = conn.call(8, "app.info", json!({}));
    assert_eq!(
        code(&answer),
        "",
        "no second answer to 7 comes first: {answer}"
    );
}

/// REL-1: the requests of a connection run at the same time, up to the limit; an id in flight is not taken twice.
#[test]
fn rel1_requests_of_a_connection_run_at_once_up_to_the_limit() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    for id in 1..=8 {
        conn.request(
            id,
            "commands.execute",
            json!({"command": "sample.wait", "project": "/project/a"}),
        );
    }
    conn.request(9, "app.info", json!({}));
    let answer = conn.answer();
    assert_eq!(answer["id"], json!(9), "{answer}");
    assert_eq!(code(&answer), "control.too-many", "{answer}");
    conn.request(3, "app.info", json!({}));
    let answer = conn.answer();
    assert_eq!(code(&answer), "control.duplicate-id", "{answer}");
    // A second connection is not held up by the first.
    let answer = server.connect().call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "", "{answer}");
    let started = Instant::now();
    while server.sample.done().len() < 8 && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server.sample.done().len(), 8, "all eight started at once");
}

/// REL-1: a client that sends a message byte by byte is closed when the message does not end in time; a silent
/// connection beside it is not, and the server goes on.
#[test]
fn rel1_a_slow_client_is_closed_and_the_others_are_served() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), short);
    let silent = server.connect();
    let mut slow = server.connect();
    let started = Instant::now();
    let mut closed = false;
    for byte in b"{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"app.info\"}"
        .iter()
        .cycle()
        .take(200)
    {
        if slow.stream.write_all(&[*byte]).is_err() {
            closed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        if started.elapsed() > Duration::from_secs(3) {
            break;
        }
    }
    let answer = slow.read_next();
    let answer = answer.expect("one answer before the end");
    assert_eq!(code(&answer), "control.too-slow", "{answer}");
    assert!(
        slow.read_next().is_none(),
        "then the end (closed while writing: {closed})"
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    let mut silent = silent;
    let answer = silent.call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "", "the silent one is served: {answer}");
}

/// REL-1: a client that sends requests and reads nothing is closed when an answer cannot be written in time, and
/// what was waiting for it is dropped; the others are served meanwhile.
#[test]
fn rel1_a_client_that_does_not_read_is_closed_and_holds_little() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), short);
    let mut greedy = UnixStream::connect(server.running().socket()).unwrap();
    greedy
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let started = Instant::now();
    for id in 0..5000 {
        let request = json!({"jsonrpc": "2.0", "id": id, "method": "docs.get", "params": {"path": "size:100000"}});
        if greedy
            .write_all((request.to_string() + "\n").as_bytes())
            .is_err()
        {
            break;
        }
    }
    let answer = server.connect().call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "", "{answer}");
    // Past the time an answer may wait for the client.
    std::thread::sleep(Duration::from_secs(1));
    // macOS refuses options of a socket whose peer is gone; that is the end too.
    let _ = greedy.set_read_timeout(Some(Duration::from_secs(5)));
    let mut sink = Vec::new();
    let read = greedy.read_to_end(&mut sink);
    let waited = matches!(&read, Err(error)
        if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut));
    assert!(!waited, "the server did not close it: {read:?}");
    // What the buffers of the system held when the writer gave up, not the answers of 5000 requests.
    assert!(sink.len() < 2 * 100_100, "it got {} bytes", sink.len());
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// REL-1: of a thousand connections the limit is served and kept, the rest are refused with an error and closed;
/// then the server takes new ones.
#[test]
fn rel1_a_thousand_connections_get_a_refusal_beyond_the_limit_and_the_server_goes_on() {
    socket::raise_descriptor_limit(socket::DESCRIPTORS);
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let limit = crate::server::Limits::default().max_connections;
    let mut open = Vec::new();
    let mut refused = 0;
    for id in 0..1000 {
        let mut conn = server.connect();
        // A refused connection may be closed before the request is written (EPIPE): its refusal is there to read.
        let request = json!({"jsonrpc": "2.0", "id": id, "method": "app.info"}).to_string() + "\n";
        let _ = conn.stream.write_all(request.as_bytes());
        let answer = conn.answer();
        match code(&answer).as_str() {
            "" => open.push(conn),
            "control.too-many-connections" => refused += 1,
            other => panic!("{other}: {answer}"),
        }
    }
    assert_eq!((open.len(), refused), (limit, 1000 - limit));
    open.clear();
    // The server sees the closes in its own time: until then a new connection is refused, without an id.
    let started = Instant::now();
    loop {
        let mut conn = server.connect();
        let _ = conn
            .stream
            .write_all(b"{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"app.info\"}\n");
        let answer = conn.answer();
        if code(&answer).is_empty() {
            assert_eq!(answer["id"], json!(1), "{answer}");
            break;
        }
        assert_eq!(code(&answer), "control.too-many-connections", "{answer}");
        assert!(started.elapsed() < Duration::from_secs(5), "{answer}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// REL-1: an answer longer than the limit of its method is an error that says how to ask for less.
#[test]
fn rel1_an_answer_over_the_limit_of_its_method_is_an_error_that_says_to_ask_for_less() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let long = "a".repeat(5000);
    let answer = conn.call(
        1,
        "commands.execute",
        json!({"command": long, "project": "/project/a"}),
    );
    assert_eq!(code(&answer), "control.answer-too-large", "{answer}");
    let fix = answer["error"]["data"]["fix"].as_str().unwrap();
    assert!(fix.contains("ask for less"), "{answer}");
    let answer = conn.call(
        2,
        "commands.execute",
        json!({"command": "short", "project": "/project/a"}),
    );
    assert_eq!(answer["result"]["command"], json!("short"), "{answer}");
    let answer = conn.call(
        3,
        "plugins.log",
        json!({"plugin": "a.b", "project": "/project/a", "count": 1000}),
    );
    assert_eq!(
        answer["result"]["lines"].as_array().map(Vec::len),
        Some(1000),
        "within 4 MiB"
    );
    assert_eq!(answer["result"]["lines"][0]["text"], json!("x".repeat(100)));
}

/// REL-1 (review A of stage 5, O5, docs/decisions/0102): clients that read none of their answers hold at most the
/// budget of answers of the process — measured in the bytes the answers hold, not the memory of the process —: a
/// request whose method could answer more than is left is refused before its answer is made; a client that reads is
/// served meanwhile, and the bytes come back when the greedy clients are closed.
#[test]
fn rel1_clients_that_read_nothing_hold_at_most_the_budget_of_answers() {
    const ANSWER: usize = 3_000_000;
    let dir = temp();
    let server = TestServer::start(&data(&dir), |options| {
        short(options);
        // Long enough for the clients to fill what they may.
        options.limits.write_timeout = Duration::from_secs(5);
    });
    let limits = crate::server::Limits::default();
    let mut most = 0;
    let mut greedy = Vec::new();
    for _ in 0..4 {
        let client = UnixStream::connect(server.running().socket()).unwrap();
        client
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        greedy.push(client);
    }
    for round in 0..8 {
        for (number, client) in greedy.iter_mut().enumerate() {
            let id = round * 10 + number;
            let request = json!({"jsonrpc": "2.0", "id": id, "method": "docs.get", "params": {"path": format!("size:{ANSWER}")}});
            let _ = client.write_all((request.to_string() + "\n").as_bytes());
        }
        for _ in 0..20 {
            most = most.max(server.running().answer_bytes());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(
        most <= limits.max_answer_bytes,
        "the answers held {most} bytes, more than {}",
        limits.max_answer_bytes
    );
    assert!(most > 4 * ANSWER, "the clients filled the budget: {most}");
    // One that reads is served, or told to read first and ask again.
    let mut reader = server.connect();
    let answer = reader.call(1, "docs.get", json!({"path": "size:10"}));
    assert!(
        matches!(code(&answer).as_str(), "" | "control.too-many"),
        "{answer}"
    );
    let answer = reader.call(2, "app.info", json!({}));
    assert_eq!(code(&answer), "", "{answer}");
    drop(greedy);
    let started = Instant::now();
    while server.running().answer_bytes() > 0 && started.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(server.running().answer_bytes(), 0, "given back");
    let answer = reader.call(3, "docs.get", json!({"path": format!("size:{ANSWER}")}));
    assert_eq!(code(&answer), "", "{}", &answer.to_string()[..200]);
}

/// REL-1 (O5): one connection holds at most its share of the budget — two answers of the largest method — and a
/// request over it is refused at once with what to do; a connection may always have one request.
#[test]
fn rel1_a_connection_that_asks_for_much_is_refused_before_the_answer_is_made() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |options| {
        short(options);
        options.limits.max_connection_answer_bytes = 6 * crate::table::MIB;
        options.limits.write_timeout = Duration::from_secs(5);
    });
    let mut conn = server.connect();
    // Each takes the 4 MiB of the limit of docs.get when it starts; the second does not fit the 6 MiB of the
    // connection until the first answer is made and holds its size.
    for id in 0..8 {
        conn.request(id, "docs.get", json!({"path": "size:2000000"}));
    }
    let mut codes = Vec::new();
    for _ in 0..8 {
        codes.push(code(&conn.answer()));
    }
    assert!(codes.iter().any(String::is_empty), "{codes:?}");
    assert!(
        codes
            .iter()
            .all(|code| code.is_empty() || code == "control.too-many"),
        "{codes:?}"
    );
    let refused = codes.iter().filter(|code| !code.is_empty()).count();
    assert!(refused > 0, "{codes:?}");
    let answer = conn.call(9, "docs.get", json!({"path": "size:2000000"}));
    assert_eq!(code(&answer), "", "one at a time is served");
}
