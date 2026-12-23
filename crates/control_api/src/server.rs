//! The server of the socket: a thread of its own (`control-api`) with a runtime of tokio of one thread
//! (docs/decisions/0091, decision 3; 0093). While nothing happens it waits in `kevent` without a timeout: no timer
//! is armed but for a message that has begun to arrive and for an answer that is being written (lesson of
//! docs/decisions/0066). [`Running::wakeups`] counts how often the thread woke, for the test of the idle socket.
//!
//! Every request is read, checked and answered here, through the table of methods and [`crate::policy`]; nothing
//! else runs a method, so `ctl`, the bridge of MCP and a program of its own pass the same checks. A method that needs
//! the application posts a job to its main thread ([`MainThread`]) and waits for it without holding that thread.
//! A job that did not start before the time of its method ran out is never run: "timed out" means "not done", and so
//! do "cancelled" and "the connection closed" (an agent that repeats a request does not do it twice).
//!
//! Every limit is per connection or per process, so that no client — garbage, a slow one, a thousand connections, a
//! message of a gigabyte — makes the application grow, hang or fall (REL-1, AR-4).

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use futures_lite::future;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{UnixListener, UnixStream, unix::OwnedWriteHalf},
    runtime,
    sync::{mpsc, oneshot, watch},
    task::AbortHandle,
};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors,
    handler::{Answer, Call, Handlers, Input, Pending, Run, Snapshot},
    policy, project,
    socket::{self, Place},
    table::{Method, Scope},
    wire::{self, Incoming},
};

/// A job for the main thread: run with what the main thread owns (`gpui::App` in the application).
pub type Job<Cx> = Box<dyn FnOnce(&mut Cx) + Send>;

/// The main thread takes no more jobs: the application quits.
#[derive(Debug)]
pub struct Gone;

/// The main thread of the application, as the server sees it.
pub trait MainThread<Cx>: Send + Sync + 'static {
    /// Queues `job` of a call about `project`, as `app.info` lists its root: an application with a window for each
    /// project gives it to that window. [`Gone`] when the main thread takes no more jobs. Must not wait.
    fn post(&self, project: Option<&Path>, job: Job<Cx>) -> Result<(), Gone>;
}

/// The limits of the channel; the ones of each method are in its row of the table.
#[derive(Clone, Debug)]
pub struct Limits {
    /// The longest line; a longer message is skipped up to its end, not kept, and answered with an error.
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
    /// The bytes of the answers of the process that are made or wait for their clients to read them: a request whose
    /// method could answer more than what is left is refused before its answer is made (`control.too-many`). A
    /// request takes the limit of the answer of its method when it starts, and the size of its answer when that is
    /// made, until the answer is written to the socket (review A of stage 5, O5, docs/decisions/0102).
    pub max_answer_bytes: usize,
    /// The same for one connection; a connection may always have one request, whatever its method answers.
    pub max_connection_answer_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_line: crate::table::MIB,
            // An application started from Finder may open 256 files before it raises its limit; the owner chose
            // 16 (docs/decisions/0091, question 13).
            max_connections: 16,
            max_in_flight: 8,
            partial_timeout: Duration::from_secs(10),
            write_timeout: Duration::from_secs(10),
            // GPUI gives the handlers of quitting 200 ms in all; the server waits at most twice this.
            quit_flush: Duration::from_millis(100),
            // Four answers of the largest method (`documents.text`, 16 MiB) for the process, two for a connection.
            max_answer_bytes: 64 * crate::table::MIB,
            max_connection_answer_bytes: 32 * crate::table::MIB,
        }
    }
}

pub struct Options {
    pub data_dir: PathBuf,
    /// Where the socket goes when the data directory is too deep ([`socket::default_short_dir`]).
    pub short_dir: PathBuf,
    pub pid: u32,
    pub safe_mode: bool,
    pub limits: Limits,
    /// The user a peer must be: [`socket::own_uid`]. A test names another to see a real connection refused.
    pub own_uid: u32,
    /// The roots of the open projects at the start; then the main thread tells ([`Running::publish`]).
    pub projects: Vec<PathBuf>,
}

impl Options {
    pub fn new(data_dir: PathBuf, safe_mode: bool) -> Self {
        Self {
            data_dir,
            short_dir: socket::default_short_dir(),
            pid: std::process::id(),
            safe_mode,
            limits: Limits::default(),
            own_uid: socket::own_uid(),
            projects: Vec::new(),
        }
    }
}

