//! The faces of the control API (AG-1, AG-5, AG-6, step 3 of stage 5, docs/decisions/0093): the socket, `webcyclone
//! ctl` and its bridge of MCP — the binary of the application — give one answer, refuse the same and list the same
//! methods; `ctl` chooses among two processes and starts nothing.
//!
//! The server is the one of the product (`webcyclone-control-api`) in this process: with the sample methods of its
//! `testing` for what the faces carry, with the handlers of the application for what they list, and, for two
//! processes, in processes of this same test binary. In `window` the program itself is there, on Rune.

mod window;

use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_control_api::{
    mcp,
    server::{self, NoMain, Options},
    table,
    testing::{PROJECT_A, PROJECT_B, TestServer, code},
};

const BINARY: &str = env!("CARGO_BIN_EXE_webcyclone");

/// `webcyclone ctl …` with the data directory of a test: the code of the exit and the line it printed.
fn ctl_in(
    data_dir: &Path,
    cwd: Option<&Path>,
    args: &[&str],
    agent: Option<&str>,
) -> (i32, String) {
    let mut command = Command::new(BINARY);
    command
        .arg("ctl")
        .args(args)
        .env("WEBCYCLONE_CONFIG_DIR", data_dir)
        .env_remove("WEBCYCLONE_AGENT")
        .stdin(Stdio::null());
    if let Some(agent) = agent {
        command.env("WEBCYCLONE_AGENT", agent);
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let output = command.output().expect("ctl runs");
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    (output.status.code().unwrap_or(-1), text)
}

fn ctl(data_dir: &Path, args: &[&str]) -> (i32, Value) {
    let (status, text) = ctl_in(data_dir, None, args, None);
    let line = text.lines().next().unwrap_or_default();
    let value = serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {text}"));
    (status, value)
}

/// The bridge of MCP of the binary, as a client sees it.
struct Bridge {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Bridge {
    fn start(data_dir: &Path, args: &[&str]) -> Self {
        let mut child = Command::new(BINARY)
            .arg("ctl")
            .args(args)
            .arg("mcp")
            .env("WEBCYCLONE_CONFIG_DIR", data_dir)
            .env_remove("WEBCYCLONE_AGENT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the bridge starts");
        let reader = BufReader::new(child.stdout.take().expect("stdout"));
        Self { child, reader }
    }

    fn send(&mut self, message: &Value) {
        self.send_raw(&message.to_string());
    }

    fn send_raw(&mut self, lines: &str) {
        let input = self.child.stdin.as_mut().expect("stdin");
        writeln!(input, "{lines}").expect("written");
    }

    fn answer(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).expect("read");
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line:?}"))
    }

    fn call(&mut self, id: u64, name: &str, arguments: Value) -> Value {
        self.send(&call_tool(id, name, arguments));
        let answer = self.answer();
        assert_eq!(answer["id"], json!(id), "{answer}");
        answer
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}

/// What a client of MCP 2026-07-28 sends with each request.
fn meta() -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
           "io.modelcontextprotocol/clientInfo": {"name": "test-client", "version": "0"},
           "io.modelcontextprotocol/clientCapabilities": {}})
}

fn call_tool(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": arguments, "_meta": meta()}})
}

/// The answer of the socket itself.
fn socket_call(server: &TestServer, method: &str, params: Value) -> Value {
    server.connect().call(1, method, params)
}

fn temp() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

