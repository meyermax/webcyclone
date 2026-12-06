//! U2: the MCP bridge on the standard streams, our own subset of MCP. Every method of the table is a tool, every
//! page of the documentation a resource; a call goes to the socket and its answer comes back.
//!
//! Both eras of MCP (specification 2026-07-28, "Versioning"): a legacy client opens with `initialize`
//! (2025-11-25 and older); a modern one sends each request with `_meta["io.modelcontextprotocol/protocolVersion"]`
//! and may probe with `server/discover`. Served: `initialize`, `ping`, `server/discover`, `tools/list`,
//! `tools/call`, `resources/list`, `resources/templates/list`, `resources/read`, `notifications/cancelled`.

use std::{
    collections::HashMap,
    io::{BufRead as _, Write as _},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

use serde_json::{Value, json};

use crate::{
    client::{self, Choice},
    error::{ApiError, RpcError, rpc},
    jsonrpc::{self, Incoming},
    table::{self, Kind},
};

/// The modern versions: per-request metadata, no handshake.
pub const MODERN: [&str; 1] = ["2026-07-28"];
/// The versions with `initialize`, newest first.
pub const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const DOCS: &str = "webcyclone://docs/";
/// `UnsupportedProtocolVersionError` of 2026-07-28.
const UNSUPPORTED_VERSION: i64 = -32022;

fn server_info() -> Value {
    json!({"name": "webcyclone", "version": table::API_VERSION})
}

const INSTRUCTIONS: &str = "Controls a running WebCyclone. Read the resource webcyclone://docs/index.md first. Errors \
                            say what was expected and how to fix it.";

/// What the bridge does with one line from the client.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// A line for the client.
    Reply(String),
    /// A request for the socket; its answer goes back to `id` as `wrap` says.
    Call {
        id: Value,
        method: String,
        params: Value,
        wrap: Wrap,
    },
    /// The client cancelled its request `id`.
    Cancel {
        id: Value,
    },
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wrap {
    Tool { modern: bool },
    Resource { uri: String, modern: bool },
}

#[derive(Default)]
pub struct Session {
    /// The version agreed by `initialize`; `None` until a legacy client opens.
    legacy: Option<String>,
    /// Shows the methods of the probe (`probe.*`) as tools: for the tests.
    pub probe_tools: bool,
}

fn error_line(id: &Value, code: i64, message: impl Into<String>, data: Option<Value>) -> String {
    let mut error = json!({"code": code, "message": message.into()});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

/// A result of a modern request carries `resultType` and the identity of the server (2026-07-28, "Statelessness").
fn complete(mut result: Value, modern: bool, cacheable: bool) -> Value {
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server_info()});
        if cacheable {
            result["ttlMs"] = json!(60_000);
            result["cacheScope"] = json!("private");
        }
    }
    result
}

/// The tools: one a method of the table. `probe_tools`: with the methods of the probe.
pub fn tool_definitions(probe_tools: bool) -> Vec<Value> {
    let shown = |method: &&table::Method| probe_tools || !method.probe_only;
    table::METHODS
        .iter()
        .filter(shown)
        .map(|method| {
            json!({
                "name": method.name,
                "title": method.summary,
                "description": format!("{} {}", method.summary, method.text),
                "inputSchema": (method.input)(),
                "outputSchema": (method.output)(),
                "annotations": {
                    "readOnlyHint": method.kind == Kind::Read,
                    "destructiveHint": false,
                    "openWorldHint": false,
                },
            })
        })
        .collect()
}

/// The resources: one a page of the documentation.
pub fn resource_definitions() -> Vec<Value> {
    table::doc_paths()
            .iter()
            .map(|path| json!({"uri": format!("{DOCS}{path}"), "name": path, "mimeType": "text/markdown"}))
            .collect()
}

/// The page a resource names.
pub fn doc_of(uri: &str) -> Option<&str> {
    uri.strip_prefix(DOCS)
}

/// What `initialize` and `server/discover` say besides the versions.
pub fn instructions() -> &'static str {
    INSTRUCTIONS
}

