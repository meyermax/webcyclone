//! The main thread behind the server: a busy one, cancelling, closing a project, quitting, who calls (AR-4, REL-1,
//! AG-1, AG-5).

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde_json::json;

use super::{data, temp};
use crate::{
    server::{self, Gone, Job, MainThread, Options, Running},
    testing::{Conn, PROJECT_A, PROJECT_B, Sample, TestServer, code, handlers},
};

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// AR-4: a call the main thread did not take before the time of its method ran out is refused with `call.timeout`
/// and never done, even when the main thread is free again; `app.info` answers while the main thread is busy.
#[test]
fn ar4_a_call_the_main_thread_did_not_take_in_time_is_refused_and_never_done() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    server.stall(Duration::from_millis(3000));
    let started = Instant::now();
    let answer = conn.call(1, "app.info", json!({}));
    assert_eq!(code(&answer), "", "{answer}");
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "app.info did not wait for the main thread"
    );
    let answer = conn.call(2, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "call.timeout", "{answer}");
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_secs(2) && waited < Duration::from_millis(2900),
        "{waited:?}"
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        server.sample.done(),
        Vec::<String>::new(),
        "timed out means not done"
    );
    let answer = conn.call(3, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "", "a free main thread does it: {answer}");
}

/// AR-4: a request cancelled, or whose connection closed, before the main thread took it is never done.
#[test]
fn ar4_a_request_cancelled_before_the_main_thread_took_it_is_never_done() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    server.stall(Duration::from_millis(800));
    conn.request(1, "documents.list", json!({"project": PROJECT_A}));
    std::thread::sleep(Duration::from_millis(100));
    conn.send(&json!({"jsonrpc": "2.0", "method": "rpc.cancel", "params": {"id": 1}}).to_string());
    assert_eq!(code(&conn.answer()), "control.cancelled");
    let mut closing = server.connect();
    closing.request(1, "documents.list", json!({"project": PROJECT_B}));
    std::thread::sleep(Duration::from_millis(100));
    drop(closing);
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(server.sample.done(), Vec::<String>::new());
}

/// AG-1: a long method starts on the main thread and answers later without holding it or the server.
#[test]
fn ag1_a_long_method_answers_later_without_holding_the_server() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let params = json!({"command": "sample.after", "arguments": {"ms": 600}, "project": PROJECT_A});
    conn.request(1, "commands.execute", params);
    let started = Instant::now();
    let answer = conn.call(2, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "", "{answer}");
    assert!(started.elapsed() < Duration::from_millis(500));
    let answer = conn.answer();
    assert_eq!(answer["id"], json!(1), "{answer}");
    assert_eq!(
        answer["result"]["command"],
        json!("sample.after"),
        "{answer}"
    );
    assert!(started.elapsed() >= Duration::from_millis(550));
}

/// REL-1: quitting answers the requests in flight with `app.quitting` and removes the socket, in a moment.
#[test]
fn rel1_quitting_answers_the_requests_in_flight_and_removes_the_socket() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let socket = server.running().socket().to_owned();
    let mut conn = server.connect();
    conn.request(
        1,
        "commands.execute",
        json!({"command": "sample.wait", "project": PROJECT_A}),
    );
    wait_until("the command started", || server.sample.done().len() == 1);
    let started = Instant::now();
    server.quit();
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "{:?}",
        started.elapsed()
    );
    let answer = conn.answer();
    assert_eq!(answer["id"], json!(1), "{answer}");
    assert_eq!(code(&answer), "app.quitting", "{answer}");
    assert!(conn.read_next().is_none(), "then the end");
    assert!(!socket.exists());
}

/// REL-1: the request of a project that closes ends with `project.closed`; the next one is `project.not-open`.
#[test]
fn rel1_a_request_of_a_project_that_closes_ends_with_project_closed() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    conn.request(
        1,
        "commands.execute",
        json!({"command": "sample.wait", "project": PROJECT_A}),
    );
    wait_until("the command started", || server.sample.done().len() == 1);
    server.running().publish(vec![PathBuf::from(PROJECT_B)]);
    let answer = conn.answer();
    assert_eq!(code(&answer), "project.closed", "{answer}");
    let answer = conn.call(2, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "project.not-open", "{answer}");
    let answer = conn.call(3, "app.info", json!({}));
    assert_eq!(answer["result"]["projects"], json!([PROJECT_B]), "{answer}");
}