struct Shared<Cx: 'static> {
    handlers: Arc<Handlers<Cx>>,
    main: Arc<dyn MainThread<Cx>>,
    safe_mode: bool,
    limits: Limits,
    own_uid: u32,
    connections: AtomicUsize,
    /// The bytes the answers of the process hold ([`Limits::max_answer_bytes`]).
    answer_bytes: Arc<AtomicUsize>,
    stop: watch::Receiver<bool>,
    /// The open projects, as the main thread last told: the snapshot methods answer from here without the main
    /// thread, so `ctl` picks a process while the application is busy.
    projects: watch::Receiver<Vec<PathBuf>>,
    /// Of them, the ones a person trusts, as the main thread last told.
    trusted: watch::Receiver<Vec<PathBuf>>,
}

/// The running server. Dropping it stops it, as [`Running::stop`] does.
pub struct Running {
    place: Place,
    stop: watch::Sender<bool>,
    projects: watch::Sender<Vec<PathBuf>>,
    trusted: watch::Sender<Vec<PathBuf>>,
    thread: Option<thread::JoinHandle<()>>,
    wakeups: Arc<AtomicU64>,
    answer_bytes: Arc<AtomicUsize>,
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

    /// What the main thread calls when the open projects change: the snapshot methods answer with them, and the
    /// requests of a project that is not open any more end with `project.closed`.
    pub fn publish(&self, projects: Vec<PathBuf>) {
        self.projects.send_if_modified(|open| {
            let changed = *open != projects;
            *open = projects;
            changed
        });
    }

    /// The bytes the answers of the process hold now: taken by the requests that run, and the answers that wait for
    /// their clients to read them ([`Limits::max_answer_bytes`]).
    pub fn answer_bytes(&self) -> usize {
        self.answer_bytes.load(Ordering::SeqCst)
    }

    /// What the main thread calls when a person trusts an open project or takes the trust back, or the open
    /// projects change: `app.info` says which of them are trusted.
    pub fn publish_trusted(&self, trusted: Vec<PathBuf>) {
        self.trusted.send_if_modified(|known| {
            let changed = *known != trusted;
            *known = trusted;
            changed
        });
    }

    /// How many times the thread of the server woke from waiting: for the test of the idle socket.
    pub fn wakeups(&self) -> u64 {
        self.wakeups.load(Ordering::SeqCst)
    }

    /// Stops taking connections, removes the socket, answers the requests in flight with `app.quitting`, writes
    /// what is left for at most [`Limits::quit_flush`], and ends the thread. Waits for that: not for the thread
    /// that draws (AR-4).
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
    ErrorCode::ControlSocketUnavailable.error(
        format!("socket {}", place.display()),
        format!("the control API is off: {error}"),
        "a socket this process can create",
        "check the data directory of WebCyclone, then start it again; the rest of WebCyclone works without the \
         control API",
    )
}

/// Starts the server of this process: the directory, the stale sockets of crashed processes, the socket, the
/// thread. Waits for the disk: not on the thread that draws (AR-4). The application works without it: an error here
/// is told to the person once, nothing else stops.
pub fn start<Cx: 'static>(
    options: Options,
    handlers: Arc<Handlers<Cx>>,
    main: Arc<dyn MainThread<Cx>>,
) -> Result<Running, ApiError> {
    socket::private_dir(&socket::control_dir(&options.data_dir))?;
    let place = socket::place(&options.data_dir, options.pid, &options.short_dir)?;
    if place.link.is_some() {
        socket::private_dir(&options.short_dir)?;
    }
    let stale_removed = socket::remove_stale(&options.data_dir);
    // A socket of this pid left by a crashed process of an earlier boot: nobody listens on it.
    if fs::symlink_metadata(&place.socket).is_ok() && !socket::is_alive(&place.socket) {
        let _ = fs::remove_file(&place.socket);
    }
    let wakeups = Arc::new(AtomicU64::new(0));
    let counted = wakeups.clone();
    let runtime = runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .on_thread_unpark(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        })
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
    let answer_bytes = Arc::new(AtomicUsize::new(0));
    let (trusted, trusted_seen) = watch::channel(Vec::new());
    let shared = Arc::new(Shared {
        handlers,
        main,
        safe_mode: options.safe_mode,
        limits: options.limits,
        own_uid: options.own_uid,
        connections: AtomicUsize::new(0),
        answer_bytes: answer_bytes.clone(),
        stop: stop_seen,
        projects: projects_seen,
        trusted: trusted_seen,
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
        projects,
        trusted,
        thread: Some(thread),
        wakeups,
        answer_bytes,
        stale_removed,
    })
}

