//! One language server process and the JSON-RPC conversation with it.
//!
//! ```text
//! callers (any thread)                 background tasks                 server
//! notify / request ──► outgoing queue ──► write_loop ───────────────────► stdin
//! request future  ◄── reply by id ◄────── read_loop  ◄──────────────────── stdout
//! ClientEvent     ◄── events channel ◄─── stderr_loop, run (exit watcher)  stderr
//! ```
//!
//! AR-4: nothing here blocks the caller. `notify` and `request` only lock a
//! mutex for a few instructions and push into an unbounded queue; encoding,
//! decoding and all pipe I/O happen in the tasks. A request is a future that
//! ends with a result, an error, or a timeout, so a stopped or dead server
//! can delay nothing but its own answers.
//!
//! The client does not depend on GPUI: tasks are started through a
//! [`Spawner`], which is GPUI's background executor in the application and
//! plain threads in the tests.

use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    process::Stdio,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use async_io::Timer;
use async_process::{ChildStderr, ChildStdin, ChildStdout, Command};
use futures_lite::{
    AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, future, io::BufReader,
};
use lsp_types::{notification::Notification, request::Request};
use serde::Serialize;
use serde_json::Value;

use super::{
    framing::{FrameDecoder, encode_frame},
    rpc::{
        Incoming, PendingRequests, RequestError, answer_server_request, notification_message,
        parse_message, request_message,
    },
    uri::path_to_uri,
};

/// How long the reader waits for the process to exit after its stdout closed.
const EXIT_GRACE: Duration = Duration::from_secs(1);
/// stderr lines forwarded to the log per server run; the rest is only drained.
const MAX_STDERR_LINES: usize = 200;
const MAX_LOG_LINE_CHARS: usize = 400;

pub type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Starts a background task. The client hands it every loop it needs.
pub type Spawner = Arc<dyn Fn(BoxFuture) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub command: ServerCommand,
    /// Project root: the server's working directory and workspace folder.
    pub root: PathBuf,
    pub initialize_timeout: Duration,
    pub request_timeout: Duration,
    /// Used twice during shutdown: for the `shutdown` answer and for the exit.
    pub shutdown_timeout: Duration,
    /// More unwritten messages than this means the server stopped reading.
    pub max_queued_messages: usize,
}