/// AG-1, AG-6: the socket, `ctl` and the bridge of MCP give one answer — a result, or the same error.
#[test]
fn ag1_three_faces_give_one_answer() {
    let dir = temp();
    let server = TestServer::start(dir.path(), |_| {});
    let mut bridge = Bridge::start(dir.path(), &[]);
    let cases = [
        ("app.info", json!({})),
        ("documents.list", json!({"project": PROJECT_A})),
        (
            "plugins.log",
            json!({"plugin": "acme.hello", "count": 2, "project": PROJECT_B}),
        ),
        (
            "commands.execute",
            json!({"command": "sample.go", "project": PROJECT_A}),
        ),
        ("plugins.log", json!({"project": PROJECT_A})),
        ("documents.list", json!({"project": "/project/c"})),
        ("documents.list", json!({})),
        (
            "plugins.log",
            json!({"plugin": "acme.hello", "count": "two", "project": PROJECT_A}),
        ),
    ];
    for (id, (method, params)) in cases.into_iter().enumerate() {
        let id = id as u64 + 10;
        let socket = socket_call(&server, method, params.clone());
        let (status, by_ctl) = ctl(dir.path(), &[method, "--json", &params.to_string()]);
        let by_mcp = bridge.call(id, method, params.clone());
        let result = &by_mcp["result"];
        match socket.get("result") {
            Some(answer) => {
                assert_eq!(status, 0, "{method} {params}: {by_ctl}");
                assert_eq!(&by_ctl, answer, "{method} {params}");
                assert_eq!(
                    &result["structuredContent"], answer,
                    "{method} {params}: {by_mcp}"
                );
                assert_eq!(result["isError"], json!(false));
                let text = result["content"][0]["text"].as_str().unwrap();
                assert_eq!(
                    &serde_json::from_str::<Value>(text).unwrap(),
                    answer,
                    "the same JSON as text"
                );
            }
            None => {
                let error = &socket["error"]["data"];
                assert_eq!(&by_ctl["error"], &socket["error"], "{method} {params}");
                assert_eq!(status, 1, "{method} {params}: {by_ctl}");
                assert_eq!(
                    result["isError"],
                    json!(true),
                    "{method} {params}: {by_mcp}"
                );
                let error: webcyclone_control_api::types::Error =
                    serde_json::from_value(error.clone()).unwrap();
                let text = mcp::error_text(&error.clone().into());
                assert_eq!(
                    result["content"][0]["text"],
                    json!(text),
                    "{method} {params}"
                );
                assert!(text.contains(error.fix.as_str()));
            }
        }
    }
    // Each face named its agent: the socket by itself, ctl, the name the client of MCP gave.
    let done = server.sample.done();
    let listed: Vec<&str> = done
        .iter()
        .filter(|line| line.starts_with("documents.list"))
        .map(String::as_str)
        .collect();
    assert_eq!(
        listed,
        [
            format!("documents.list {PROJECT_A} by socket"),
            format!("documents.list {PROJECT_A} by ctl"),
            format!("documents.list {PROJECT_A} by test-client"),
        ]
    );
}

/// AG-5: with `--safe-mode` every face is refused a method that acts, with the same error, and nothing runs; the
/// check is in the server, which every face reaches.
#[test]
fn ag5_safe_mode_refuses_every_method_that_acts_on_every_face() {
    let dir = temp();
    let server = TestServer::start(dir.path(), |options| options.safe_mode = true);
    let params = json!({"command": "sample.go", "project": PROJECT_A});
    let socket = socket_call(&server, "commands.execute", params.clone());
    assert_eq!(code(&socket), "control.safe-mode", "{socket}");
    let (status, by_ctl) = ctl(
        dir.path(),
        &[
            "commands.execute",
            "--command",
            "sample.go",
            "--project",
            PROJECT_A,
        ],
    );
    assert_eq!((status, &by_ctl["error"]), (1, &socket["error"]));
    let mut bridge = Bridge::start(dir.path(), &[]);
    let by_mcp = bridge.call(1, "commands.execute", params);
    assert_eq!(by_mcp["result"]["isError"], json!(true));
    let text = by_mcp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("error control.safe-mode\n"), "{text}");
    // What reads answers.
    let by_mcp = bridge.call(2, "documents.list", json!({"project": PROJECT_A}));
    assert_eq!(by_mcp["result"]["isError"], json!(false), "{by_mcp}");
    drop(bridge);
    assert_eq!(
        server.sample.done(),
        vec![format!("documents.list {PROJECT_A} by test-client")]
    );
}

/// AG-1: every face names exactly the methods of the table that have a handler in the application: the error of
/// an unknown method on the socket, the help of `ctl`, the tools of MCP.
#[test]
fn ag1_every_face_lists_exactly_the_methods_with_a_handler() {
    let dir = temp();
    let handlers = Arc::new(webcyclone_app::control::handlers());
    let expected: Vec<&str> = handlers.methods().map(|method| method.name).collect();
    let answering: Vec<&str> = table::answering().map(|method| method.name).collect();
    assert_eq!(expected, answering);
    assert!(!expected.is_empty());
    let mut options = Options::new(dir.path().to_owned(), false);
    options.projects = vec![PathBuf::from(PROJECT_A)];
    let running = server::start(options, handlers, Arc::new(NoMain)).expect("starts");
    let socket =
        webcyclone_control_api::testing::Conn::to(running.socket()).call(1, "no.such", json!({}));
    let named = socket["error"]["data"]["expected"].as_str().unwrap();
    assert_eq!(
        named,
        format!("one of: {}", expected.join(", ")),
        "the socket"
    );
    let (status, help) = ctl_in(dir.path(), None, &["--help"], None);
    assert_eq!(status, 0);
    let listed: Vec<&str> = help
        .lines()
        .skip_while(|line| *line != "Methods:")
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(listed, expected, "ctl --help: {help}");
    let mut bridge = Bridge::start(dir.path(), &[]);
    bridge.send(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": meta()}}),
    );
    let tools = bridge.answer();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, expected, "MCP: {tools}");
    let info = &tools["result"]["tools"][0];
    assert_eq!(info["annotations"]["readOnlyHint"], json!(true), "{info}");
    assert_eq!(
        info["inputSchema"],
        table::find("app.info").unwrap().input_schema()
    );
    assert_eq!(
        info["outputSchema"],
        table::find("app.info").unwrap().output_schema()
    );
    // And the real handler answers through every face.
    let (status, by_ctl) = ctl(dir.path(), &["app.info"]);
    assert_eq!(status, 0, "{by_ctl}");
    assert_eq!(by_ctl["projects"], json!([PROJECT_A]));
    assert_eq!(
        by_ctl["api_version"],
        json!(webcyclone_control_api::API_VERSION)
    );
    let by_mcp = bridge.call(2, "app.info", json!({}));
    assert_eq!(by_mcp["result"]["structuredContent"], by_ctl);
    drop(bridge);
    running.stop();
}

