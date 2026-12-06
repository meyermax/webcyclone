//! The error of the contract (AG-6, `errors.wit`: `api-error`) and how it rides in an error of JSON-RPC.
//!
//! JSON-RPC gives an error a number and a line; the four parts an agent acts on (code, place, what was expected,
//! how to fix it) go into `error.data`, whole, as the contract has them. The number says only who is to blame:
//! the message itself (-32700, -32600), the name of the method (-32601), the parameters (-32602), or the method
//! that ran (-32000…-32019: implementation-defined in JSON-RPC and in MCP 2026-07-28, "Error Codes").

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// `errors.wit`: `api-error`, without `source` (a place in the files of a plugin: never one for the API).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ApiError {
    /// `<area>.<reason>`, stable: `control.person-only`.
    pub code: String,
    /// Where: `method commands.execute, params.command`.
    pub place: String,
    /// What happened.
    pub message: String,
    /// What was expected instead.
    pub expected: String,
    /// How to fix it.
    pub fix: String,
}

impl ApiError {
    pub fn new(
        code: &str,
        place: impl Into<String>,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code: code.to_owned(),
            place: place.into(),
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
        }
    }

    /// The text a model reads in a failed tool of MCP: the four parts on their lines.
    pub fn to_text(&self) -> String {
        format!(
            "error {}\nplace: {}\nmessage: {}\nexpected: {}\nfix: {}",
            self.code, self.place, self.message, self.expected, self.fix
        )
    }
}

/// The numbers of JSON-RPC 2.0.
pub mod rpc {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    /// A method ran and refused or failed: the reason is the `ApiError` in `data`.
    pub const METHOD_FAILED: i64 = -32000;
    /// The request was cancelled by `rpc.cancel` (the number LSP uses for the same).
    pub const CANCELLED: i64 = -32800;
}

/// An error of JSON-RPC with an `ApiError` in `data`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub error: ApiError,
}

impl RpcError {
    pub fn new(code: i64, error: ApiError) -> Self {
        Self { code, error }
    }

    /// The `error` member of a response: the line is the message of the `ApiError`, so that a client that shows
    /// only the line of JSON-RPC still says what happened.
    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "message": format!("{}: {}", self.error.code, self.error.message),
            "data": self.error,
        })
    }

    /// Reads the `error` member of a response back.
    pub fn from_json(value: &Value) -> Option<Self> {
        let code = value.get("code")?.as_i64()?;
        let error = match value.get("data") {
            Some(data) => serde_json::from_value(data.clone()).ok()?,
            // An error of a server that does not speak AG-6 (not ours): the line is all there is.
            None => ApiError::new(
                "control.unknown-error",
                "the response",
                value.get("message").and_then(Value::as_str).unwrap_or(""),
                "an error with an ApiError in data",
                "report it",
            ),
        };
        Some(Self { code, error })
    }
}