impl ClientConfig {
    pub fn new(command: ServerCommand, root: PathBuf) -> Self {
        Self {
            command,
            root,
            initialize_timeout: Duration::from_secs(15),
            request_timeout: Duration::from_secs(5),
            shutdown_timeout: Duration::from_secs(2),
            max_queued_messages: 20_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerState {
    /// The process is being started or `initialize` is in flight.
    Starting,
    Running,
    /// A request timed out and the server has been silent since.
    NotResponding,
    /// `shutdown` was requested by us.
    Stopping,
    /// Exited after our `shutdown`. The exit code is not judged:
    /// `tsc --lsp` exits with 1 in that case.
    Stopped,
    /// Could not start, crashed, or broke the protocol.
    Failed {
        reason: String,
        restartable: bool,
    },
}

impl ServerState {
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Stopped | Self::Failed { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientEvent {
    State(ServerState),
    /// One line for the Log panel.
    Log(String),
}

/// A message that is encoded only when the writer gets to it, off the caller's thread.
type Encode = Box<dyn FnOnce() -> serde_json::Result<Vec<u8>> + Send>;

enum Outgoing {
    Message(Encode),
    /// `initialize` is done: the writer may start sending the queue.
    Ready,
    /// Close the server's stdin and stop writing.
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    /// The handshake and answers to the server's own requests.
    Urgent,
    /// Everything else; held back until the handshake is done.
    Queue,
}

struct Shared {
    state: ServerState,
    pending: PendingRequests,
    shutdown_requested: bool,
    pid: Option<u32>,
    capabilities: Option<Arc<lsp_types::ServerCapabilities>>,
}

struct Inner {
    config: ClientConfig,
    shared: Mutex<Shared>,
    /// Set once the connection is unusable: later messages are dropped.
    dead: AtomicBool,
    urgent: Sender<Outgoing>,
    queue: Sender<Outgoing>,
    events: Sender<ClientEvent>,
    kill: Sender<()>,
    /// Closed (never sent to) when the process has exited or failed to start.
    exited: (Sender<()>, Receiver<()>),
}

/// Handle to a running (or failed) server. Cheap to clone.
#[derive(Clone)]
pub struct LspClient {
    inner: Arc<Inner>,
}

impl LspClient {
    /// Starts the server in the background and returns immediately.
    ///
    /// Messages sent before the handshake completes are queued and delivered
    /// after it. State changes and log lines arrive on the returned channel.
    pub fn start(config: ClientConfig, spawner: Spawner) -> (Self, Receiver<ClientEvent>) {
        let (urgent, urgent_rx) = async_channel::unbounded();
        let (queue, queue_rx) = async_channel::unbounded();
        let (events, events_rx) = async_channel::unbounded();
        let (kill, kill_rx) = async_channel::bounded(1);
        let inner = Arc::new(Inner {
            config,
            shared: Mutex::new(Shared {
                state: ServerState::Starting,
                pending: PendingRequests::default(),
                shutdown_requested: false,
                pid: None,
                capabilities: None,
            }),
            dead: AtomicBool::new(false),
            urgent,
            queue,
            events,
            kill,
            exited: async_channel::bounded(1),
        });
        spawner(Box::pin(run(
            inner.clone(),
            spawner.clone(),
            urgent_rx,
            queue_rx,
            kill_rx,
        )));
        (Self { inner }, events_rx)
    }

    pub fn state(&self) -> ServerState {
        self.inner.lock().state.clone()
    }

    /// Process id once the server has been spawned.
    #[cfg(test)]
    pub fn pid(&self) -> Option<u32> {
        self.inner.lock().pid
    }

    /// What the server announced in `initialize`, once it is running.
    pub fn capabilities(&self) -> Option<Arc<lsp_types::ServerCapabilities>> {
        self.inner.lock().capabilities.clone()
    }

    /// Requests waiting for an answer right now.
    #[cfg(test)]
    pub fn pending_requests(&self) -> usize {
        self.inner.lock().pending.len()
    }

    /// Sends a request. The message is queued by this call; the returned
    /// future only waits for the answer. Dropping the future before it
    /// finishes sends `$/cancelRequest`.
    pub fn request<R>(
        &self,
        params: R::Params,
    ) -> impl Future<Output = Result<R::Result, RequestError>> + Send + 'static + use<R>
    where
        R: Request,
        R::Params: Send + 'static,
        R::Result: Send + 'static,
    {
        self.request_with_timeout::<R>(params, self.inner.config.request_timeout)
    }

    pub fn request_with_timeout<R>(
        &self,
        params: R::Params,
        timeout: Duration,
    ) -> impl Future<Output = Result<R::Result, RequestError>> + Send + 'static + use<R>
    where
        R: Request,
        R::Params: Send + 'static,
        R::Result: Send + 'static,
    {
        let reply = self
            .inner
            .start_request(Lane::Queue, R::METHOD, params, timeout);
        async move {
            // Typed decoding happens wherever this future is polled: callers
            // poll it on a background executor.
            serde_json::from_value(reply.await?)
                .map_err(|error| RequestError::InvalidResponse(format!("{}: {error}", R::METHOD)))
        }
    }

    /// Queues a notification. Returns at once; never waits for the server.
    pub fn notify<N>(&self, params: N::Params)
    where
        N: Notification,
        N::Params: Send + 'static,
    {
        self.notify_lazy::<N, _>(move || params);
    }

    /// Like [`Self::notify`], but `build` runs in the writer task. For
    /// parameters that are expensive to produce, such as a whole document.
    pub fn notify_lazy<N, F>(&self, build: F)
    where
        N: Notification,
        F: FnOnce() -> N::Params + Send + 'static,
    {
        self.inner.enqueue(
            Lane::Queue,
            Outgoing::Message(Box::new(move || {
                let params = serde_json::to_value(build())?;
                serde_json::to_vec(&notification_message(N::METHOD, params))
            })),
        );
    }

    /// Polite stop: `shutdown`, `exit`, close stdin, wait, then kill.
    ///
    /// After this the state is [`ServerState::Stopped`] whatever the exit
    /// code was. Safe to call on a server that already exited.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        let inner = self.inner.clone();
        async move {
            let was_running = {
                let mut shared = inner.lock();
                shared.shutdown_requested = true;
                matches!(
                    shared.state,
                    ServerState::Running | ServerState::NotResponding
                )
            };
            inner.transition(ServerState::Stopping);
            if inner.has_exited() {
                return;
            }

            let timeout = inner.config.shutdown_timeout;
            if was_running {
                let answer = inner
                    .start_request(Lane::Queue, "shutdown", Value::Null, timeout)
                    .await;
                if let Err(error) = answer {
                    inner.log(format!("shutdown was not confirmed: {error}"));
                }
                inner.enqueue(
                    Lane::Queue,
                    Outgoing::Message(Box::new(|| {
                        serde_json::to_vec(&notification_message("exit", Value::Null))
                    })),
                );
                inner.enqueue(Lane::Queue, Outgoing::Close);
                if inner.wait_for_exit(timeout).await {
                    return;
                }
                inner.log("server did not exit after `exit`; killing it".into());
            }
            // Never initialized, or ignored `exit`.
            inner.request_kill();
            inner.wait_for_exit(timeout).await;
        }
    }

    /// Kills the process without the shutdown handshake.
    #[cfg(test)]
    pub fn kill(&self) {
        self.inner.request_kill();
    }

    /// Waits until the process is gone, up to `timeout`. Returns whether it is.
    #[cfg(test)]
    pub fn wait_for_exit(
        &self,
        timeout: Duration,
    ) -> impl Future<Output = bool> + Send + 'static + use<> {
        let inner = self.inner.clone();
        async move { inner.wait_for_exit(timeout).await }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        // A panic while holding the lock must not take the UI down with it.
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, event: ClientEvent) {
        // Unbounded channel: fails only when nobody listens any more.
        let _ = self.events.try_send(event);
    }

    fn log(&self, line: String) {
        self.emit(ClientEvent::Log(truncate(line)));
    }

    /// Moves to `next` unless a terminal state was reached already.
    fn transition(&self, next: ServerState) -> bool {
        {
            let mut shared = self.lock();
            if shared.state.is_terminal() || shared.state == next {
                return false;
            }
            shared.state = next.clone();
        }
        self.emit(ClientEvent::State(next));
        true
    }

    /// The connection is unusable: fail everything and get rid of the process.
    fn fail(&self, reason: String, restartable: bool) {
        self.dead.store(true, Ordering::SeqCst);
        let failed = self
            .lock()
            .pending
            .close(RequestError::ServerGone(reason.clone()));
        if self.transition(ServerState::Failed {
            reason: reason.clone(),
            restartable,
        }) && failed > 0
        {
            self.log(format!("{failed} pending request(s) failed: {reason}"));
        }
        self.request_kill();
    }

    fn request_kill(&self) {
        let _ = self.kill.try_send(());
    }

    fn has_exited(&self) -> bool {
        self.exited.0.is_closed()
    }

    async fn wait_for_exit(&self, timeout: Duration) -> bool {
        let exited = self.exited.1.clone();
        future::or(
            async {
                // Nothing is ever sent: `recv` ends when the channel is closed.
                let _ = exited.recv().await;
                true
            },
            async {
                Timer::after(timeout).await;
                false
            },
        )
        .await
    }

    fn enqueue(&self, lane: Lane, message: Outgoing) {
        if self.dead.load(Ordering::SeqCst) {
            return;
        }
        let sender = match lane {
            Lane::Urgent => &self.urgent,
            Lane::Queue => &self.queue,
        };
        if lane == Lane::Queue && sender.len() >= self.config.max_queued_messages {
            self.fail(
                format!(
                    "{} messages wait to be written: the server does not read its input",
                    sender.len()
                ),
                true,
            );
            return;
        }
        let _ = sender.try_send(message);
    }

    fn start_request<P>(
        self: &Arc<Self>,
        lane: Lane,
        method: &'static str,
        params: P,
        timeout: Duration,
    ) -> impl Future<Output = Result<Value, RequestError>> + Send + 'static + use<P>
    where
        P: Serialize + Send + 'static,
    {
        let deadline = Instant::now() + timeout;
        let registered = self.lock().pending.register().map(|(id, reply)| {
            // From here on, dropping the guard forgets the request and tells the server.
            let guard = PendingGuard {
                inner: self.clone(),
                id,
            };
            self.enqueue(
                lane,
                Outgoing::Message(Box::new(move || {
                    let params = serde_json::to_value(params)?;
                    serde_json::to_vec(&request_message(id, method, params))
                })),
            );
            (guard, reply)
        });

        let inner = self.clone();
        async move {
            let (guard, reply) = registered?;
            let answer = future::or(async { Some(reply.recv().await) }, async {
                Timer::at(deadline).await;
                None
            })
            .await;
            match answer {
                Some(Ok(result)) => result,
                // The sender was dropped without an answer: the table was torn down.
                Some(Err(_)) => Err(RequestError::ServerGone("connection closed".into())),
                None => {
                    drop(guard);
                    inner.on_timeout(method, timeout);
                    Err(RequestError::Timeout {
                        method: method.to_string(),
                        after: timeout,
                    })
                }
            }
        }
    }

    fn on_timeout(&self, method: &str, timeout: Duration) {
        let was_running = {
            let mut shared = self.lock();
            let was_running = shared.state == ServerState::Running;
            if was_running {
                shared.state = ServerState::NotResponding;
            }
            was_running
        };
        self.log(format!(
            "{method} got no answer in {} ms",
            timeout.as_millis()
        ));
        if was_running {
            self.emit(ClientEvent::State(ServerState::NotResponding));
        }
    }

    /// Anything arriving from the server proves it is alive.
    fn mark_responsive(&self) {
        let recovered = {
            let mut shared = self.lock();
            let recovered = shared.state == ServerState::NotResponding;
            if recovered {
                shared.state = ServerState::Running;
            }
            recovered
        };
        if recovered {
            self.emit(ClientEvent::State(ServerState::Running));
        }
    }

    /// Handles one message body from the server. An error means the stream
    /// cannot be trusted any more.
    fn handle_frame(&self, body: &[u8]) -> Result<(), String> {
        let message =
            parse_message(body).map_err(|error| format!("invalid JSON-RPC message: {error}"))?;
        self.mark_responsive();
        match message {
            Incoming::Response {
                id: Some(id),
                result,
            } => {
                // An unknown id is a late answer to a request we gave up on.
                self.lock().pending.resolve(id, result);
            }
            Incoming::Response { id: None, result } => {
                if let Err(error) = result {
                    self.log(format!("server reported: {error}"));
                }
            }
            Incoming::Request { id, method, params } => {
                let answer = answer_server_request(id, &method, &params);
                if answer.get("error").is_some() {
                    self.log(format!("unsupported server request `{method}` refused"));
                }
                self.enqueue(
                    Lane::Urgent,
                    Outgoing::Message(Box::new(move || serde_json::to_vec(&answer))),
                );
            }
            Incoming::Notification { method, params } => {
                if matches!(method.as_str(), "window/logMessage" | "window/showMessage")
                    && let Some(line) = server_message(&params)
                {
                    self.log(line);
                }
            }
        }
        Ok(())
    }

    fn on_exit(&self, status: std::io::Result<std::process::ExitStatus>) {
        let description = match status {
            Ok(status) => status.to_string(),
            Err(error) => format!("waiting for the process failed: {error}"),
        };
        self.dead.store(true, Ordering::SeqCst);

        let (was_shutdown, failed) = {
            let mut shared = self.lock();
            let failed = shared.pending.close(RequestError::ServerGone(format!(
                "server process exited ({description})"
            )));
            (shared.shutdown_requested, failed)
        };

        let mut line = format!("server process exited ({description})");
        if failed > 0 {
            line.push_str(&format!("; {failed} pending request(s) failed"));
        }
        self.log(line);

        if was_shutdown {
            self.transition(ServerState::Stopped);
        } else {
            self.transition(ServerState::Failed {
                reason: format!("server exited unexpectedly ({description})"),
                restartable: true,
            });
        }
        // Let the writer go even if it is idle.
        let _ = self.urgent.try_send(Outgoing::Close);
        self.exited.0.close();
    }
}

/// Removes a request from the table when its future ends early, and tells
/// the server it may stop working on it.
struct PendingGuard {
    inner: Arc<Inner>,
    id: i64,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        // Already answered requests are gone from the table: nothing to cancel.
        if !self.inner.lock().pending.forget(self.id) {
            return;
        }
        let id = self.id;
        self.inner.enqueue(
            Lane::Queue,
            Outgoing::Message(Box::new(move || {
                serde_json::to_vec(&notification_message(
                    "$/cancelRequest",
                    serde_json::json!({ "id": id }),
                ))
            })),
        );
    }
}

/// Owns the process: starts it, starts the I/O tasks, waits for the exit.
async fn run(
    inner: Arc<Inner>,
    spawner: Spawner,
    urgent: Receiver<Outgoing>,
    queue: Receiver<Outgoing>,
    kill: Receiver<()>,
) {
    let command = &inner.config.command;
    inner.log(format!(
        "starting {} {}",
        command.program.display(),
        command.args.join(" ")
    ));

    // The process dies with the application even without a clean shutdown.
    let spawned = Command::new(&command.program)
        .args(&command.args)
        .current_dir(&inner.config.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            inner.fail(
                format!("cannot start {}: {error}", command.program.display()),
                false,
            );
            inner.exited.0.close();
            return;
        }
    };
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        inner.fail("server process has no stdio pipes".into(), false);
        let _ = child.kill();
        inner.exited.0.close();
        return;
    };
    inner.lock().pid = Some(child.id());
    inner.log(format!("server process started, pid {}", child.id()));

