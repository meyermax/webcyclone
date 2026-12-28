//! The conversation with the server, a background task of its own (REL-1, AR-4).
//!
//! One loop writes what the handlers put into the queue, reads what the server writes and counts the
//! seconds. Nobody waits for it: a handler only puts a message into the queue, a request waits for its
//! answer on its own, and the core drops it when it takes too long. When the server ends without being
//! asked, it is started again after a pause that grows; after [`MAX_FAILURES`] failures one after another
//! it stays stopped until the user starts it.

use std::{
    future::poll_fn,
    sync::atomic::Ordering,
    task::{Poll, Waker},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    documents::{DocumentEdits, Indentation},
    errors::ApiError,
    processes::{EnvironmentVariable, ProcessOutput},
    status_bar::ProgressReport,
    text::{Position, Range, TextEdit},
    texts::{Label, Message},
};

use crate::{
    Lsp, Outgoing, Ready, Root, State, Timing, Watcher,
    framing::{self, Decoder},
    glob::Glob,
    imports::Imports,
    locate::Program,
    package_servers::Look,
    status::Shown,
    style::Style,
    tsserver::Bridge,
    uri,
};

/// The clock of the conversation.
const TICK: u32 = 1000;
/// How many ticks the server has to answer `initialize`.
const HELLO_TICKS: u32 = 60;
/// A request that waits for so many ticks without a word from the server: it is not responding. Less than
/// the 5 s after which the core gives up a request while the user types.
const QUIET_TICKS: u32 = 3;
/// The same of TypeScript 5 and 6, which does one thing after another: a search in a big project takes some seconds.
const QUIET_TICKS_OF_THE_OLD: u32 = 15;
/// Failures one after another before the server stays stopped.
pub(crate) const MAX_FAILURES: u32 = 5;
/// The first pause before a new start; it doubles with every failure.
pub(crate) const FIRST_PAUSE: u32 = 500;
/// A server that ran this long before it failed starts the count again.
const LONG_RUN: Duration = Duration::from_secs(60);
/// How long the next server waits for the first diagnostics of a server of a plugin that has said hello, in seconds.
const SILENT_TICKS: u32 = 3;
/// How many lines of what the server wrote to its error output and its log are kept.
const LOG_LINES: usize = 30;
const LONGEST_LINE: usize = 500;

enum Ended {
    /// It was stopped on purpose: started again at once.
    Wanted,
    Failed {
        ran_long: bool,
    },
    /// The program of a described server cannot start: it is not there, or not a program.
    CannotStart(ApiError),
    /// TypeScript 5 or 6 of the project cannot start: there is no Node.js. With its version.
    NoNode(String),
    /// Nobody asked anything for a while: it starts again with the next question.
    Asleep,
}

enum Next {
    Write(Outgoing),
    Read(Result<ProcessOutput, ApiError>),
    Tick,
}

#[derive(Default)]
struct Ticks {
    since_start: u32,
    /// While something waits for an answer and the server says nothing.
    quiet: u32,
    /// Since the client said something.
    idle: u32,
    /// Since the server said hello.
    since_hello: u32,
}

impl Lsp {
    pub(crate) async fn conversation(&self) -> Result<(), ApiError> {
        let result = loop {
            let result = self.serve().await;
            // Somebody asked while it was falling asleep, and waits.
            if !std::mem::take(&mut self.state().is_woken) {
                break result;
            }
        };
        let (waiting, is_missed) = {
            let mut state = self.state();
            state.is_talking = false;
            // The end of the task gives the turn back by itself.
            state.holds_turn = false;
            // A document that was opened while the project seemed not to use the package was not looked at.
            let is_missed = state.shown == Shown::Nothing && state.package.is_opened;
            (forget(&mut state), is_missed)
        };
        wake(waiting);
        if is_missed && self.own().is_some() {
            self.talk()?;
        }
        // A document of the second server may have come while it ended.
        let is_over = self.state().shown == Shown::Nothing && !self.is_given_away();
        if is_over && self.is_second() && self.wants_server() {
            self.talk()?;
        }
        result
    }

