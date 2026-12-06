//! Question 3 of the probe: a request that needs the main thread, a main thread that is busy, an application that
//! quits and a project that closes while a request runs (AR-4, REL-1).

mod common;

use std::time::{Duration, Instant};

use common::{App, PROJECT_A, code};
use serde_json::json;

#[test]
fn ar4_a_call_the_main_thread_did_not_take_in_time_is_refused_and_never_done() {
    let app = App::start(|_| {});
    let mut busy = app.connect();
    busy.request(1, "probe.block-main", json!({"ms": 3000}));
    std::thread::sleep(Duration::from_millis(100));
    let mut agent = app.connect();
    let began = Instant::now();
    let answer = agent.call(
        2,
        "commands.execute",
        json!({"command": "acme.hello.say-hello"}),
    );
    assert_eq!(code(&answer), "call.timeout", "{answer}");
    let waited = began.elapsed();
    assert!(
        waited >= Duration::from_secs(2) && waited < Duration::from_millis(2600),
        "{waited:?}"
    );
    // The server answered while the main thread was held: it did not wait for it.
    assert!(agent.call(3, "docs.get", json!({}))["result"].is_object());
    assert!(busy.answer()["result"].is_object(), "the long call ends");
    let after = agent.call(4, "app.info", json!({}));
    assert!(after["result"].is_object(), "{after}");
    drop((busy, agent));
    let state = app.quit();
    assert!(
        state.executed.is_empty(),
        "timed out means not done: {:?}",
        state.executed
    );
}

#[test]
fn ar4_a_request_cancelled_before_the_main_thread_took_it_is_never_done() {
    let app = App::start(|_| {});
    let mut busy = app.connect();
    busy.request(1, "probe.block-main", json!({"ms": 800}));
    std::thread::sleep(Duration::from_millis(100));
    let mut agent = app.connect();
    agent.request(
        2,
        "commands.execute",
        json!({"command": "acme.hello.say-hello"}),
    );
    agent.send(r#"{"jsonrpc":"2.0","method":"rpc.cancel","params":{"id":2}}"#);
    assert_eq!(agent.answer()["error"]["code"], json!(-32800));
    // And a request whose connection closes is abandoned the same way.
    let mut gone = app.connect();
    gone.request(3, "commands.execute", json!({"command": "editor.save"}));
    std::thread::sleep(Duration::from_millis(50));
    drop(gone);
    assert!(busy.answer()["result"].is_object());
    let after = agent.call(4, "app.info", json!({}));
    assert!(after["result"].is_object());
    drop((busy, agent));
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}

#[test]
fn rel1_quitting_answers_the_requests_in_flight_and_removes_the_socket() {
    let mut app = App::start(|_| {});
    let socket = app.running().socket().to_path_buf();
    let mut conn = app.connect();
    conn.request(1, "probe.wait", json!({"ms": 10_000}));
    conn.request(2, "probe.wait", json!({"ms": 10_000}));
    std::thread::sleep(Duration::from_millis(100));
    let began = Instant::now();
    app.running.take().expect("running").stop();
    let stopped = began.elapsed();
    let mut ids = Vec::new();
    while let Some(answer) = conn.next() {
        assert_eq!(code(&answer), "app.quitting", "{answer}");
        ids.push(answer["id"].as_u64().unwrap_or(0));
    }
    ids.sort_unstable();
    assert_eq!(ids, [1, 2]);
    assert!(stopped < Duration::from_millis(500), "{stopped:?}");
    assert!(!socket.exists());
    app.quit();
}

#[test]
fn rel1_a_request_of_a_project_that_closes_ends_with_project_closed() {
    let app = App::start(|_| {});
    let mut waiting = app.connect();
    waiting.request(1, "probe.wait", json!({"ms": 10_000, "project": PROJECT_A}));
    let mut person = app.connect();
    let closed = person.call(2, "probe.close-project", json!({"project": PROJECT_A}));
    assert!(closed["result"].is_object(), "{closed}");
    let answer = waiting.answer();
    assert_eq!(
        (answer["id"].clone(), code(&answer)),
        (json!(1), "project.closed".to_owned()),
        "{answer}"
    );
    let again = person.call(3, "plugins.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&again), "project.not-open", "{again}");
    app.quit();
}

#[test]
fn rel1_a_main_thread_that_is_gone_answers_app_quitting_at_once() {
    let app = App::start(|_| {});
    app.host.quit();
    let mut conn = app.connect();
    let began = Instant::now();
    let answer = conn.call(1, "plugins.list", json!({}));
    assert_eq!(code(&answer), "app.quitting", "{answer}");
    assert!(began.elapsed() < Duration::from_millis(500));
    // What the server keeps itself still answers: ctl can tell which process it is.
    assert!(conn.call(2, "app.info", json!({}))["result"].is_object());
    app.quit();
}
