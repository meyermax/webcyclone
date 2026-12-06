//! The base of the tests of a method of the control API against the running application (step 4 of stage 5,
//! docs/decisions/0096): the application with its projects and its channel (`webcyclone_app::control::start`), a
//! method called through the real socket, through `webcyclone ctl` and through the bridge of MCP of the binary, and
//! the jobs the server sends to the main thread run by the test. Shared by the binaries of the tests of the
//! application (`tests/application/control_calls.rs`, `tests/restore`): it knows only the context of GPUI of the
//! test, how the test lets everything run, and the directory of the settings of the user.
//!
//! The server runs on a thread of its own and sends a method of `Main` or the start of a method of `Long` to the
//! main thread. In the product a task of GPUI takes it; the executor of the tests of GPUI refuses a task that a
//! thread of the system wakes. Here the jobs go to the test instead (`ControlStartup::main_thread`): while a call
//! waits for its answer, the test runs each job in `cx.update` and lets everything the job started run
//! (`Running::settle`). Nothing sleeps and nothing polls: the test waits for the next job or the answer, whichever
//! comes first, and the server answers every request, at worst with `call.timeout` at the time of the method.
//!
//! A method whose work a thread of the system finishes and a task of GPUI waits for (the host of plugins) needs
//! [`Api::with_threads`]: the executor may park, and the test waits for the next job or the answer in it, so that
//! what those threads wake runs meanwhile.
//!
//! ```ignore
//! let api = control_calls::api(&profile, &running);
//! let listed = api.faces("documents.list", json!({})).expect("an answer");
//! let refused = api.faces("documents.text", json!({"path": "nope.ts"})).unwrap_err();
//! assert_eq!(refused.code, "documents.not-open");
//! ```

use std::{
    cell::Cell,
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};

use gpui_kit::{App, TestAppContext};
use serde_json::{Value, json};
use webcyclone_app::control::{self, ControlStartup};
use webcyclone_control_api::{
    mcp,
    server::{Gone, Job, MainThread},
    types::Error,
};

/// The binary of the application: `ctl` and its bridge of MCP.
const BINARY: &str = env!("CARGO_BIN_EXE_webcyclone");

/// How long a face may take to answer, at most: a limit that turns a hang into a failure that says so. The server
/// answers before it with `call.timeout` (the longest time of a method is 300 s).
const LIMIT: Duration = Duration::from_secs(600);

/// Through what a test calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// A request of JSON-RPC on the socket, as a program of its own sends it.
    Socket,
    /// `webcyclone ctl <method> --json '…'`.
    Ctl,
    /// `tools/call` of the bridge `webcyclone ctl mcp`, as a client of MCP 2026-07-28 sends it.
    Mcp,
}

impl Face {
    pub const ALL: [Self; 3] = [Self::Socket, Self::Ctl, Self::Mcp];
}

/// What a face answered: the result of the method, or its error as the control API gives it.
pub type Answered = Result<Value, Error>;

enum Event {
    Job(Job<App>),
    Answer(Answered),
    /// The thread of the call failed: what it said.
    Failed(String),
}

/// The main thread of the server is the test: a job waits in a channel until the test runs it.
struct ToTheTest(async_channel::Sender<Event>);

impl MainThread<App> for ToTheTest {
    fn post(&self, job: Job<App>) -> Result<(), Gone> {
        self.0.try_send(Event::Job(job)).map_err(|_| Gone)
    }
}

/// The channel of the control API of a running application, called by a test.
pub struct Api<'a> {
    cx: TestAppContext,
    /// Lets everything run that can, as the test does after each of its steps.
    settle: Box<dyn Fn() + 'a>,
    /// `WEBCYCLONE_CONFIG_DIR` of `ctl` and the bridge: the one of the profile, whose data directory has the socket.
    config: PathBuf,
    socket: PathBuf,
    sender: async_channel::Sender<Event>,
    events: async_channel::Receiver<Event>,
    threads: Cell<bool>,
}