/// AG-1, AG-12 (stage 6, docs/decisions/0125): a method of the table that waits for its handler — the port to Rust
/// until the steps that make its handlers — is unknown on every face of the application: the socket refuses it as a
/// name of no method and names it among none, `ctl` refuses its call and its help and does not list it, the bridge of
/// MCP has no tool of it and refuses a call of it.
#[test]
fn ag1_ag12_a_method_that_waits_for_its_handler_is_unknown_on_every_face() {
    let waiting: Vec<&str> = table::all()
        .map(|method| method.name)
        .filter(|name| webcyclone_control_api::is_waiting(name))
        .collect();
    // Stage 6 emptied the list at its step 6 (docs/decisions/0131): nothing waits now; what follows holds for the
    // methods a later stage makes wait.
    assert!(waiting.is_empty(), "{waiting:?}");
    let dir = temp();
    let handlers = Arc::new(webcyclone_app::control::handlers());
    let mut options = Options::new(dir.path().to_owned(), false);
    options.projects = vec![PathBuf::from(PROJECT_A)];
    let running = server::start(options, handlers, Arc::new(NoMain)).expect("starts");
    let (status, help) = ctl_in(dir.path(), None, &["--help"], None);
    assert_eq!(status, 0);
    let mut bridge = Bridge::start(dir.path(), &[]);
    bridge.send(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": meta()}}),
    );
    let tools = bridge.answer();
    for (number, name) in waiting.iter().enumerate() {
        let socket = webcyclone_control_api::testing::Conn::to(running.socket()).call(
            1,
            name,
            json!({"plugin": "acme.hello"}),
        );
        assert_eq!(
            code(&socket),
            "control.unknown-method",
            "the socket: {socket}"
        );
        let expected = socket["error"]["data"]["expected"].as_str().unwrap();
        assert!(
            !expected.split([' ', ',']).any(|named| named == *name),
            "the socket names {name}: {expected}"
        );
        for args in [vec![*name, "--plugin", "acme.hello"], vec![*name, "--help"]] {
            let (status, refused) = ctl(dir.path(), &args);
            assert_ne!(status, 0, "ctl {args:?}");
            assert_eq!(
                refused["error"]["data"]["code"],
                json!("control.unknown-method"),
                "ctl {args:?}: {refused}"
            );
        }
        assert!(
            help.lines()
                .all(|line| line.split_whitespace().next() != Some(*name)),
            "ctl --help lists {name}: {help}"
        );
        let listed = tools["result"]["tools"].as_array().unwrap();
        assert!(
            listed.iter().all(|tool| tool["name"] != json!(name)),
            "MCP lists {name}"
        );
        let id = 10 + u64::try_from(number).unwrap();
        bridge.send(&call_tool(id, name, json!({"plugin": "acme.hello"})));
        let called = bridge.answer();
        assert_eq!(called["id"], json!(id), "{called}");
        assert!(
            called.get("result").is_none() && called["error"]["message"].is_string(),
            "MCP calls {name}: {called}"
        );
    }
    drop(bridge);
    running.stop();
}

/// Not a test by itself: a process of the application for `ag1_two_processes_…`, started by it with the binary of
/// these tests. It serves the handlers of the application until its standard input closes.
#[test]
#[ignore = "started by ag1_two_processes_have_two_sockets_and_ctl_takes_the_one_named"]
fn a_process_of_the_application() {
    let (Some(data), Some(projects)) = (
        std::env::var_os("WEBCYCLONE_TEST_DATA"),
        std::env::var_os("WEBCYCLONE_TEST_PROJECTS"),
    ) else {
        return;
    };
    let mut options = Options::new(PathBuf::from(data), false);
    options.projects = std::env::split_paths(&projects).collect();
    let handlers = Arc::new(webcyclone_app::control::handlers());
    let running = server::start(options, handlers, Arc::new(NoMain)).expect("starts");
    println!("listening {}", running.name().display());
    let _ = std::io::stdout().flush();
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    running.stop();
}