enum Accepted {
    Stop,
    Connection(std::io::Result<UnixStream>),
}

async fn serve<Cx: 'static>(listener: UnixListener, shared: Arc<Shared<Cx>>) {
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
                let limit = shared.limits.max_connections;
                if shared.connections.load(Ordering::SeqCst) >= limit {
                    let error = ErrorCode::ControlTooManyConnections.error(
                        "the socket",
                        format!("{limit} connections are open"),
                        format!("at most {limit} connections at once"),
                        "close connections you do not use; one connection carries many requests at once",
                    );
                    tokio::spawn(refuse(stream, error));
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
async fn refuse(mut stream: UnixStream, error: ApiError) {
    let line = wire::failure(&Value::Null, &error) + "\n";
    let written = stream.write_all(line.as_bytes());
    let _ = tokio::time::timeout(Duration::from_secs(1), written).await;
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

async fn connection<Cx: 'static>(stream: UnixStream, shared: &Arc<Shared<Cx>>) {
    let admitted = match stream.peer_cred() {
        Ok(peer) => socket::admit(peer.uid(), peer.pid(), shared.own_uid),
        Err(error) => Err(ErrorCode::ControlForeignUser.error(
            "connection",
            format!("the user of the peer is not known: {error}"),
            "a process of the same user",
            "connect from a process of the user who runs WebCyclone",
        )),
    };
    if let Err(error) = admitted {
        refuse(stream, error).await;
        return;
    }
    let limits = &shared.limits;
    let (mut reader, writer) = stream.into_split();
    let (out, lines) = mpsc::channel::<Line>(limits.max_in_flight + 8);
    let connection_bytes = Arc::new(AtomicUsize::new(0));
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
                    let read = reader.read(&mut chunk);
                    match tokio::time::timeout_at(deadline.into(), read).await {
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
            Event::Read(Ok(0) | Err(_)) => break End::Gone,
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
                    wire::failure(&Value::Null, &too_large(limits.max_line)),
                );
                continue;
            }
            buffer.extend_from_slice(piece);
            let line = std::mem::take(&mut buffer);
            let line = line.strip_suffix(b"\r").unwrap_or(&line);
            if !line.iter().all(u8::is_ascii_whitespace) {
                take_line(line, shared, &connection_bytes, &in_flight, &out);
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
            answer(&out, wire::failure(&id, &quitting()));
        }
    }
    if let End::Slow = end {
        let seconds = limits.partial_timeout.as_secs_f64();
        let error = ErrorCode::ControlTooSlow.error(
            "the connection",
            format!("a message did not end within {seconds} s; the connection is closed"),
            "a whole line at once",
            "write each request as one line ending with \\n, then connect again",
        );
        answer(&out, wire::failure(&Value::Null, &error));
    }
    drop(out);
    let _ = tokio::time::timeout(limits.quit_flush, writer).await;
}

/// A line to write, with the bytes of the budget of answers it holds until it is written or dropped.
struct Line {
    text: String,
    _held: Option<Held>,
}

/// Bytes of the budget of answers of the process and of a connection ([`Limits::max_answer_bytes`]), given back when
/// dropped.
struct Held {
    process: Arc<AtomicUsize>,
    connection: Arc<AtomicUsize>,
    bytes: usize,
}

