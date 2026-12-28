//! TypeScript 5 and 6 (L2, docs/decisions/0217). They speak no protocol of language servers, only the one of their
//! `tsserver.js`: this is the translator between it and the client, which goes on as it does with TypeScript 7.
//!
//! The bridge takes the messages of one side and gives the ones for the other: it starts nothing and waits for nothing, so the
//! whole of it is seen by a test. What it keeps:
//!
//! - **one queue**: `tsserver` does one thing after another, and a question is about the text it was asked in. Edits and
//!   questions go in the order the client said them, the next question when the one before has its answer. One that the
//!   client takes back before its turn is not asked at all;
//! - **the texts** of the documents the server has: some questions want the offset of a place, not its line;
//! - **the files held for a question** ([`crate::navigation`]): they are opened and closed together, with the question
//!   that needs them, so that the projects of the last question are still there for the next one.
//!
//! - [`questions`]: what a question of the client is in the words of `tsserver`, and its answer;
//! - [`convert`]: the places, the kinds and the texts;
//! - [`preferences`]: the settings.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde_json::{Value, json};
use webcyclone_plugin_api::positions::Lines;

use crate::{conversation, uri};

mod convert;
mod preferences;
mod questions;
#[cfg(test)]
mod tests;

/// The oldest version that is asked in this way: the ones before it do not know every question (`findSourceDefinition`).
pub(crate) const OLDEST: [u32; 2] = [4, 7];
/// What a text of the version zero is: the client gives it for a question, no editor has it.
const HELD: u64 = 0;
/// How often the diagnostics of a document are asked again when something else came in between.
const MOST_ATTEMPTS: u32 = 5;
/// The ids of the questions of the bridge itself to the client.
const SETTINGS: &str = "settings";
const REFRESH: &str = "refresh";

/// A failure in the words of the protocol of language servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refusal {
    code: i64,
    message: String,
}

impl Refusal {
    /// The request failed: what the client shows is the message.
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self {
            code: -32803,
            message: message.into(),
        }
    }
}

/// What `tsserver` said to a command: its `body`, or why there is none.
pub(super) type Heard = Result<Value, Refusal>;

/// What goes on with the answer to a command.
type Then = Box<dyn FnOnce(&Bridge, Heard) -> Step + Send>;

/// A question of the client on its way to an answer.
pub(super) enum Step {
    Ask(&'static str, Value, Then),
    Done(Result<Value, Refusal>),
}

impl Step {
    /// One command whose answer is made into the one for the client.
    pub(super) fn ask(
        command: &'static str,
        arguments: Value,
        answer: impl FnOnce(&Bridge, &Value) -> Value + Send + 'static,
    ) -> Self {
        Self::Ask(
            command,
            arguments,
            Box::new(move |bridge, heard| Self::Done(heard.map(|body| answer(bridge, &body)))),
        )
    }