struct Process {
    child: Child,
    socket: PathBuf,
}

impl Process {
    fn start(data_dir: &Path, projects: &[&Path]) -> Self {
        let projects = std::env::join_paths(projects).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "control::a_process_of_the_application",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env("WEBCYCLONE_TEST_DATA", data_dir)
            .env("WEBCYCLONE_TEST_PROJECTS", projects)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("a process starts");
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let socket = loop {
            let mut line = String::new();
            assert!(
                reader.read_line(&mut line).unwrap() > 0,
                "the process ended"
            );
            if let Some(socket) = line.trim().strip_prefix("listening ") {
                break PathBuf::from(socket);
            }
        };
        Self { child, socket }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}

fn pids_of(value: &Value) -> String {
    value["error"]["data"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// AG-1: two processes have two sockets named by their pids; `ctl` takes the one `--pid` or `--project` names, or
/// the one whose project holds the current directory, else says that there are several and lists them; with one
/// left it takes that one.
#[test]
fn ag1_two_processes_have_two_sockets_and_ctl_takes_the_one_named() {
    let dir = temp();
    let projects = temp();
    let (a, b) = (projects.path().join("a"), projects.path().join("b"));
    std::fs::create_dir_all(a.join("src")).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let first = Process::start(dir.path(), &[&a]);
    let second = Process::start(dir.path(), &[&b]);
    assert_ne!(first.socket, second.socket);
    for process in [&first, &second] {
        assert_eq!(
            process.socket,
            dir.path()
                .join("control")
                .join(format!("{}.sock", process.pid()))
        );
    }
    let pid_of = |args: &[&str], cwd: Option<&Path>| {
        let (status, text) = ctl_in(dir.path(), cwd, args, None);
        let value: Value = serde_json::from_str(text.trim()).unwrap();
        (status, value)
    };
    let (status, info) = pid_of(&["--pid", &second.pid().to_string(), "app.info"], None);
    assert_eq!((status, &info["pid"]), (0, &json!(second.pid())), "{info}");
    let (status, info) = pid_of(&["--project", a.to_str().unwrap(), "app.info"], None);
    assert_eq!((status, &info["pid"]), (0, &json!(first.pid())), "{info}");
    let (status, info) = pid_of(&["app.info"], Some(&a.join("src")));
    assert_eq!(
        (status, &info["pid"]),
        (0, &json!(first.pid())),
        "the current directory: {info}"
    );
    let (status, info) = pid_of(&["app.info"], Some(projects.path()));
    assert_eq!(status, 3, "{info}");
    assert_eq!(code(&info), "control.many-processes");
    let listed = pids_of(&info);
    assert!(
        listed.contains(&first.pid().to_string()) && listed.contains(&second.pid().to_string()),
        "{info}"
    );
    let (status, info) = pid_of(&["--pid", "1", "app.info"], None);
    assert_eq!(
        (status, code(&info).as_str()),
        (3, "control.no-such-process"),
        "{info}"
    );
    let (status, info) = pid_of(
        &["--project", projects.path().to_str().unwrap(), "app.info"],
        None,
    );
    assert_eq!(
        (status, code(&info).as_str()),
        (3, "control.no-such-process"),
        "{info}"
    );
    let second_pid = second.pid();
    drop(second);
    let (status, info) = pid_of(&["app.info"], Some(projects.path()));
    assert_eq!(
        (status, &info["pid"]),
        (0, &json!(first.pid())),
        "one left: {info}"
    );
    assert!(
        !dir.path()
            .join("control")
            .join(format!("{second_pid}.sock"))
            .exists()
    );
}

/// AG-1: without an application `ctl` says so with what to do, exits with 3 and makes nothing; the bridge of MCP
/// lists its tools and answers a call the same way.
#[test]
fn ag1_ctl_without_a_running_application_says_so_and_starts_nothing() {
    let dir = temp();
    let data = dir.path().join("data");
    let (status, answer) = ctl(&data, &["app.info"]);
    assert_eq!(status, 3, "{answer}");
    assert_eq!(code(&answer), "control.not-running");
    assert!(
        answer["error"]["data"]["fix"]
            .as_str()
            .unwrap()
            .contains("ctl starts nothing")
    );
    assert!(!data.exists(), "ctl made nothing");
    let mut bridge = Bridge::start(&data, &[]);
    bridge.send(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": meta()}}),
    );
    assert!(
        bridge.answer()["result"]["tools"]
            .as_array()
            .is_some_and(|tools| !tools.is_empty())
    );
    let answer = bridge.call(2, "app.info", json!({}));
    assert_eq!(answer["result"]["isError"], json!(true));
    let text = answer["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("error control.not-running\n"), "{text}");
    drop(bridge);
    assert!(!data.exists(), "the bridge made nothing");
}

/// AG-1: `ctl` reads the parameters by the input schema of the method, names the agent, and the project `--project`
/// chose is the one of a method of a project; what it cannot read is a usage error with the code of exit 2.
#[test]
fn ag1_ctl_takes_parameters_by_the_schema_and_names_the_agent() {
    let dir = temp();
    let server = TestServer::start(dir.path(), |_| {});
    let (status, answer) = ctl(
        dir.path(),
        &[
            "plugins.log",
            "--plugin",
            "acme.hello",
            "--count",
            "3",
            "--project",
            PROJECT_A,
        ],
    );
    assert_eq!(status, 0, "{answer}");
    assert_eq!(
        answer["lines"].as_array().map(Vec::len),
        Some(3),
        "--count is a number"
    );
    let (status, answer) = ctl(
        dir.path(),
        &[
            "plugins.log",
            "--json",
            "{\"plugin\": \"x.y\"}",
            "--count",
            "1",
            "--project",
            PROJECT_B,
        ],
    );
    assert_eq!((status, &answer["plugin"]), (0, &json!("x.y")), "{answer}");
    let (status, _) = ctl(
        dir.path(),
        &[
            "--project",
            PROJECT_B,
            "--agent",
            "my agent",
            "documents.list",
        ],
    );
    assert_eq!(status, 0);
    let (status, text) = ctl_in(
        dir.path(),
        None,
        &["documents.list", "--project", PROJECT_A],
        Some("from-variable"),
    );
    assert_eq!(status, 0, "{text}");
    let done = server.sample.done();
    assert_eq!(
        done,
        [
            format!("documents.list {PROJECT_B} by my agent"),
            format!("documents.list {PROJECT_A} by from-variable"),
        ]
    );
    for (args, expected) in [
        (
            &["--agent", "two\nlines", "app.info"][..],
            "control.invalid-agent",
        ),
        (&["app.info", "--json", "[1]"], "control.usage"),
        (&["plugins.log", "--plugin"], "control.usage"),
        (&["plugins.log", "plugin"], "control.usage"),
        (&["--pid", "x", "app.info"], "control.usage"),
        (&["--verbose", "app.info"], "control.usage"),
        (&["no.such"], "control.unknown-method"),
    ] {
        let (status, answer) = ctl(dir.path(), args);
        assert_eq!(
            (status, code(&answer).as_str()),
            (2, expected),
            "{args:?}: {answer}"
        );
    }
    let (status, text) = ctl_in(dir.path(), None, &["plugins.log", "--help"], None);
    assert_eq!(status, 0);
    assert!(text.contains("--plugin <string>  required."), "{text}");
    assert!(text.contains("[--count <integer>]"), "{text}");
}

/// AG-1: the bridge serves a client of either era of MCP: `initialize` (2025-11-25) and `server/discover`
/// (2026-07-28); it names itself and the version of the API.
#[test]
fn ag1_mcp_serves_a_client_of_either_era() {
    let dir = temp();
    let _server = TestServer::start(dir.path(), |_| {});
    let mut modern = Bridge::start(dir.path(), &[]);
    modern.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "server/discover", "params": {"_meta": meta()}}));
    let discovered = modern.answer();
    let versions = discovered["result"]["supportedVersions"]
        .as_array()
        .expect("versions");
    assert!(versions.contains(&json!("2026-07-28")), "{discovered}");
    assert!(
        discovered["result"]["capabilities"]["tools"].is_object(),
        "{discovered}"
    );
    assert!(
        discovered["result"]["capabilities"]["resources"].is_object(),
        "the pages of the documentation: {discovered}"
    );
    let tools = {
        modern.send(&json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list", "params": {"_meta": meta()}}));
        modern.answer()
    };
    assert_eq!(tools["result"]["resultType"], json!("complete"), "{tools}");
    let failed = modern.call(6, "plugins.log", json!({}));
    assert_eq!(
        failed["result"]["resultType"],
        json!("complete"),
        "{failed}"
    );
    let answer = modern.call(2, "app.info", json!({}));
    assert_eq!(
        answer["result"]["resultType"],
        json!("complete"),
        "every result says it is complete: {answer}"
    );
    assert_eq!(
        answer["result"]["structuredContent"]["pid"],
        json!(std::process::id())
    );
    let mut legacy = Bridge::start(dir.path(), &[]);
    legacy.send(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "old-client", "version": "1"}}}),
    );
    let opened = legacy.answer();
    assert_eq!(
        opened["result"]["protocolVersion"],
        json!("2025-06-18"),
        "{opened}"
    );
    assert_eq!(opened["result"]["serverInfo"]["name"], json!("webcyclone"));
    assert_eq!(
        opened["result"]["serverInfo"]["version"],
        json!(webcyclone_control_api::API_VERSION)
    );
    legacy.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    legacy.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "documents.list", "arguments": {"project": PROJECT_A}}}));
    let answer = legacy.answer();
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    assert!(
        answer["result"].get("resultType").is_none(),
        "an older client gets its shape: {answer}"
    );
    legacy.send(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "no.such", "arguments": {}}}));
    let answer = legacy.answer();
    assert_eq!(
        answer["error"]["code"],
        json!(-32602),
        "an unknown tool is a protocol error: {answer}"
    );
    // A method of the table this server does not answer is no tool either.
    let call = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": "settings.set", "arguments": {"key": "a.b", "value": 1}}});
    legacy.send(&call);
    let answer = legacy.answer();
    assert_eq!(answer["error"]["code"], json!(-32602), "{answer}");
}