impl Held {
    /// Takes `bytes` if both budgets have them — a connection with nothing held may take any — or says how much is
    /// held.
    fn take(
        process: &Arc<AtomicUsize>,
        connection: &Arc<AtomicUsize>,
        bytes: usize,
        limits: &Limits,
    ) -> Result<Self, (usize, usize)> {
        let taken = process.try_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
            (held.saturating_add(bytes) <= limits.max_answer_bytes).then(|| held + bytes)
        });
        let held_by_process = match taken {
            Ok(_) => process.load(Ordering::SeqCst),
            Err(held) => return Err((held, connection.load(Ordering::SeqCst))),
        };
        let taken = connection.try_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
            (held == 0 || held.saturating_add(bytes) <= limits.max_connection_answer_bytes)
                .then(|| held + bytes)
        });
        if let Err(held) = taken {
            process.fetch_sub(bytes, Ordering::SeqCst);
            return Err((held_by_process.saturating_sub(bytes), held));
        }
        Ok(Self {
            process: process.clone(),
            connection: connection.clone(),
            bytes,
        })
    }

    /// Holds `bytes` from now on, at most what it held: the answer is made and its size known.
    fn shrink(&mut self, bytes: usize) {
        let given_back = self.bytes.saturating_sub(bytes);
        self.process.fetch_sub(given_back, Ordering::SeqCst);
        self.connection.fetch_sub(given_back, Ordering::SeqCst);
        self.bytes -= given_back;
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.process.fetch_sub(self.bytes, Ordering::SeqCst);
        self.connection.fetch_sub(self.bytes, Ordering::SeqCst);
    }
}

/// The answers that wait for the clients to read them hold too much: a request is refused before its answer is made.
fn too_many_answer_bytes(
    method: &str,
    (process, connection): (usize, usize),
    limits: &Limits,
) -> ApiError {
    ErrorCode::ControlTooMany.error(
        format!("method {method}"),
        format!(
            "the answers being made or waiting for their clients to read them hold {process} bytes of the process \
             and {connection} of this connection; the answer of {method} may need more than is left"
        ),
        format!(
            "at most {} bytes of answers in the process and {} in one connection",
            limits.max_answer_bytes, limits.max_connection_answer_bytes
        ),
        "read the answers you asked for before you ask for more, and ask for less at once: a `path`, a `limit`",
    )
}

/// Queues a line without waiting: a client that reads nothing fills the queue, and its connection is closed by
/// the writer's timeout.
fn answer(out: &mpsc::Sender<Line>, text: String) {
    let _ = out.try_send(Line { text, _held: None });
}

async fn write_lines(
    mut writer: OwnedWriteHalf,
    mut lines: mpsc::Receiver<Line>,
    timeout: Duration,
    broken: watch::Sender<bool>,
) {
    while let Some(line) = lines.recv().await {
        let Line { mut text, _held } = line;
        text.push('\n');
        match tokio::time::timeout(timeout, writer.write_all(text.as_bytes())).await {
            Ok(Ok(())) => {}
            _ => {
                let _ = broken.send(true);
                return;
            }
        }
        // The bytes are given back when the line is written: `_held` drops here.
    }
    let _ = writer.shutdown().await;
}

fn too_large(max: usize) -> ApiError {
    ErrorCode::ControlTooLarge.error(
        "the message",
        format!("the message is longer than {max} bytes and was skipped without being read"),
        format!("a line of at most {max} bytes"),
        "send less in one request: the page methods.md (`docs.get`) names the limit of each method",
    )
}