    async fn serve(&self) -> Result<(), ApiError> {
        {
            let mut state = self.state();
            (state.is_asleep, state.is_woken) = (false, false);
        }
        loop {
            // Turned off while it ran: a restart that was asked for ends it instead (docs/decisions/0120).
            if self.is_off() {
                self.end_turn();
                self.state().package.is_opened = false;
                self.take_back_the_problems();
                return match self.own() {
                    Some(_) => self.say_nothing(),
                    None => self.show(Shown::Off),
                };
            }
            // The person gave the files to the server of a plugin: two would say everything twice.
            if self.is_given_away() {
                self.end_turn();
                return self.say_nothing();
            }
            // No open document has its version any more.
            if self.is_second() && !self.wants_server() {
                self.end_turn();
                return self.show(Shown::Nothing);
            }
            // The projects that do not use a package see nothing of its server.
            if let Some(own) = self.own() {
                let looked = self.look_for(own).await;
                match looked {
                    Look::Found(_) => {}
                    Look::Nothing => {
                        self.end_turn();
                        return self.say_nothing();
                    }
                    Look::TooOld(version) => {
                        self.end_turn();
                        return self.tell_too_old(own, &version);
                    }
                }
            }
            // Nobody allowed its program: it waits for no turn, and its item says why.
            if let Some(refused) = self.refusal() {
                self.end_turn();
                return self.tell_refused(&refused);
            }
            // One server of the process starts at a time, only for a project on the screen or one somebody waits for
            // (docs/decisions/0119). Meanwhile nothing goes on, and the indicator of operations shows nothing (UI-10).
            self.show(Shown::Waiting)?;
            let _ = self.host.status_bar.progress(None);
            self.host
                .background
                .take_turn(self.ids.conversation.clone())
                .await?;
            self.state().holds_turn = true;
            // The person gave the files away, or turned it off, while it waited.
            if self.is_off() || self.is_given_away() {
                continue;
            }
            self.show(Shown::Starting)?;
            // The start of the server is an operation of the conversation until it answers (UI-10).
            let starting = Message::new("status.starting");
            let _ = self.host.status_bar.progress(Some(ProgressReport {
                title: Some(Label::Message(starting)),
                detail: None,
                fraction: None,
                stoppable: false,
            }));
            let (wanted, memory) = (self.wanted_version(), self.wanted_memory());
            let is_trusted = self.host.project.is_trusted();
            {
                let mut state = self.state();
                (state.wanted, state.memory) = (wanted, memory);
                state.was_trusted = Some(is_trusted);
            }
            let Some(program) = self.program().await? else {
                return Ok(());
            };
            let ended = self.run(program).await;
            // Whatever it did, its start is over: the next server of the process may start.
            self.end_turn();
            let waiting = forget(&mut self.state());
            wake(waiting);
            let ran_long = match ended {
                Ended::Wanted => continue,
                Ended::Failed { ran_long } => ran_long,
                Ended::CannotStart(error) => return self.tell_cannot_start(&error),
                // TypeScript 7 answers in its place.
                Ended::NoNode(version) => {
                    self.tell_no_node(&version)?;
                    continue;
                }
                Ended::Asleep => {
                    return self.show(match self.is_second() && !self.wants_server() {
                        true => Shown::Nothing,
                        false => Shown::Asleep,
                    });
                }
            };
            let failures = {
                let mut state = self.state();
                state.failures = if ran_long { 1 } else { state.failures + 1 };
                state.failures
            };
            if failures > MAX_FAILURES {
                return self.tell_stopped(failures);
            }
            self.show(Shown::Restarting)?;
            self.host
                .background
                .sleep(FIRST_PAUSE << (failures - 1))
                .await;
        }
    }

    /// The server of a package does not run: neither its item nor its problems are there.
    fn say_nothing(&self) -> Result<(), ApiError> {
        self.take_back_the_problems();
        self.show(Shown::Nothing)
    }

    /// One process of the server, from its start to its end.
    async fn run(&self, program: Program) -> Ended {
        let root = self.host.project.root().await;
        let root = Root {
            uri: uri::from_path(&root),
            name: root
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_owned(),
            path: root,
        };
        let memory = self.state().memory;
        let is_old = program.library.is_some();
        let mut arguments = program.arguments.clone();
        // The limit of Node.js is an argument of it, before the script.
        if let Some(megabytes) = memory.filter(|_| is_old) {
            arguments.insert(0, format!("--max-old-space-size={megabytes}"));
        }
        let mut command = self.under_python(&program.path, arguments);
        if let Some(server) = self.described() {
            command.environment = server.environment.clone();
        }
        // TypeScript 7 is a program of Go, whose runtime reads the limit itself.
        if let Some(megabytes) = memory.filter(|_| !is_old) {
            let limit = EnvironmentVariable::set("GOMEMLIMIT", format!("{megabytes}MiB"));
            command.environment.push(limit);
        }
        if is_old {
            self.state().node = Some((program.path.clone(), false));
        }
        let began = Instant::now();
        self.state().timing = Timing {
            began: Some(began),
            ..Timing::default()
        };
        let started = self.host.processes.start(self.ids.server.clone(), command);
        let process = match started.await {
            Ok(process) => {
                self.state().timing.process = Some(began.elapsed());
                process
            }
            // A described program that is not there does not come by itself: the user is told at once.
            Err(error) if self.described().is_some() && error.code == "processes.cannot-start" => {
                return Ended::CannotStart(error);
            }
            Err(error) if is_old && error.code == "processes.cannot-start" => {
                self.note(format!("{}: {}", error.code, error.message));
                self.state().node = Some((program.path, true));
                return Ended::NoNode(program.version);
            }
            Err(error) => {
                self.note(format!("{}: {}", error.code, error.message));
                return Ended::Failed { ran_long: false };
            }
        };
        // It speaks another protocol: what goes to it and comes from it is translated.
        let mut bridge = is_old.then(|| Bridge::new(&root.path, &program.version));
        {
            let mut state = self.state();
            state.process = Some(process);
            state.last_id += 1;
            let id = state.last_id;
            state.hello = Some(id);
            let mut hello = initialize(&root);
            if let Some(server) = self.described() {
                server.introduce(&mut hello);
            }
            let body = request(id, "initialize", &hello);
            state.root = Some(root);
            state.pending = Some(program);
            state.push(Outgoing::Body(body));
        }
        let mut decoder = Decoder::default();
        let mut is_broken = false;
        let mut reading = self.host.processes.read(process);
        let mut tick = self.host.background.sleep(TICK);
        let mut ticks = Ticks::default();
        loop {
            let next = poll_fn(|cx| {
                {
                    let mut state = self.state();
                    if let Some(message) = state.outgoing.pop_front() {
                        return Poll::Ready(Next::Write(message));
                    }
                    state.writer = Some(cx.waker().clone());
                }
                if let Poll::Ready(output) = reading.as_mut().poll(cx) {
                    return Poll::Ready(Next::Read(output));
                }
                tick.as_mut().poll(cx).map(|()| Next::Tick)
            })
            .await;
            match next {
                Next::Write(message) => {
                    ticks.idle = 0;
                    self.write(process, message, bridge.as_mut()).await;
                }
                Next::Tick => {
                    tick = self.host.background.sleep(TICK);
                    self.tick(process, &mut ticks, bridge.as_ref());
                }
                Next::Read(output) => {
                    reading = self.host.processes.read(process);
                    match output {
                        Ok(ProcessOutput::Standard(bytes)) if !is_broken => {
                            self.heard(&mut ticks);
                            decoder.push(&bytes);
                            let bridge = bridge.as_mut();
                            is_broken = !self.take_messages(process, &mut decoder, bridge).await;
                        }
                        Ok(ProcessOutput::Standard(_)) => {}
                        Ok(ProcessOutput::Error(bytes)) => self.note_error_output(&bytes),
                        Ok(ProcessOutput::Exited(code)) => return self.ended(code),
                        // It is gone without a word.
                        Err(error) => {
                            self.note(format!("{}: {}", error.code, error.message));
                            return self.ended(None);
                        }
                    }
                }
            }
        }
    }