/// AG-1, AR-4: a call the client cancels gets no answer, and what had not started is not done.
#[test]
fn ag1_mcp_a_cancelled_call_gets_no_answer_and_is_not_done() {
    let dir = temp();
    let server = TestServer::start(dir.path(), |_| {});
    let mut bridge = Bridge::start(dir.path(), &[]);
    assert_eq!(bridge.call(9, "app.info", json!({}))["id"], json!(9));
    server.stall(Duration::from_millis(2500));
    bridge.send(&call_tool(
        1,
        "commands.execute",
        json!({"command": "sample.go", "project": PROJECT_A}),
    ));
    std::thread::sleep(Duration::from_millis(300));
    bridge.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": 1, "_meta": meta()}}),
    );
    let next = bridge.call(2, "app.info", json!({}));
    assert_eq!(
        next["id"],
        json!(2),
        "no answer to the cancelled call first"
    );
    std::thread::sleep(Duration::from_millis(2500));
    drop(bridge);
    assert_eq!(server.sample.done(), Vec::<String>::new());
}

/// AR-4: a call and its cancel in one write — a bridge just started by agents of protection reads both before the
/// call runs — is not done (found by the probe of the channel).
#[test]
fn ag1_mcp_a_call_cancelled_together_with_its_sending_is_not_done() {
    let dir = temp();
    let server = TestServer::start(dir.path(), |_| {});
    let mut bridge = Bridge::start(dir.path(), &[]);
    assert_eq!(bridge.call(9, "app.info", json!({}))["id"], json!(9));
    server.stall(Duration::from_millis(2000));
    let call = call_tool(
        1,
        "commands.execute",
        json!({"command": "sample.go", "project": PROJECT_A}),
    );
    let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": 1, "_meta": meta()}});
    bridge.send_raw(&format!("{call}\n{cancel}"));
    assert_eq!(bridge.call(2, "app.info", json!({}))["id"], json!(2));
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(2300).saturating_sub(started.elapsed()));
    drop(bridge);
    assert_eq!(server.sample.done(), Vec::<String>::new());
}