/// The bytes of the parameters of a request as one line of JSON, without `_meta`: what the limit of a method measures.
/// The same parameters measure the same through every face — `ctl` and the bridge of MCP write the line themselves and
/// add `_meta` of their agent, an agent on the socket writes its own, spaces and all.
fn size_of(params: &Value) -> usize {
    struct Counted(usize);
    impl std::io::Write for Counted {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counted = Counted(0);
    match serde_json::to_writer(&mut counted, params) {
        Ok(()) => counted.0,
        Err(_) => usize::MAX,
    }
}

/// The parameters of a request are more than the limit of its method.
fn too_large_for(method: &Method, size: usize) -> ApiError {
    let max = method.limits.input;
    ErrorCode::ControlTooLarge.error(
        format!("method {}, params", method.name),
        format!(
            "the parameters are {size} bytes, more than the {max} of {}",
            method.name
        ),
        format!("parameters of at most {max} bytes as one line of JSON, without `_meta`"),
        "send less in one request: the page methods.md (`docs.get`) names the limit of each method",
    )
}

/// WebCyclone quits: what is in flight ends with this, and nothing new starts.
pub fn quitting() -> ApiError {
    ErrorCode::AppQuitting.error(
        "the application",
        "WebCyclone quits; the request was not finished, and what had not started is not done",
        "a running WebCyclone",
        "wait for the person to start WebCyclone again, then repeat the request",
    )
}

fn cancelled() -> ApiError {
    ErrorCode::ControlCancelled.error(
        "the request",
        "cancelled by the client; what had not started is not done",
        "—",
        "call it again if you still need it",
    )
}

fn take_line<Cx: 'static>(
    line: &[u8],
    shared: &Arc<Shared<Cx>>,
    connection_bytes: &Arc<AtomicUsize>,
    in_flight: &InFlight,
    out: &mpsc::Sender<Line>,
) {
    match wire::parse(line) {
        Incoming::Invalid { id, class, error } => answer(out, wire::failure_of(&id, class, &error)),
        Incoming::Batch => {
            let error = ErrorCode::ControlBatch.error(
                "the message",
                "a batch of requests is not taken",
                "one request a line",
                "send the requests one a line without waiting: they run at the same time anyway",
            );
            answer(out, wire::failure(&Value::Null, &error));
        }
        Incoming::Notification { method, params } if method == wire::CANCEL => {
            let Some(id) = params.get("id") else { return };
            let handle = in_flight
                .lock()
                .ok()
                .and_then(|mut map| map.remove(&wire::key(id)));
            if let Some(handle) = handle {
                handle.abort();
                answer(out, wire::failure(id, &cancelled()));
            }
        }
        // JSON-RPC answers no notification; a method of the table never runs without an id to answer to.
        Incoming::Notification { .. } => {}
        Incoming::Request { id, method, params } => {
            let key = wire::key(&id);
            let Ok(mut map) = in_flight.lock() else {
                return;
            };
            let most = shared.limits.max_in_flight;
            let refusal = if map.contains_key(&key) {
                Some((
                    ErrorCode::ControlDuplicateId,
                    "a request with this id is in flight",
                ))
            } else if map.len() >= most {
                Some((
                    ErrorCode::ControlTooMany,
                    "too many requests of this connection are in flight",
                ))
            } else {
                None
            };
            if let Some((code, message)) = refusal {
                let error = code.error(
                    format!("request {key}"),
                    message,
                    format!("at most {most} requests in flight, each with its own id"),
                    "wait for answers before sending more",
                );
                answer(out, wire::failure(&id, &error));
                return;
            }
            // Before anything of the method runs: the most its answer may be, of the budget of answers. A method that
            // is not there answers an error of a few bytes.
            let most_bytes = shared
                .handlers
                .get(&method)
                .map_or(crate::table::KIB, |handler| handler.method.limits.output);
            let limits = &shared.limits;
            let mut held =
                match Held::take(&shared.answer_bytes, connection_bytes, most_bytes, limits) {
                    Ok(held) => held,
                    Err(held) => {
                        let error = too_many_answer_bytes(&method, held, limits);
                        answer(out, wire::failure(&id, &error));
                        return;
                    }
                };
            let task = tokio::spawn({
                let (shared, in_flight, out, key) =
                    (shared.clone(), in_flight.clone(), out.clone(), key.clone());
                async move {
                    let text = match dispatch(&shared, &method, params).await {
                        Ok(result) => wire::success(&id, result),
                        Err(error) => wire::failure(&id, &error),
                    };
                    held.shrink(text.len() + 1);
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
                        place.send(Line {
                            text,
                            _held: Some(held),
                        });
                    }
                }
            });
            // A runtime of one thread: the task does not run before it is in the map.
            map.insert(key, task.abort_handle());
        }
    }
}

