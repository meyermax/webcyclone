//! The plugin with the core and the services of the tests: documents in memory, a server that the test
//! plays (`MemoryProcess`), downloads that the test offers, a clock that the test moves.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
};

use async_channel::Sender;
use serde_json::{Value, json};
use webcyclone_builtin_lsp as lsp;
use webcyclone_core::{
    Calls, Limits, Operations, Registry, Runtime as _, TrustLevel,
    api::{
        documents::{Document, Documents as _},
        errors::ApiError,
        status_bar::StatusLevel,
    },
    testing::{ManualRuntime, MemoryProcess, TestHost},
};

pub const MAIN: &str = "src/главная.ts";
pub const OTHER: &str = "src/other.tsx";
/// Cyrillic and an emoji before everything that is looked for: no two units of positions agree.
pub const MAIN_TEXT: &str = "const 👋 = '👩‍👩‍👧';\nlet user = { имя: 1 };\nuser.\n";
pub const OTHER_TEXT: &str = "// 🎉 праздник\r\nexport const x = <div/>;\n";
/// Where the downloaded package is in these tests.
pub const DOWNLOADED: &str = "/downloads/typescript";

pub fn platform() -> &'static str {
    lsp::platform().expect("TypeScript has a package for this platform")
}

/// The program of TypeScript 7 of the project, the way npm puts it there.
pub fn program_of_project() -> String {
    format!(
        "node_modules/@typescript/typescript-{}/lib/{}",
        platform(),
        lsp::EXECUTABLE
    )
}

pub fn program_downloaded() -> String {
    format!("{DOWNLOADED}/package/lib/{}", lsp::EXECUTABLE)
}

pub struct Client {
    pub host: TestHost,
    /// The operations of the process; the project's are of `/project` (UI-10).
    pub operations: Operations,
}

impl Client {
    /// A project with two files; nothing of TypeScript yet.
    pub fn new(runtime: &Arc<ManualRuntime>) -> Self {
        Self::with_limits(Limits::default(), runtime)
    }

    pub fn with_limits(limits: Limits, runtime: &Arc<ManualRuntime>) -> Self {
        let runtime = runtime.clone();
        let registry = Registry::new();
        let operations = Operations::new(runtime.clone());
        registry.set_operations(operations.of_project(std::path::Path::new("/project")));
        let calls = Calls::with_limits(registry, runtime.clone(), limits);
        let host = TestHost::with_calls(calls, runtime);
        host.documents.add_file(MAIN, MAIN_TEXT);
        host.documents.add_file(OTHER, OTHER_TEXT);
        host.documents.add_file("README.md", "user\n");
        let plugin = lsp::plugin(host.host());
        host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        Self { host, operations }
    }

    /// TypeScript of a version in `node_modules`, the way npm installs it.
    pub fn with_typescript(self, version: &str) -> Self {
        let package = format!("{{\"name\": \"typescript\", \"version\": \"{version}\"}}");
        let documents = &self.host.documents;
        documents.add_file("node_modules/typescript/package.json", &package);
        let native = format!("node_modules/@typescript/typescript-{}", platform());
        documents.add_file(&format!("{native}/package.json"), &package);
        documents.add_file(&program_of_project(), "");
        self.host.processes.add_program(&program_of_project());
        self
    }

    /// A trusted project with TypeScript 7.
    pub fn trusted(runtime: &Arc<ManualRuntime>) -> Self {
        let client = Self::new(runtime).with_typescript("7.0.2");
        client.host.trust.set(true);
        client
    }

    /// The package of the pinned version is at its address, with its checksum.
    pub fn offer_download(&self) {
        let url = lsp::package_url().unwrap();
        self.host
            .downloads
            .offer(&url, lsp::package_sha512().unwrap(), DOWNLOADED);
        self.host.processes.add_program(&program_downloaded());
    }

    /// Opens the main file of a trusted project; the server says hello.
    pub fn started(runtime: &Arc<ManualRuntime>) -> (Self, Server) {
        let client = Self::trusted(runtime);
        client.host.documents.open(MAIN);
        let server = client.hello(runtime);
        (client, server)
    }

    /// The last process; the client said `initialize`, and it answers.
    pub fn hello(&self, runtime: &Arc<ManualRuntime>) -> Server {
        runtime.run();
        let server = self.server();
        let initialize = server.take_request("initialize");
        server.answer(&initialize["id"], json!({
            "capabilities": {"textDocumentSync": {"openClose": true, "change": 2, "save": true}},
            "serverInfo": {"name": "typescript-go", "version": "7.0.2"},
        }));
        runtime.run();
        server
    }

    pub fn server(&self) -> Server {
        let started = self.host.processes.started();
        Server::new(started.into_iter().last().expect("a process"))
    }

    pub fn processes(&self) -> usize {
        self.host.processes.started().len()
    }

    pub fn document(&self, path: &str) -> Document {
        let open = self.host.documents.open_documents().into_iter();
        let document = open.into_iter().find(|document| document.path == path);
        document.expect("the document is open")
    }

