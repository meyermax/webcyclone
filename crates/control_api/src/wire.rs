//! The messages of the socket: JSON-RPC 2.0, one message a line — the framing of the stdio transport of MCP, which
//! needs no `Content-Length`: a client in any language writes a line and reads a line (docs/decisions/0091,
//! decision 2). No batches. A notification gets no answer; the one notification the server takes is [`CANCEL`].
//!
//! Who calls is said in the parameters, as MCP says its metadata: `params._meta.agent` names the agent (one printable
//! line) and `params._meta.face` the way it came (`ctl`, `mcp`; a program of its own leaves it out). The server takes
//! `_meta` out before the input of the method is read (docs/decisions/0093).

use serde_json::{Map, Value, json};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors::{self, class},
    handler::{Agent, Face},
};

/// The notification that cancels a request of the same connection: `{"id": <its id>}`. `rpc.` is the prefix
/// JSON-RPC keeps for such extensions.
pub const CANCEL: &str = "rpc.cancel";
/// The member of the parameters that says who calls, as in MCP.
pub const META: &str = "_meta";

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
    /// An array: a batch. Not served: requests on one connection run at the same time anyway.
    Batch,
    /// Not a request: the error to answer, with the id if one could be read, and the class.
    Invalid {
        id: Value,
        class: i64,
        error: ApiError,
    },
}

fn invalid(id: Value, class: i64, message: String, expected: &str) -> Incoming {
    let error = ErrorCode::ControlInvalidMessage.error(
        "the message",
        message,
        expected,
        "send one JSON-RPC 2.0 request a line: {\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"app.info\"}; the \
         connection goes on",
    );
    Incoming::Invalid { id, class, error }
}

/// Reads one line, without its `\n`.
pub fn parse(line: &[u8]) -> Incoming {
    let value: Value = match serde_json::from_slice(line) {
        Ok(value) => value,
        Err(error) => {
            let message = format!("not JSON: {error}");
            return invalid(Value::Null, class::PARSE_ERROR, message, "a JSON object");
        }
    };
    let object = match value {
        Value::Object(object) => object,
        Value::Array(_) => return Incoming::Batch,
        _ => {
            let message = "not an object".to_owned();
            return invalid(
                Value::Null,
                class::INVALID_REQUEST,
                message,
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
                class::INVALID_REQUEST,
                "the id is not a string or an integer".to_owned(),
                "an id that is a string or an integer, never null",
            );
        }
    };
    let answer_to = id.clone().unwrap_or(Value::Null);
    if object.get("jsonrpc") != Some(&json!("2.0")) {
        let message = "no \"jsonrpc\": \"2.0\"".to_owned();
        return invalid(
            answer_to,
            class::INVALID_REQUEST,
            message,
            "\"jsonrpc\": \"2.0\"",
        );
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        let message = "no method".to_owned();
        return invalid(
            answer_to,
            class::INVALID_REQUEST,
            message,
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

/// An error answer: the class from the code of the error (`errors::class_of`).
pub fn failure(id: &Value, error: &ApiError) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": errors::to_rpc(error)}).to_string()
}

/// An error answer of a given class: -32700 for a line that is not JSON.
pub fn failure_of(id: &Value, class: i64, error: &ApiError) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": errors::to_rpc_of(class, error)}).to_string()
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

/// Who calls, as `_meta` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub agent: Agent,
    pub face: Face,
}

impl Face {
    /// The word of `_meta.face`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Socket => "socket",
            Self::Ctl => "ctl",
            Self::Mcp => "mcp",
        }
    }

    /// The name of an agent that gave none: the way it came.
    pub fn unnamed(self) -> Agent {
        Agent::new(self.word()).expect("a word is a name")
    }
}

/// Parameters with `_meta` added: what `ctl` and the bridge of MCP send.
pub fn with_meta(params: Value, caller: &Caller) -> Value {
    let mut object = match params {
        Value::Object(object) => object,
        Value::Null => Map::new(),
        // Not an object: the server refuses it as the parameters of any method.
        other => return other,
    };
    object.insert(
        META.to_owned(),
        json!({"agent": caller.agent.name(), "face": caller.face.word()}),
    );
    Value::Object(object)
}

/// Takes `_meta` out of the parameters of a request: who calls. Without it, an agent named after the way it came.
pub fn take_meta(method: &str, params: &mut Value) -> Result<Caller, ApiError> {
    let meta = match params.as_object_mut() {
        Some(object) => object.remove(META),
        None => None,
    };
    let meta = match meta {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(meta)) => meta,
        Some(other) => {
            let problem = format!("params.{META} is {other}, not an object");
            return Err(errors::invalid_params(method, problem));
        }
    };
    let face = match meta.get("face") {
        None | Some(Value::Null) => Face::Socket,
        Some(Value::String(word)) => match word.as_str() {
            "socket" => Face::Socket,
            "ctl" => Face::Ctl,
            "mcp" => Face::Mcp,
            other => {
                let problem =
                    format!("params.{META}.face is {other:?}, not one of socket, ctl, mcp");
                return Err(errors::invalid_params(method, problem));
            }
        },
        Some(other) => {
            let problem = format!("params.{META}.face is {other}, not a string");
            return Err(errors::invalid_params(method, problem));
        }
    };
    let agent = match meta.get("agent") {
        None | Some(Value::Null) => face.unnamed(),
        Some(Value::String(name)) => Agent::new(name)?,
        Some(other) => {
            let problem = format!("params.{META}.agent is {other}, not a string");
            return Err(errors::invalid_params(method, problem));
        }
    };
    Ok(Caller { agent, face })
}
