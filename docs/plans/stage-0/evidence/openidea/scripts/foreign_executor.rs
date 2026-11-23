//! Stage 0 experiment (WebCyclone, AR-4): can `ide-jsonrpc` be used from an
//! executor that is not tokio, with tokio confined to one dedicated thread?
//!
//! The test thread stands in for the GPUI foreground executor: it has no tokio
//! context and drives futures with `futures::executor::block_on`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use ide_jsonrpc::{NoopHandler, Peer, RpcError};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// A Content-Length framed echo server: answers every request with its params,
/// except `hang`, which it never answers.
const SERVER: &str = r#"
import sys, json
inp, out = sys.stdin.buffer, sys.stdout.buffer
while True:
    length = None
    while True:
        line = inp.readline()
        if not line:
            sys.exit(0)
        line = line.strip()
        if not line:
            break
        name, _, value = line.partition(b":")
        if name.lower() == b"content-length":
            length = int(value)
    message = json.loads(inp.read(length))
    if "id" not in message or message.get("method") == "hang":
        continue
    body = json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": message.get("params")}).encode()
    out.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    out.flush()
"#;

/// One tokio worker thread owns all transport tasks.
fn transport_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("jsonrpc-tokio")
        .enable_all()
        .build()
        .unwrap()
}

fn spawn_server(runtime: &tokio::runtime::Runtime) -> Peer {
    // `Peer::spawn` calls `tokio::spawn`, so it needs the runtime context; the guard gives it
    // without moving the caller onto a tokio thread.
    let _context = runtime.enter();
    Peer::spawn(
        "python3",
        &["-c".into(), SERVER.into()],
        &std::env::temp_dir(),
        &[],
        Arc::new(NoopHandler),
        Box::new(|line| eprintln!("server stderr: {line}")),
    )
    .unwrap()
}

#[test]
fn ar_4_request_is_awaited_on_a_foreign_executor() {
    let runtime = transport_runtime();
    let peer = spawn_server(&runtime);

    assert!(tokio::runtime::Handle::try_current().is_err(), "the caller must not be inside tokio");
    for round in 0..100 {
        let reply: Value = block_on(peer.request("echo", json!({ "round": round, "text": "привет 👋" }), None)).unwrap();
        assert_eq!(reply, json!({ "round": round, "text": "привет 👋" }));
    }

    peer.kill();
    assert_eq!(block_on(peer.closed()), None);
    block_on(peer.exited());
}

#[test]
fn ar_4_cancellation_from_a_foreign_thread_ends_the_request() {
    let runtime = transport_runtime();
    let peer = spawn_server(&runtime);

    let cancel = CancellationToken::new();
    let canceller = {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            cancel.cancel();
        })
    };
    let started = Instant::now();
    let result = block_on(peer.request::<_, Value>("hang", (), Some(cancel)));
    assert!(matches!(result, Err(RpcError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
    canceller.join().unwrap();

    // The connection survives a cancelled request.
    let reply: Value = block_on(peer.request("echo", json!(1), None)).unwrap();
    assert_eq!(reply, json!(1));
    peer.kill();
}

#[test]
fn rel_1_server_exit_fails_the_pending_request_instead_of_hanging() {
    let runtime = transport_runtime();
    let peer = spawn_server(&runtime);
    let pid = peer.pid().unwrap();

    let killer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        std::process::Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap();
    });
    let result = block_on(peer.request::<_, Value>("hang", (), None));
    assert!(matches!(result, Err(RpcError::Closed)), "{result:?}");
    killer.join().unwrap();
    block_on(peer.closed());
    assert!(peer.is_closed());
}

#[test]
fn spawning_outside_a_tokio_context_panics() {
    let result = std::panic::catch_unwind(|| {
        Peer::spawn("python3", &["-c".into(), SERVER.into()], &std::env::temp_dir(), &[], Arc::new(NoopHandler), Box::new(|_| {}))
    });
    assert!(result.is_err(), "Peer::spawn is documented to need a tokio runtime");
}
