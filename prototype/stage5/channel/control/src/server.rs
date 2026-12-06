//! The server of the socket: a thread of its own (`control-api`) with a runtime of tokio of one thread. It waits in
//! `kevent` without a timeout while nothing happens: no timer is armed but for a message that has begun to arrive
//! and for an answer that is being written (lesson of docs/decisions/0066).
//!
//! A method that needs the registry runs on the main thread: the server posts a job ([`MainThread`]) and waits for
//! its answer without holding the main thread. A job that did not start before the time of its method ran out is
//! never run: "timed out" means "not done" (an agent that retries does not do it twice).
//!
//! Every limit is per connection or per process, so that no client — garbage, a slow one, a thousand connections,
//! a message of a gigabyte — makes the application grow, hang or fall (REL-1, AR-4).

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use futures_lite::future;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{UnixListener, UnixStream, unix::OwnedWriteHalf},
    runtime,
    sync::{mpsc, oneshot, watch},
    task::AbortHandle,
};

use crate::{
    error::{ApiError, RpcError, rpc},
    jsonrpc::{self, Incoming},
    paths::{self, Place},
    policy,
    state::State,
    table::{self, Method, Runs},
};

/// A job for the main thread: in the product `FnOnce(&mut App)`, run by a task of GPUI.
pub type MainJob = Box<dyn FnOnce(&mut State) + Send>;

/// The main thread takes no more jobs: the application quits.
#[derive(Debug)]
pub struct Gone;

/// The main thread of the application, as the server sees it.
pub trait MainThread: Send + Sync + 'static {
    /// Queues `job`; [`Gone`] when the main thread takes no more jobs. Must not wait.
    fn post(&self, job: MainJob) -> Result<(), Gone>;
}

#[derive(Clone, Debug)]
pub struct Limits {
    /// The longest line; a longer message is skipped up to its end and answered with an error.
    pub max_line: usize,
    /// Connections of the process at once; one more is answered with an error and closed.
    pub max_connections: usize,
    /// Requests of a connection at once.
    pub max_in_flight: usize,
    /// How long a message that began to arrive may take to end: a client that sends a byte a minute is closed.
    pub partial_timeout: Duration,
    /// How long an answer may wait for the client to read it.
    pub write_timeout: Duration,
    /// How long a quitting application waits for the last answers to be written.
    pub quit_flush: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_line: 1024 * 1024,
            max_connections: 32,
            max_in_flight: 8,
            partial_timeout: Duration::from_secs(10),
            write_timeout: Duration::from_secs(10),
            quit_flush: Duration::from_millis(200),
        }
    }
}

pub struct Options {
    pub data_dir: PathBuf,
    /// Where the socket goes when the data directory is too deep ([`paths::default_short_dir`]).
    pub short_dir: PathBuf,
    pub pid: u32,
    pub safe_mode: bool,
    pub limits: Limits,
    /// The user a peer must be: [`paths::own_uid`]. A test names another to see a real connection refused.
    pub own_uid: u32,
    /// The roots of the open projects at the start; then the main thread tells ([`Running::publisher`]).
    pub projects: Vec<String>,
}

impl Options {
    pub fn new(data_dir: PathBuf, safe_mode: bool) -> Self {
        Self {
            data_dir,
            short_dir: paths::default_short_dir(),
            pid: std::process::id(),
            safe_mode,
            limits: Limits::default(),
            own_uid: paths::own_uid(),
            projects: Vec::new(),
        }
    }
}

struct Shared {
    main: Arc<dyn MainThread>,
    safe_mode: bool,
    limits: Limits,
    own_uid: u32,
    connections: AtomicUsize,
    stop: watch::Receiver<bool>,
    /// The open projects, as the main thread last told: `app.info` answers from here without the main thread, so
    /// `ctl` picks a process while the application is busy.
    projects: watch::Receiver<Vec<String>>,
    pid: u32,
}

/// The running server. Dropping it stops it, as [`Running::stop`] does.
pub struct Running {
    place: Place,
    stop: watch::Sender<bool>,
    projects: Arc<watch::Sender<Vec<String>>>,
    thread: Option<thread::JoinHandle<()>>,
    /// Sockets of crashed processes removed at the start.
    pub stale_removed: usize,
}

