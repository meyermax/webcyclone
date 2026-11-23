//! JSON-RPC 2.0 messages and the table of requests waiting for an answer.
//!
//! No I/O here: the client's reader task parses bodies with
//! [`parse_message`] and routes responses through [`PendingRequests`].

use std::{collections::HashMap, fmt, time::Duration};

use serde_json::{Value, json};

/// JSON-RPC "method not found".
pub const METHOD_NOT_FOUND: i64 = -32601;

/// Why a request did not produce a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    /// The server did not answer in time. It may be busy or stopped.
    Timeout { method: String, after: Duration },
    /// The server process is gone or the connection is unusable.
    ServerGone(String),
    /// The server answered with a JSON-RPC error.
    Rpc { code: i64, message: String },
    /// The answer does not have the shape the protocol promises.
    InvalidResponse(String),
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout { method, after } => {
                write!(f, "{method} timed out after {} ms", after.as_millis())
            }
            Self::ServerGone(reason) => write!(f, "language server is not available: {reason}"),
            Self::Rpc { code, message } => write!(f, "server error {code}: {message}"),
            Self::InvalidResponse(reason) => write!(f, "invalid response: {reason}"),
        }
    }
}

impl std::error::Error for RequestError {}

/// One decoded message from the server.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// Answer to one of our requests. `id` is `None` when the server could
    /// not tell which request it answers (JSON-RPC allows `null` there).
    Response {
        id: Option<i64>,
        result: Result<Value, RequestError>,
    },
    /// The server asks the client; `id` is echoed back as is.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
}

/// Parses one message body. Anything that is not JSON-RPC is an error string
/// for the log; nothing here panics on server data.
pub fn parse_message(body: &[u8]) -> Result<Incoming, String> {
    let value: Value = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let Value::Object(mut message) = value else {
        return Err("message is not a JSON object".into());
    };

    let id = message.remove("id").filter(|id| !id.is_null());
    if let Some(method) = message.remove("method") {
        let Value::String(method) = method else {
            return Err("`method` is not a string".into());
        };
        let params = message.remove("params").unwrap_or(Value::Null);
        return Ok(match id {
            Some(id) => Incoming::Request { id, method, params },
            None => Incoming::Notification { method, params },
        });
    }

    let result = if let Some(error) = message.remove("error") {
        Err(RequestError::Rpc {
            code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        })
    } else if let Some(result) = message.remove("result") {
        Ok(result)
    } else {
        return Err("message has neither `method`, `result` nor `error`".into());
    };

    let id = match id {
        None => None,
        Some(id) => Some(
            id.as_i64()
                .ok_or_else(|| format!("response id {id} is not one of ours"))?,
        ),
    };
    Ok(Incoming::Response { id, result })
}

/// `params` is left out when it is `null`: `shutdown` and `exit` have none.
pub fn request_message(id: i64, method: &str, params: Value) -> Value {
    let mut message = json!({ "jsonrpc": "2.0", "id": id, "method": method });
    if !params.is_null() {
        message["params"] = params;
    }
    message
}

pub fn notification_message(method: &str, params: Value) -> Value {
    let mut message = json!({ "jsonrpc": "2.0", "method": method });
    if !params.is_null() {
        message["params"] = params;
    }
    message
}

