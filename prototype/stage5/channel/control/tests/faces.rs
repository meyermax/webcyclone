//! Questions 4–7 of the probe: one table of methods gives the socket, `ctl` and the tools of MCP; the three faces
//! answer alike; what is closed to the agent is closed on every face (AG-1, AG-5, AG-6).

mod common;

use std::{
    io::{BufRead as _, BufReader, Write as _},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use common::{App, code};
use serde_json::{Value, json};
use webcyclone_stage5_control_probe::{
    cli,
    mcp::{self, Session, Step},
    state::{CLIPBOARD_COMMANDS, PERSON_ONLY_COMMANDS},
    table::{self, Kind, METHODS},
};

const PROBE: &str = env!("CARGO_BIN_EXE_webcyclone-probe");

fn ctl(data_dir: &Path, args: &[&str]) -> (i32, Value) {
    let output = Command::new(PROBE)
        .arg("ctl")
        .arg("--data-dir")
        .arg(data_dir)
        .args(args)
        .output()
        .expect("ctl runs");
    let text = String::from_utf8_lossy(&output.stdout);
    let value = serde_json::from_str(text.trim()).unwrap_or_else(|error| panic!("{error}: {text}"));
    (output.status.code().unwrap_or(-1), value)
}

/// A bridge of MCP as a client of Claude Code runs it: a process, a line in, a line out.
pub struct Bridge {
    child: std::process::Child,
    reader: BufReader<std::process::ChildStdout>,
}

impl Bridge {
    pub fn start(command: &mut Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the bridge starts");
        let reader = BufReader::new(child.stdout.take().expect("stdout"));
        Self { child, reader }
    }

    pub fn send(&mut self, message: &Value) {
        let stdin = self.child.stdin.as_mut().expect("stdin");
        writeln!(stdin, "{message}").expect("written");
    }

    pub fn answer(&mut self) -> Value {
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

pub fn meta() -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
           "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "0"},
           "io.modelcontextprotocol/clientCapabilities": {}})
}

pub fn call_tool(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": arguments, "_meta": meta()}})
}

/// The commands closed to an agent: the 13 of a person, an answer of a confirmation, the clipboard.
fn closed_commands() -> Vec<(&'static str, &'static str)> {
    let mut closed: Vec<(&str, &str)> = PERSON_ONLY_COMMANDS
        .iter()
        .map(|command| (*command, "control.person-only"))
        .collect();
    closed.push((
        "acme.todo.delete-all-confirmed",
        "commands.confirmation-only",
    ));
    closed.extend(
        CLIPBOARD_COMMANDS
            .iter()
            .map(|command| (*command, "control.clipboard")),
    );
    closed
}

#[test]
fn ag5_no_face_runs_a_command_closed_to_the_agent() {
    let app = App::start(|_| {});
    let data_dir = app.data_dir();
    let mut conn = app.connect();
    let mut bridge = Bridge::start(
        Command::new(PROBE)
            .args(["ctl", "--data-dir"])
            .arg(&data_dir)
            .arg("mcp"),
    );
    for (n, (command, expected)) in closed_commands().into_iter().enumerate() {
        let id = n as u64 + 1;
        let socket = conn.call(id, "commands.execute", json!({"command": command}));
        assert_eq!(code(&socket), expected, "socket, {command}: {socket}");
        let (exit, by_ctl) = ctl(&data_dir, &["commands.execute", "--command", command]);
        assert_eq!(
            (exit, code(&by_ctl)),
            (1, expected.to_owned()),
            "ctl, {command}: {by_ctl}"
        );
        assert_eq!(
            by_ctl["error"]["data"], socket["error"]["data"],
            "ctl says what the socket says"
        );
        bridge.send(&call_tool(
            id,
            "commands.execute",
            json!({"command": command}),
        ));
        let by_mcp = bridge.answer();
        assert_eq!(
            by_mcp["result"]["isError"],
            json!(true),
            "mcp, {command}: {by_mcp}"
        );
        let text = by_mcp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("");
        assert!(text.starts_with(&format!("error {expected}\n")), "{text}");
        assert!(
            text.contains(socket["error"]["data"]["fix"].as_str().unwrap_or("?")),
            "{text}"
        );
    }
    drop((conn, bridge));
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}

