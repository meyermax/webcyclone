//! The base of the tests of a method of the control API against the running program (docs/decisions/0096, 0165): the
//! program with its project and its channel (`webcyclone_app::control::start`), a method called through the real socket,
//! through `webcyclone ctl` and through the bridge of MCP of the binary, and the jobs the server sends to the main
//! thread run by the test.
//!
//! The server runs on a thread of its own and sends a method of `Main` or the start of a method of `Long` to the main
//! thread. In the product the window takes it; here the jobs go to the test instead (`ControlStartup::main_thread`), so
//! that a test does something right before a job or right after it. While a call waits for its answer the test runs the
//! jobs and draws frames of the window, so that what the job started runs too. The server answers every request, at
//! worst with `call.timeout` at the time of the method.
//!
//! ```ignore
//! let api = control_calls::api(&profile, &running);
//! let listed = api.faces("documents.list", json!({})).expect("an answer");
//! let refused = api.faces("documents.text", json!({"path": "nope.ts"})).unwrap_err();
//! assert_eq!(refused.code, "documents.not-open");
//! ```

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_app::control::{self, ControlStartup};
use webcyclone_control_api::{
    ctl, mcp,
    server::{Gone, Job, MainThread},
    types::Error,
};
use webcyclone_ui::State;

use crate::agents::support::{Profile, Running};

/// The binary of the application: `ctl` and its bridge of MCP.
const BINARY: &str = env!("CARGO_BIN_EXE_webcyclone");
/// How long the faces may give answers that differ because the program still works on something.
const AT_REST: Duration = Duration::from_secs(20);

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

    /// The agent a call through this face is of: no face here names one, so the socket and `ctl` are named after the
    /// way they came and the bridge of MCP after its client ([`CLIENT`]).
    pub fn agent(self) -> &'static str {
        match self {
            Self::Socket => "socket",
            Self::Ctl => "ctl",
            Self::Mcp => CLIENT,
        }
    }

    /// The face after this one, the last followed by the first: the one that rolls back what this one did.
    pub fn next(self) -> Self {
        match self {
            Self::Socket => Self::Ctl,
            Self::Ctl => Self::Mcp,
            Self::Mcp => Self::Socket,
        }
    }
}

/// The name the client of MCP of these tests gives itself: the bridge names its agent after it.
pub const CLIENT: &str = "test-client";

/// What a face answered: the result of the method, or its error as the control API gives it.
pub type Answered = Result<Value, Error>;

enum Event {
    Job(Job<State>),
    Answer(Answered),
    /// The thread of the call failed: what it said.
    Failed(String),
}

/// The main thread of the server is the test: a job waits in a channel until the test runs it.
struct ToTheTest(async_channel::Sender<Event>);

impl MainThread<State> for ToTheTest {
    fn post(&self, _: Option<&Path>, job: Job<State>) -> Result<(), Gone> {
        self.0.try_send(Event::Job(job)).map_err(|_| Gone)
    }
}

/// The windows of the program while a call of a test waits for its answer.
pub trait Windows {
    /// A turn of every window.
    fn turn(&self);

    /// Runs a job the server sent to the main thread, when the test takes them itself ([`ToTheTest`]).
    fn run(&self, job: Job<State>);
}

impl Windows for Running {
    fn turn(&self) {
        self.frame();
    }

    fn run(&self, job: Job<State>) {
        self.update(|s| job(s));
    }
}

/// The channel of the control API of a running program, called by a test.
pub struct Api<'a> {
    windows: &'a dyn Windows,
    /// `WEBCYCLONE_CONFIG_DIR` of `ctl` and the bridge: the one of the profile, whose data directory has the socket.
    config: PathBuf,
    socket: PathBuf,
    sender: async_channel::Sender<Event>,
    events: async_channel::Receiver<Event>,
}

/// The channel of the control API of the program of `running`, with the files of the user of `profile`.
pub fn api<'a>(profile: &Profile, running: &'a Running) -> Api<'a> {
    api_with(profile, running, |_| {})
}