/// AG-5 (step 5 of stage 5, docs/decisions/0097): every command closed to an agent — the ones only a person runs, the
/// clipboard, the windows where a person chooses, types or confirms — is refused on every face with the same error,
/// its code from the table, and none of them runs; the check is in the server, before any handler, so a program of
/// its own on the socket gets the same.
#[test]
fn ag5_every_command_closed_to_an_agent_is_refused_on_every_face() {
    use webcyclone_control_api::policy::CLOSED;
    let dir = temp();
    let server = TestServer::start(dir.path(), |_| {});
    let mut bridge = Bridge::start(dir.path(), &[]);
    for (id, row) in CLOSED.iter().enumerate() {
        let command = row.command;
        let params = json!({"command": command, "project": PROJECT_A});
        let socket = socket_call(&server, "commands.execute", params.clone());
        assert_eq!(code(&socket), row.code.as_str(), "{command}: {socket}");
        assert_eq!(
            socket["error"]["data"]["fix"],
            json!(row.instead),
            "{socket}"
        );
        let (status, by_ctl) = ctl(
            dir.path(),
            &[
                "commands.execute",
                "--command",
                command,
                "--project",
                PROJECT_A,
            ],
        );
        assert_eq!(
            (status, &by_ctl["error"]),
            (1, &socket["error"]),
            "{command}"
        );
        let by_mcp = bridge.call(id as u64 + 1, "commands.execute", params);
        assert_eq!(by_mcp["result"]["isError"], json!(true), "{by_mcp}");
        let text = by_mcp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with(&format!("error {}\n", row.code.as_str())),
            "{command}: {text}"
        );
    }
    drop(bridge);
    assert_eq!(server.sample.done(), Vec::<String>::new(), "nothing ran");
    // What is not closed runs.
    let open = socket_call(
        &server,
        "commands.execute",
        json!({"command": "sample.go", "project": PROJECT_A}),
    );
    assert_eq!(code(&open), "", "{open}");
}