    spawner(Box::pin(write_loop(inner.clone(), stdin, urgent, queue)));
    spawner(Box::pin(read_loop(inner.clone(), stdout)));
    spawner(Box::pin(stderr_loop(inner.clone(), stderr)));
    spawner(Box::pin(handshake(inner.clone())));

    let exit = future::or(async { Some(child.status().await) }, async {
        let _ = kill.recv().await;
        None
    })
    .await;
    let status = match exit {
        Some(status) => status,
        None => {
            let _ = child.kill();
            child.status().await
        }
    };
    inner.on_exit(status);
}

async fn handshake(inner: Arc<Inner>) {
    let started = Instant::now();
    let params = initialize_params(&inner.config.root);
    let answer = inner
        .start_request(
            Lane::Urgent,
            lsp_types::request::Initialize::METHOD,
            params,
            inner.config.initialize_timeout,
        )
        .await
        .and_then(|value| {
            serde_json::from_value::<lsp_types::InitializeResult>(value)
                .map_err(|error| RequestError::InvalidResponse(format!("initialize: {error}")))
        });

    match answer {
        Ok(result) => {
            let server = result
                .server_info
                .map(|info| format!("{} {}", info.name, info.version.unwrap_or_default()))
                .unwrap_or_else(|| "server".into());
            inner.lock().capabilities = Some(Arc::new(result.capabilities));
            inner.enqueue(
                Lane::Urgent,
                Outgoing::Message(Box::new(|| {
                    serde_json::to_vec(&notification_message(
                        lsp_types::notification::Initialized::METHOD,
                        serde_json::json!({}),
                    ))
                })),
            );
            inner.enqueue(Lane::Urgent, Outgoing::Ready);
            if inner.transition(ServerState::Running) {
                inner.log(format!(
                    "{} initialized in {} ms",
                    server.trim(),
                    started.elapsed().as_millis()
                ));
            }
        }
        Err(error) => inner.fail(format!("initialize failed: {error}"), true),
    }
}