    async fn write(&self, process: u32, message: Outgoing, bridge: Option<&mut Bridge>) {
        let body = match message {
            Outgoing::Body(body) => body,
            Outgoing::Later(make) => make(),
        };
        match bridge {
            None => self.send(process, framing::frame(&body)),
            Some(bridge) => {
                // It is the JSON of this client.
                bridge.hear_the_client(serde_json::from_slice(&body).unwrap_or_default());
                self.carry(process, bridge).await;
            }
        }
    }

    /// Gives each side what the translation has for it, until there is nothing more.
    async fn carry(&self, process: u32, bridge: &mut Bridge) {
        for command in bridge.for_the_server() {
            self.send(process, command);
        }
        for message in bridge.for_the_client() {
            self.message(process, &message).await;
        }
    }

    fn send(&self, process: u32, bytes: Vec<u8>) {
        let sent = self.host.processes.write(process, bytes);
        if let Err(error) = sent
            && error.code == "processes.queue-full"
        {
            // It does not read: the conversation ends, and with it what waits.
            self.note("the server does not read its input".into());
            let _ = self.host.processes.kill(process);
        }
        // Another error means that it has ended: `read` says so.
    }

    /// The messages that are whole; `false` when the output is not the protocol.
    async fn take_messages(
        &self,
        process: u32,
        decoder: &mut Decoder,
        mut bridge: Option<&mut Bridge>,
    ) -> bool {
        loop {
            match decoder.next() {
                Ok(Some(body)) => {
                    let Ok(message) = serde_json::from_slice::<Value>(&body) else {
                        let text = String::from_utf8_lossy(&body);
                        self.note(format!("a message that is not JSON: {text}"));
                        continue;
                    };
                    match bridge.as_deref_mut() {
                        None => self.message(process, &message).await,
                        Some(bridge) => {
                            bridge.hear_the_server(message);
                            self.carry(process, bridge).await;
                        }
                    }
                }
                Ok(None) => return true,
                Err(error) => {
                    self.note(format!(
                        "the server wrote what is not the protocol: {error}"
                    ));
                    let _ = self.host.processes.kill(process);
                    return false;
                }
            }
        }
    }

