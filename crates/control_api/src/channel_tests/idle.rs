//! The idle socket costs nothing (lesson of docs/decisions/0066): the thread of the server does not wake while nothing
//! happens, with connections that are silent and without any. Measured inside the process: the runtime counts every
//! time the thread wakes from waiting (`on_thread_unpark`).

use std::time::Duration;

use serde_json::json;

use super::{data, temp};
use crate::testing::{TestServer, code};

/// REL-1, AR-4: after the start and a call, three seconds with a silent connection and three without one wake the
/// thread of the server not once.
#[test]
fn rel1_ar4_an_idle_socket_does_not_wake_the_process() {
    let dir = temp();
    let server = TestServer::start(&data(&dir), |_| {});
    let mut conn = server.connect();
    assert_eq!(code(&conn.call(1, "app.info", json!({}))), "");
    assert_eq!(
        code(&conn.call(2, "documents.list", json!({"project": "/project/a"}))),
        ""
    );
    // What the call left — the answer written, the timers of the call — ends now.
    std::thread::sleep(Duration::from_millis(300));
    let before = server.running().wakeups();
    std::thread::sleep(Duration::from_secs(3));
    let silent = server.running().wakeups() - before;
    drop(conn);
    std::thread::sleep(Duration::from_millis(300));
    let before = server.running().wakeups();
    std::thread::sleep(Duration::from_secs(3));
    let alone = server.running().wakeups() - before;
    assert_eq!(
        (silent, alone),
        (0, 0),
        "wakeups with a silent connection, then without one"
    );
    // The count is real: a call wakes it.
    let mut conn = server.connect();
    assert_eq!(code(&conn.call(3, "app.info", json!({}))), "");
    assert!(server.running().wakeups() > before);
}