impl Session {
    pub fn step(&mut self, line: &[u8]) -> Step {
        let (id, method, params) = match jsonrpc::parse(line) {
            Incoming::Request { id, method, params } => (id, method, params),
            Incoming::Notification { method, params } => {
                return match method.as_str() {
                    "notifications/cancelled" => match params.get("requestId") {
                        Some(id) => Step::Cancel { id: id.clone() },
                        None => Step::Nothing,
                    },
                    _ => Step::Nothing,
                };
            }
            Incoming::Invalid { id, error } => {
                return Step::Reply(error_line(&id, error.code, error.error.message, None));
            }
            Incoming::Batch => {
                return Step::Reply(error_line(
                    &Value::Null,
                    rpc::INVALID_REQUEST,
                    "no batches",
                    None,
                ));
            }
        };
        let requested = params
            .pointer("/_meta")
            .and_then(|meta| meta.get(VERSION_KEY))
            .and_then(Value::as_str);
        match method.as_str() {
            "initialize" => {
                let asked = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let agreed = LEGACY
                    .iter()
                    .find(|version| **version == asked)
                    .unwrap_or(&LEGACY[0]);
                self.legacy = Some((*agreed).to_owned());
                let result = json!({
                    "protocolVersion": agreed,
                    "capabilities": {"tools": {}, "resources": {}},
                    "serverInfo": server_info(),
                    "instructions": INSTRUCTIONS,
                });
                return Step::Reply(jsonrpc::success(&id, result));
            }
            "ping" => return Step::Reply(jsonrpc::success(&id, json!({}))),
            _ => {}
        }
        let modern = match (requested, &self.legacy) {
            (Some(version), _) if MODERN.contains(&version) => true,
            (Some(version), None) => {
                let mut supported: Vec<&str> = MODERN.to_vec();
                supported.extend(LEGACY);
                let data = json!({"supported": supported, "requested": version});
                return Step::Reply(error_line(
                    &id,
                    UNSUPPORTED_VERSION,
                    "Unsupported protocol version",
                    Some(data),
                ));
            }
            (_, Some(_)) => false,
            (None, None) => {
                let message =
                    format!("request _meta is missing {VERSION_KEY}, and no initialize came first");
                return Step::Reply(error_line(&id, rpc::INVALID_PARAMS, message, None));
            }
        };
        let reply = |result: Value, cacheable: bool| {
            Step::Reply(jsonrpc::success(&id, complete(result, modern, cacheable)))
        };
        match method.as_str() {
            "server/discover" => {
                let mut supported: Vec<&str> = MODERN.to_vec();
                supported.extend(LEGACY);
                let result = json!({
                    "supportedVersions": supported,
                    "capabilities": {"tools": {}, "resources": {}},
                    "instructions": INSTRUCTIONS,
                });
                reply(result, true)
            }
            "tools/list" => reply(json!({"tools": tool_definitions(self.probe_tools)}), true),
            "resources/list" => reply(json!({"resources": resource_definitions()}), true),
            "resources/templates/list" => reply(json!({"resourceTemplates": []}), true),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let known =
                    table::find(name).is_some_and(|method| self.probe_tools || !method.probe_only);
                if !known {
                    return Step::Reply(error_line(
                        &id,
                        rpc::INVALID_PARAMS,
                        format!("Unknown tool: {name}"),
                        None,
                    ));
                }
                Step::Call {
                    id,
                    method: name.to_owned(),
                    params: params
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                    wrap: Wrap::Tool { modern },
                }
            }
            "resources/read" => {
                let uri = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                match uri.strip_prefix(DOCS) {
                    Some(path) => Step::Call {
                        id,
                        method: "docs.get".to_owned(),
                        params: json!({"path": path}),
                        wrap: Wrap::Resource { uri, modern },
                    },
                    None => Step::Reply(error_line(
                        &id,
                        rpc::INVALID_PARAMS,
                        "Resource not found",
                        Some(json!({"uri": uri})),
                    )),
                }
            }
            other => Step::Reply(error_line(
                &id,
                rpc::METHOD_NOT_FOUND,
                format!("Method not found: {other}"),
                None,
            )),
        }
    }
}

/// The answer of the socket as the client of MCP expects it. A method that refused or failed is a failed tool
/// (`isError`) with the four parts of AG-6 as text, so the model can act on them; an unknown tool is an error
/// of the protocol.
pub fn wrap(wrap: &Wrap, id: &Value, answer: Result<Value, RpcError>) -> String {
    match (wrap, answer) {
        (Wrap::Tool { modern }, Ok(value)) => {
            let result = json!({
                "content": [{"type": "text", "text": value.to_string()}],
                "structuredContent": value,
                "isError": false,
            });
            jsonrpc::success(id, complete(result, *modern, false))
        }
        (Wrap::Tool { .. }, Err(error)) if error.code == rpc::METHOD_NOT_FOUND => error_line(
            id,
            rpc::INVALID_PARAMS,
            format!("Unknown tool: {}", error.error.place),
            None,
        ),
        (Wrap::Tool { modern }, Err(error)) => {
            let result = json!({
                "content": [{"type": "text", "text": error.error.to_text()}],
                "isError": true,
            });
            jsonrpc::success(id, complete(result, *modern, false))
        }
        (Wrap::Resource { uri, modern }, Ok(value)) => {
            let text = value.get("text").cloned().unwrap_or_default();
            let result =
                json!({"contents": [{"uri": uri, "mimeType": "text/markdown", "text": text}]});
            jsonrpc::success(id, complete(result, *modern, true))
        }
        (Wrap::Resource { uri, .. }, Err(error)) => error_line(
            id,
            rpc::INVALID_PARAMS,
            "Resource not found",
            Some(json!({"uri": uri, "error": error.error})),
        ),
    }
}