    async fn message(&self, process: u32, message: &Value) {
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id").filter(|id| !id.is_null());
        match (method, id) {
            (Some(method), Some(id)) => {
                let params = message.get("params").unwrap_or(&Value::Null);
                let body = match self.answer(method, params).await {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    Err((code, text)) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": code, "message": text},
                    }),
                };
                self.state()
                    .push(Outgoing::Body(body.to_string().into_bytes()));
            }
            (Some(method), None) => {
                let params = message.get("params").unwrap_or(&Value::Null);
                self.notification(method, params);
            }
            (None, Some(id)) => self.response(process, id, message),
            (None, None) => self.note("a message that is neither a request nor an answer".into()),
        }
    }

    fn response(&self, process: u32, id: &Value, message: &Value) {
        let Some(id) = id.as_i64() else {
            return; // not one of ours
        };
        let answer = match message.get("error") {
            Some(error) => Err(self.server_error(error)),
            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
        };
        let mut state = self.state();
        if state.hello == Some(id) {
            drop(state);
            return self.hello(process, answer);
        }
        // An answer to a request that was cancelled is for nobody.
        if let Some(waiting) = state.waiting.get_mut(&id) {
            waiting.answer = Some(answer);
            if let Some(waker) = waiting.waker.take() {
                waker.wake();
            }
        }
    }

    /// The answer to `initialize`: from now on the server gets the documents and the requests.
    fn hello(&self, process: u32, answer: Result<Value, ApiError>) {
        let result = match answer {
            Ok(result) => result,
            Err(error) => {
                self.note(format!("initialize: {}", error.message));
                let _ = self.host.processes.kill(process);
                return;
            }
        };
        let capabilities = &result["capabilities"];
        let sync = &capabilities["textDocumentSync"];
        let save = sync
            .get("save")
            .is_some_and(|save| save.as_bool() != Some(false));
        // TypeScript 7 is asked; a described server only if it says it can be.
        let pull = self.described().is_none() || has(&capabilities["diagnosticProvider"]);
        {
            let mut state = self.state();
            let Some(program) = state.pending.take() else {
                return;
            };
            let info = &result["serverInfo"]["version"];
            state.ready = Some(Ready {
                version: info.as_str().unwrap_or(&program.version).to_owned(),
                instead_of: program.instead_of,
                origin: program.origin,
                save,
                pull,
                capabilities: capabilities.clone(),
                since: Instant::now(),
            });
            state.timing.answer = state.timing.began.map(|began| began.elapsed());
            state.hello = None;
            state.notify("initialized", json!({}));
            // The settings of the description, as the server reads them besides `workspace/configuration`.
            if let Some(settings) = self.described().and_then(|server| server.settings.as_ref()) {
                let settings = json!({"settings": settings});
                state.notify("workspace/didChangeConfiguration", settings);
            }
            self.send_everything(&mut state);
            wake(std::mem::take(&mut state.ready_wakers));
        }
        // With nothing to tell about, the start is over once it answered; else with its first diagnostics.
        if self.state().sent.is_empty() {
            self.end_turn();
        }
        self.pull_diagnostics();
        let _ = self.hide_missing();
        let is_of_the_project = {
            let state = self.state();
            let ready = state.ready.as_ref();
            ready.is_some_and(|ready| ready.instead_of.is_none())
        };
        if self.described().is_none() && is_of_the_project {
            let _ = self.host.notifications.hide(crate::NO_NODE.into());
        }
        let _ = self.show(Shown::Ready);
        // The start is over (UI-10).
        let work = self.state().progress.values().next_back().cloned();
        let _ = self.report_work(work.as_ref());
    }

    /// What the server asks the client.
    async fn answer(&self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        match method {
            "workspace/configuration" => Ok(self.configuration(params)),
            "client/registerCapability" => {
                self.register(params);
                Ok(Value::Null)
            }
            "client/unregisterCapability" => {
                self.unregister(params);
                Ok(Value::Null)
            }
            "window/workDoneProgress/create" => Ok(Value::Null),
            "window/showMessageRequest" => {
                // The buttons of a notification are known in advance: the server gets no choice.
                let kind = params["type"].as_u64().unwrap_or(3);
                let _ = self.tell_message(kind, params["message"].as_str().unwrap_or_default());
                Ok(Value::Null)
            }
            "workspace/workspaceFolders" => {
                let state = self.state();
                let folder = state
                    .root
                    .as_ref()
                    .map(|root| json!({"uri": root.uri, "name": root.name}));
                Ok(json!(folder.into_iter().collect::<Vec<_>>()))
            }
            "workspace/applyEdit" => Ok(self.apply_edit(params).await),
            // Files changed on the disk: what is wrong in the open ones is asked for again.
            "workspace/diagnostic/refresh" => {
                self.pull_diagnostics();
                Ok(Value::Null)
            }
            method if method.starts_with("workspace/") && method.ends_with("/refresh") => {
                Ok(Value::Null)
            }
            method => Err((-32601, format!("the client does not support {method}"))),
        }
    }

    fn notification(&self, method: &str, params: &Value) {
        match method {
            "window/showMessage" => {
                let kind = params["type"].as_u64().unwrap_or(3);
                let _ = self.tell_message(kind, params["message"].as_str().unwrap_or_default());
            }
            "window/logMessage" if params["type"].as_u64().is_some_and(|kind| kind <= 2) => {
                self.note(params["message"].as_str().unwrap_or_default().to_owned());
            }
            "$/progress" => self.progress(params),
            // TypeScript 7 is asked (`textDocument/diagnostic`); a described server says them when it wants.
            "textDocument/publishDiagnostics" if self.described().is_some() => {
                self.pushed_diagnostics(params);
            }
            // The rest is not for the user.
            _ => {}
        }
    }

    fn progress(&self, params: &Value) {
        let token = params["token"].to_string();
        let value = &params["value"];
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        let mut ended_work = false;
        let (shown, work) = {
            let mut state = self.state();
            match value["kind"].as_str() {
                Some("begin") => {
                    let work = crate::ServerWork {
                        title: text("title").unwrap_or_default(),
                        message: text("message"),
                        percentage: value["percentage"].as_f64(),
                    };
                    state.progress.insert(token, work);
                }
                Some("report") => {
                    if let Some(work) = state.progress.get_mut(&token) {
                        if let Some(message) = text("message") {
                            work.message = Some(message);
                        }
                        if let Some(percentage) = value["percentage"].as_f64() {
                            work.percentage = Some(percentage);
                        }
                    }
                }
                Some("end") => {
                    // The last work it said it does after its hello is over: so is its start.
                    if state.progress.remove(&token).is_some()
                        && state.progress.is_empty()
                        && state.ready.is_some()
                    {
                        ended_work = true;
                    }
                }
                _ => {}
            }
            let work = state.progress.values().next_back().cloned();
            let shown = match &work {
                Some(work) => Some(Shown::Busy(work.title.clone())),
                None if state.ready.is_some() => Some(Shown::Ready),
                None => None,
            };
            (shown, work)
        };
        if ended_work {
            self.end_turn();
        }
        // What the server does is an operation of the conversation, with what it says and how far it is (UI-10).
        let _ = self.report_work(work.as_ref());
        if let Some(shown) = shown {
            let _ = self.show(shown);
        }
    }

    /// Reports what the server does to the indicator of operations, or that it does nothing: the call is the background
    /// task of the conversation (UI-10). The title is the server's, as its item says it.
    fn report_work(&self, work: Option<&crate::ServerWork>) -> Result<(), ApiError> {
        let report = work.map(|work| ProgressReport {
            title: Some(Label::Message(
                Message::new("status.busy").with("title", work.title.clone()),
            )),
            detail: work.message.clone().map(Label::Data),
            fraction: work.percentage.map(|percentage| percentage / 100.),
            stoppable: false,
        });
        self.host.status_bar.progress(report)
    }

    /// The settings of the server; the indentation is the one of the document it was asked about last.
    fn configuration(&self, params: &Value) -> Value {
        let items = params["items"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some(server) = self.described() {
            let sections = items
                .iter()
                .map(|item| server.section(item["section"].as_str()));
            return Value::Array(sections.collect());
        }
        let told = Told {
            indentation: self.current_indentation(),
            imports: Imports::of(&self.host),
            style: Style::of(&self.host),
            with_libraries: self.state().looks_in_libraries(),
        };
        let settings = settings(&told);
        self.state().told = Some(told);
        let sections = items.iter().map(|item| {
            let section = item["section"].as_str().unwrap_or_default();
            settings.get(section).cloned().unwrap_or(Value::Null)
        });
        Value::Array(sections.collect())
    }

    /// What the server was told, or the one of the editor the user is in.
    pub(crate) fn current_indentation(&self) -> Indentation {
        if let Some(told) = &self.state().told {
            return told.indentation;
        }
        let open = self.host.documents.open_documents();
        let active = self.host.documents.active().map(|active| active.path);
        let ours = open
            .iter()
            .filter(|document| self.serves_document(document));
        let mut ours: Vec<_> = ours.collect();
        ours.sort_by_key(|document| Some(&document.path) != active.as_ref());
        let first = ours.first().map(|document| document.indentation);
        first.unwrap_or(Indentation {
            size: 4,
            tabs: false,
        })
    }

    fn register(&self, params: &Value) {
        let registrations = params["registrations"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut state = self.state();
        for registration in registrations {
            if registration["method"] != "workspace/didChangeWatchedFiles" {
                continue;
            }
            let id = registration["id"].as_str().unwrap_or_default().to_owned();
            let watchers = registration["registerOptions"]["watchers"].as_array();
            let watchers = watchers.map(Vec::as_slice).unwrap_or_default();
            let watchers = watchers.iter().filter_map(watcher).collect();
            state.watchers.push((id, watchers));
        }
    }

    fn unregister(&self, params: &Value) {
        // The protocol spells it so.
        let gone = params["unregisterations"]
            .as_array()
            .or(params["unregistrations"].as_array());
        let gone: Vec<&str> = gone
            .into_iter()
            .flatten()
            .filter_map(|item| item["id"].as_str())
            .collect();
        self.state()
            .watchers
            .retain(|(id, _)| !gone.contains(&id.as_str()));
    }

    /// `workspace/applyEdit`: the core applies the edits, all of them or none.
    async fn apply_edit(&self, params: &Value) -> Value {
        let edits = match self.document_edits(&params["edit"], None) {
            Ok(edits) => edits,
            Err(reason) => return json!({"applied": false, "failureReason": reason}),
        };
        match self.host.documents.apply(edits).await {
            Ok(()) => json!({"applied": true}),
            Err(error) => json!({"applied": false, "failureReason": error.message}),
        }
    }

    /// The edits of a `WorkspaceEdit`. A document without a version in it gets the one the server had when it
    /// was asked (`versions`), or has now: the positions are in that text, and the core refuses them for
    /// another one. A file the server did not have open gets none: the text on the disk.
    pub(crate) fn document_edits(
        &self,
        edit: &Value,
        versions: Option<&std::collections::BTreeMap<String, u32>>,
    ) -> Result<Vec<DocumentEdits>, String> {
        let state = self.state();
        let versions = versions.unwrap_or(&state.sent);
        let mut documents = Vec::new();
        let mut add = |uri: &str, version: Option<u32>, edits: &Value| -> Result<(), String> {
            let path = state
                .api_path(uri)
                .ok_or_else(|| format!("{uri} is not a file"))?;
            // The positions are in the text the server has.
            let version = version.or_else(|| versions.get(&path).copied());
            let edits = edits.as_array().map(Vec::as_slice).unwrap_or_default();
            let edits = edits
                .iter()
                .map(|edit| text_edit(edit).ok_or("an edit without a range"));
            documents.push(DocumentEdits {
                path,
                version,
                edits: edits.collect::<Result<_, _>>()?,
            });
            Ok(())
        };
        if let Some(changes) = edit["documentChanges"].as_array() {
            for change in changes {
                if change.get("kind").is_some() {
                    return Err("files are not created, renamed or deleted".into());
                }
                let document = &change["textDocument"];
                let version = document["version"]
                    .as_u64()
                    .and_then(|version| u32::try_from(version).ok());
                add(
                    document["uri"].as_str().unwrap_or_default(),
                    version,
                    &change["edits"],
                )?;
            }
        } else if let Some(changes) = edit["changes"].as_object() {
            for (uri, edits) in changes {
                add(uri, None, edits)?;
            }
        }
        Ok(documents)
    }

    fn tick(&self, process: u32, ticks: &mut Ticks, bridge: Option<&Bridge>) {
        ticks.since_start += 1;
        // The person chose another TypeScript or another Node.js, or gave it more memory.
        let now = (self.wanted_version(), self.wanted_memory());
        let has_another_node = self.has_another_node();
        let is_another = has_another_node || {
            let state = self.state();
            now != (state.wanted.clone(), state.memory)
        };
        if is_another {
            let _ = self.restart();
            return;
        }
        self.follow_suggestions();
        ticks.idle += 1;
        if (bridge.is_some() || self.is_second()) && self.may_rest(ticks.idle) {
            let _ = self.host.processes.kill(process);
            return;
        }
        let (starting, waits) = {
            let state = self.state();
            (state.hello.is_some(), !state.waiting.is_empty())
        };
        if !starting {
            ticks.since_hello += 1;
            // A server of a plugin may have nothing to say of its documents at all: the next one does not wait for that.
            let is_at_work = !self.state().progress.is_empty();
            if self.described().is_some() && ticks.since_hello >= SILENT_TICKS && !is_at_work {
                self.end_turn();
            }
        }
        // It says that it reads a project, and nothing more until it has.
        let is_loading = bridge.is_some_and(Bridge::is_loading);
        ticks.quiet = match waits && !is_loading {
            true => ticks.quiet + 1,
            false => 0,
        };
        let most = match bridge {
            Some(_) => QUIET_TICKS_OF_THE_OLD,
            None => QUIET_TICKS,
        };
        if starting && ticks.since_start >= HELLO_TICKS {
            self.note(format!("no answer to initialize in {HELLO_TICKS} s"));
            let _ = self.host.processes.kill(process);
        } else if !starting && ticks.quiet >= most {
            let _ = self.show(Shown::NotResponding);
        }
    }

    /// Whether nobody needs the server: a process of Node.js keeps a whole project in the memory. From now on it is asleep.
    fn may_rest(&self, idle: u32) -> bool {
        let after = match self.wants_server() {
            true => &crate::RESTS_AFTER,
            false => &crate::RESTS_ALONE_AFTER,
        };
        if idle < after.load(Ordering::Relaxed) {
            return false;
        }
        let mut state = self.state();
        let is_busy = !state.outgoing.is_empty() || !state.waiting.is_empty();
        if state.ready.is_none() || is_busy || !state.progress.is_empty() {
            return false;
        }
        // A question from now on waits for the next process.
        state.ready = None;
        state.is_asleep = true;
        true
    }

    fn heard(&self, ticks: &mut Ticks) {
        ticks.quiet = 0;
        let shown = self.state().shown.clone();
        if shown == Shown::NotResponding {
            let _ = self.show(Shown::Ready);
        }
    }

    fn ended(&self, code: Option<i32>) -> Ended {
        let mut state = self.state();
        if std::mem::take(&mut state.restart) {
            return Ended::Wanted;
        }
        if state.is_asleep {
            return Ended::Asleep;
        }
        let ran_long = state
            .ready
            .as_ref()
            .is_some_and(|ready| ready.since.elapsed() >= LONG_RUN);
        let line = match code {
            Some(code) => format!("the server ended with the code {code}"),
            None => "the server was killed".to_owned(),
        };
        push_log(&mut state, line);
        Ended::Failed { ran_long }
    }

    /// Stops the server on purpose; the conversation starts it again. Without a conversation one is
    /// started if a document needs it.
    pub(crate) fn restart(&self) -> Result<(), ApiError> {
        let (process, is_talking) = {
            let mut state = self.state();
            if state.process.is_some() {
                state.restart = true;
            }
            (state.process, state.is_talking)
        };
        match process {
            Some(process) => self.host.processes.kill(process),
            // Between two starts the next one comes anyway.
            None if is_talking => Ok(()),
            None if self.wants_server() => self.talk(),
            None => Ok(()),
        }
    }

    /// The start of the server is over — it answered, said its first diagnostics, ended its first work, or ended —:
    /// the turn goes to the next server of the process (docs/decisions/0119).
    pub(crate) fn end_turn(&self) {
        if std::mem::take(&mut self.state().holds_turn) {
            let _ = self.host.background.end_turn(self.ids.conversation.clone());
        }
    }

    /// The server said diagnostics; the first time since its start, the item says how long that took.
    pub(crate) fn said_diagnostics(&self) {
        let shows_ready = {
            let mut state = self.state();
            let timing = state.timing;
            match (timing.began, timing.answer, timing.diagnostics) {
                (Some(began), Some(_), None) => {
                    state.timing.diagnostics = Some(began.elapsed());
                    state.shown == Shown::Ready
                }
                _ => false,
            }
        };
        if shows_ready {
            let _ = self.show(Shown::Ready);
        }
    }

    /// A person or an agent waits for the server: it starts as if its project were on the screen. After `talk`, so
    /// that the task runs.
    pub(crate) fn wanted(&self) {
        let _ = self
            .host
            .background
            .want_turn(self.ids.conversation.clone());
    }

    /// The command «download»: the pinned version, then a conversation with it.
    pub(crate) async fn install(&self) -> Result<(), ApiError> {
        // Step 5 of stage 4 asks for the permission of the address here (docs/decisions/0077).
        if let Some(server) = self.described()
            && let Err(error) = server.ask_download()
        {
            return self.tell_refused(&error);
        }
        self.hide_missing()?;
        self.show(Shown::Downloading)?;
        match self.host.downloads.fetch(self.ids.package.clone()).await {
            Ok(_) => {
                self.state().failures = 0;
                self.count_a_change();
                // The person pressed Download: they wait for it.
                self.restart()?;
                self.wanted();
                Ok(())
            }
            Err(error) => {
                self.show(Shown::Missing)?;
                self.tell_download_failed(&error)
            }
        }
    }

    pub(crate) fn note(&self, line: String) {
        push_log(&mut self.state(), line);
    }

    fn note_error_output(&self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let mut state = self.state();
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            push_log(&mut state, line.to_owned());
        }
    }
}

