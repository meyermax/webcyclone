//! JSON-RPC 2.0 messages, one a line (the framing of the stdio transport of MCP 2026-07-28, which it recommends
//! for any stream: no `Content-Length`, a client in any language writes a line and reads a line).

use serde_json::{Value, json};

use crate::error::{ApiError, RpcError, rpc};

/// The notification that cancels a request of the same connection: `{"id": <its id>}`. `rpc.` is the prefix
/// JSON-RPC keeps for such extensions.
pub const CANCEL: &str = "rpc.cancel";

#[derive(Debug, PartialEq)]
pub enum Incoming {
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    /// An array: a batch. Not served: requests on one connection already run at the same time.
    Batch,
    /// Not a request: the error to answer, with the id if one could be read.
    Invalid {
        id: Value,
        error: RpcError,
    },
}

fn invalid(id: Value, code: i64, message: String, expected: &str) -> Incoming {
    Incoming::Invalid {
        id,
        error: RpcError::new(
            code,
            ApiError::new(
                "control.invalid-message",
                "the message",
                message,
                expected,
                "send one JSON-RPC 2.0 request a line: {\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"app.info\"}",
            ),
        ),
    }
}

/// Reads one line (without its `\n`).
pub fn parse(line: &[u8]) -> Incoming {
    let value: Value = match serde_json::from_slice(line) {
        Ok(value) => value,
        Err(error) => {
            return invalid(
                Value::Null,
                rpc::PARSE_ERROR,
                format!("not JSON: {error}"),
                "a JSON object",
            );
        }
    };
    let object = match value {
        Value::Object(object) => object,
        Value::Array(_) => return Incoming::Batch,
        _ => {
            return invalid(
                Value::Null,
                rpc::INVALID_REQUEST,
                "not an object".to_owned(),
                "a JSON object",
            );
        }
    };
    // An id that is not a string or an integer is no id to answer to.
    let id = match object.get("id") {
        None => None,
        Some(id @ Value::String(_)) => Some(id.clone()),
        Some(id @ Value::Number(number)) if number.is_i64() || number.is_u64() => Some(id.clone()),
        Some(_) => {
            return invalid(
                Value::Null,
                rpc::INVALID_REQUEST,
                "the id is not a string or an integer".to_owned(),
                "an id that is a string or an integer, never null",
            );
        }
    };
    let answer_to = id.clone().unwrap_or(Value::Null);
    if object.get("jsonrpc") != Some(&json!("2.0")) {
        return invalid(
            answer_to,
            rpc::INVALID_REQUEST,
            "no \"jsonrpc\": \"2.0\"".to_owned(),
            "\"jsonrpc\": \"2.0\"",
        );
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return invalid(
            answer_to,
            rpc::INVALID_REQUEST,
            "no method".to_owned(),
            "\"method\": \"<name>\"",
        );
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    match id {
        Some(id) => Incoming::Request {
            id,
            method: method.to_owned(),
            params,
        },
        None => Incoming::Notification {
            method: method.to_owned(),
            params,
        },
    }
}

pub fn success(id: &Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

pub fn failure(id: &Value, error: &RpcError) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": error.to_json()}).to_string()
}

pub fn request(id: u64, method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub fn notification(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

/// The key of an id in the maps of a connection: `1` and `"1"` are different ids.
pub fn key(id: &Value) -> String {
    id.to_string()
}
