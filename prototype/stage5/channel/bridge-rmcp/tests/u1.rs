//! U1 against the same socket and the same table as U2: the same tools, the same answers, the same refusals.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_stage5_control_probe::{
    jsonrpc, mcp,
    server::{self, MainThread as _, Options, Running, ThreadHost},
    state::{PERSON_ONLY_COMMANDS, State},
    table::METHODS,
};

const U1: &str = env!("CARGO_BIN_EXE_webcyclone-probe-rmcp");

struct App {
    running: Option<Running>,
    host: Arc<ThreadHost>,
    main: Option<JoinHandle<State>>,
    dir: tempfile::TempDir,
}

impl App {
    fn start() -> Self {
        let dir = tempfile::tempdir().expect("a directory");
        let mut options = Options::new(dir.path().join("data"), false);
        options.projects = vec!["/project/a".to_owned()];
        let (host, main) = ThreadHost::start(State::sample(
            std::process::id(),
            false,
            vec![PathBuf::from("/project/a")],
        ));
        let running = server::start(options, host.clone()).expect("starts");
        let publish = running.publisher();
        host.post(Box::new(move |state: &mut State| {
            state.on_projects = Some(Box::new(publish))
        }))
        .expect("posted");
        Self {
            running: Some(running),
            host,
            main: Some(main),
            dir,
        }
    }

    fn data_dir(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    /// A raw request on the socket, for what the bridge should give back.
    fn socket_call(&self, method: &str, params: &Value) -> Value {
        let mut stream = std::os::unix::net::UnixStream::connect(
            self.running.as_ref().expect("running").socket(),
        )
        .expect("connects");
        writeln!(stream, "{}", jsonrpc::request(1, method, params)).expect("written");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("read");
        serde_json::from_str(&line).expect("json")
    }

    fn quit(mut self) -> State {
        self.running.take().expect("running").stop();
        self.host.quit();
        self.main.take().expect("main").join().expect("ends")
    }
}

struct Bridge {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Bridge {
    fn start(data_dir: &PathBuf) -> Self {
        let mut child = Command::new(U1)
            .args(["ctl", "--data-dir"])
            .arg(data_dir)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("U1 starts");
        let reader = BufReader::new(child.stdout.take().expect("stdout"));
        Self { child, reader }
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.child.stdin.as_mut().expect("stdin"), "{message}").expect("written");
    }

    fn send_raw(&mut self, lines: &str) {
        writeln!(self.child.stdin.as_mut().expect("stdin"), "{lines}").expect("written");
    }

    fn answer(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).expect("read");
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}"))
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}

fn meta() -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
           "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "0"},
           "io.modelcontextprotocol/clientCapabilities": {}})
}

fn call_tool(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": arguments, "_meta": meta()}})
}

#[test]
fn ag1_u1_lists_the_tools_of_the_table_and_answers_as_the_socket() {
    let app = App::start();
    let mut bridge = Bridge::start(&app.data_dir());
    bridge.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {"_meta": meta()}}));
    let discovered = bridge.answer();
    let versions = discovered["result"]["supportedVersions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        versions.contains(&json!("2026-07-28")) && versions.contains(&json!("2025-11-25")),
        "{discovered}"
    );
    bridge.send(
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {"_meta": meta()}}),
    );
    let listed = bridge.answer();
    let tools = listed["result"]["tools"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let ours = mcp::tool_definitions(false);
    assert_eq!(tools.len(), ours.len(), "{listed}");
    for (theirs, ours) in tools.iter().zip(&ours) {
        assert_eq!(theirs["name"], ours["name"]);
        assert_eq!(
            theirs["inputSchema"], ours["inputSchema"],
            "{}",
            ours["name"]
        );
        assert_eq!(
            theirs["outputSchema"], ours["outputSchema"],
            "{}",
            ours["name"]
        );
    }
    for (n, method) in METHODS
        .iter()
        .filter(|method| !method.probe_only)
        .enumerate()
    {
        let params: Value = serde_json::from_str(method.example).expect("an example");
        let socket = app.socket_call(method.name, &params);
        bridge.send(&call_tool(10 + n as u64, method.name, params));
        let answer = bridge.answer();
        assert_eq!(
            answer["result"]["structuredContent"], socket["result"],
            "{}: {answer}",
            method.name
        );
    }
    drop(bridge);
    app.quit();
}