impl State {
    /// The path of the API of a URI: relative to the root when it is inside.
    pub(crate) fn api_path(&self, uri: &str) -> Option<String> {
        let path = uri::to_path(uri)?;
        let root = self.root.as_ref()?;
        let relative = path
            .strip_prefix(&root.path)
            .and_then(|rest| rest.strip_prefix('/'));
        Some(relative.map_or(path.clone(), str::to_owned))
    }
}

/// What a process of the server leaves behind: requests that wait get an error.
fn forget(state: &mut State) -> Vec<Waker> {
    state.process = None;
    state.ready = None;
    state.hello = None;
    state.pending = None;
    state.outgoing.clear();
    state.writer = None;
    state.sent.clear();
    state.told = None;
    state.marks.forget(None);
    state.watchers.clear();
    state.progress.clear();
    state.completion = None;
    state.signature = None;
    state.restart = false;
    state.projects = None;
    state.held.clear();
    state.actions.forget();
    let waiting = state.waiting.drain().map(|(_, waiting)| waiting.waker);
    let mut wakers: Vec<Waker> = waiting.flatten().collect();
    wakers.append(&mut state.ready_wakers);
    wakers
}

pub(crate) fn wake(wakers: Vec<Waker>) {
    for waker in wakers {
        waker.wake();
    }
}