/// The methods step 5 of stage 5 makes, each with parameters that are wrong in a way the server sees before the
/// main thread (docs/decisions/0097).
fn garbage() -> Vec<(&'static str, Value)> {
    let huge = "x".repeat(70 * 1024);
    vec![
        ("commands.list", json!({"plugin": 5})),
        ("commands.list", json!({"plugins": "acme"})),
        ("commands.execute", json!({})),
        ("commands.execute", json!({"command": ["ui.find-action"]})),
        (
            "commands.execute",
            json!({"command": "a.b", "arguments": [1, 2]}),
        ),
        (
            "commands.execute",
            json!({"command": "a.b", "arguments": {"x": {"nested": true}}}),
        ),
        ("commands.execute", json!({"command": huge})),
        ("settings.list", json!({"prefix": {}})),
        ("settings.set", json!({"key": "editor.autosave"})),
        (
            "settings.set",
            json!({"key": "editor.autosave", "value": null}),
        ),
        (
            "settings.set",
            json!({"key": "editor.autosave", "value": {"a": 1}}),
        ),
        ("settings.set", json!({"key": "git.path", "value": huge})),
        ("settings.reset", json!({"key": 1})),
        ("keymap.bind", json!({"command": "a.b"})),
        (
            "keymap.bind",
            json!({"command": "a.b", "keys": "f5", "platforms": ["amiga"]}),
        ),
        ("keymap.bind", json!({"command": "a.b", "keys": huge})),
        ("keymap.unbind", json!({"keys": "f5"})),
        ("plugins.create", json!({"id": 7})),
        ("plugins.create", json!({"id": "acme.x", "name": huge})),
        ("plugins.reload", json!({})),
        ("plugins.freeze", json!({"plugin": null})),
        (
            "plugins.unfreeze",
            json!({"plugin": "acme.x", "force": true}),
        ),
    ]
}

/// AG-5, AG-6, REL-1: with the handlers of the application, every method that acts is refused in --safe-mode before
/// anything of it runs, and the parameters of the methods of step 5 that are garbage or too large are refused with
/// their place before the main thread — which answers nothing here: a call that reached it would end with
/// `app.quitting`.
#[test]
fn ag5_ag6_rel1_methods_that_act_refuse_safe_mode_and_garbage_before_the_main_thread() {
    let dir = temp();
    let handlers = Arc::new(webcyclone_app::control::handlers());
    let mut options = Options::new(dir.path().to_owned(), true);
    options.projects = vec![PathBuf::from(PROJECT_A)];
    let safe = server::start(options, handlers.clone(), Arc::new(NoMain)).expect("starts");
    let mut acting = 0;
    for method in handlers.methods().filter(|method| !method.kind.is_read()) {
        acting += 1;
        let answer = webcyclone_control_api::testing::Conn::to(safe.socket()).call(
            1,
            method.name,
            json!({}),
        );
        assert_eq!(
            code(&answer),
            "control.safe-mode",
            "{}: {answer}",
            method.name
        );
    }
    assert!(acting >= 13, "{acting} methods that act");
    safe.stop();

    let other = temp();
    let mut options = Options::new(other.path().to_owned(), false);
    options.projects = vec![PathBuf::from(PROJECT_A)];
    let running = server::start(options, handlers, Arc::new(NoMain)).expect("starts");
    for (method, mut params) in garbage() {
        if table::find(method).unwrap().scope == webcyclone_control_api::Scope::Project {
            params
                .as_object_mut()
                .unwrap()
                .insert("project".into(), json!(PROJECT_A));
        }
        let answer = webcyclone_control_api::testing::Conn::to(running.socket()).call(
            1,
            method,
            params.clone(),
        );
        let code = code(&answer);
        assert!(
            code == "control.invalid-params" || code == "control.too-large",
            "{method} {}: {answer}",
            params.to_string().chars().take(120).collect::<String>()
        );
        assert!(
            !answer["error"]["data"]["place"]
                .as_str()
                .unwrap_or_default()
                .is_empty(),
            "{answer}"
        );
    }
    // The settings only a person changes: refused by the server before the main thread too.
    for (method, params) in [
        (
            "settings.set",
            json!({"key": "app.control-api", "value": false, "project": PROJECT_A}),
        ),
        (
            "settings.reset",
            json!({"key": "terminal.programs-write-the-clipboard", "project": PROJECT_A}),
        ),
    ] {
        let answer =
            webcyclone_control_api::testing::Conn::to(running.socket()).call(1, method, params);
        assert_eq!(code(&answer), "control.person-only", "{method}: {answer}");
    }
    running.stop();
}

