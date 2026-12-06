//! U1: the MCP bridge on rmcp 3.12.1. `webcyclone-probe-rmcp ctl [--data-dir <dir>] [--pid <pid>] [--project
//! <root>] mcp`: the same tools, resources and socket as U2 (`webcyclone-probe ctl mcp`); rmcp speaks the
//! protocol — both eras, `initialize` and the requests of 2026-07-28 with `server/discover`.
//!
//! A call takes a connection of its own: cancelling it (`notifications/cancelled`, which rmcp turns into the
//! cancellation token of the request) shuts the connection, and the server drops what was in flight on it.

use std::{
    net::Shutdown,
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt as _,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ListResourcesResult,
        ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
        ReadResourceResult, ServerConfig,
    },
    service::RequestContext,
};
use serde_json::{Value, json};
use webcyclone_stage5_control_probe::{
    client::{self, Choice},
    error::{ApiError, RpcError, rpc},
    mcp, table,
};

struct Bridge {
    data_dir: PathBuf,
    choice: Choice,
    probe_tools: bool,
}

fn internal(error: impl std::fmt::Display) -> McpError {
    McpError::internal_error(error.to_string(), None)
}

impl Bridge {
    /// Calls the socket on a thread that may wait; the token of the request cancels it.
    async fn call(
        &self,
        method: &str,
        params: Value,
        context: &RequestContext<RoleServer>,
    ) -> Result<Value, RpcError> {
        let (data_dir, choice, method) = (
            self.data_dir.clone(),
            self.choice.clone(),
            method.to_owned(),
        );
        let (stream_tx, stream_rx) = std::sync::mpsc::channel();
        // rmcp may hand over a request whose cancel came with it: the token is cancelled before the call starts.
        // The thread looks at this after it has given its socket away, the cancel sets it before it looks for the
        // socket: one of the two always sees the other.
        let cancelled = Arc::new(AtomicBool::new(context.ct.is_cancelled()));
        let seen = cancelled.clone();
        let call = tokio::task::spawn_blocking(move || {
            let gone = || {
                RpcError::new(
                    rpc::CANCELLED,
                    ApiError::new(
                        "control.cancelled",
                        "the request",
                        "cancelled by the client",
                        "—",
                        "—",
                    ),
                )
            };
            if seen.load(Ordering::SeqCst) {
                return Err(gone());
            }
            let (_, mut client) = client::connect_chosen(&data_dir, &choice)
                .map_err(|error| RpcError::new(rpc::METHOD_FAILED, error))?;
            if let Ok(stream) = client.stream() {
                let _ = stream_tx.send(stream);
            }
            if seen.load(Ordering::SeqCst) {
                return Err(gone());
            }
            client.call(&method, params)
        });
        tokio::select! {
            answer = call => answer.unwrap_or_else(|error| Err(RpcError::new(rpc::INTERNAL_ERROR,
                ApiError::new("control.internal", "the bridge",
                    error.to_string(), "an answer", "report it")))),
            () = context.ct.cancelled() => {
                cancelled.store(true, Ordering::SeqCst);
                if let Ok(stream) = stream_rx.try_recv() {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                Err(RpcError::new(rpc::CANCELLED, ApiError::new(
                    "control.cancelled", "the request", "cancelled by the client", "—", "—")))
            }
        }
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        serde_json::from_value(json!({
            "protocolVersion": "2025-11-25",
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {"name": "webcyclone", "version": table::API_VERSION},
            "instructions": mcp::instructions(),
        }))
        .expect("a valid configuration")
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        serde_json::from_value(json!({"tools": mcp::tool_definitions(self.probe_tools)}))
            .map_err(internal)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let name = request.name.to_string();
        let known = table::find(&name).is_some_and(|method| self.probe_tools || !method.probe_only);
        if !known {
            return Err(McpError::invalid_params(
                format!("Unknown tool: {name}"),
                None,
            ));
        }
        let params = Value::Object(request.arguments.unwrap_or_default());
        let answer = self.call(&name, params, &context).await;
        let result = match answer {
            Ok(value) => json!({
                "content": [{"type": "text", "text": value.to_string()}],
                "structuredContent": value,
                "isError": false,
            }),
            Err(error) if error.code == rpc::METHOD_NOT_FOUND => {
                return Err(McpError::invalid_params(
                    format!("Unknown tool: {name}"),
                    None,
                ));
            }
            Err(error) => json!({
                "content": [{"type": "text", "text": error.error.to_text()}],
                "isError": true,
            }),
        };
        let result: CallToolResult = serde_json::from_value(result).map_err(internal)?;
        Ok(result.into())
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        serde_json::from_value(json!({"resources": mcp::resource_definitions()})).map_err(internal)
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let uri = request.uri;
        let Some(path) = mcp::doc_of(&uri) else {
            return Err(McpError::resource_not_found(
                "Resource not found",
                Some(json!({"uri": uri})),
            ));
        };
        match self.call("docs.get", json!({"path": path}), &context).await {
            Ok(value) => {
                let text = value.get("text").cloned().unwrap_or_default();
                let result =
                    json!({"contents": [{"uri": uri, "mimeType": "text/markdown", "text": text}]});
                let result: ReadResourceResult =
                    serde_json::from_value(result).map_err(internal)?;
                Ok(result.into())
            }
            Err(error) => Err(McpError::resource_not_found(
                "Resource not found",
                Some(json!({"uri": uri, "error": error.error})),
            )),
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut choice = Choice {
        cwd: std::env::current_dir().ok(),
        ..Choice::default()
    };
    let mut data_dir = std::env::var_os("WEBCYCLONE_CONFIG_DIR").map(PathBuf::from);
    let mut rest = args.as_slice();
    if rest.first().map(String::as_str) == Some("ctl") {
        rest = &rest[1..];
    }
    loop {
        match rest {
            [flag, value, tail @ ..] if flag == "--data-dir" => {
                (data_dir, rest) = (Some(PathBuf::from(value)), tail)
            }
            [flag, value, tail @ ..] if flag == "--project" => {
                (choice.project, rest) = (Some(PathBuf::from(value)), tail)
            }
            [flag, value, tail @ ..] if flag == "--pid" => {
                (choice.pid, rest) = (value.parse().ok(), tail)
            }
            _ => break,
        }
    }
    let (Some(data_dir), [mcp]) = (data_dir, rest) else {
        eprintln!(
            "usage: webcyclone-probe-rmcp ctl [--data-dir <dir>] [--pid <pid>] [--project <root>] mcp"
        );
        return ExitCode::from(2);
    };
    if mcp != "mcp" {
        eprintln!("usage: webcyclone-probe-rmcp ctl … mcp");
        return ExitCode::from(2);
    }
    let bridge = Bridge {
        data_dir,
        choice,
        probe_tools: std::env::var_os("WEBCYCLONE_PROBE_TOOLS").is_some(),
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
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
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
