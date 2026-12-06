//! The bridge of MCP: `webcyclone ctl [--pid N] [--project <root>] [--agent <name>] mcp`, a server of MCP on the
//! standard streams on `rmcp` (plan of stage 5, decision 1, М1 with У1; docs/decisions/0089, question 5; 0091,
//! decision 4; 0093). `rmcp` speaks the protocol of both eras: `initialize` (2025-11-25 and older) and the requests of
//! 2026-07-28 with `server/discover`.
//!
//! Every method of the table that answers in this build is a tool with its schemas and `readOnlyHint`. A call goes
//! to the socket of the chosen process with a connection of its own; cancelling it (`notifications/cancelled`, which
//! `rmcp` turns into the token of the request) shuts the connection, and the server drops what was in flight on it.
//! A method that refuses or fails is a result with `isError` and the text of its error (AG-6); a success is
//! `structuredContent` and the same JSON as text. The bridge checks nothing a method may do: the server does.
//!
//! The pages of the documentation for agents are resources (decision 4 of the plan; docs/decisions/0100):
//! `webcyclone://docs/<path>`, the same text as `docs.get` with that path, from this binary — the bridge answers them
//! itself, also while no WebCyclone runs. `resources/list` names the pages in the order of reading; `resources/read`
//! also gives the files of the plugins the pages show.

use std::{
    net::Shutdown,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt as _,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ListResourceTemplatesResult,
        ListResourcesResult, ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, ServerConfig,
    },
    service::RequestContext,
};
use serde_json::{Value, json};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    client,
    ctl::{self, Target},
    documentation,
    errors::class,
    handler::Face,
    table::{self, API_VERSION, Method},
    wire,
};

/// What `initialize` and `server/discover` say besides the versions.
pub const INSTRUCTIONS: &str = "Controls a running WebCyclone, an IDE for JavaScript and TypeScript. Call app.info \
                                first: it names the process, the versions and the open projects. Every error says \
                                its code, where it happened, what was expected and how to fix it.";

/// What every result says in MCP 2026-07-28 ("Statelessness": a result is `complete` or asks for input). A result
/// read from JSON without it has none, and `rmcp` does not add it; for a client of an older version `rmcp` takes it
/// out (found with the trace of a real client, docs/decisions/0093).
const RESULT_COMPLETE: &str = "complete";

/// How long a client may keep the list or a page of the documentation, in milliseconds (`ttlMs` of MCP 2026-07-28,
/// which every list and every read of a resource carries: `rmcp` puts 0 and `private` into a result without them and
/// takes them out for a client of an older version). The pages are this binary's: they change with it, not while it
/// runs.
const FRESH_MS: u64 = 60 * 60 * 1000;

/// Who may keep them (`cacheScope`): nothing in them is the person's.
const CACHE_SCOPE: &str = "public";

/// The tools: one for each method that answers in this build, in the order of the table.
pub fn tools() -> Vec<Value> {
    table::answering().map(tool).collect()
}

fn tool(method: &Method) -> Value {
    let annotations = match method.kind.is_read() {
        true => json!({"readOnlyHint": true, "openWorldHint": false}),
        false => json!({"readOnlyHint": false, "openWorldHint": false}),
    };
    json!({
        "name": method.name,
        "title": method.summary,
        "description": format!("{} {}", method.summary, method.text),
        "inputSchema": method.input_schema(),
        "outputSchema": method.output_schema(),
        "annotations": annotations,
    })
}

/// The resources: a page of the documentation each, in the order of reading.
pub fn resources() -> Vec<Value> {
    documentation::pages()
        .into_iter()
        .map(|page| {
            let size = documentation::file(&page.path).map_or(0, str::len);
            json!({
                "uri": documentation::uri(&page.path),
                "name": page.path,
                "title": page.title,
                "description": page.about,
                "mimeType": documentation::mime_type(&page.path),
                "size": size,
            })
        })
        .collect()
}

/// The result of `resources/read` of `uri`; `None`: the documentation has no such file.
pub fn resource(uri: &str) -> Option<Value> {
    let path = documentation::path_of(uri)?;
    let text = documentation::file(path)?;
    Some(json!({
        "resultType": RESULT_COMPLETE,
        "ttlMs": FRESH_MS,
        "cacheScope": CACHE_SCOPE,
        "contents": [{"uri": uri, "mimeType": documentation::mime_type(path), "text": text}],
    }))
}

/// The text a model reads in a failed tool: the parts of the error on their lines.
pub fn error_text(error: &ApiError) -> String {
    format!(
        "error {}\nplace: {}\nmessage: {}\nexpected: {}\nfix: {}",
        error.code, error.place, error.message, error.expected, error.fix
    )
}

/// The result of `tools/call` for an answer of the socket; `None`: a protocol error, the tool is unknown.
pub fn tool_result(answer: Result<Value, (i64, ApiError)>) -> Option<Value> {
    match answer {
        Ok(value) => Some(json!({
            "resultType": RESULT_COMPLETE,
            "content": [{"type": "text", "text": value.to_string()}],
            "structuredContent": value,
            "isError": false,
        })),
        Err((class::METHOD_NOT_FOUND, _)) => None,
        Err((_, error)) => Some(json!({
            "resultType": RESULT_COMPLETE,
            "content": [{"type": "text", "text": error_text(&error)}],
            "isError": true,
        })),
    }
}

struct Bridge {
    data_dir: PathBuf,
    target: Target,
}

