//! A scripted language server for the client tests (NAV-2, NAV-3, REL-1, AR-4).
//!
//! It runs as a separate process on purpose: the tests kill it, stop it with
//! SIGSTOP and let it die in the middle of a request, which an in-process
//! fake cannot show.
//!
//! The process is this same test executable, started again with
//! [`ENTRY_TEST`] selected (see `testing::mock_server`). That keeps the mock
//! in step with the code under test without depending on where cargo puts
//! other binaries. The test harness prints to stdout, so the LSP stream uses
//! descriptors 3 (input) and 4 (output), which the launching shell wires to
//! the pipes of the client.
//!
//! | Scenario | Behaviour |
//! | --- | --- |
//! | `normal` | answers everything; exits with code 1 after `exit`, like `tsc --lsp` can |
//! | `crash-on-start` | exits with code 7 before reading anything |
//! | `die-on-completion` | exits with code 3 when a completion request arrives |
//! | `hang-on-completion` | never answers completion requests, answers the rest |
//! | `garbage-on-completion` | answers a completion request with bytes that are not a frame |
//! | `bad-json-on-completion` | answers a completion request with a frame that is not JSON |
//! | `ignore-shutdown` | ignores `shutdown`, `exit` and the end of its input |
//! | `silent` | reads everything and never answers, not even `initialize` |
//! | `noisy-stderr` | `normal`, after 300 lines and one 2 MiB line without a newline on stderr |
//!
//! Besides LSP it answers `mock/state` with everything it has seen, so a test
//! can check what really arrived over the pipe.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, Write},
};

use serde_json::{Value, json};

/// Set by the launcher; tells [`mock_server_entry`] which scenario to play.
pub const SCENARIO_VAR: &str = "WEBCYCLONE_MOCK_LSP_SCENARIO";
/// Full name of the test that is the child process's entry point.
pub const ENTRY_TEST: &str = "lsp::mock_server::mock_server_entry";