async fn write_loop(
    inner: Arc<Inner>,
    mut stdin: ChildStdin,
    urgent: Receiver<Outgoing>,
    queue: Receiver<Outgoing>,
) {
    let mut ready = false;
    loop {
        let next = if ready {
            // `or` prefers its first future: urgent messages overtake the queue.
            future::or(urgent.recv(), queue.recv()).await
        } else {
            urgent.recv().await
        };
        let encode = match next {
            Ok(Outgoing::Message(encode)) => encode,
            Ok(Outgoing::Ready) => {
                ready = true;
                continue;
            }
            Ok(Outgoing::Close) | Err(_) => break,
        };
        let body = match encode() {
            Ok(body) => body,
            Err(error) => {
                inner.log(format!("cannot encode a message: {error}"));
                continue;
            }
        };
        let written = async {
            stdin.write_all(&encode_frame(&body)).await?;
            stdin.flush().await
        }
        .await;
        if let Err(error) = written {
            if !inner.has_exited() {
                inner.log(format!("writing to the server failed: {error}"));
            }
            break;
        }
    }
    // Dropping stdin closes the pipe: the server sees end of input.
}

async fn read_loop(inner: Arc<Inner>, mut stdout: ChildStdout) {
    let mut decoder = FrameDecoder::default();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match stdout.read(&mut chunk).await {
            Ok(0) => break,
            Ok(read) => decoder.push(&chunk[..read]),
            Err(error) => {
                inner.log(format!("reading from the server failed: {error}"));
                break;
            }
        }
        loop {
            let problem = match decoder.next_frame() {
                Ok(Some(body)) => inner.handle_frame(&body).err(),
                Ok(None) => break,
                Err(error) => Some(format!("broken frame: {error}")),
            };
            if let Some(problem) = problem {
                inner.fail(format!("protocol error: {problem}"), true);
                return;
            }
        }
    }
    // stdout is closed. A server that keeps running without it is useless.
    if !inner.wait_for_exit(EXIT_GRACE).await {
        inner.request_kill();
    }
}