    /// What a call made of it, which must have ended.
    pub fn result<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
        runtime: &Arc<ManualRuntime>,
    ) -> T {
        self.spawn(future, runtime).take(runtime)
    }

    /// A call that is polled while the test plays the server, as the editor polls it: a provider after
    /// the first one is asked only then.
    pub fn spawn<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
        runtime: &Arc<ManualRuntime>,
    ) -> Pending<T> {
        pending(future, runtime)
    }

    pub fn run(&self, command: &str, runtime: &Arc<ManualRuntime>) -> Result<(), ApiError> {
        let call = self.host.calls.run_command(command, Vec::new()).unwrap();
        self.result(call, runtime)
    }

    /// The item of the plugin in the status bar.
    pub fn status(&self) -> (String, StatusLevel) {
        let items = self.host.services.status_items.items("en").into_iter();
        let mut items = items.filter(|item| item.id == "lsp.status");
        let item = items.next().expect("the plugin shows its status");
        (item.text, item.level)
    }

    pub fn status_command(&self) -> Option<String> {
        let items = self.host.services.status_items.items("en").into_iter();
        let mut items = items.filter(|item| item.id == "lsp.status");
        items.next().and_then(|item| item.command)
    }

    /// The notifications that are shown: id and text.
    pub fn notifications(&self) -> Vec<(String, String)> {
        let shown = self.host.services.notifications.shown("en").into_iter();
        shown.map(|shown| (shown.id, shown.text)).collect()
    }

    pub fn stats(&self) -> (u64, Option<ApiError>) {
        let stats = self.host.registry.stats("lsp").unwrap();
        (stats.errors, stats.last_error)
    }
}

/// A call that runs; dropping it cancels it.
pub struct Pending<T> {
    result: Arc<Mutex<Option<T>>>,
    _kept: Sender<()>,
}

/// Runs it as a task until it ends or nobody waits for it.
pub fn pending<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
    runtime: &Arc<ManualRuntime>,
) -> Pending<T> {
    let result = Arc::new(Mutex::new(None));
    let sent = result.clone();
    let (kept, dropped) = async_channel::bounded::<()>(1);
    runtime.spawn(Box::pin(async move {
        let ended = async { Some(future.await) };
        let gone = async {
            let _ = dropped.recv().await;
            None
        };
        if let Some(ended) = futures_lite::future::or(ended, gone).await {
            *sent.lock().unwrap() = Some(ended);
        }
    }));
    runtime.run();
    Pending {
        result,
        _kept: kept,
    }
}

impl<T> Pending<T> {
    /// What it made of it, which must have ended.
    pub fn take(self, runtime: &Arc<ManualRuntime>) -> T {
        runtime.run();
        let result = self.result.lock().unwrap().take();
        result.expect("the call ended")
    }
}

/// The other side of the conversation.
pub struct Server {
    pub process: MemoryProcess,
    unread: RefCell<Vec<u8>>,
}

impl Server {
    pub fn new(process: MemoryProcess) -> Self {
        Self {
            process,
            unread: RefCell::default(),
        }
    }

    /// The messages the client wrote since the last time.
    pub fn heard(&self) -> Vec<Value> {
        let mut unread = self.unread.borrow_mut();
        unread.extend(self.process.read_input());
        let mut messages = Vec::new();
        while let Some(end) = find(&unread, b"\r\n\r\n") {
            let headers = std::str::from_utf8(&unread[..end]).unwrap();
            let length: usize = headers
                .strip_prefix("Content-Length: ")
                .expect("only Content-Length")
                .parse()
                .unwrap();
            let start = end + 4;
            if unread.len() < start + length {
                break;
            }
            let body = &unread[start..start + length];
            messages.push(serde_json::from_slice(body).expect("JSON"));
            unread.drain(..start + length);
        }
        messages
    }

    /// What the client said, short: the methods, and `answer <id>` for an answer.
    pub fn methods(&self) -> Vec<String> {
        self.heard().iter().map(describe).collect()
    }

    /// The next request or notification with this method; the others before it are dropped.
    pub fn take_request(&self, method: &str) -> Value {
        let heard = self.heard();
        let found = heard
            .into_iter()
            .find(|message| message["method"] == method);
        found.unwrap_or_else(|| panic!("the client did not send {method}"))
    }

    pub fn say(&self, message: Value) {
        let body = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        self.process.write(frame);
    }

    pub fn answer(&self, id: &Value, result: Value) {
        self.say(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.say(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn ask(&self, id: &str, method: &str, params: Value) {
        self.say(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }
}

pub fn describe(message: &Value) -> String {
    match message["method"].as_str() {
        Some(method) => method.to_owned(),
        None => format!("answer {}", message["id"]),
    }
}

fn find(bytes: &[u8], wanted: &[u8]) -> Option<usize> {
    bytes
        .windows(wanted.len())
        .position(|window| window == wanted)
}

/// The URI of a file of the project of the tests.
pub fn uri(path: &str) -> String {
    let mut uri = "file:///project/".to_owned();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}