impl<'a> Api<'a> {
    /// Starts the channel of the application of `cx`, whose user has the settings in `config` (the data directory
    /// with the socket is the same there, `WEBCYCLONE_CONFIG_DIR` of `ctl` and the bridge); `settle` lets everything
    /// run that can; `change` changes the start: `--safe-mode`, other limits.
    pub fn start(
        cx: &TestAppContext,
        config: &Path,
        settle: impl Fn() + 'a,
        change: impl FnOnce(&mut ControlStartup),
    ) -> Self {
        let config = config.to_owned();
        let settings = webcyclone_core::Paths::new(&config).settings();
        let (sender, events) = async_channel::unbounded();
        let mut startup = ControlStartup::new(config.clone(), Some(settings), false);
        startup.main_thread = Some(Arc::new(ToTheTest(sender.clone())));
        change(&mut startup);
        let task = cx.update(|cx| control::start(startup, cx));
        task.detach();
        settle();
        let socket = cx
            .read(control::socket_path)
            .expect("the server of the control API runs");
        Self {
            cx: cx.clone(),
            settle: Box::new(settle),
            config,
            socket,
            sender,
            events,
            threads: Cell::new(false),
        }
    }

    /// Lets a call wait for threads of the system that wake tasks of GPUI, as the host of plugins does: the executor
    /// parks while nothing can run (`allow_parking`).
    pub fn with_threads(self) -> Self {
        self.cx.executor().allow_parking();
        self.threads.set(true);
        self
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The answer of a method by the socket.
    pub fn call(&self, method: &str, params: Value) -> Answered {
        self.by(Face::Socket, method, params)
    }

    /// The answer of a method that reads, by each face: the socket, `ctl` and the bridge of MCP give the same, which
    /// is the answer. Not for a method that acts: it would act three times.
    pub fn faces(&self, method: &str, params: Value) -> Answered {
        let socket = self.by(Face::Socket, method, params.clone());
        let ctl = self.by(Face::Ctl, method, params.clone());
        assert_eq!(ctl, socket, "{method} {params}: ctl and the socket");
        let by_mcp = self.mcp(method, params.clone(), || {});
        match &socket {
            Ok(answer) => assert_eq!(
                by_mcp,
                Ok(answer.clone()),
                "{method} {params}: MCP and the socket"
            ),
            Err(error) => assert_eq!(
                by_mcp,
                Err(mcp::error_text(&error.clone().into())),
                "{method} {params}: MCP and the socket"
            ),
        }
        socket
    }

    /// The answer of a method by one face. MCP gives the text of an error, not its fields: its error here is that
    /// text in `message`.
    pub fn by(&self, face: Face, method: &str, params: Value) -> Answered {
        self.by_then(face, method, params, || {})
    }

    /// The same, with `between` run right after the first job of the call on the main thread, before anything that
    /// job started runs: a document or a project closed while a method of `Long` works.
    pub fn by_then(
        &self,
        face: Face,
        method: &str,
        params: Value,
        between: impl FnOnce(),
    ) -> Answered {
        match face {
            Face::Mcp => self.mcp(method, params, between).map_err(|text| Error {
                code: text
                    .lines()
                    .next()
                    .and_then(|line| line.strip_prefix("error "))
                    .unwrap_or_default()
                    .to_owned(),
                place: String::new(),
                message: text,
                expected: String::new(),
                fix: String::new(),
                source: None,
            }),
            Face::Socket => {
                let socket = self.socket.clone();
                let request =
                    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
                self.wait(between, move || answered(&socket_line(&socket, &request)))
            }
            Face::Ctl => {
                let (config, method) = (self.config.clone(), method.to_owned());
                self.wait(between, move || {
                    let output = Command::new(BINARY)
                        .arg("ctl")
                        .arg(&method)
                        .arg("--json")
                        .arg(params.to_string())
                        .env("WEBCYCLONE_CONFIG_DIR", &config)
                        .env_remove("WEBCYCLONE_AGENT")
                        .current_dir(&config)
                        .stdin(Stdio::null())
                        .output()
                        .expect("ctl runs");
                    let text = String::from_utf8_lossy(&output.stdout).into_owned();
                    let line = text.lines().next().unwrap_or_default();
                    let value: Value = serde_json::from_str(line)
                        .unwrap_or_else(|error| panic!("ctl {method}: {error}: {text:?}"));
                    let code = output.status.code();
                    match value.get("error") {
                        Some(_) => {
                            assert_eq!(
                                code,
                                Some(1),
                                "ctl {method}: a method that refuses: {value}"
                            );
                            answered(&value)
                        }
                        None => {
                            assert_eq!(code, Some(0), "ctl {method}: {value}");
                            Ok(value)
                        }
                    }
                })
            }
        }
    }

    /// The bridge of MCP: the result, or the text of the error.
    fn mcp(&self, method: &str, params: Value, between: impl FnOnce()) -> Result<Value, String> {
        let (config, method) = (self.config.clone(), method.to_owned());
        let answered = self.wait(between, move || {
            let mut child = Command::new(BINARY)
                .arg("ctl")
                .arg("mcp")
                .env("WEBCYCLONE_CONFIG_DIR", &config)
                .env_remove("WEBCYCLONE_AGENT")
                .current_dir(&config)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("the bridge starts");
            let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                              "io.modelcontextprotocol/clientInfo": {"name": "test-client", "version": "0"},
                              "io.modelcontextprotocol/clientCapabilities": {}});
            let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                              "params": {"name": method, "arguments": params, "_meta": meta}});
            let mut input = child.stdin.take().expect("stdin");
            writeln!(input, "{call}").expect("written");
            let mut line = String::new();
            BufReader::new(child.stdout.take().expect("stdout"))
                .read_line(&mut line)
                .expect("read");
            drop(input);
            let _ = child.wait();
            let answer: Value = serde_json::from_str(&line)
                .unwrap_or_else(|error| panic!("MCP {method}: {error}: {line:?}"));
            let result = &answer["result"];
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            match result["isError"].as_bool() {
                Some(false) => {
                    let structured = result["structuredContent"].clone();
                    let same: Value = serde_json::from_str(text).expect("the same JSON as text");
                    assert_eq!(structured, same, "MCP {method}: the text and the structured content");
                    Ok(structured)
                }
                Some(true) => Err(Error {
                    code: String::new(),
                    place: String::new(),
                    message: text.to_owned(),
                    expected: String::new(),
                    fix: String::new(),
                    source: None,
                }),
                None => panic!("MCP {method}: not a result of a tool: {answer}"),
            }
        });
        answered.map_err(|error| error.message)
    }

    /// Runs `call` on a thread of its own and, until it has the answer, the jobs the server sends to the main thread:
    /// each in `cx.update`, then everything it started.
    fn wait(
        &self,
        between: impl FnOnce(),
        call: impl FnOnce() -> Answered + Send + 'static,
    ) -> Answered {
        let answers = self.sender.clone();
        let caller = std::thread::Builder::new()
            .name("control caller".into())
            .spawn(move || {
                let event = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)) {
                    Ok(answer) => Event::Answer(answer),
                    Err(panic) => Event::Failed(
                        panic
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()))
                            .unwrap_or_default(),
                    ),
                };
                let _ = answers.try_send(event);
            })
            .expect("a thread");
        let mut between = Some(between);
        let answer = loop {
            let event = if self.threads.get() {
                let executor = self.cx.foreground_executor().clone();
                executor.block_test(self.events.recv())
            } else {
                self.events.recv_blocking()
            };
            match event.expect("the channel of the test is open") {
                Event::Job(job) => {
                    self.cx.update(|cx| job(cx));
                    if let Some(between) = between.take() {
                        between();
                    }
                    (self.settle)();
                }
                Event::Answer(answer) => break answer,
                Event::Failed(message) => panic!("{message}"),
            }
        };
        caller.join().expect("the caller ends");
        answer
    }
}

/// One request on the socket and the line of its answer.
fn socket_line(socket: &Path, request: &Value) -> Value {
    let stream = UnixStream::connect(socket).expect("connects");
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let mut writer = stream.try_clone().unwrap();
    writer
        .write_all((request.to_string() + "\n").as_bytes())
        .unwrap();
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .unwrap_or_else(|error| panic!("no answer to {request}: {error}"));
    serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line:?}"))
}

/// The result of a line of JSON-RPC, or the error of the control API in its `data`.
fn answered(line: &Value) -> Answered {
    if let Some(result) = line.get("result") {
        return Ok(result.clone());
    }
    let data = line["error"]["data"].clone();
    Err(serde_json::from_value(data).unwrap_or_else(|error| panic!("{error}: {line}")))
}