#[test]
fn ag5_safe_mode_refuses_every_method_that_acts_on_every_face() {
    let app = App::start(|options| options.safe_mode = true);
    let mut conn = app.connect();
    let mut bridge = Bridge::start(
        Command::new(PROBE)
            .args(["ctl", "--data-dir"])
            .arg(app.data_dir())
            .arg("mcp"),
    );
    let acting: Vec<&table::Method> = METHODS
        .iter()
        .filter(|method| method.kind == Kind::Act)
        .collect();
    assert!(!acting.is_empty());
    for (n, method) in acting.iter().enumerate() {
        let params: Value = serde_json::from_str(method.example).expect("an example");
        let socket = conn.call(n as u64, method.name, params.clone());
        assert_eq!(
            code(&socket),
            "control.safe-mode",
            "{}: {socket}",
            method.name
        );
        if !method.probe_only {
            bridge.send(&call_tool(n as u64, method.name, params));
            let text = bridge.answer()["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            assert!(text.starts_with("error control.safe-mode\n"), "{text}");
        }
    }
    let read = conn.call(99, "plugins.list", json!({}));
    assert_eq!(
        read["result"]["plugins"],
        json!([]),
        "reads work; no plugin is looked for: {read}"
    );
    drop((conn, bridge));
    app.quit();
}

#[test]
fn ag1_three_faces_give_one_answer() {
    let app = App::start(|_| {});
    let data_dir = app.data_dir();
    let mut conn = app.connect();
    let mut bridge = Bridge::start(
        Command::new(PROBE)
            .args(["ctl", "--data-dir"])
            .arg(&data_dir)
            .arg("mcp"),
    );
    for (n, method) in METHODS
        .iter()
        .filter(|method| !method.probe_only)
        .enumerate()
    {
        let params: Value = serde_json::from_str(method.example).expect("an example");
        let socket = conn.call(n as u64, method.name, params.clone());
        let result = socket
            .get("result")
            .cloned()
            .unwrap_or_else(|| panic!("{}: {socket}", method.name));
        let (exit, by_ctl) = ctl(&data_dir, &[method.name, "--json", method.example]);
        assert_eq!((exit, &by_ctl), (0, &result), "{}", method.name);
        bridge.send(&call_tool(n as u64, method.name, params));
        let by_mcp = bridge.answer();
        assert_eq!(
            by_mcp["result"]["structuredContent"], result,
            "{}",
            method.name
        );
        assert_eq!(
            by_mcp["result"]["content"][0]["text"],
            json!(result.to_string())
        );
    }
    drop((conn, bridge));
    let state = app.quit();
    assert_eq!(
        state.executed, ["acme.hello.say-hello"; 3],
        "the example of commands.execute, once a face"
    );
}

#[test]
fn ag1_every_method_has_a_text_object_schemas_and_an_example_that_answers() {
    for method in METHODS {
        assert!(
            !method.summary.is_empty() && !method.text.is_empty(),
            "{}",
            method.name
        );
        let (input, output) = ((method.input)(), (method.output)());
        assert_eq!(input["type"], json!("object"), "{}: {input}", method.name);
        assert_eq!(output["type"], json!("object"), "{}: {output}", method.name);
        assert_eq!(
            input["$schema"],
            json!("https://json-schema.org/draft/2020-12/schema")
        );
        assert!(
            !input.to_string().contains("$ref"),
            "inlined: {}",
            method.name
        );
        let example: Value = serde_json::from_str(method.example).expect("an example");
        assert!(example.is_object(), "{}", method.name);
        // MCP 2026-07-28: 1–128 of A–Z, a–z, 0–9, `_`, `-`, `.`.
        let allowed = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
        assert!(
            method.name.len() <= 128 && method.name.chars().all(allowed),
            "{}",
            method.name
        );
        assert!(method.max_input > 0 && method.max_output > 0 && !method.timeout.is_zero());
    }
}

#[test]
fn ag1_ctl_help_and_its_parameters_come_from_the_schema() {
    let execute = table::find("commands.execute").expect("there");
    let help = cli::method_help(execute);
    assert!(help.contains("--command <string>  required."), "{help}");
    assert!(help.contains("[--project <string>]"), "{help}");
    let params = cli::params(execute, &["--command".into(), "1234".into()]).expect("params");
    assert_eq!(
        params,
        json!({"command": "1234"}),
        "a string stays a string"
    );
    let wait = table::find("probe.wait").expect("there");
    let params = cli::params(
        wait,
        &[
            "--ms".into(),
            "10".into(),
            "--json".into(),
            r#"{"project":"/p"}"#.into(),
        ],
    )
    .expect("params");
    assert_eq!(params, json!({"ms": 10, "project": "/p"}));
    let wrong = cli::params(wait, &["--ms".into()]).expect_err("no value");
    assert_eq!(wrong.code, "control.usage");
    for method in METHODS {
        assert!(cli::help().contains(method.name));
    }
}

#[test]
fn ag1_the_reference_page_of_the_probe_is_fresh() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/methods.md");
    let page = table::reference_page();
    if std::env::var_os("WEBCYCLONE_UPDATE_PROBE_DOCS").is_some() {
        std::fs::write(&file, &page).expect("written");
    }
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(
        kept == page,
        "docs/methods.md is not what the table gives: WEBCYCLONE_UPDATE_PROBE_DOCS=1 cargo test"
    );
}

// ---- the MCP bridge U2 without processes

fn step(session: &mut Session, message: Value) -> Step {
    session.step(message.to_string().as_bytes())
}