/// The same, with the start changed: `--safe-mode`, other limits.
pub fn api_with<'a>(
    profile: &Profile,
    running: &'a Running,
    change: impl FnOnce(&mut ControlStartup),
) -> Api<'a> {
    let config = profile.config();
    let (sender, events) = async_channel::unbounded();
    let mut startup = ControlStartup::new(config.clone(), Some(profile.settings()), false);
    startup.main_thread = Some(Arc::new(ToTheTest(sender.clone())));
    change(&mut startup);
    running.update(|s| control::start(startup, s));
    running.until("the server of the control API runs", |running| {
        running.update(|s| control::socket_path(s)).is_some()
    });
    let socket = running
        .update(|s| control::socket_path(s))
        .expect("the server of the control API runs");
    Api {
        windows: running,
        config,
        socket,
        sender,
        events,
    }
}

/// The channel of a program whose windows run the jobs themselves, as in the application: `config` is the directory of
/// its configuration, `socket` the one its server listens to.
pub fn api_of(windows: &dyn Windows, config: PathBuf, socket: PathBuf) -> Api<'_> {
    let (sender, events) = async_channel::unbounded();
    Api {
        windows,
        config,
        socket,
        sender,
        events,
    }
}

impl<'a> Api<'a> {
    /// The same channel with somebody else at the windows: a person who answers what is asked there.
    pub fn seen_by(self, windows: &'a dyn Windows) -> Self {
        Self { windows, ..self }
    }
}