/// The one way into a method, whatever face the request came through: the socket, `ctl` and the bridge of MCP are
/// clients of this socket.
async fn dispatch<Cx: 'static>(
    shared: &Arc<Shared<Cx>>,
    name: &str,
    mut params: Value,
) -> Result<Value, ApiError> {
    let handlers = &shared.handlers;
    let Some(handler) = handlers.get(name) else {
        let answering = handlers.methods().map(|method| method.name);
        return Err(errors::unknown_method_among(name, answering));
    };
    let method = handler.method;
    let caller = wire::take_meta(name, &mut params)?;
    let size = size_of(&params);
    if size > method.limits.input {
        return Err(too_large_for(method, size));
    }
    policy::allow(method, shared.safe_mode)?;
    let requested = method.take_project(&mut params)?;
    // The parameters first: what does not fit is said before which project.
    let input = (handler.read)(params)?;
    // What no agent runs or changes (AG-5): refused before anything else looks at it.
    policy::check_input(&input)?;
    let project = match method.scope {
        Scope::Project => {
            let open = shared.projects.borrow().clone();
            Some(project::resolve(requested.as_deref(), &open)?)
        }
        Scope::Application => None,
    };
    let deadline = Instant::now() + method.limits.time;
    let (call, cancel) = Call::new(caller.agent, caller.face, project.clone(), deadline);
    let work = async {
        match &handler.run {
            Run::Snapshot(run) => {
                let snapshot = Snapshot {
                    projects: shared.projects.borrow().clone(),
                    trusted: shared.trusted.borrow().clone(),
                    safe_mode: shared.safe_mode,
                };
                run(&snapshot, &call, input)
            }
            Run::Server(run) => run(&call, input),
            Run::Main(_) => on_main(shared, method, call.clone(), input).await,
            Run::Long(_) => long(shared, method, call.clone(), input).await,
        }
    };
    let answer = match project {
        Some(root) => {
            let mut projects = shared.projects.clone();
            let closed = async {
                let _ = projects.wait_for(|open| !open.contains(&root)).await;
                Err(project_closed(&root))
            };
            let answer = future::or(work, closed).await;
            // The window of the project went with the job: the application goes on, only the project is closed.
            let is_open = shared.projects.borrow().contains(&root);
            match answer {
                Err(error) if error.code == quitting().code && !is_open => {
                    Err(project_closed(&root))
                }
                answer => answer,
            }
        }
        None => work.await,
    };
    // Whatever ended the call, what has not started must not start.
    cancel.cancel();
    let value = answer?.into_value()?;
    // Counted, not written: no copy of a large answer only to measure it.
    let size = size_of(&value);
    let most = method.limits.output;
    if size > most {
        return Err(ErrorCode::ControlAnswerTooLarge.error(
            format!("method {}", method.name),
            format!("the answer is {size} bytes, more than {most}"),
            format!("an answer of at most {most} bytes"),
            "ask for less: a `limit`, a `path`, a `prefix`, a narrower filter",
        ));
    }
    Ok(value)
}

fn project_closed(root: &Path) -> ApiError {
    ErrorCode::ProjectClosed.error(
        format!("project {}", root.display()),
        "the project was closed while the request ran; what had not started is not done",
        "an open project",
        "call app.info for the open projects",
    )
}

fn not_taken(method: &Method) -> ApiError {
    let seconds = method.limits.time.as_secs_f64();
    ErrorCode::CallTimeout.error(
        format!("method {}", method.name),
        format!(
            "the main thread of WebCyclone did not take the call within {seconds} s; it was not done and will \
             not be"
        ),
        "an application that answers",
        "repeat the request; if it times out again, WebCyclone is busy or hangs: ask the person to look at it",
    )
}

fn not_finished(method: &Method) -> ApiError {
    let seconds = method.limits.time.as_secs_f64();
    ErrorCode::CallTimeout.error(
        format!("method {}", method.name),
        format!("the method did not answer within {seconds} s and was cancelled"),
        "an answer within the time of the method",
        "check with the methods that read what was done, then repeat the request if it is still needed",
    )
}

fn wrong_handler(method: &Method) -> ApiError {
    ErrorCode::ControlInternal.error(
        format!("method {}", method.name),
        "the handler of the method is not the one its row says",
        "a handler that runs where the table says",
        "report it: this is a mistake of WebCyclone",
    )
}

const PENDING: u8 = 0;
const RUNNING: u8 = 1;
const ABANDONED: u8 = 2;

/// Abandons a job that has not started when the request goes away: cancelled, its connection closed, its project
/// closed, its time out, or the application quitting.
struct Abandon(Arc<AtomicU8>);