fn push_log(state: &mut State, line: String) {
    let line = match line.char_indices().nth(LONGEST_LINE) {
        Some((end, _)) => line[..end].to_owned(),
        None => line,
    };
    state.log.push_back(line);
    while state.log.len() > LOG_LINES {
        state.log.pop_front();
    }
}

pub(crate) fn request(id: i64, method: &str, params: &Value) -> Vec<u8> {
    let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    body.to_string().into_bytes()
}

impl Lsp {
    pub(crate) fn server_error(&self, error: &Value) -> ApiError {
        let message = error["message"]
            .as_str()
            .unwrap_or("the server answered with an error");
        ApiError {
            code: "lsp.server-error".into(),
            place: format!("plugin {}", self.ids.plugin),
            message: format!("{message} ({})", error["code"]),
            expected: format!("an answer of {}", self.server_name()),
            fix: format!(
                "ask again; if it repeats, restart the server with `{}`",
                self.ids.restart
            ),
            source: None,
        }
    }
}

/// Whether a capability of `initialize` is there: an object or `true`.
pub(crate) fn has(capability: &Value) -> bool {
    !matches!(capability, Value::Null | Value::Bool(false))
}

fn watcher(watcher: &Value) -> Option<Watcher> {
    let pattern = &watcher["globPattern"];
    let pattern = match pattern.as_str() {
        Some(pattern) => pattern.to_owned(),
        None => {
            // A relative pattern: the base is a URI or a workspace folder.
            let base = &pattern["baseUri"];
            let base = base.as_str().or(base["uri"].as_str())?;
            let base = uri::to_path(base)?;
            format!(
                "{}/{}",
                base.trim_end_matches('/'),
                pattern["pattern"].as_str()?
            )
        }
    };
    let kinds = watcher["kind"].as_u64().unwrap_or(7);
    Some(Watcher {
        glob: Glob::new(&pattern),
        kinds: u8::try_from(kinds).unwrap_or(7),
    })
}