/// The main thread of an application whose project A closes with its window while a job for it waits: the job goes with
/// the window, and the server hears of the project before it.
struct Closing(Arc<Mutex<Option<Running>>>);

impl MainThread<Sample> for Closing {
    fn post(&self, project: Option<&Path>, job: Job<Sample>) -> Result<(), Gone> {
        assert_eq!(
            project,
            Some(Path::new(PROJECT_A)),
            "whose window it is for"
        );
        let running = self.0.lock().unwrap();
        let running = running.as_ref().expect("the server runs");
        running.publish(vec![PathBuf::from(PROJECT_B)]);
        drop(job);
        Ok(())
    }
}

/// REL-1, UI-8 (docs/decisions/0171): the job of a call goes with the window of its project: the project is closed, the
/// application does not quit. With the project still open a job nobody runs is the end of the application.
#[test]
fn sa_rel1_ui8_a_job_that_went_with_the_window_of_its_project_is_project_closed() {
    let dir = temp();
    let mut options = Options::new(data(&dir), false);
    options.projects = vec![PathBuf::from(PROJECT_A), PathBuf::from(PROJECT_B)];
    let kept = Arc::<Mutex<Option<Running>>>::default();
    let main = Arc::new(Closing(kept.clone()));
    let running = server::start(options, Arc::new(handlers()), main).expect("the server starts");
    let mut conn = Conn::to(running.socket());
    *kept.lock().unwrap() = Some(running);
    let answer = conn.call(1, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "project.closed", "{answer}");
    let running = kept.lock().unwrap().take();
    running.expect("the server runs").stop();
}

/// REL-1: without a main thread a method that needs it answers `app.quitting` at once.
#[test]
fn rel1_a_main_thread_that_is_gone_answers_app_quitting_at_once() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    server.main.quit();
    let started = Instant::now();
    let answer = server
        .connect()
        .call(1, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "app.quitting", "{answer}");
    assert!(started.elapsed() < Duration::from_millis(500));
}

/// AG-5: with `--safe-mode` a method that acts is refused before anything runs; the ones that read answer.
#[test]
fn ag5_safe_mode_refuses_a_method_that_acts_before_it_runs() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |options| options.safe_mode = true);
    let mut conn = server.connect();
    let answer = conn.call(
        1,
        "commands.execute",
        json!({"command": "sample.go", "project": PROJECT_A}),
    );
    assert_eq!(code(&answer), "control.safe-mode", "{answer}");
    let answer = conn.call(2, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(code(&answer), "", "{answer}");
    assert_eq!(
        conn.call(3, "app.info", json!({}))["result"]["safe_mode"],
        json!(true)
    );
    assert_eq!(
        server.sample.done(),
        vec![format!("documents.list {PROJECT_A} by socket")]
    );
}

/// AG-1: who calls comes in `_meta`; a name that cannot be shown is refused; a method of a project is about the one
/// named, or the only one.
#[test]
fn ag1_the_caller_and_the_project_of_a_call_come_from_its_parameters() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    let named = json!({"project": PROJECT_B, "_meta": {"agent": "claude-code", "face": "mcp"}});
    assert_eq!(code(&conn.call(1, "documents.list", named)), "");
    for (meta, expected) in [
        (json!({"agent": "two\nlines"}), "control.invalid-agent"),
        (json!({"agent": ""}), "control.invalid-agent"),
        (json!({"agent": 1}), "control.invalid-params"),
        (json!({"face": "telnet"}), "control.invalid-params"),
        (json!("ctl"), "control.invalid-params"),
    ] {
        let params = json!({"project": PROJECT_A, "_meta": meta});
        let answer = conn.call(2, "documents.list", params);
        assert_eq!(code(&answer), expected, "{meta}: {answer}");
    }
    let answer = conn.call(3, "app.info", json!({"_meta": {"agent": "a"}}));
    assert_eq!(code(&answer), "", "app.info takes `_meta` too: {answer}");
    assert_eq!(
        server.sample.done(),
        vec![format!("documents.list {PROJECT_B} by claude-code")]
    );
    drop(conn);
    let only = temp();
    let one = TestServer::start_with(&data(&only), vec![PathBuf::from(PROJECT_A)], |_| {});
    assert_eq!(
        code(&one.connect().call(1, "documents.list", json!({}))),
        ""
    );
    assert_eq!(
        one.sample.done(),
        vec![format!("documents.list {PROJECT_A} by socket")]
    );
}