impl Api<'_> {
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The answer of a method by the socket.
    pub fn call(&self, method: &str, params: Value) -> Answered {
        self.by(Face::Socket, method, params)
    }

    /// The answer of a method that reads, by each face: the socket, `ctl` and the bridge of MCP give the same, which
    /// is the answer. Not for a method that acts: it would act three times.
    ///
    /// The program works on between the calls: after a file is opened the parts of the editor ask the language server one
    /// after another, and `plugins.list` counts it. So answers that differ are a fault only when the socket still says
    /// what it said before them; otherwise all are asked again, until the program is at rest or [`AT_REST`] is over.
    pub fn faces(&self, method: &str, params: Value) -> Answered {
        let until = Instant::now() + AT_REST;
        let mut socket = self.by(Face::Socket, method, params.clone());
        loop {
            let ctl = self.by(Face::Ctl, method, params.clone());
            let by_mcp = self.mcp(method, params.clone(), || {}, || {});
            let for_mcp = socket
                .clone()
                .map_err(|error| mcp::error_text(&error.into()));
            if ctl == socket && by_mcp == for_mcp {
                return socket;
            }
            let after = self.by(Face::Socket, method, params.clone());
            if after == socket || Instant::now() > until {
                assert_eq!(ctl, socket, "{method} {params}: ctl and the socket");
                assert_eq!(by_mcp, for_mcp, "{method} {params}: MCP and the socket");
            }
            socket = after;
        }
    }

    /// The refusal of a method by each face: the same error — code, place and words, by MCP its text — from the socket,
    /// `ctl` and the bridge of MCP, and no face answers. The error of the socket. Not for a call that would act if it
    /// were not refused.
    pub fn refused(&self, method: &str, params: Value) -> Error {
        match self.faces(method, params.clone()) {
            Ok(answer) => {
                panic!("{method} {params}: answered {answer}, where each face must refuse")
            }
            Err(error) => error,
        }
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
        self.around(face, method, params, || {}, between)
    }

    fn around(
        &self,
        face: Face,
        method: &str,
        params: Value,
        before: impl FnOnce(),
        between: impl FnOnce(),
    ) -> Answered {
        match face {
            Face::Mcp => self
                .mcp(method, params, before, between)
                .map_err(|text| Error {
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
                self.wait(before, between, move || {
                    answered(&socket_line(&socket, &request))
                })
            }
            Face::Ctl => {
                let (config, method) = (self.config.clone(), method.to_owned());
                self.wait(before, between, move || {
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
                            // Whose error it is: the method's, the command line's, no process.
                            let refused = answered(&value);
                            let class = refused
                                .as_ref()
                                .err()
                                .map(|error| ctl::exit_for(&error.code));
                            assert_eq!(
                                code,
                                class.map(i32::from),
                                "ctl {method}: the code of the exit of a refusal: {value}"
                            );
                            refused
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
    fn mcp(
        &self,
        method: &str,
        params: Value,
        before: impl FnOnce(),
        between: impl FnOnce(),
    ) -> Result<Value, String> {
        let (config, method) = (self.config.clone(), method.to_owned());
        let answered = self.wait(before, between, move || {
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
                              "io.modelcontextprotocol/clientInfo": {"name": CLIENT, "version": "0"},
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

    /// The answer of `call` — a program of the test that calls the control API its own way, such as the command of a
    /// session of an agent —, with the jobs the server sends to the main thread run meanwhile. Only the tests of the
    /// built-in plugin `agent` call it: a build without it or without the terminal has none.
    #[cfg_attr(
        not(all(feature = "builtin-agent", feature = "builtin-terminal")),
        allow(dead_code)
    )]
    pub fn through(&self, call: impl FnOnce() -> Answered + Send + 'static) -> Answered {
        self.wait(|| {}, || {}, call)
    }

    /// Runs `call` on a thread of its own and, until it has the answer, the jobs the server sends to the main thread:
    /// each as the window runs it, with frames of the window between them.
    fn wait(
        &self,
        before: impl FnOnce(),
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
        let (mut before, mut between) = (Some(before), Some(between));
        let deadline = Instant::now() + LIMIT;
        let answer = loop {
            match self.events.try_recv() {
                Ok(Event::Job(job)) => {
                    if let Some(before) = before.take() {
                        before();
                    }
                    self.windows.run(job);
                    if let Some(between) = between.take() {
                        between();
                    }
                }
                Ok(Event::Answer(answer)) => break answer,
                Ok(Event::Failed(message)) => panic!("{message}"),
                Err(_) => {
                    assert!(Instant::now() < deadline, "no answer in {LIMIT:?}");
                    self.windows.turn();
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        };
        caller.join().expect("the caller ends");
        answer
    }
}

/// The answer of a method by the socket on this thread, for a test that turns the windows itself.
pub fn ask_the_socket(socket: &Path, method: &str, params: Value) -> Answered {
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    answered(&socket_line(socket, &request))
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

/// What does not fit in `value` by `schema`: the subset of JSON Schema 2020-12 the table writes with `schemars` (types,
/// properties, required, additional properties, items, const, enum, oneOf, anyOf, minimum, maximum, the formats of
/// whole numbers). Each problem with its place: `$.plugins[0].state`.
pub fn schema_problems(schema: &Value, value: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    check(schema, value, "$", &mut problems);
    problems
}

fn check(schema: &Value, value: &Value, at: &str, problems: &mut Vec<String>) {
    let Some(schema) = schema.as_object() else {
        // `true` takes anything, `false` nothing.
        if schema == &Value::Bool(false) {
            problems.push(format!("{at}: nothing is allowed here"));
        }
        return;
    };
    if let Some(types) = schema.get("type") {
        let names: Vec<&str> = match types {
            Value::String(name) => vec![name.as_str()],
            Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        let is = |name: &str| match name {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            _ => false,
        };
        if !names.iter().any(|name| is(name)) {
            problems.push(format!("{at}: {value} is not of the type {types}"));
            return;
        }
    }
    if let Some(expected) = schema.get("const")
        && expected != value
    {
        problems.push(format!("{at}: {value} is not {expected}"));
    }
    if let Some(Value::Array(choices)) = schema.get("enum")
        && !choices.contains(value)
    {
        problems.push(format!("{at}: {value} is none of {choices:?}"));
    }
    if let Some(number) = value.as_f64() {
        if let Some(least) = schema.get("minimum").and_then(Value::as_f64)
            && number < least
        {
            problems.push(format!("{at}: {number} is less than {least}"));
        }
        if let Some(most) = schema.get("maximum").and_then(Value::as_f64)
            && number > most
        {
            problems.push(format!("{at}: {number} is more than {most}"));
        }
        let most = match schema.get("format").and_then(Value::as_str) {
            Some("uint8") => Some(f64::from(u8::MAX)),
            Some("uint16") => Some(f64::from(u16::MAX)),
            Some("uint32") => Some(f64::from(u32::MAX)),
            _ => None,
        };
        if let Some(most) = most
            && number > most
        {
            problems.push(format!("{at}: {number} does not fit its format"));
        }
    }
    for (keyword, exactly_one) in [("oneOf", true), ("anyOf", false)] {
        if let Some(Value::Array(choices)) = schema.get(keyword) {
            let fitting = choices
                .iter()
                .filter(|choice| schema_problems(choice, value).is_empty())
                .count();
            if fitting == 0 || (exactly_one && fitting > 1) {
                problems.push(format!(
                    "{at}: {value} fits {fitting} of the choices of {keyword}"
                ));
            }
        }
    }
    if let Value::Object(object) = value {
        let properties = schema.get("properties").and_then(Value::as_object);
        if let Some(Value::Array(required)) = schema.get("required") {
            for name in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    problems.push(format!("{at}: `{name}` is missing"));
                }
            }
        }
        for (name, field) in object {
            let place = format!("{at}.{name}");
            match properties.and_then(|properties| properties.get(name)) {
                Some(property) => check(property, field, &place, problems),
                None => match schema.get("additionalProperties") {
                    Some(Value::Bool(false)) => {
                        problems.push(format!("{place}: the schema has no such field"))
                    }
                    Some(other) if other.is_object() => check(other, field, &place, problems),
                    // An answer is written by its type: a field the schema does not name is a field the agent
                    // reads about nowhere.
                    _ if properties.is_some() => {
                        problems.push(format!("{place}: the schema has no such field"))
                    }
                    _ => {}
                },
            }
        }
    }
    if let (Value::Array(items), Some(item)) = (value, schema.get("items")) {
        for (index, element) in items.iter().enumerate() {
            check(item, element, &format!("{at}[{index}]"), problems);
        }
    }
}

/// AG-1, AR-4: a method of the running application answers through the socket, `ctl` and the bridge of MCP alike: one
/// that the thread of the server answers (`app.info`), one that starts on the main thread — here the test — and
/// ends on a thread of its own (`recording.list`), and its refusal.
#[test]
fn ag1_a_method_of_the_running_application_answers_through_the_three_faces() {
    let profile = Profile::new();
    let running = profile.start();
    let api = api(&profile, &running);
    let info = api.faces("app.info", json!({})).expect("app.info answers");
    assert_eq!(info["pid"], json!(std::process::id()), "{info}");
    // A folder of a global plugin made after the start: the application does not load it (it does not watch the
    // disk in a test), the method lists its recordings.
    let folder = profile.plugins().join("acme.quiet");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.toml"), "id = \"acme.quiet\"\n").unwrap();
    let listed: Answered = api.faces("recording.list", json!({"plugin": "acme.quiet"}));
    assert_eq!(
        listed,
        Ok(json!({"plugin": "acme.quiet", "recordings": []}))
    );
    let refused = api
        .faces("recording.list", json!({"plugin": "acme.nope"}))
        .expect_err("an unknown plugin is refused");
    assert_eq!(refused.code, "plugin.not-found", "{refused:?}");
    // One face at a time; the socket by itself.
    for face in Face::ALL {
        let refused = api.by(face, "recording.list", json!({"plugin": "acme.nope"}));
        assert_eq!(refused.unwrap_err().code, "plugin.not-found", "{face:?}");
    }
    assert_eq!(api.call("app.info", json!({})).unwrap(), info);
    assert!(api.socket().exists());
}

/// AG-1, AG-4: a method whose work a thread of the system finishes for a task of GPUI — here the queue of the
/// repository of the configuration, as every method of step 5 that writes it — answers through the base with the
/// executor that waits for those threads (`Api::with_threads`): a commit of the agent, then nothing more to commit,
/// by each face.
#[test]
fn ag1_ag4_a_method_a_thread_of_the_system_finishes_answers_with_threads() {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let running = profile.start();
    let config = webcyclone_core::Paths::new(profile.settings().parent().unwrap());
    running.update(|cx| webcyclone_app::agent_changes::start(&config, true, cx));
    let api = api(&profile, &running);
    // The repository is made in the background first: the list waits for it in the queue.
    let history = api.call("changes.list", json!({})).expect("the history");
    assert_eq!(history["changes"][0]["kind"], "initial", "{history}");
    std::fs::write(profile.settings(), "[editor]\nautosave = true\n").unwrap();
    let params = json!({"paths": ["settings.toml"], "message": "autosave"});
    let committed = api
        .call("changes.commit", params.clone())
        .expect("a commit");
    assert!(
        committed["change"]
            .as_str()
            .is_some_and(|change| !change.is_empty()),
        "{committed}"
    );
    for face in Face::ALL {
        let refused = api.by(face, "changes.commit", params.clone()).unwrap_err();
        assert_eq!(refused.code, "changes.nothing", "{face:?}: {refused:?}");
    }
}