pub(crate) fn position(value: &Value) -> Option<Position> {
    let line = u32::try_from(value["line"].as_u64()?).ok()?;
    let character = u32::try_from(value["character"].as_u64()?).ok()?;
    Some(Position::new(line, character))
}

pub(crate) fn range(value: &Value) -> Option<Range> {
    Some(Range::new(
        position(&value["start"])?,
        position(&value["end"])?,
    ))
}

pub(crate) fn text_edit(value: &Value) -> Option<TextEdit> {
    let new_text = value["newText"].as_str()?.to_owned();
    Some(TextEdit::new(range(&value["range"])?, new_text))
}

/// What the settings of the server follow from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Told {
    pub(crate) indentation: Indentation,
    pub(crate) imports: Imports,
    pub(crate) style: Style,
    /// The symbols of the libraries are among the ones of the project (N34, NV-59).
    pub(crate) with_libraries: bool,
}

/// The settings of the sections the server asks for (probes of step 6: `js/ts`, `typescript`,
/// `javascript`, `editor`). The server reads them from `didChangeConfiguration` as well.
pub(crate) fn settings(told: &Told) -> Value {
    let Indentation { size, tabs } = told.indentation;
    let format = json!({
        "tabSize": size,
        "indentSize": size,
        "convertTabsToSpaces": !tabs,
        "semicolons": told.style.semicolons,
    });
    let mut preferences = json!({
        "includeCompletionsForModuleExports": true,
        "includeCompletionsWithInsertText": true,
        "includeAutomaticOptionalChainCompletions": true,
        "quoteStyle": told.style.quotes,
        // Step 7: with aliases a rename from a usage gives `greet as salute`.
        "useAliasesForRenames": false,
        // `name=""` or `name={}` with a place inside (docs/decisions/0194): without a word the name goes in alone.
        "jsxAttributeCompletionStyle": "auto",
    });
    if let (Some(all), Value::Object(imports)) =
        (preferences.as_object_mut(), told.imports.preferences())
    {
        all.extend(imports);
    }
    // The server computes them when it is asked for hints; the editor shows the kinds the person wants. Which names of
    // parameters are before a literal and which before anything else the client says (`insight.rs`).
    let hints = json!({
        "parameterNames": {"enabled": "all", "suppressWhenArgumentMatchesName": true},
        "parameterTypes": {"enabled": true},
        "variableTypes": {"enabled": true, "suppressWhenTypeMatchesName": true},
        "propertyDeclarationTypes": {"enabled": true},
        "functionLikeReturnTypes": {"enabled": true},
        "enumMemberValues": {"enabled": true},
    });
    // Only `workspace/symbol` looks at it.
    let symbols = json!({"excludeLibrarySymbols": !told.with_libraries});
    let language = json!({
        "format": format,
        "preferences": preferences,
        "inlayHints": hints,
        "workspaceSymbols": symbols,
    });
    json!({
        "js/ts": language,
        "typescript": language,
        "javascript": language,
        "editor": {"tabSize": size, "insertSpaces": !tabs, "indentSize": size, "detectIndentation": false},
    })
}