async fn stderr_loop(inner: Arc<Inner>, stderr: ChildStderr) {
    // stderr must be drained even when nobody reads the log, or the server
    // blocks on a full pipe.
    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    let mut forwarded = 0;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if forwarded == MAX_STDERR_LINES {
            continue;
        }
        forwarded += 1;
        if forwarded == MAX_STDERR_LINES {
            inner.log("stderr: further output is not shown".into());
            continue;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end();
        if !text.is_empty() {
            inner.log(format!("stderr: {text}"));
        }
    }
}

/// A `window/logMessage` or `window/showMessage` worth a line in the Log
/// panel: errors and warnings only, first line only. `tsc --lsp` logs every
/// handled request and whole project dumps at the lower levels.
fn server_message(params: &Value) -> Option<String> {
    const WARNING: u64 = 2;
    let level = params.get("type").and_then(Value::as_u64)?;
    if level > WARNING {
        return None;
    }
    let text = params.get("message").and_then(Value::as_str)?;
    let first_line = text.lines().find(|line| !line.trim().is_empty())?;
    let kind = if level == WARNING { "warning" } else { "error" };
    Some(format!("server {kind}: {}", first_line.trim()))
}

fn truncate(line: String) -> String {
    match line.char_indices().nth(MAX_LOG_LINE_CHARS) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

/// What this client tells the server about itself.
fn initialize_params(root: &std::path::Path) -> lsp_types::InitializeParams {
    use lsp_types::{
        ClientCapabilities, ClientInfo, CompletionClientCapabilities, CompletionItemCapability,
        GeneralClientCapabilities, GotoCapability, InitializeParams, PositionEncodingKind,
        TextDocumentClientCapabilities, TextDocumentSyncClientCapabilities,
        WorkspaceClientCapabilities, WorkspaceFolder,
    };

    let root_uri = path_to_uri(root);
    let folder_name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into());

    InitializeParams {
        process_id: Some(std::process::id()),
        client_info: Some(ClientInfo {
            name: env!("CARGO_PKG_NAME").into(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        }),
        workspace_folders: root_uri.map(|uri| {
            vec![WorkspaceFolder {
                uri,
                name: folder_name,
            }]
        }),
        capabilities: ClientCapabilities {
            general: Some(GeneralClientCapabilities {
                // The only encoding every server must support. Columns are
                // converted at the client boundary (`position.rs`).
                position_encodings: Some(vec![PositionEncodingKind::UTF16]),
                ..Default::default()
            }),
            text_document: Some(TextDocumentClientCapabilities {
                synchronization: Some(TextDocumentSyncClientCapabilities {
                    dynamic_registration: Some(false),
                    will_save: Some(false),
                    will_save_wait_until: Some(false),
                    did_save: Some(false),
                }),
                completion: Some(CompletionClientCapabilities {
                    completion_item: Some(CompletionItemCapability {
                        // The editor inserts plain text: no snippet placeholders.
                        snippet_support: Some(false),
                        ..Default::default()
                    }),
                    context_support: Some(true),
                    ..Default::default()
                }),
                definition: Some(GotoCapability {
                    dynamic_registration: Some(false),
                    link_support: Some(true),
                }),
                ..Default::default()
            }),
            workspace: Some(WorkspaceClientCapabilities {
                configuration: Some(true),
                workspace_folders: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn rel_1_only_server_errors_and_warnings_reach_the_log() {
        assert_eq!(
            server_message(&json!({"type": 1, "message": "сбой 💥\nstack line"})),
            Some("server error: сбой 💥".into())
        );
        assert_eq!(
            server_message(&json!({"type": 2, "message": "\n  deprecated option  \n"})),
            Some("server warning: deprecated option".into())
        );
        // Info and log levels: `tsc --lsp` reports every request there.
        assert_eq!(
            server_message(&json!({"type": 3, "message": "handled method"})),
            None
        );
        assert_eq!(
            server_message(&json!({"type": 4, "message": "snapshot dump"})),
            None
        );
        // Malformed parameters are ignored, not trusted.
        assert_eq!(server_message(&json!({"message": "no level"})), None);
        assert_eq!(server_message(&json!({"type": 1})), None);
        assert_eq!(server_message(&json!({"type": 1, "message": "\n\n"})), None);
        assert_eq!(server_message(&json!(null)), None);
    }

    #[test]
    fn rel_1_log_lines_are_cut_at_a_character_boundary() {
        let long = "я".repeat(MAX_LOG_LINE_CHARS + 10);
        let cut = truncate(long);
        assert_eq!(cut.chars().count(), MAX_LOG_LINE_CHARS + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(truncate("short 👋".into()), "short 👋");
    }

    #[test]
    fn nav_2_initialize_announces_utf16_and_plain_text_completions() {
        let params =
            serde_json::to_value(initialize_params(std::path::Path::new("/work/мой проект")))
                .unwrap();
        assert_eq!(
            params["capabilities"]["general"]["positionEncodings"],
            json!(["utf-16"])
        );
        assert_eq!(
            params["capabilities"]["textDocument"]["completion"]["completionItem"]["snippetSupport"],
            json!(false)
        );
        assert_eq!(
            params["capabilities"]["textDocument"]["definition"]["linkSupport"],
            json!(true)
        );
        assert_eq!(
            params["capabilities"]["workspace"]["configuration"],
            json!(true)
        );
        assert_eq!(
            params["workspaceFolders"],
            json!([{
                "uri": "file:///work/%D0%BC%D0%BE%D0%B9%20%D0%BF%D1%80%D0%BE%D0%B5%D0%BA%D1%82",
                "name": "мой проект"
            }])
        );
    }
}