/// AG-7, AG-1: the bridge of MCP gives the pages of the documentation for agents as resources — the ones `docs.list`
/// lists, in its order, each with the text `docs.get` gives — to a client of either era, with what MCP 2026-07-28
/// asks of every list and read (`resultType`, `ttlMs`, `cacheScope`) and none of it to an older one; also while no
/// WebCyclone runs. An unknown resource is an error of the protocol with the nearest pages.
#[test]
fn ag7_ag1_mcp_gives_the_pages_of_the_documentation_as_resources() {
    use webcyclone_control_api::documentation;
    let dir = temp();
    let mut modern = Bridge::start(dir.path(), &[]);
    modern.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list", "params": {"_meta": meta()}}));
    let listed = modern.answer();
    let result = &listed["result"];
    assert_eq!(result["resultType"], json!("complete"), "{listed}");
    // The pages are the binary's and nobody's own: anyone may keep them for an hour.
    assert_eq!(result["ttlMs"], json!(3_600_000), "{listed}");
    assert_eq!(result["cacheScope"], json!("public"), "{listed}");
    let resources = result["resources"].as_array().expect("resources");
    let pages = documentation::pages();
    assert_eq!(resources.len(), pages.len(), "{listed}");
    for (resource, page) in resources.iter().zip(&pages) {
        assert_eq!(
            resource["uri"],
            json!(format!("webcyclone://docs/{}", page.path))
        );
        assert_eq!(resource["name"], json!(page.path));
        assert_eq!(resource["title"], json!(page.title));
        assert_eq!(resource["description"], json!(page.about));
        assert_eq!(resource["mimeType"], json!("text/markdown"));
    }
    assert_eq!(
        resources[0]["name"],
        json!("README.md"),
        "the overview first"
    );
    for (id, page) in pages.iter().enumerate() {
        let uri = format!("webcyclone://docs/{}", page.path);
        modern.send(
            &json!({"jsonrpc": "2.0", "id": 10 + id, "method": "resources/read",
                            "params": {"uri": uri, "_meta": meta()}}),
        );
        let read = modern.answer();
        assert_eq!(read["result"]["resultType"], json!("complete"), "{uri}");
        assert_eq!(read["result"]["ttlMs"], json!(3_600_000), "{uri}");
        assert_eq!(read["result"]["cacheScope"], json!("public"), "{uri}");
        let contents = &read["result"]["contents"][0];
        assert_eq!(contents["uri"], json!(uri));
        assert_eq!(contents["mimeType"], json!("text/markdown"));
        let text = documentation::get(Some(&page.path)).unwrap().text;
        assert!(
            contents["text"] == json!(text),
            "{uri}: the text of docs.get"
        );
    }
    modern.send(
        &json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read",
                        "params": {"uri": "webcyclone://docs/../secret.md", "_meta": meta()}}),
    );
    let refused = modern.answer();
    assert_eq!(refused["error"]["code"], json!(-32602), "{refused}");
    modern.send(
        &json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read",
                        "params": {"uri": "webcyclone://docs/eror.md", "_meta": meta()}}),
    );
    let refused = modern.answer();
    assert_eq!(refused["error"]["code"], json!(-32602), "{refused}");
    assert!(
        refused["error"]["data"]["nearest"]
            .as_array()
            .is_some_and(|nearest| nearest.contains(&json!("webcyclone://docs/errors.md"))),
        "{refused}"
    );
    modern.send(&json!({"jsonrpc": "2.0", "id": 4, "method": "resources/templates/list", "params": {"_meta": meta()}}));
    let templates = modern.answer();
    assert_eq!(
        templates["result"]["resourceTemplates"],
        json!([]),
        "{templates}"
    );

    let mut legacy = Bridge::start(dir.path(), &[]);
    legacy.send(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "old-client", "version": "1"}}}),
    );
    let opened = legacy.answer();
    assert!(
        opened["result"]["capabilities"]["resources"].is_object(),
        "{opened}"
    );
    legacy.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    legacy.send(
        &json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read",
                        "params": {"uri": "webcyclone://docs/README.md"}}),
    );
    let read = legacy.answer();
    assert!(
        read["result"]["contents"][0]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("# ")),
        "{read}"
    );
    for field in ["resultType", "ttlMs", "cacheScope"] {
        assert!(
            read["result"].get(field).is_none(),
            "an older client gets its shape: {read}"
        );
    }
}