#[test]
fn ag5_u1_refuses_what_the_socket_refuses_with_the_same_text() {
    let app = App::start();
    let mut bridge = Bridge::start(&app.data_dir());
    for (n, command) in PERSON_ONLY_COMMANDS.iter().enumerate() {
        bridge.send(&call_tool(
            n as u64,
            "commands.execute",
            json!({"command": command}),
        ));
        let answer = bridge.answer();
        assert_eq!(answer["result"]["isError"], json!(true), "{answer}");
        let text = answer["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(text.starts_with("error control.person-only\n"), "{text}");
    }
    bridge.send(&call_tool(99, "plugins.grant", json!({})));
    assert_eq!(
        bridge.answer()["error"]["code"],
        json!(-32602),
        "an unknown tool is an error of the protocol"
    );
    drop(bridge);
    let state = app.quit();
    assert!(state.executed.is_empty());
}

#[test]
fn ag1_u1_serves_a_legacy_client_too() {
    let app = App::start();
    let mut bridge = Bridge::start(&app.data_dir());
    bridge.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "old", "version": "1"}}}));
    let opened = bridge.answer();
    assert_eq!(
        opened["result"]["protocolVersion"],
        json!("2025-06-18"),
        "{opened}"
    );
    bridge.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    bridge.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "app.info", "arguments": {}}}));
    let answer = bridge.answer();
    assert_eq!(
        answer["result"]["structuredContent"]["projects"],
        json!(["/project/a"]),
        "{answer}"
    );
    drop(bridge);
    app.quit();
}

#[test]
fn ag1_u1_a_cancelled_call_gets_no_answer_and_is_not_done() {
    let app = App::start();
    let mut bridge = Bridge::start(&app.data_dir());
    // Running and answering before the main thread is held (see the test of U2).
    bridge.send(&call_tool(9, "docs.get", json!({})));
    assert_eq!(bridge.answer()["id"], json!(9));
    // The main thread is held; the call waits for it.
    let socket = app
        .running
        .as_ref()
        .expect("running")
        .socket()
        .to_path_buf();
    let busy = std::thread::spawn(move || {
        let mut stream = std::os::unix::net::UnixStream::connect(socket).expect("connects");
        writeln!(
            stream,
            "{}",
            jsonrpc::request(1, "probe.block-main", &json!({"ms": 3000}))
        )
        .expect("written");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("read");
    });
    std::thread::sleep(Duration::from_millis(100));
    bridge.send(&call_tool(
        1,
        "commands.execute",
        json!({"command": "acme.hello.say-hello"}),
    ));
    std::thread::sleep(Duration::from_millis(200));
    bridge.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}}),
    );
    bridge.send(&call_tool(2, "docs.get", json!({})));
    let next = bridge.answer();
    assert_eq!(
        next["id"],
        json!(2),
        "no answer to the cancelled call: {next}"
    );
    busy.join().expect("ends");
    std::thread::sleep(Duration::from_millis(100));
    drop(bridge);
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}

/// Found by the probe: a bridge that starts late (a new binary the agents of protection look at first) gets the
/// call and its cancel together; rmcp hands the call over with its token cancelled already, and a bridge that
/// starts the call anyway does it.
#[test]
fn ag1_u1_a_call_cancelled_together_with_its_sending_is_not_done() {
    let app = App::start();
    let mut bridge = Bridge::start(&app.data_dir());
    bridge.send(&json!({"jsonrpc": "2.0", "id": 9, "method": "server/discover", "params": {"_meta": meta()}}));
    assert_eq!(bridge.answer()["id"], json!(9));
    let socket = app
        .running
        .as_ref()
        .expect("running")
        .socket()
        .to_path_buf();
    let busy = std::thread::spawn(move || {
        let mut stream = std::os::unix::net::UnixStream::connect(socket).expect("connects");
        writeln!(
            stream,
            "{}",
            jsonrpc::request(1, "probe.block-main", &json!({"ms": 3000}))
        )
        .expect("written");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("read");
    });
    std::thread::sleep(Duration::from_millis(200));
    // The call and its cancel in one write: rmcp reads both before the handler of the call runs.
    let call = call_tool(
        1,
        "commands.execute",
        json!({"command": "acme.hello.say-hello"}),
    );
    let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1, "_meta": meta()}});
    bridge.send_raw(&format!("{call}\n{cancel}"));
    bridge.send(&call_tool(2, "docs.get", json!({})));
    assert_eq!(bridge.answer()["id"], json!(2));
    busy.join().expect("ends");
    std::thread::sleep(Duration::from_millis(100));
    drop(bridge);
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}