    pub(super) fn done(answer: Value) -> Self {
        Self::Done(Ok(answer))
    }
}

/// What waits for its turn.
enum Job {
    /// The client gives, changes or takes back a text: the method and its parameters.
    Document(String, Value),
    Question {
        id: Value,
        method: String,
        params: Value,
    },
    /// The settings of the client: with the id of `initialize`, when it waits for them.
    Settings {
        hello: Option<Value>,
        settings: Value,
    },
}

/// The command that `tsserver` works on.
struct Current {
    seq: u64,
    /// The question of the client; `None`: nobody waits for it.
    id: Option<Value>,
    then: Option<Then>,
    is_cancelled: bool,
}

/// The diagnostics of a document that were asked for. They come as events, and `tsserver` answers other questions between
/// them: this is no part of the queue.
struct Errors {
    seq: u64,
    id: Value,
    file: String,
    attempts: u32,
    /// What came, by the name of its event.
    found: BTreeMap<String, Value>,
}

/// A document that the server has, or gets with the next question.
struct Text {
    text: String,
    kind: &'static str,
    /// Given for a question.
    is_held: bool,
}

pub(crate) struct Bridge {
    /// The real root of the project.
    root: String,
    version: [u32; 2],
    seq: u64,
    /// The id of `initialize`, until the settings of the client are here.
    hello: Option<Value>,
    texts: HashMap<String, Text>,
    /// The files that `tsserver` has open, held ones too.
    open: BTreeSet<String>,
    /// The held files that it opens and closes with the next question.
    to_open: BTreeSet<String>,
    to_close: BTreeSet<String>,
    queue: VecDeque<Job>,
    current: Option<Current>,
    errors: Option<Errors>,
    /// The projects that are being loaded.
    loading: BTreeSet<String>,
    to_server: Vec<Value>,
    to_client: Vec<Value>,
}

impl Bridge {
    pub(crate) fn new(root: &str, version: &str) -> Self {
        Self {
            root: root.to_owned(),
            version: numbers(version),
            seq: 0,
            hello: None,
            texts: HashMap::new(),
            open: BTreeSet::new(),
            to_open: BTreeSet::new(),
            to_close: BTreeSet::new(),
            queue: VecDeque::new(),
            current: None,
            errors: None,
            loading: BTreeSet::new(),
            to_server: Vec::new(),
            to_client: Vec::new(),
        }
    }

    pub(super) fn is_at_least(&self, version: [u32; 2]) -> bool {
        self.version >= version
    }

    /// The server reads a project: it says nothing meanwhile, however long that takes.
    pub(crate) fn is_loading(&self) -> bool {
        !self.loading.is_empty()
    }

    /// What `tsserver` gets now: a line of JSON for each command.
    pub(crate) fn for_the_server(&mut self) -> Vec<Vec<u8>> {
        let commands = std::mem::take(&mut self.to_server).into_iter();
        commands
            .map(|command| format!("{command}\n").into_bytes())
            .collect()
    }

    /// What the client gets now.
    pub(crate) fn for_the_client(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.to_client)
    }

    /// A message of the client.
    pub(crate) fn hear_the_client(&mut self, mut message: Value) {
        let params = part(&mut message, "/params");
        let id = message.get("id").filter(|id| !id.is_null()).cloned();
        match (message["method"].as_str(), id) {
            (Some("initialize"), Some(id)) => {
                self.hello = Some(id);
                // The settings come first: a project is read with them.
                let items = json!({"items": [{"section": preferences::SECTION}]});
                self.ask_the_client(SETTINGS, "workspace/configuration", items);
            }
            (Some(method), Some(id)) => {
                let method = method.to_owned();
                self.queue.push_back(Job::Question { id, method, params });
            }
            (Some("$/cancelRequest"), None) => self.cancel(&params["id"]),
            (Some("workspace/didChangeConfiguration"), None) => {
                let settings = params["settings"][preferences::SECTION].clone();
                self.queue.push_back(Job::Settings {
                    hello: None,
                    settings,
                });
            }
            (Some(method), None) if method.starts_with("textDocument/did") => {
                self.queue
                    .push_back(Job::Document(method.to_owned(), params));
            }
            (None, Some(id)) if id == SETTINGS => {
                let settings = part(&mut message, "/result/0");
                let hello = self.hello.take();
                self.queue.push_front(Job::Settings { hello, settings });
            }
            // It watches the files itself and has no use for the rest.
            _ => {}
        }
        self.go_on();
    }

    /// A message of `tsserver`.
    pub(crate) fn hear_the_server(&mut self, mut message: Value) {
        match message["type"].as_str() {
            Some("event") => {
                let body = part(&mut message, "/body");
                self.event(message["event"].as_str().unwrap_or_default(), body);
            }
            Some("response") => {
                let seq = message["request_seq"].as_u64().unwrap_or_default();
                let heard = heard(&mut message);
                match self.current.take_if(|current| current.seq == seq) {
                    Some(current) => self.answered(current, heard),
                    // Nobody waits for an edit: a refusal of one is worth a line of the log.
                    None => self.note(&heard),
                }
            }
            _ => {}
        }
        self.go_on();
    }