struct Pending {
    id: Value,
    wrap: Wrap,
}

/// The connection to the socket of the bridge, made at the first call.
struct Link {
    writer: UnixStream,
    next: u64,
    pending: Arc<Mutex<HashMap<u64, Pending>>>,
}

type Out = Arc<Mutex<std::io::Stdout>>;

fn write_out(out: &Out, line: &str) {
    if let Ok(mut out) = out.lock() {
        let _ = out.write_all(line.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }
}

fn open_link(data_dir: &std::path::Path, choice: &Choice, out: &Out) -> Result<Link, ApiError> {
    let (_, client) = client::connect_chosen(data_dir, choice)?;
    let (writer, reader) = client.into_parts();
    let pending: Arc<Mutex<HashMap<u64, Pending>>> = Arc::default();
    let (answers, out) = (pending.clone(), out.clone());
    thread::spawn(move || {
        for line in reader.lines() {
            let Ok(line) = line else { break };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(socket_id) = value.get("id").and_then(Value::as_u64) else {
                continue;
            };
            // A request the client cancelled is not in the map any more: its answer is not passed on.
            let Some(pending) = answers
                .lock()
                .ok()
                .and_then(|mut map| map.remove(&socket_id))
            else {
                continue;
            };
            let answer = match value.get("result") {
                Some(result) => Ok(result.clone()),
                None => Err(value
                    .get("error")
                    .and_then(RpcError::from_json)
                    .unwrap_or_else(|| {
                        RpcError::new(rpc::INTERNAL_ERROR, crate::server::quitting())
                    })),
            };
            write_out(&out, &wrap(&pending.wrap, &pending.id, answer));
        }
        // The application quit: every request in flight fails.
        let left: Vec<Pending> = answers
            .lock()
            .map(|mut map| map.drain().map(|(_, p)| p).collect())
            .unwrap_or_default();
        for pending in left {
            let error = RpcError::new(rpc::METHOD_FAILED, crate::server::quitting());
            write_out(&out, &wrap(&pending.wrap, &pending.id, Err(error)));
        }
    });
    Ok(Link {
        writer,
        next: 1,
        pending,
    })
}

/// `ctl mcp`: reads the client on the standard input until it closes it.
pub fn run(data_dir: PathBuf, choice: Choice, probe_tools: bool) {
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));
    let mut session = Session {
        probe_tools,
        ..Session::default()
    };
    let mut link: Option<Link> = None;
    let trace = std::env::var_os("WEBCYCLONE_MCP_TRACE").map(PathBuf::from);
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if let Some(trace) = &trace
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(trace)
        {
            let _ = writeln!(file, "{line}");
        }
        match session.step(line.as_bytes()) {
            Step::Reply(text) => write_out(&out, &text),
            Step::Nothing => {}
            Step::Cancel { id } => {
                let Some(link) = &mut link else { continue };
                let found = link.pending.lock().ok().and_then(|mut map| {
                    let socket_id = map
                        .iter()
                        .find(|(_, pending)| pending.id == id)
                        .map(|(socket_id, _)| *socket_id)?;
                    map.remove(&socket_id).map(|_| socket_id)
                });
                if let Some(socket_id) = found {
                    let cancel = jsonrpc::notification(jsonrpc::CANCEL, &json!({"id": socket_id}));
                    let _ = writeln!(link.writer, "{cancel}");
                }
            }
            Step::Call {
                id,
                method,
                params,
                wrap: how,
            } => {
                // A link whose application quit is made again.
                let alive = link
                    .as_ref()
                    .is_some_and(|link| link.writer.peer_addr().is_ok());
                if !alive {
                    link = None;
                }
                if link.is_none() {
                    match open_link(&data_dir, &choice, &out) {
                        Ok(made) => link = Some(made),
                        Err(error) => {
                            write_out(
                                &out,
                                &wrap(&how, &id, Err(RpcError::new(rpc::METHOD_FAILED, error))),
                            );
                            continue;
                        }
                    }
                }
                let Some(link) = &mut link else { continue };
                let socket_id = link.next;
                link.next += 1;
                if let Ok(mut map) = link.pending.lock() {
                    map.insert(socket_id, Pending { id, wrap: how });
                }
                let _ = writeln!(
                    link.writer,
                    "{}",
                    jsonrpc::request(socket_id, &method, &params)
                );
            }
        }
    }
}