pub fn response_message(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error_message(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// What the client answers to a request from the server.
///
/// `tsc --lsp` sends `workspace/configuration` and
/// `client/registerCapability`, servers on top of `tsserver` also send
/// `window/workDoneProgress/create`. A server waits for these answers, so an
/// unknown method gets an error instead of silence.
pub fn answer_server_request(id: Value, method: &str, params: &Value) -> Value {
    match method {
        "workspace/configuration" => {
            // One `null` per requested section: "no setting, use your default".
            let count = params
                .get("items")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            response_message(id, Value::Array(vec![Value::Null; count]))
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create" => response_message(id, Value::Null),
        _ => error_message(
            id,
            METHOD_NOT_FOUND,
            &format!("method `{method}` is not supported by this client"),
        ),
    }
}

type Reply = Result<Value, RequestError>;

/// Requests that were sent and wait for a response, by id.
///
/// Once [`PendingRequests::close`] is called (the server is gone), every
/// waiter gets the error and new registrations are refused with it.
pub struct PendingRequests {
    next_id: i64,
    waiting: HashMap<i64, async_channel::Sender<Reply>>,
    closed: Option<RequestError>,
}

impl Default for PendingRequests {
    fn default() -> Self {
        Self {
            next_id: 1,
            waiting: HashMap::new(),
            closed: None,
        }
    }
}

impl PendingRequests {
    /// Allocates an id and the channel its response will arrive on.
    pub fn register(&mut self) -> Result<(i64, async_channel::Receiver<Reply>), RequestError> {
        if let Some(error) = &self.closed {
            return Err(error.clone());
        }
        let id = self.next_id;
        self.next_id += 1;
        let (sender, receiver) = async_channel::bounded(1);
        self.waiting.insert(id, sender);
        Ok((id, receiver))
    }

    /// Delivers a response. Returns `false` for an id nobody waits for: a
    /// late answer to a request that timed out or was cancelled.
    pub fn resolve(&mut self, id: i64, reply: Reply) -> bool {
        match self.waiting.remove(&id) {
            Some(sender) => {
                // The waiter may be gone already; that is not an error.
                let _ = sender.try_send(reply);
                true
            }
            None => false,
        }
    }

    /// Forgets a request. Returns `true` if it was still waiting.
    pub fn forget(&mut self, id: i64) -> bool {
        self.waiting.remove(&id).is_some()
    }

    /// Fails every waiting request and all future ones with `error`.
    pub fn close(&mut self, error: RequestError) -> usize {
        let failed = self.waiting.len();
        for (_, sender) in self.waiting.drain() {
            let _ = sender.try_send(Err(error.clone()));
        }
        self.closed.get_or_insert(error);
        failed
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.waiting.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Incoming, String> {
        parse_message(text.as_bytes())
    }

    #[test]
    fn nav_2_messages_are_classified_by_shape() {
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","id":7,"result":{"items":[]}}"#),
            Ok(Incoming::Response {
                id: Some(7),
                result: Ok(json!({"items": []})),
            })
        );
        // `result: null` is a valid answer (shutdown, empty definition).
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","id":8,"result":null}"#),
            Ok(Incoming::Response {
                id: Some(8),
                result: Ok(Value::Null),
            })
        );
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","id":9,"error":{"code":-32603,"message":"сбой 💥"}}"#),
            Ok(Incoming::Response {
                id: Some(9),
                result: Err(RequestError::Rpc {
                    code: -32603,
                    message: "сбой 💥".into(),
                }),
            })
        );
        assert_eq!(
            parse(
                r#"{"jsonrpc":"2.0","id":"ts1","method":"workspace/configuration","params":{"items":[{}]}}"#
            ),
            Ok(Incoming::Request {
                id: json!("ts1"),
                method: "workspace/configuration".into(),
                params: json!({"items": [{}]}),
            })
        );
        assert_eq!(
            parse(
                r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"hi"}}"#
            ),
            Ok(Incoming::Notification {
                method: "window/logMessage".into(),
                params: json!({"type": 3, "message": "hi"}),
            })
        );
        // An error the server could not attribute to a request.
        assert_eq!(
            parse(r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"parse error"}}"#),
            Ok(Incoming::Response {
                id: None,
                result: Err(RequestError::Rpc {
                    code: -32700,
                    message: "parse error".into(),
                }),
            })
        );
    }

    #[test]
    fn nav_2_outgoing_messages_omit_null_params() {
        assert_eq!(
            request_message(3, "textDocument/definition", json!({"x": 1})),
            json!({"jsonrpc": "2.0", "id": 3, "method": "textDocument/definition", "params": {"x": 1}})
        );
        assert_eq!(
            request_message(4, "shutdown", Value::Null),
            json!({"jsonrpc": "2.0", "id": 4, "method": "shutdown"})
        );
        assert_eq!(
            notification_message("exit", Value::Null),
            json!({"jsonrpc": "2.0", "method": "exit"})
        );
        assert_eq!(
            notification_message("initialized", json!({})),
            json!({"jsonrpc": "2.0", "method": "initialized", "params": {}})
        );
    }

    #[test]
    fn rel_1_malformed_messages_are_errors_not_panics() {
        for body in [
            "",
            "not json",
            "[1,2,3]",
            "42",
            r#"{"jsonrpc":"2.0"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"{"jsonrpc":"2.0","method":17}"#,
            r#"{"jsonrpc":"2.0","id":"abc","result":1}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":"#,
        ] {
            assert!(parse(body).is_err(), "{body:?} must be rejected");
        }
    }

    #[test]
    fn nav_2_server_requests_get_the_answers_the_server_waits_for() {
        assert_eq!(
            answer_server_request(
                json!(1),
                "workspace/configuration",
                &json!({"items": [{"section": "typescript"}, {"section": "js/ts"}]}),
            ),
            json!({"jsonrpc": "2.0", "id": 1, "result": [null, null]})
        );
        for method in [
            "client/registerCapability",
            "client/unregisterCapability",
            "window/workDoneProgress/create",
        ] {
            assert_eq!(
                answer_server_request(json!("r1"), method, &json!({})),
                json!({"jsonrpc": "2.0", "id": "r1", "result": null}),
                "{method}"
            );
        }
    }

    #[test]
    fn nav_2_an_unknown_server_request_is_answered_with_method_not_found() {
        let answer = answer_server_request(json!(5), "workspace/applyEdit", &Value::Null);
        assert_eq!(answer["id"], json!(5));
        assert_eq!(answer["error"]["code"], json!(-32601));
        assert!(answer.get("result").is_none());
    }

    #[test]
    fn nav_2_responses_are_routed_to_the_request_with_the_same_id() {
        let mut pending = PendingRequests::default();
        let (first, first_reply) = pending.register().unwrap();
        let (second, second_reply) = pending.register().unwrap();
        let (third, third_reply) = pending.register().unwrap();
        assert_eq!((first, second, third), (1, 2, 3));

        // Answers arrive out of order.
        assert!(pending.resolve(third, Ok(json!("third"))));
        assert!(pending.resolve(first, Ok(json!("first"))));
        assert_eq!(first_reply.try_recv().unwrap(), Ok(json!("first")));
        assert_eq!(third_reply.try_recv().unwrap(), Ok(json!("third")));
        assert!(second_reply.try_recv().is_err(), "no answer for 2 yet");
        assert_eq!(pending.len(), 1);

        // Unknown and already answered ids are reported, not delivered twice.
        assert!(!pending.resolve(first, Ok(json!("again"))));
        assert!(!pending.resolve(99, Ok(Value::Null)));

        // A forgotten (timed out, cancelled) request ignores a late answer.
        assert!(pending.forget(second));
        assert!(!pending.resolve(second, Ok(json!("late"))));
        assert!(second_reply.try_recv().is_err());
    }

    #[test]
    fn rel_1_closing_fails_every_waiting_and_every_future_request() {
        let mut pending = PendingRequests::default();
        let (_, first_reply) = pending.register().unwrap();
        let (_, second_reply) = pending.register().unwrap();

        let gone = RequestError::ServerGone("exit status: 3".into());
        assert_eq!(pending.close(gone.clone()), 2);
        assert_eq!(first_reply.try_recv().unwrap(), Err(gone.clone()));
        assert_eq!(second_reply.try_recv().unwrap(), Err(gone.clone()));
        assert_eq!(pending.len(), 0);

        assert_eq!(pending.register().err(), Some(gone.clone()));
        // The first reason wins: later closes do not rewrite it.
        pending.close(RequestError::ServerGone("other".into()));
        assert_eq!(pending.register().err(), Some(gone));
    }
}