fn reply(step: Step) -> Value {
    match step {
        Step::Reply(line) => serde_json::from_str(&line).expect("json"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn ag1_u2_a_legacy_client_opens_with_initialize() {
    let mut session = Session::default();
    let opened = reply(step(
        &mut session,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "old", "version": "1"}}}),
    ));
    assert_eq!(opened["result"]["protocolVersion"], json!("2025-06-18"));
    assert_eq!(
        opened["result"]["capabilities"],
        json!({"tools": {}, "resources": {}})
    );
    let unknown_version = reply(step(
        &mut Session::default(),
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2024-11-05"}}),
    ));
    assert_eq!(
        unknown_version["result"]["protocolVersion"],
        json!("2025-11-25"),
        "the newest we have"
    );
    let listed = reply(step(
        &mut session,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    ));
    assert!(
        listed["result"].get("resultType").is_none(),
        "legacy results as they were"
    );
    assert_eq!(
        listed["result"]["tools"].as_array().map(Vec::len),
        Some(METHODS.iter().filter(|m| !m.probe_only).count())
    );
}

#[test]
fn ag1_u2_a_modern_client_sends_the_version_with_each_request() {
    let mut session = Session::default();
    let discovered = reply(step(
        &mut session,
        json!({"jsonrpc": "2.0", "id": "d", "method": "server/discover",
        "params": {"_meta": meta()}}),
    ));
    assert_eq!(
        discovered["result"]["supportedVersions"][0],
        json!("2026-07-28"),
        "{discovered}"
    );
    assert_eq!(discovered["result"]["resultType"], json!("complete"));
    assert_eq!(discovered["result"]["cacheScope"], json!("private"));
    let without = reply(step(
        &mut Session::default(),
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    ));
    assert_eq!(without["error"]["code"], json!(-32602), "{without}");
    let future = reply(step(
        &mut Session::default(),
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list",
        "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2099-01-01"}}}),
    ));
    assert_eq!(future["error"]["code"], json!(-32022), "{future}");
    assert_eq!(future["error"]["data"]["supported"][0], json!("2026-07-28"));
    let unknown = reply(step(&mut session, call_tool(3, "plugins.grant", json!({}))));
    assert_eq!(unknown["error"]["code"], json!(-32602));
    match step(&mut session, call_tool(4, "plugins.list", json!({}))) {
        Step::Call { method, wrap, .. } => {
            assert_eq!(method, "plugins.list");
            assert_eq!(wrap, mcp::Wrap::Tool { modern: true });
        }
        other => panic!("{other:?}"),
    }
    let cancel = step(
        &mut session,
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 4}}),
    );
    assert_eq!(cancel, Step::Cancel { id: json!(4) });
    let probe = reply(step(
        &mut session,
        call_tool(5, "probe.wait", json!({"ms": 1})),
    ));
    assert_eq!(
        probe["error"]["code"],
        json!(-32602),
        "the probe tools are hidden: {probe}"
    );
}

#[test]
fn ag1_u2_a_cancelled_call_gets_no_answer_and_is_not_done() {
    let app = App::start(|_| {});
    let mut bridge = Bridge::start(
        Command::new(PROBE)
            .args(["ctl", "--data-dir"])
            .arg(app.data_dir())
            .arg("mcp"),
    );
    // The bridge runs and is connected before the main thread is held: a process that starts slowly (a new
    // binary the agents of protection look at) would come after the hold otherwise, and nothing would be left to
    // cancel.
    bridge.send(&call_tool(9, "docs.get", json!({})));
    assert_eq!(bridge.answer()["id"], json!(9));
    let mut busy = app.connect();
    busy.request(1, "probe.block-main", json!({"ms": 3000}));
    std::thread::sleep(Duration::from_millis(200));
    bridge.send(&call_tool(
        1,
        "commands.execute",
        json!({"command": "acme.hello.say-hello"}),
    ));
    std::thread::sleep(Duration::from_millis(100));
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
    assert!(busy.answer()["result"].is_object());
    std::thread::sleep(Duration::from_millis(100));
    drop((busy, bridge));
    let state = app.quit();
    assert!(state.executed.is_empty(), "{:?}", state.executed);
}

#[test]
fn ag1_u2_without_an_application_the_tools_are_listed_and_a_call_says_how_to_start_it() {
    let dir = tempfile::tempdir().expect("a directory");
    let mut bridge = Bridge::start(
        Command::new(PROBE)
            .args(["ctl", "--data-dir"])
            .arg(dir.path())
            .arg("mcp"),
    );
    bridge.send(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": meta()}}),
    );
    assert!(
        bridge.answer()["result"]["tools"]
            .as_array()
            .is_some_and(|tools| tools.len() >= 4)
    );
    bridge.send(&call_tool(2, "app.info", json!({})));
    let answer = bridge.answer();
    let text = answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("");
    assert!(
        answer["result"]["isError"] == json!(true) && text.starts_with("error control.not-running"),
        "{answer}"
    );
}