    fn answered(&mut self, current: Current, heard: Heard) {
        let Current {
            id,
            then,
            is_cancelled,
            ..
        } = current;
        if id.is_none() {
            self.note(&heard);
        }
        if is_cancelled {
            return;
        }
        if let Some(then) = then {
            let step = then(self, heard);
            self.take(id, step);
        }
    }

    /// Goes on with a question: the next command, or the answer.
    fn take(&mut self, id: Option<Value>, step: Step) {
        match step {
            Step::Ask(command, arguments, then) => {
                let seq = self.command(command, arguments);
                self.current = Some(Current {
                    seq,
                    id,
                    then: Some(then),
                    is_cancelled: false,
                });
            }
            Step::Done(answer) => {
                if let Some(id) = id {
                    self.answer(&id, answer);
                }
            }
        }
    }

    /// Starts what waits, as long as `tsserver` is free.
    fn go_on(&mut self) {
        while self.current.is_none()
            && let Some(job) = self.queue.pop_front()
        {
            match job {
                Job::Document(method, params) => self.document(&method, &params),
                Job::Question { id, method, params } => {
                    if self.settle() {
                        // The files of the question first.
                        self.queue.push_front(Job::Question { id, method, params });
                    } else if method == "textDocument/diagnostic" {
                        self.ask_for_errors(id, &params, 1);
                    } else {
                        let step = self.question(&method, &params);
                        self.take(Some(id), step);
                    }
                }
                Job::Settings { hello, settings } => {
                    let step = self.introduce(&settings, hello.is_some());
                    self.take(hello, step);
                }
            }
        }
    }

    /// Tells the settings; with them the client learns what the server can, when it asked.
    fn introduce(&self, settings: &Value, is_new: bool) -> Step {
        let arguments = preferences::configure(settings);
        if !is_new {
            return Step::ask("configure", arguments, |_, _| Value::Null);
        }
        let of_loose_files = preferences::of_loose_files(self.is_at_least([5, 0]));
        // A server that knows none of these answers all the same: the client has a version from the package.
        Step::Ask(
            "configure",
            arguments,
            Box::new(move |_, _| {
                Step::Ask(
                    "compilerOptionsForInferredProjects",
                    of_loose_files,
                    Box::new(|_, _| {
                        Step::Ask(
                            "status",
                            json!({}),
                            Box::new(|_, heard| {
                                let version = part(&mut heard.unwrap_or_default(), "/version");
                                Step::done(json!({
                                    "capabilities": questions::capabilities(),
                                    "serverInfo": {"name": "tsserver", "version": version},
                                }))
                            }),
                        )
                    }),
                )
            }),
        )
    }

    fn document(&mut self, method: &str, params: &Value) {
        let document = &params["textDocument"];
        let Some(path) = document["uri"].as_str().and_then(uri::to_path) else {
            return;
        };
        match method {
            "textDocument/didOpen" => {
                let is_held = document["version"].as_u64().unwrap_or(HELD) == HELD;
                let text = Text {
                    text: document["text"].as_str().unwrap_or_default().to_owned(),
                    kind: convert::script_kind(document["languageId"].as_str().unwrap_or_default()),
                    is_held,
                };
                self.texts.insert(path.clone(), text);
                self.to_close.remove(&path);
                self.to_open.insert(path);
                if !is_held {
                    // A person looks at it: its project is read now, not with the first question.
                    self.settle();
                }
            }
            "textDocument/didChange" => self.change(&path, &params["contentChanges"]),
            "textDocument/didClose" => {
                let is_held = self.texts.remove(&path).is_none_or(|text| text.is_held);
                self.to_open.remove(&path);
                if self.open.contains(&path) {
                    self.to_close.insert(path);
                }
                if !is_held {
                    self.settle();
                }
            }
            _ => {}
        }
    }