/// What the client tells about itself: only what it does (NAV-1).
fn initialize(root: &Root) -> Value {
    let markup = json!(["markdown", "plaintext"]);
    json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "WebCyclone", "version": env!("CARGO_PKG_VERSION")},
        "locale": "en",
        "rootPath": root.path,
        "rootUri": root.uri,
        "workspaceFolders": [{"uri": root.uri, "name": root.name}],
        "capabilities": {
            "general": {"positionEncodings": ["utf-16"]},
            "window": {
                "workDoneProgress": true,
                "showMessage": {"messageActionItem": {"additionalPropertiesSupport": false}},
            },
            "workspace": {
                "applyEdit": true,
                "workspaceEdit": {"documentChanges": true, "failureHandling": "abort"},
                "configuration": true,
                "workspaceFolders": true,
                "didChangeConfiguration": {"dynamicRegistration": true},
                "didChangeWatchedFiles": {"dynamicRegistration": true, "relativePatternSupport": true},
                // Step 7: Search Everywhere, the commands of code actions.
                "symbol": {"symbolKind": {"valueSet": (1..=26).collect::<Vec<_>>()}},
                "executeCommand": {},
            },
            "textDocument": {
                "synchronization": {
                    "dynamicRegistration": false,
                    "willSave": false,
                    "willSaveWaitUntil": false,
                    "didSave": true,
                },
                "completion": {
                    "contextSupport": true,
                    "completionItem": {
                        // Some servers complete only for clients that take them (vscode-json-languageserver 1.3.4).
                        "snippetSupport": true,
                        "commitCharactersSupport": false,
                        "documentationFormat": markup,
                        "deprecatedSupport": true,
                        "preselectSupport": true,
                        "tagSupport": {"valueSet": [1]},
                        "insertReplaceSupport": true,
                        "labelDetailsSupport": true,
                        "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]},
                    },
                    "completionItemKind": {"valueSet": (1..=25).collect::<Vec<_>>()},
                },
                "hover": {"contentFormat": markup},
                "signatureHelp": {
                    "contextSupport": true,
                    "signatureInformation": {
                        "documentationFormat": markup,
                        "parameterInformation": {"labelOffsetSupport": true},
                        "activeParameterSupport": true,
                    },
                },
                // Step 7 (NAV-3, NAV-4, NAV-5, ED-6).
                "definition": {"linkSupport": true},
                "implementation": {"linkSupport": true},
                "typeDefinition": {"linkSupport": true},
                "references": {},
                "documentHighlight": {},
                "inlayHint": {},
                "callHierarchy": {},
                "typeHierarchy": {},
                "rename": {"prepareSupport": true},
                "codeAction": {
                    "codeActionLiteralSupport": {"codeActionKind": {
                        "valueSet": ["quickfix", "refactor", "source", "source.organizeImports"],
                    }},
                    "isPreferredSupport": true,
                    "disabledSupport": true,
                    "dataSupport": true,
                    "resolveSupport": {"properties": ["edit"]},
                },
                "formatting": {},
                "documentSymbol": {
                    "hierarchicalDocumentSymbolSupport": true,
                    "symbolKind": {"valueSet": (1..=26).collect::<Vec<_>>()},
                },
                // Asked for: the server does not push them (probes of step 7).
                "diagnostic": {
                    "dynamicRegistration": false,
                    "relatedDocumentSupport": false,
                    "relatedInformation": true,
                    "tagSupport": {"valueSet": [1, 2]},
                    "codeDescriptionSupport": false,
                    "dataSupport": false,
                },
            },
        },
    })
}