/// Not a test: the entry point of the mock server process. Without the
/// scenario variable (a plain `cargo test -- --ignored`) it does nothing.
#[test]
#[ignore = "entry point of the mock language server child process"]
fn mock_server_entry() {
    let Ok(scenario) = std::env::var(SCENARIO_VAR) else {
        return;
    };
    eprintln!("mock-lsp: scenario {scenario}");
    if scenario == "crash-on-start" {
        eprintln!("mock-lsp: crashing on purpose");
        std::process::exit(7);
    }

    if scenario == "noisy-stderr" {
        for index in 0..300 {
            eprintln!("mock-lsp: noise {index}");
        }
        eprint!("{}", "y".repeat(2 * 1024 * 1024));
    }

    let input = File::open("/dev/fd/3").expect("descriptor 3 is the LSP input");
    let out = File::options()
        .write(true)
        .open("/dev/fd/4")
        .expect("descriptor 4 is the LSP output");
    let mut server = Server {
        scenario,
        out,
        documents: BTreeMap::new(),
        received: Vec::new(),
        client_answers: BTreeMap::new(),
        cancelled: Vec::new(),
        change_params: Vec::new(),
        completion_params: Vec::new(),
        definition_params: Vec::new(),
        initialize_params: Value::Null,
    };
    let mut input = BufReader::new(input);
    while let Some(message) = read_message(&mut input) {
        server.handle(message);
    }

    if server.scenario == "ignore-shutdown" {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
    // The harness would report the "test" on stdout and exit with 0 anyway.
    std::process::exit(0);
}

struct Document {
    text: String,
    version: i64,
}

struct Server {
    scenario: String,
    out: File,
    documents: BTreeMap<String, Document>,
    /// Methods in the order they arrived.
    received: Vec<String>,
    /// The client's answers to our requests, by request id.
    client_answers: BTreeMap<String, Value>,
    cancelled: Vec<Value>,
    change_params: Vec<Value>,
    completion_params: Vec<Value>,
    definition_params: Vec<Value>,
    initialize_params: Value,
}

impl Server {
    fn handle(&mut self, message: Value) {
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response to one of our requests.
            if let Some(id) = id {
                self.client_answers.insert(id.to_string(), message.clone());
            }
            return;
        };
        self.received.push(method.to_string());
        if self.scenario == "silent" {
            return;
        }

        match method {
            "initialize" => {
                self.initialize_params = params;
                // Ask the client the things real servers ask, plus one it cannot know.
                self.send(json!({
                    "jsonrpc": "2.0", "id": "cfg-1", "method": "workspace/configuration",
                    "params": { "items": [{ "section": "typescript" }, { "section": "javascript" }] }
                }));
                self.send(json!({
                    "jsonrpc": "2.0", "id": 9001, "method": "client/registerCapability",
                    "params": { "registrations": [] }
                }));
                self.send(json!({
                    "jsonrpc": "2.0", "id": 9002, "method": "window/workDoneProgress/create",
                    "params": { "token": "load" }
                }));
                self.send(json!({
                    "jsonrpc": "2.0", "id": 9003, "method": "mock/unknownRequest", "params": {}
                }));
                self.send(json!({
                    "jsonrpc": "2.0", "method": "window/logMessage",
                    "params": { "type": 2, "message": "mock-lsp готов 👋\nsecond line" }
                }));
                self.send(json!({
                    "jsonrpc": "2.0", "method": "window/logMessage",
                    "params": { "type": 4, "message": "mock-lsp: noisy trace" }
                }));
                self.reply(
                    id,
                    json!({
                        "capabilities": {
                            "positionEncoding": "utf-16",
                            "textDocumentSync": { "openClose": true, "change": 2 },
                            "completionProvider": { "triggerCharacters": ["."] },
                            "definitionProvider": true
                        },
                        "serverInfo": { "name": "mock-lsp", "version": "0.0.1" }
                    }),
                );
            }
            "textDocument/didOpen" => {
                let document = &params["textDocument"];
                self.documents.insert(
                    document["uri"].as_str().unwrap_or_default().to_string(),
                    Document {
                        text: document["text"].as_str().unwrap_or_default().to_string(),
                        version: document["version"].as_i64().unwrap_or(0),
                    },
                );
            }
            "textDocument/didChange" => {
                self.change_params.push(params.clone());
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                if let Some(document) = self.documents.get_mut(uri) {
                    document.version = params["textDocument"]["version"].as_i64().unwrap_or(0);
                    for change in params["contentChanges"].as_array().into_iter().flatten() {
                        apply_change(&mut document.text, change);
                    }
                }
            }
            "textDocument/didClose" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
                self.documents.remove(uri);
            }
            "textDocument/completion" => {
                self.completion_params.push(params.clone());
                match self.scenario.as_str() {
                    "die-on-completion" => {
                        eprintln!("mock-lsp: dying in the middle of a request");
                        std::process::exit(3);
                    }
                    "hang-on-completion" => {}
                    "garbage-on-completion" => {
                        self.write_raw(b"this is not a frame\r\n\r\n{}");
                    }
                    "bad-json-on-completion" => {
                        self.write_raw(b"Content-Length: 9\r\n\r\n{not json");
                    }
                    _ => self.reply(id, self.completion_items(&params)),
                }
            }
            "textDocument/definition" => {
                self.definition_params.push(params.clone());
                self.reply(id, self.definition(&params));
            }
            "$/cancelRequest" => self.cancelled.push(params["id"].clone()),
            "mock/state" => self.reply(id, self.state()),
            "shutdown" => {
                if self.scenario != "ignore-shutdown" {
                    self.reply(id, Value::Null);
                }
            }
            "exit" => {
                if self.scenario != "ignore-shutdown" {
                    // `tsc --lsp` exits with 1 here while stdin is still open.
                    std::process::exit(1);
                }
            }
            _ => {
                if let Some(id) = id {
                    self.send(json!({
                        "jsonrpc": "2.0", "id": id,
                        "error": { "code": -32601, "message": format!("unknown method {method}") }
                    }));
                }
            }
        }
    }

    /// A fixed list, unsorted and unfiltered like a real server's, plus one
    /// item per word of the line under the cursor so tests can see that the
    /// request position was understood.
    fn completion_items(&self, params: &Value) -> Value {
        let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
        let line = params["position"]["line"].as_u64().unwrap_or(0) as usize;
        let character = params["position"]["character"].as_u64().unwrap_or(0) as usize;
        let prefix: String = self
            .documents
            .get(uri)
            .map(|document| {
                let position = json!({ "line": line, "character": 0 });
                let start = utf16_position_to_offset(&document.text, &position);
                let position = json!({ "line": line, "character": character });
                let end = utf16_position_to_offset(&document.text, &position);
                document.text[start..end].to_string()
            })
            .unwrap_or_default();

        json!({
            "isIncomplete": false,
            "items": [
                { "label": "zeta", "kind": 6, "sortText": "11" },
                { "label": "displayName", "kind": 5, "sortText": "11", "detail": "string" },
                { "label": "greeting", "kind": 5, "sortText": "11", "detail": "string" },
                { "label": "приветствие", "kind": 5, "sortText": "11", "detail": "string" },
                { "label": "greet", "kind": 3, "sortText": "10", "insertText": "greet" },
                { "label": "alpha", "kind": 6, "sortText": "12" },
                { "label": format!("line-prefix:{prefix}"), "kind": 1, "sortText": "99" }
            ]
        })
    }

    /// Points into `defs.ts` next to the requested file, at the word `target`
    /// on line 1, which the tests put after an emoji: UTF-16 columns 15..21.
    fn definition(&self, params: &Value) -> Value {
        let uri = params["textDocument"]["uri"].as_str().unwrap_or_default();
        let directory = uri.rsplit_once('/').map_or("", |(directory, _)| directory);
        json!([{
            "uri": format!("{directory}/defs.ts"),
            "range": {
                "start": { "line": 1, "character": 15 },
                "end": { "line": 1, "character": 21 }
            }
        }])
    }

    fn state(&self) -> Value {
        let documents: BTreeMap<&str, Value> = self
            .documents
            .iter()
            .map(|(uri, document)| {
                (
                    uri.as_str(),
                    json!({ "text": document.text, "version": document.version }),
                )
            })
            .collect();
        json!({
            "documents": documents,
            "received": self.received,
            "clientAnswers": self.client_answers,
            "cancelled": self.cancelled,
            "changeParams": self.change_params,
            "completionParams": self.completion_params,
            "definitionParams": self.definition_params,
            "initializeParams": self.initialize_params,
        })
    }

    fn reply(&mut self, id: Option<Value>, result: Value) {
        if let Some(id) = id {
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        }
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        self.write_raw(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }

    fn write_raw(&mut self, bytes: &[u8]) {
        let _ = self.out.write_all(bytes);
        let _ = self.out.flush();
    }
}