    fn change(&mut self, path: &str, changes: &Value) {
        let Some(kept) = self.texts.get_mut(path) else {
            return;
        };
        let mut commands = Vec::new();
        let mut is_whole = false;
        for change in changes.as_array().into_iter().flatten() {
            let text = change["text"].as_str().unwrap_or_default();
            let Some(range) = conversation::range(&change["range"]) else {
                kept.text = text.to_owned();
                is_whole = true;
                continue;
            };
            let offsets = Lines::new(&kept.text).offsets(&kept.text, range);
            kept.text.replace_range(offsets, text);
            commands.push(json!({
                "file": path,
                "line": range.start.line + 1, "offset": range.start.character + 1,
                "endLine": range.end.line + 1, "endOffset": range.end.character + 1,
                "insertString": text,
            }));
        }
        if is_whole || !self.open.contains(path) {
            // The text as it is after all of them.
            self.to_open.insert(path.to_owned());
            self.settle();
            return;
        }
        for command in commands {
            self.command("change", command);
        }
    }

    /// Opens and closes at once what waits for it; `false`: nothing does.
    fn settle(&mut self) -> bool {
        if self.to_open.is_empty() && self.to_close.is_empty() {
            return false;
        }
        let to_open = std::mem::take(&mut self.to_open).into_iter();
        let opened: Vec<Value> = to_open
            .filter_map(|path| {
                let text = self.texts.get(&path)?;
                let file = json!({
                    "file": path, "fileContent": text.text, "scriptKindName": text.kind,
                    "projectRootPath": self.root,
                });
                self.open.insert(path);
                Some(file)
            })
            .collect();
        let closed = std::mem::take(&mut self.to_close);
        self.open.retain(|path| !closed.contains(path));
        let arguments = json!({"openFiles": opened, "changedFiles": [], "closedFiles": closed});
        let seq = self.command("updateOpen", arguments);
        self.current = Some(Current {
            seq,
            id: None,
            then: None,
            is_cancelled: false,
        });
        true
    }

    /// `geterr` says what is wrong in three events. Another change stops it half way: then it is asked again.
    fn ask_for_errors(&mut self, id: Value, params: &Value, attempts: u32) {
        let Some(file) = questions::file(params) else {
            return self.answer(&id, Err(Refusal::new("the document is not a file")));
        };
        self.ask_for_errors_of(id, file, attempts);
    }

    fn ask_for_errors_of(&mut self, id: Value, file: String, attempts: u32) {
        let seq = self.command("geterr", json!({"files": [file], "delay": 0}));
        let before = self.errors.replace(Errors {
            seq,
            id,
            file,
            attempts,
            found: BTreeMap::new(),
        });
        if let Some(before) = before {
            let why = Refusal::new("another document was asked about");
            self.answer(&before.id, Err(why));
        }
    }

    fn event(&mut self, event: &str, mut body: Value) {
        match event {
            "syntaxDiag" | "semanticDiag" | "suggestionDiag" => {
                if let Some(errors) = &mut self.errors
                    && body["file"].as_str() == Some(errors.file.as_str())
                {
                    let found = part(&mut body, "/diagnostics");
                    errors.found.insert(event.to_owned(), found);
                }
            }
            "requestCompleted" => {
                let seq = body["request_seq"].as_u64();
                if let Some(errors) = self.errors.take_if(|errors| Some(errors.seq) == seq) {
                    self.errors_are_there(errors);
                }
            }
            "projectLoadingStart" => {
                let project = body["projectName"].as_str().unwrap_or_default().to_owned();
                let name = convert::in_the_project(&project, &self.root);
                let value = json!({"kind": "begin", "title": format!("Loading {name}")});
                self.progress(&project, &value);
                self.loading.insert(project);
            }
            "projectLoadingFinish" => {
                let project = body["projectName"].as_str().unwrap_or_default();
                if self.loading.remove(project) {
                    self.progress(project, &json!({"kind": "end"}));
                }
            }
            // Files changed on the disk: what is wrong in the open ones may be something else now.
            "projectsUpdatedInBackground" => {
                self.ask_the_client(REFRESH, "workspace/diagnostic/refresh", Value::Null);
            }
            _ => {}
        }
    }