impl Running {
    /// The name in the control directory of the data directory: the socket or the link to it.
    pub fn name(&self) -> &Path {
        self.place.link.as_deref().unwrap_or(&self.place.socket)
    }

    /// The path the socket is bound to.
    pub fn socket(&self) -> &Path {
        &self.place.socket
    }

    /// What the main thread calls when the open projects change: `app.info` answers with them, and the requests
    /// of a project that is not open any more end with `project.closed`.
    pub fn publisher(&self) -> impl Fn(Vec<String>) + Send + Sync + 'static {
        let projects = self.projects.clone();
        move |open: Vec<String>| {
            projects.send_replace(open);
        }
    }

    /// Stops taking connections, removes the socket, answers the requests in flight with `app.quitting`, writes
    /// what is left for at most [`Limits::quit_flush`], and ends the thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        let _ = self.stop.send(true);
        let _ = fs::remove_file(&self.place.socket);
        if let Some(link) = &self.place.link {
            let _ = fs::remove_file(link);
        }
        let _ = thread.join();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn unavailable(place: &Path, error: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        "control.socket-unavailable",
        format!("socket {}", place.display()),
        format!("the control API is off: {error}"),
        "a socket this process can create",
        "check the data directory of WebCyclone, then start it again",
    )
}

/// Starts the server of this process: the directory, the stale sockets of crashed processes, the socket, the
/// thread. The application works without it: an error here is told to the person once, nothing else stops.
pub fn start(options: Options, main: Arc<dyn MainThread>) -> Result<Running, ApiError> {
    paths::private_dir(&paths::control_dir(&options.data_dir))?;
    let stale_removed = paths::remove_stale(&options.data_dir);
    let place = paths::place(&options.data_dir, options.pid, &options.short_dir)?;
    if place.link.is_some() {
        paths::private_dir(&options.short_dir)?;
    }
    // A socket of the same pid left by a crashed process is gone with the stale ones: one that is still there
    // has a process behind it, and `bind` says so.
    let runtime = runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|error| unavailable(&place.socket, error))?;
    let listener = {
        let _entered = runtime.enter();
        UnixListener::bind(&place.socket).map_err(|error| unavailable(&place.socket, error))?
    };
    // The directory is 0700 already: nobody else could connect between `bind` and this.
    fs::set_permissions(&place.socket, fs::Permissions::from_mode(0o600))
        .map_err(|error| unavailable(&place.socket, error))?;
    if let Some(link) = &place.link {
        let _ = fs::remove_file(link);
        symlink(&place.socket, link).map_err(|error| unavailable(link, error))?;
    }
    let (stop, stop_seen) = watch::channel(false);
    let (projects, projects_seen) = watch::channel(options.projects);
    let shared = Arc::new(Shared {
        main,
        safe_mode: options.safe_mode,
        limits: options.limits,
        own_uid: options.own_uid,
        connections: AtomicUsize::new(0),
        stop: stop_seen,
        projects: projects_seen,
        pid: options.pid,
    });
    let thread = thread::Builder::new()
        .name("control-api".to_owned())
        .spawn(move || {
            runtime.block_on(serve(listener, shared));
            runtime.shutdown_timeout(Duration::from_millis(100));
        })
        .map_err(|error| unavailable(&place.socket, error))?;
    Ok(Running {
        place,
        stop,
        projects: Arc::new(projects),
        thread: Some(thread),
        stale_removed,
    })
}

enum Accepted {
    Stop,
    Connection(std::io::Result<UnixStream>),
}