impl Drop for Abandon {
    fn drop(&mut self) {
        let _ = self
            .0
            .compare_exchange(PENDING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// Posts `run` to the main thread and waits for what it sends back; a job the main thread did not take before the
/// deadline of the call is never run.
async fn on_main_thread<Cx: 'static, T: Send + 'static>(
    shared: &Arc<Shared<Cx>>,
    method: &Method,
    (project, deadline): (Option<&Path>, Instant),
    run: impl FnOnce(&mut Cx) -> T + Send + 'static,
) -> Result<T, ApiError> {
    let (sender, mut answer) = oneshot::channel();
    let turn = Arc::new(AtomicU8::new(PENDING));
    let _abandon = Abandon(turn.clone());
    let job_turn = turn.clone();
    let job: Job<Cx> = Box::new(move |cx| {
        let taken = job_turn.compare_exchange(PENDING, RUNNING, Ordering::SeqCst, Ordering::SeqCst);
        if taken.is_ok() {
            let _ = sender.send(run(cx));
        }
    });
    if shared.main.post(project, job).is_err() {
        return Err(quitting());
    }
    match tokio::time::timeout_at(deadline.into(), &mut answer).await {
        Ok(Ok(result)) => Ok(result),
        // The job was dropped without running: the main thread is gone.
        Ok(Err(_)) => Err(quitting()),
        Err(_) => {
            let abandoned =
                turn.compare_exchange(PENDING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst);
            match abandoned {
                Ok(_) => Err(not_taken(method)),
                // It has started: it ends soon (the main thread does not wait, AR-4), and its answer is the answer.
                Err(_) => answer.await.map_err(|_| quitting()),
            }
        }
    }
}

async fn on_main<Cx: 'static>(
    shared: &Arc<Shared<Cx>>,
    method: &'static Method,
    call: Call,
    input: Input,
) -> Result<Answer, ApiError> {
    let handlers = shared.handlers.clone();
    let project = call.project().map(Path::to_owned);
    let about = (project.as_deref(), call.deadline());
    let run = move |cx: &mut Cx| match handlers.get(method.name).map(|handler| &handler.run) {
        Some(Run::Main(run)) => run(cx, &call, input),
        _ => Err(wrong_handler(method)),
    };
    on_main_thread(shared, method, about, run).await?
}

async fn long<Cx: 'static>(
    shared: &Arc<Shared<Cx>>,
    method: &'static Method,
    call: Call,
    input: Input,
) -> Result<Answer, ApiError> {
    let handlers = shared.handlers.clone();
    let deadline = call.deadline();
    let project = call.project().map(Path::to_owned);
    let about = (project.as_deref(), deadline);
    let start = move |cx: &mut Cx| match handlers.get(method.name).map(|handler| &handler.run) {
        Some(Run::Long(run)) => run(cx, call, input),
        _ => Pending::ready(Err(wrong_handler(method))),
    };
    let pending = on_main_thread(shared, method, about, start).await?;
    // Started: the rest of its time. Dropping the work at the deadline cancels the call.
    match tokio::time::timeout_at(deadline.into(), pending).await {
        Ok(answer) => answer,
        Err(_) => Err(not_finished(method)),
    }
}

/// The main thread of a test or of a process without windows: a thread that runs the jobs in order.
pub struct ThreadMain<Cx: Send + 'static> {
    sender: Mutex<Option<std::sync::mpsc::Sender<Job<Cx>>>>,
}

impl<Cx: Send + 'static> ThreadMain<Cx> {
    /// Starts the thread with `cx`; the handle gives it back when [`ThreadMain::quit`] ends the thread.
    pub fn start(mut cx: Cx) -> (Arc<Self>, thread::JoinHandle<Cx>) {
        let (sender, jobs) = std::sync::mpsc::channel::<Job<Cx>>();
        let thread = thread::Builder::new()
            .name("main".to_owned())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    job(&mut cx);
                }
                cx
            })
            .expect("a thread");
        let main = Arc::new(Self {
            sender: Mutex::new(Some(sender)),
        });
        (main, thread)
    }

    /// Takes no more jobs; the ones queued run, then the thread ends.
    pub fn quit(&self) {
        if let Ok(mut sender) = self.sender.lock() {
            sender.take();
        }
    }
}

impl<Cx: Send + 'static> MainThread<Cx> for ThreadMain<Cx> {
    fn post(&self, _: Option<&Path>, job: Job<Cx>) -> Result<(), Gone> {
        let sender = self.sender.lock().map_err(|_| Gone)?;
        sender.as_ref().ok_or(Gone)?.send(job).map_err(|_| Gone)
    }
}

/// A main thread that takes nothing: a process that serves only what the thread of the server answers.
pub struct NoMain;

impl<Cx: 'static> MainThread<Cx> for NoMain {
    fn post(&self, _: Option<&Path>, _: Job<Cx>) -> Result<(), Gone> {
        Err(Gone)
    }
}