fn internal(error: impl std::fmt::Display) -> McpError {
    McpError::internal_error(error.to_string(), None)
}

fn cancelled() -> (i64, ApiError) {
    let error = ErrorCode::ControlCancelled.error(
        "the request",
        "cancelled by the client; what had not started is not done",
        "—",
        "call it again if you still need it",
    );
    (class::CANCELLED, error)
}

impl Bridge {
    /// Calls the socket on a thread that may wait; the token of the request cancels it.
    async fn call(
        &self,
        method: &str,
        params: Value,
        context: &RequestContext<RoleServer>,
    ) -> Result<Value, (i64, ApiError)> {
        let given = context.client_info().map(|info| info.name);
        let caller = ctl::caller(Face::Mcp, self.target.agent.as_ref(), given.as_deref());
        let (data_dir, choice, method) = (
            self.data_dir.clone(),
            self.target.choice.clone(),
            method.to_owned(),
        );
        let (stream_tx, stream_rx) = std::sync::mpsc::channel();
        // rmcp may hand over a request whose cancel came with it: the token is cancelled before the call starts
        // (report of the probe of the channel). The thread looks at this after it has given its socket away, the
        // cancel sets it before it looks for the socket: one of the two always sees the other.
        let cancelled_flag = Arc::new(AtomicBool::new(context.ct.is_cancelled()));
        let seen = cancelled_flag.clone();
        let call = tokio::task::spawn_blocking(move || {
            if seen.load(Ordering::SeqCst) {
                return Err(cancelled());
            }
            let chosen = client::connect_chosen(&data_dir, &choice, &caller)
                .map_err(|error| (class::METHOD_FAILED, error))?;
            let mut client = chosen.client;
            if let Ok(stream) = client.stream() {
                let _ = stream_tx.send(stream);
            }
            if seen.load(Ordering::SeqCst) {
                return Err(cancelled());
            }
            let params = ctl::with_project(&method, params, chosen.project.as_deref());
            client.call(&method, wire::with_meta(params, &caller))
        });
        let answered = async {
            call.await.unwrap_or_else(|error| {
                let error = ErrorCode::ControlInternal.error(
                    "the bridge of MCP",
                    error.to_string(),
                    "an answer",
                    "report it: this is a mistake of WebCyclone; call again",
                );
                Err((class::METHOD_FAILED, error))
            })
        };
        let token = context.ct.clone();
        let gone = async move {
            token.cancelled().await;
            cancelled_flag.store(true, Ordering::SeqCst);
            if let Ok(stream) = stream_rx.try_recv() {
                let _ = stream.shutdown(Shutdown::Both);
            }
            Err(cancelled())
        };
        futures_lite::future::or(gone, answered).await
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        serde_json::from_value(json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {"name": "webcyclone", "version": API_VERSION},
            "instructions": INSTRUCTIONS,
        }))
        .expect("a valid configuration")
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let listed = json!({"resultType": RESULT_COMPLETE, "tools": tools()});
        serde_json::from_value(listed).map_err(internal)
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let listed = json!({"resultType": RESULT_COMPLETE, "ttlMs": FRESH_MS, "cacheScope": CACHE_SCOPE,
                            "resources": resources()});
        serde_json::from_value(listed).map_err(internal)
    }

    async fn list_resource_templates(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        // Every file is listed or linked by a page: no template.
        let listed = json!({"resultType": RESULT_COMPLETE, "ttlMs": FRESH_MS, "cacheScope": CACHE_SCOPE,
                            "resourceTemplates": []});
        serde_json::from_value(listed).map_err(internal)
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let uri = request.uri;
        let Some(result) = resource(&uri) else {
            // 2026-07-28: an unknown resource is -32602 (clients of older versions also take it).
            let path = uri.strip_prefix(documentation::URI_PREFIX).unwrap_or(&uri);
            let nearest: Vec<String> = documentation::nearest(path, 3)
                .into_iter()
                .map(documentation::uri)
                .collect();
            return Err(McpError::invalid_params(
                "Resource not found",
                Some(json!({"uri": uri, "nearest": nearest})),
            ));
        };
        let result: ReadResourceResult = serde_json::from_value(result).map_err(internal)?;
        Ok(result.into())
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.to_string();
        let unknown = || McpError::invalid_params(format!("Unknown tool: {name}"), None);
        // A name the table does not have cannot answer; the others are the server's to answer or refuse.
        if table::find(&name).is_none() {
            return Err(unknown());
        }
        let params = Value::Object(request.arguments.unwrap_or_default());
        let answer = self.call(&name, params, &context).await;
        let Some(result) = tool_result(answer) else {
            return Err(unknown());
        };
        let result: CallToolResult = serde_json::from_value(result).map_err(internal)?;
        Ok(result.into())
    }
}

/// Serves MCP on the standard streams until the input ends: the code of the exit.
pub fn serve(data_dir: PathBuf, target: Target) -> u8 {
    let bridge = Bridge { data_dir, target };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("webcyclone ctl mcp: {error}");
            return ctl::FAILED;
        }
    };
    let served = runtime.block_on(async {
        let service = bridge
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|error| error.to_string())?;
        service.waiting().await.map_err(|error| error.to_string())
    });
    match served {
        Ok(_) => ctl::OK,
        Err(error) => {
            // The standard output is the protocol's: what is wrong goes to the standard error.
            eprintln!("webcyclone ctl mcp: {error}");
            ctl::FAILED
        }
    }
}