fn read_message(input: &mut impl BufRead) -> Option<Value> {
    let mut content_length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0; content_length?];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

/// Applies one `TextDocumentContentChangeEvent` with UTF-16 positions,
/// independently of the client's own conversion code.
fn apply_change(text: &mut String, change: &Value) {
    let new_text = change["text"].as_str().unwrap_or_default();
    let range = &change["range"];
    if range.is_null() {
        *text = new_text.to_string();
        return;
    }
    let start = utf16_position_to_offset(text, &range["start"]);
    let end = utf16_position_to_offset(text, &range["end"]);
    text.replace_range(start..end.max(start), new_text);
}

fn utf16_position_to_offset(text: &str, position: &Value) -> usize {
    let line = position["line"].as_u64().unwrap_or(0);
    let character = position["character"].as_u64().unwrap_or(0) as usize;

    // Lines end at `\n`, `\r\n` or a lone `\r`, as the protocol defines them.
    let bytes = text.as_bytes();
    let mut line_start = 0;
    for _ in 0..line {
        let Some(found) = bytes[line_start..]
            .iter()
            .position(|byte| matches!(byte, b'\n' | b'\r'))
        else {
            return text.len();
        };
        line_start += found + 1;
        if bytes[line_start - 1] == b'\r' && bytes.get(line_start) == Some(&b'\n') {
            line_start += 1;
        }
    }

    let mut units = 0;
    for (index, c) in text[line_start..].char_indices() {
        if matches!(c, '\n' | '\r') || units >= character {
            return line_start + index;
        }
        units += c.len_utf16();
    }
    text.len()
}