    fn errors_are_there(&mut self, errors: Errors) {
        let Errors {
            id,
            file,
            attempts,
            found,
            ..
        } = errors;
        let kinds = ["syntaxDiag", "semanticDiag", "suggestionDiag"];
        if kinds.iter().all(|kind| found.contains_key(*kind)) {
            let found = found.values().filter_map(Value::as_array).flatten();
            let items: Vec<Value> = found.filter_map(convert::diagnostic).collect();
            return self.answer(&id, Ok(json!({"kind": "full", "items": items})));
        }
        if attempts < MOST_ATTEMPTS {
            return self.ask_for_errors_of(id, file, attempts + 1);
        }
        let why = "TypeScript did not end the check of the file";
        self.answer(&id, Err(Refusal::new(why)));
    }

    /// Nobody waits for the answer any more.
    fn cancel(&mut self, id: &Value) {
        let is_it = |job: &Job| matches!(job, Job::Question { id: of, .. } if of == id);
        self.queue.retain(|job| !is_it(job));
        self.errors.take_if(|errors| errors.id == *id);
        if let Some(current) = &mut self.current
            && current.id.as_ref() == Some(id)
        {
            current.is_cancelled = true;
        }
    }

    fn command(&mut self, command: &str, arguments: Value) -> u64 {
        self.seq += 1;
        self.to_server.push(json!({
            "seq": self.seq, "type": "request", "command": command, "arguments": arguments,
        }));
        self.seq
    }

    fn answer(&mut self, id: &Value, answer: Result<Value, Refusal>) {
        self.to_client.push(match answer {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(Refusal { code, message }) => {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
            }
        });
    }

    fn ask_the_client(&mut self, id: &str, method: &str, params: Value) {
        self.to_client
            .push(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    fn tell_the_client(&mut self, method: &str, params: Value) {
        self.to_client
            .push(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn progress(&mut self, token: &str, value: &Value) {
        self.tell_the_client("$/progress", json!({"token": token, "value": value}));
    }

    /// A failure that nobody waits for goes to the log of the server.
    fn note(&mut self, heard: &Heard) {
        if let Err(Refusal { message, .. }) = heard {
            let params = json!({"type": 2, "message": message});
            self.tell_the_client("window/logMessage", params);
        }
    }

    pub(super) fn text(&self, path: &str) -> Option<&str> {
        self.texts.get(path).map(|text| text.text.as_str())
    }
}

/// Takes a part out of a message; nothing when it is not there.
fn part(message: &mut Value, pointer: &str) -> Value {
    message
        .pointer_mut(pointer)
        .map(Value::take)
        .unwrap_or_default()
}

/// The body of an answer. `No content available.` is an answer with nothing in it, not a failure.
fn heard(message: &mut Value) -> Heard {
    if message["success"].as_bool() == Some(true) {
        return Ok(part(message, "/body"));
    }
    let said = message["message"].as_str().unwrap_or_default();
    if said == "No content available." {
        return Ok(Value::Null);
    }
    // After the first line comes the stack of the program.
    let said = said.trim_start_matches("Error processing request. ");
    let said = said.lines().next().unwrap_or_default().trim();
    Err(Refusal::new(match said {
        "" => "TypeScript did not answer",
        said => said,
    }))
}

/// The first two numbers of a version.
pub(crate) fn numbers(version: &str) -> [u32; 2] {
    let mut parts = version.split(['.', '-']);
    [(); 2].map(|()| parts.next().and_then(|it| it.parse().ok()).unwrap_or(0))
}