async fn serve(listener: UnixListener, shared: Arc<Shared>) {
    let mut stop = shared.stop.clone();
    loop {
        let stopped = async {
            let _ = stop.wait_for(|stopped| *stopped).await;
            Accepted::Stop
        };
        let accepted =
            async { Accepted::Connection(listener.accept().await.map(|(stream, _)| stream)) };
        match future::or(stopped, accepted).await {
            Accepted::Stop => break,
            Accepted::Connection(Ok(stream)) => {
                if shared.connections.load(Ordering::SeqCst) >= shared.limits.max_connections {
                    let error = ApiError::new(
                        "control.too-many-connections",
                        "the socket",
                        format!("{} connections are open", shared.limits.max_connections),
                        "fewer connections at once",
                        "close connections you do not use; one connection carries many requests",
                    );
                    tokio::spawn(refuse(stream, RpcError::new(rpc::METHOD_FAILED, error)));
                    continue;
                }
                shared.connections.fetch_add(1, Ordering::SeqCst);
                let shared = shared.clone();
                tokio::spawn(async move {
                    connection(stream, &shared).await;
                    shared.connections.fetch_sub(1, Ordering::SeqCst);
                });
            }
            // Out of descriptors and the like: no busy loop, try again a little later.
            Accepted::Connection(Err(_)) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
    // The connections see the stop too; they answer what is in flight and end.
    let deadline = Instant::now() + shared.limits.quit_flush * 2;
    while shared.connections.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Answers once and closes: a connection the server does not take.
async fn refuse(mut stream: UnixStream, error: RpcError) {
    let line = jsonrpc::failure(&Value::Null, &error) + "\n";
    let _ = tokio::time::timeout(Duration::from_secs(1), stream.write_all(line.as_bytes())).await;
}

enum Event {
    Read(std::io::Result<usize>),
    Slow,
    Stop,
    Broken,
}

enum End {
    /// The client closed its side or the socket failed.
    Gone,
    /// A message did not end in time.
    Slow,
    /// The application quits.
    Stop,
    /// An answer could not be written in time.
    Broken,
}

type InFlight = Arc<Mutex<HashMap<String, AbortHandle>>>;

async fn connection(stream: UnixStream, shared: &Arc<Shared>) {
    let admitted = match stream.peer_cred() {
        Ok(peer) => paths::admit(peer.uid(), peer.pid(), shared.own_uid),
        Err(error) => Err(ApiError::new(
            "control.foreign-user",
            "connection",
            format!("the user of the peer is not known: {error}"),
            "a process of the same user",
            "connect from a process of the user who runs WebCyclone",
        )),
    };
    if let Err(error) = admitted {
        refuse(stream, RpcError::new(rpc::METHOD_FAILED, error)).await;
        return;
    }
    let limits = &shared.limits;
    let (mut reader, writer) = stream.into_split();
    let (out, lines) = mpsc::channel::<String>(64);
    let (broken_tx, mut broken) = watch::channel(false);
    let writer = tokio::spawn(write_lines(writer, lines, limits.write_timeout, broken_tx));
    let in_flight: InFlight = Arc::default();
    let mut stop = shared.stop.clone();
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    let mut discarding = false;
    // When the message being read began to arrive: only then is a timer armed.
    let mut began: Option<Instant> = None;
    let end = loop {
        let deadline = began.map(|began| began + limits.partial_timeout);
        let read = async {
            match deadline {
                Some(deadline) => {
                    match tokio::time::timeout_at(deadline.into(), reader.read(&mut chunk)).await {
                        Ok(read) => Event::Read(read),
                        Err(_) => Event::Slow,
                    }
                }
                None => Event::Read(reader.read(&mut chunk).await),
            }
        };
        let stopped = async {
            let _ = stop.wait_for(|stopped| *stopped).await;
            Event::Stop
        };
        let failed = async {
            let _ = broken.wait_for(|broken| *broken).await;
            Event::Broken
        };
        let count = match future::or(future::or(stopped, failed), read).await {
            Event::Read(Ok(0)) | Event::Read(Err(_)) => break End::Gone,
            Event::Read(Ok(count)) => count,
            Event::Slow => break End::Slow,
            Event::Stop => break End::Stop,
            Event::Broken => break End::Broken,
        };
        let mut rest = &chunk[..count];
        while let Some(at) = rest.iter().position(|byte| *byte == b'\n') {
            let piece = &rest[..at];
            rest = &rest[at + 1..];
            began = None;
            if discarding || buffer.len() + piece.len() > limits.max_line {
                discarding = false;
                buffer = Vec::new();
                answer(
                    &out,
                    jsonrpc::failure(&Value::Null, &too_large(limits.max_line)),
                );
                continue;
            }
            buffer.extend_from_slice(piece);
            let line = std::mem::take(&mut buffer);
            let line = line.strip_suffix(b"\r").unwrap_or(&line);
            if !line.iter().all(u8::is_ascii_whitespace) {
                take_line(line, shared, &in_flight, &out);
            }
        }
        if !rest.is_empty() {
            began.get_or_insert_with(Instant::now);
            if !discarding && buffer.len() + rest.len() > limits.max_line {
                discarding = true;
                buffer = Vec::new();
            }
            if !discarding {
                buffer.extend_from_slice(rest);
            }
        }
    };
    let abandoned: Vec<(String, AbortHandle)> = in_flight
        .lock()
        .map(|mut map| map.drain().collect())
        .unwrap_or_default();
    for (key, handle) in abandoned {
        handle.abort();
        if let End::Stop = end {
            let id: Value = serde_json::from_str(&key).unwrap_or(Value::Null);
            answer(
                &out,
                jsonrpc::failure(&id, &RpcError::new(rpc::METHOD_FAILED, quitting())),
            );
        }
    }
    if let End::Slow = end {
        let error = ApiError::new(
            "control.too-slow",
            "the connection",
            format!(
                "a message did not end within {} s",
                limits.partial_timeout.as_secs()
            ),
            "a whole line at once",
            "write each request as one line ending with \\n",
        );
        answer(
            &out,
            jsonrpc::failure(&Value::Null, &RpcError::new(rpc::INVALID_REQUEST, error)),
        );
    }
    drop(out);
    let _ = tokio::time::timeout(limits.quit_flush, writer).await;
}

/// Queues a line without waiting: a client that reads nothing fills the queue, and its connection is closed by
/// the writer's timeout.
fn answer(out: &mpsc::Sender<String>, line: String) {
    let _ = out.try_send(line);
}

async fn write_lines(
    mut writer: OwnedWriteHalf,
    mut lines: mpsc::Receiver<String>,
    timeout: Duration,
    broken: watch::Sender<bool>,
) {
    while let Some(mut line) = lines.recv().await {
        line.push('\n');
        match tokio::time::timeout(timeout, writer.write_all(line.as_bytes())).await {
            Ok(Ok(())) => {}
            _ => {
                let _ = broken.send(true);
                return;
            }
        }
    }
    let _ = writer.shutdown().await;
}

fn too_large(max: usize) -> RpcError {
    RpcError::new(
        rpc::INVALID_REQUEST,
        ApiError::new(
            "control.too-large",
            "the message",
            format!("the message is longer than {max} bytes and was skipped"),
            format!("a line of at most {max} bytes"),
            "send less in one request: the reference page names the limit of each method",
        ),
    )
}

pub fn quitting() -> ApiError {
    ApiError::new(
        "app.quitting",
        "the application",
        "WebCyclone quits; the request was not finished",
        "a running WebCyclone",
        "start WebCyclone again and repeat the request",
    )
}

fn take_line(line: &[u8], shared: &Arc<Shared>, in_flight: &InFlight, out: &mpsc::Sender<String>) {
    match jsonrpc::parse(line) {
        Incoming::Invalid { id, error } => answer(out, jsonrpc::failure(&id, &error)),
        Incoming::Batch => {
            let error = ApiError::new(
                "control.batch",
                "the message",
                "a batch of requests is not served",
                "one request a line",
                "send the requests one a line without waiting: they run at the same time",
            );
            answer(
                out,
                jsonrpc::failure(&Value::Null, &RpcError::new(rpc::INVALID_REQUEST, error)),
            );
        }
        Incoming::Notification { method, params } if method == jsonrpc::CANCEL => {
            let Some(id) = params.get("id") else { return };
            let handle = in_flight
                .lock()
                .ok()
                .and_then(|mut map| map.remove(&jsonrpc::key(id)));
            if let Some(handle) = handle {
                handle.abort();
                let error = ApiError::new(
                    "control.cancelled",
                    "the request",
                    "cancelled by the client",
                    "—",
                    "—",
                );
                answer(
                    out,
                    jsonrpc::failure(id, &RpcError::new(rpc::CANCELLED, error)),
                );
            }
        }
        // JSON-RPC answers no notification; a method of the table is never run without an id to answer to.
        Incoming::Notification { .. } => {}
        Incoming::Request { id, method, params } => {
            let key = jsonrpc::key(&id);
            let Ok(mut map) = in_flight.lock() else {
                return;
            };
            let refusal = match () {
                () if map.contains_key(&key) => Some((
                    "control.duplicate-id",
                    "a request with this id is in flight",
                )),
                () if map.len() >= shared.limits.max_in_flight => Some((
                    "control.too-many",
                    "too many requests of this connection are in flight",
                )),
                () => None,
            };
            if let Some((code, message)) = refusal {
                let error = ApiError::new(
                    code,
                    format!("request {key}"),
                    message,
                    format!(
                        "at most {} requests in flight, each with its own id",
                        shared.limits.max_in_flight
                    ),
                    "wait for answers before sending more",
                );
                answer(
                    out,
                    jsonrpc::failure(&id, &RpcError::new(rpc::INVALID_REQUEST, error)),
                );
                return;
            }
            let size = line.len();
            let task = tokio::spawn({
                let (shared, in_flight, out, key) =
                    (shared.clone(), in_flight.clone(), out.clone(), key.clone());
                async move {
                    let line = match dispatch(&shared, &method, params, size).await {
                        Ok(result) => jsonrpc::success(&id, result),
                        Err(error) => jsonrpc::failure(&id, &error),
                    };
                    // A place in the queue first, while the request still counts in flight: a client that reads
                    // nothing holds at most `max_in_flight` answers, not one a request it sends.
                    let Ok(place) = out.reserve().await else {
                        return;
                    };
                    // Who takes the request out of the map answers it: this task, a cancel or the end.
                    let mine = in_flight
                        .lock()
                        .map(|mut map| map.remove(&key).is_some())
                        .unwrap_or(false);
                    if mine {
                        place.send(line);
                    }
                }
            });
            // A runtime of one thread: the task does not run before it is in the map.
            map.insert(key, task.abort_handle());
        }
    }
}

/// The one way into a method, whatever face the request came through: the socket, `ctl` and both bridges of MCP
/// are clients of this socket.
async fn dispatch(
    shared: &Arc<Shared>,
    name: &str,
    params: Value,
    size: usize,
) -> Result<Value, RpcError> {
    let Some(method) = table::find(name) else {
        let error = ApiError::new(
            "control.unknown-method",
            format!("method {name}"),
            format!("there is no method {name}"),
            "a method of the reference page",
            "list the methods with `webcyclone ctl --help`",
        );
        return Err(RpcError::new(rpc::METHOD_NOT_FOUND, error));
    };
    if size > method.max_input {
        return Err(too_large(method.max_input));
    }
    policy::allow(method, shared.safe_mode)
        .map_err(|error| RpcError::new(rpc::METHOD_FAILED, error))?;
    let result = match method.runs {
        Runs::Here(run) => run(params),
        Runs::Main(run) => on_main(shared, method, Box::new(move |state| run(state, params))).await,
        Runs::Wait => wait(shared, params).await,
        Runs::Info => info(shared, params),
    };
    let value = result.map_err(|error| {
        let code = match error.code.as_str() {
            "control.invalid-params" => rpc::INVALID_PARAMS,
            _ => rpc::METHOD_FAILED,
        };
        RpcError::new(code, error)
    })?;
    let size = serde_json::to_string(&value).map_or(0, |text| text.len());
    if size > method.max_output {
        let error = ApiError::new(
            "control.answer-too-large",
            format!("method {}", method.name),
            format!(
                "the answer is {size} bytes, more than {}",
                method.max_output
            ),
            format!("an answer of at most {} bytes", method.max_output),
            "ask for less: a project, a page",
        );
        return Err(RpcError::new(rpc::METHOD_FAILED, error));
    }
    Ok(value)
}

const PENDING: u8 = 0;
const RUNNING: u8 = 1;
const ABANDONED: u8 = 2;

/// Abandons a job that has not started when the request goes away: cancelled, its connection closed, or the
/// application quitting.
struct Abandon(Arc<AtomicU8>);

impl Drop for Abandon {
    fn drop(&mut self) {
        let _ = self
            .0
            .compare_exchange(PENDING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst);
    }
}

type MainRun = Box<dyn FnOnce(&mut State) -> Result<Value, ApiError> + Send>;

async fn on_main(shared: &Arc<Shared>, method: &Method, run: MainRun) -> Result<Value, ApiError> {
    let (sender, mut answer) = oneshot::channel();
    let turn = Arc::new(AtomicU8::new(PENDING));
    let _abandon = Abandon(turn.clone());
    let job_turn = turn.clone();
    let job: MainJob = Box::new(move |state| {
        if job_turn
            .compare_exchange(PENDING, RUNNING, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let _ = sender.send(run(state));
        }
    });
    if shared.main.post(job).is_err() {
        return Err(quitting());
    }
    match tokio::time::timeout(method.timeout, &mut answer).await {
        Ok(Ok(result)) => result,
        // The job was dropped without running: the main thread is gone.
        Ok(Err(_)) => Err(quitting()),
        Err(_) => {
            match turn.compare_exchange(PENDING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => Err(ApiError::new(
                    "call.timeout",
                    format!("method {}", method.name),
                    format!(
                        "the main thread of WebCyclone did not take the call within {} s; it was not done",
                        method.timeout.as_secs()
                    ),
                    "an application that answers",
                    "repeat the request; if it times out again, WebCyclone hangs: look at its window",
                )),
                // It has started: it ends soon (the main thread does not wait, AR-4), and its answer is the answer.
                Err(_) => answer.await.unwrap_or_else(|_| Err(quitting())),
            }
        }
    }
}

fn project_closed(project: &str) -> ApiError {
    ApiError::new(
        "project.closed",
        format!("project {project}"),
        "the project was closed while the request ran",
        "an open project",
        "open the project again and repeat the request",
    )
}

fn info(shared: &Arc<Shared>, params: Value) -> Result<Value, ApiError> {
    let table::NoInput {} = table::parse("app.info", params)?;
    Ok(json!(table::AppInfo {
        pid: shared.pid,
        api_version: table::API_VERSION.to_owned(),
        safe_mode: shared.safe_mode,
        projects: shared.projects.borrow().clone(),
    }))
}

async fn wait(shared: &Arc<Shared>, params: Value) -> Result<Value, ApiError> {
    let input: table::WaitInput = table::parse("probe.wait", params)?;
    let ms = input.ms.min(60_000);
    let slept = async {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        Ok(json!({"waited_ms": ms}))
    };
    let mut stop = shared.stop.clone();
    let quit = async {
        let _ = stop.wait_for(|stopped| *stopped).await;
        Err(quitting())
    };
    let Some(project) = input.project else {
        return future::or(slept, quit).await;
    };
    let mut projects = shared.projects.clone();
    let gone = async {
        let _ = projects.wait_for(|open| !open.contains(&project)).await;
        Err(project_closed(&project))
    };
    future::or(slept, future::or(quit, gone)).await
}

/// A main thread for the tests and the headless application of the probe: a thread that runs the jobs in order.
pub struct ThreadHost {
    sender: Mutex<Option<std::sync::mpsc::Sender<MainJob>>>,
}

impl ThreadHost {
    /// Starts the thread with `state`; the handle gives the state back when [`ThreadHost::quit`] ends it.
    pub fn start(mut state: State) -> (Arc<Self>, thread::JoinHandle<State>) {
        let (sender, jobs) = std::sync::mpsc::channel::<MainJob>();
        let thread = thread::Builder::new()
            .name("main".to_owned())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    job(&mut state);
                }
                state
            })
            .expect("a thread");
        (
            Arc::new(Self {
                sender: Mutex::new(Some(sender)),
            }),
            thread,
        )
    }

    /// Takes no more jobs; the ones queued run, then the thread ends.
    pub fn quit(&self) {
        if let Ok(mut sender) = self.sender.lock() {
            sender.take();
        }
    }
}

impl MainThread for ThreadHost {
    fn post(&self, job: MainJob) -> Result<(), Gone> {
        let sender = self.sender.lock().map_err(|_| Gone)?;
        sender.as_ref().ok_or(Gone)?.send(job).map_err(|_| Gone)
    }
}
