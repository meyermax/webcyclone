//! A built-in plugin for a small language server: the example of `docs/plans/stage-2/api-guide.md` and
//! the plugin of the scenarios in `contract.rs`. A test checks that the code in the guide is the code here.
//!
//! Like a crate in `crates/builtin` it sees nothing but the plugin API (AR-3).
//!
//! The protocol of the server is lines: `complete 7 3:14`, `cancel 7`, `7 first second`.

use std::{
    collections::{BTreeMap, HashMap},
    future::poll_fn,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Poll, Waker},
};

use webcyclone_plugin_api::{
    BoxFuture, Handlers, Host, Plugin,
    background::BackgroundTask,
    background_handler::BackgroundHandler,
    command_handler::CommandHandler,
    commands::{Argument, Command},
    diagnostics::{Diagnostic, Severity},
    document_handler::DocumentHandler,
    documents::{Document, DocumentChange, DocumentEdits, DocumentEvent},
    downloads::{Download, DownloadContent},
    errors::ApiError,
    icons::Icon,
    language_handler::LanguageHandler,
    languages::{
        CodeAction, CodeActionKind, CompletionDetails, CompletionItem, CompletionList,
        DocumentSymbol, Feature, HoverText, Indentation, LanguageProvider, Location, Place,
        RenameTarget, SignatureHelp, SymbolKind, Target,
    },
    listeners::{DocumentListener, ProjectListener},
    manifest::{Contribution, Manifest, StringResource},
    notifications::{Notification, NotificationAction},
    positions::{self, Lines},
    processes::{Process, ProcessCommand, ProcessOutput},
    project::{EntryKind, ProjectEvent},
    project_handler::ProjectHandler,
    search::{SearchKind, SearchQuery, SearchResult, SearchSource, SearchTarget},
    search_handler::SearchHandler,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    text::{Position, Range, Span, TextEdit},
    texts::{Message, MessageArgument},
    tool_window_handler::ToolWindowHandler,
    tool_windows::{self, ContentKind, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
};

const PROVIDER: &str = "mini.typescript";
const FILES: &str = "mini.files";
const STATUS: &str = "mini.server";
const MISSING: &str = "mini.missing";
const CONVERSATION: &str = "mini.conversation";
const INSTALLATION: &str = "mini.installation";
const SERVER: &str = "mini.server";
const PACKAGE: &str = "mini.package";
const USAGES: &str = "mini.usages";
const FIND_USAGES: &str = "mini.find-usages";
const INSTALL: &str = "mini.install";

/// The server of the project, if it has one.
const SERVER_OF_PROJECT: &str = "node_modules/mini/server";

/// How long the server may take to say hello.
const HELLO: u32 = 2_000;

pub fn plugin(host: Host) -> Plugin {
    let mini = Arc::new(Mini {
        host,
        state: Mutex::default(),
    });
    Plugin {
        manifest: Manifest {
            id: "mini".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: "0.2.0".into(),
            contributions: contributions(),
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("language.en.toml").into(),
            }],
        },
        handlers: Handlers {
            command_handler: Some(mini.clone()),
            tool_window_handler: Some(mini.clone()),
            document_handler: Some(mini.clone()),
            project_handler: Some(mini.clone()),
            language_handler: Some(mini.clone()),
            search_handler: Some(mini.clone()),
            background_handler: Some(mini),
            ..Handlers::default()
        },
    }
}

fn contributions() -> Vec<Contribution> {
    vec![
        DocumentListener {
            languages: vec!["typescript".into()],
        }
        .into(),
        ProjectListener { file_changes: true }.into(),
        LanguageProvider {
            id: PROVIDER.into(),
            languages: vec!["typescript".into()],
            features: vec![Feature::Completion, Feature::Usages, Feature::Rename],
            completion_triggers: vec![".".into()],
            signature_triggers: Vec::new(),
        }
        .into(),
        SearchSource {
            id: FILES.into(),
            kind: SearchKind::Files,
        }
        .into(),
        StatusItem {
            id: STATUS.into(),
            side: Side::Right,
            order: 15,
        }
        .into(),
        Notification {
            id: MISSING.into(),
            severity: Severity::Warning,
            text_key: "server.missing".into(),
            actions: vec![
                NotificationAction {
                    title_key: "server.install".into(),
                    command: INSTALL.into(),
                },
                NotificationAction {
                    title_key: "server.trust".into(),
                    command: "app.trust-project".into(),
                },
            ],
        }
        .into(),
        BackgroundTask {
            id: CONVERSATION.into(),
            at_start: false,
        }
        .into(),
        BackgroundTask {
            id: INSTALLATION.into(),
            at_start: false,
        }
        .into(),
        Process { id: SERVER.into() }.into(),
        Download {
            id: PACKAGE.into(),
            url: "https://registry.example.org/mini-server-7.0.2.tgz".into(),
            sha512: SHA512.into(),
            content: DownloadContent::TarGz,
        }
        .into(),
        ToolWindow {
            id: USAGES.into(),
            title_key: "usages".into(),
            location: tool_windows::Location::Bottom,
            content: ContentKind::Tree,
            open_at_start: false,
        }
        .into(),
        command(FIND_USAGES, "commands.find-usages"),
        command(INSTALL, "commands.install"),
    ]
}

/// `dist.integrity` of the package without `sha512-`.
pub const SHA512: &str =
    "8FYau96o3NKOhbjKi/qNvG/W5jhzxkbdm5sj9AbZ/5T5sWqn3hJgLfGx27sRKZWTvyzCP8dLRBTf5tBTSRVUNA==";

fn command(id: &str, title_key: &str) -> Contribution {
    Command {
        id: id.into(),
        title_key: title_key.into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
}

struct Mini {
    host: Host,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// From the start of the conversation to its end.
    is_talking: bool,
    /// The process, when it has said hello.
    server: Option<u32>,
    /// The version of each document the server has.
    sent: BTreeMap<String, u32>,
    last_request: u64,
    waiting: HashMap<u64, Waiting>,
    usages: Vec<Location>,
}

/// A request to the server that has no answer yet.
#[derive(Default)]
struct Waiting {
    answer: Option<String>,
    waker: Option<Waker>,
}

impl Mini {
    /// Not held across an `await`.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, server: u32, line: &str) -> Result<(), ApiError> {
        let sent = self
            .host
            .processes
            .write(server, format!("{line}\n").into_bytes());
        if let Err(error) = &sent
            && error.code == "processes.queue-full"
        {
            // It does not read: the conversation ends, and with it what waits.
            self.host.processes.kill(server)?;
        }
        sent
    }

    fn show(&self, message: Message, level: StatusLevel) -> Result<(), ApiError> {
        let status = Status {
            text: message,
            tooltip: None,
            level,
            command: None,
        };
        self.host.status_bar.update(STATUS.into(), Some(status))
    }
}

// The documents.

impl DocumentHandler for Mini {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                DocumentEvent::Opened(document) => {
                    self.opened(&document)?;
                    // The first document starts the server.
                    self.talk()
                }
                DocumentEvent::Changed(change) => self.changed(change),
                DocumentEvent::Saved(_) => Ok(()),
                DocumentEvent::Closed(path) => self.closed(&path),
                DocumentEvent::Lost => self.send_everything(),
            }
        })
    }
}

impl Mini {
    /// The text and its version are taken under the lock: no change comes between.
    fn opened(&self, document: &Document) -> Result<(), ApiError> {
        let mut state = self.state();
        let Some(text) = self.host.documents.text(document.path.clone()) else {
            return Ok(()); // closed already
        };
        self.check(&document.path, text.version, &text.text)?;
        let Some(server) = state.server else {
            return Ok(()); // it gets everything when it has said hello
        };
        state.sent.insert(document.path.clone(), text.version);
        let line = format!(
            "open {} {}",
            document.path,
            positions::utf16_len(&text.text)
        );
        self.send(server, &line)
    }

    fn changed(&self, change: DocumentChange) -> Result<(), ApiError> {
        let DocumentChange {
            path,
            previous_version,
            version,
            edits,
        } = change;
        if let Some(text) = self.host.documents.text(path.clone()) {
            self.check(&path, text.version, &text.text)?;
        }
        let mut state = self.state();
        let Some(server) = state.server else {
            return Ok(());
        };
        let known = state.sent.get(&path).copied();
        if known.is_some_and(|known| version <= known) {
            return Ok(()); // the text had it already
        }
        match edits {
            Some(edits) if known == Some(previous_version) => {
                state.sent.insert(path.clone(), version);
                // The ranges are what the server understands.
                for TextEdit { range, new_text } in edits {
                    let new_text = new_text.replace('\n', "\\n");
                    self.send(server, &format!("change {path} {range} {new_text}"))?;
                }
                Ok(())
            }
            _ => self.send_text(&mut state, server, &path),
        }
    }

    fn closed(&self, path: &str) -> Result<(), ApiError> {
        let mut state = self.state();
        let was_sent = state.sent.remove(path).is_some();
        match state.server {
            Some(server) if was_sent => self.send(server, &format!("close {path}")),
            _ => Ok(()),
        }
    }

    /// The server gets what is open now, whatever it had.
    fn send_everything(&self) -> Result<(), ApiError> {
        let mut state = self.state();
        let Some(server) = state.server else {
            return Ok(());
        };
        let mut sent = std::mem::take(&mut state.sent);
        for document in self.host.documents.open_documents() {
            if document.language == "typescript" {
                self.send_text(&mut state, server, &document.path)?;
                sent.remove(&document.path);
            }
        }
        // What it had and what is not open any more.
        for path in sent.into_keys() {
            self.send(server, &format!("close {path}"))?;
        }
        Ok(())
    }

    fn send_text(&self, state: &mut State, server: u32, path: &str) -> Result<(), ApiError> {
        let Some(text) = self.host.documents.text(path.to_owned()) else {
            return Ok(());
        };
        state.sent.insert(path.to_owned(), text.version);
        let line = format!("open {path} {}", positions::utf16_len(&text.text));
        self.send(server, &line)
    }

    /// Every `TODO` is a problem.
    fn check(&self, path: &str, version: u32, text: &str) -> Result<(), ApiError> {
        let lines = Lines::new(text);
        let found = text.match_indices("TODO").map(|(start, todo)| Diagnostic {
            range: lines.range(text, start..start + todo.len()),
            severity: Severity::Warning,
            message: "something is to be done".into(),
            code: Some("todo".into()),
            source: Some("mini".into()),
            tags: Vec::new(),
        });
        self.host.diagnostics.publish(
            PROVIDER.into(),
            path.to_owned(),
            Some(version),
            found.collect(),
        )
    }
}

// The server.

impl BackgroundHandler for Mini {
    fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match task.as_str() {
                CONVERSATION => self.conversation().await,
                INSTALLATION => {
                    self.host.downloads.fetch(PACKAGE.into()).await?;
                    self.talk()
                }
                _ => Err(unexpected(&task)),
            }
        })
    }
}

impl Mini {
    /// Starts the conversation unless there is one. A task that is started while it runs is run once more:
    /// without the question a server that ends would be started again for every document that was opened.
    fn talk(&self) -> Result<(), ApiError> {
        let was_talking = std::mem::replace(&mut self.state().is_talking, true);
        match was_talking {
            true => Ok(()),
            false => self.host.background.start(CONVERSATION.into()),
        }
    }

    async fn conversation(&self) -> Result<(), ApiError> {
        let ended = match self.program().await {
            Ok(Some(program)) => self.converse(program).await,
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        };
        // Whatever happened, nothing waits for the server, and the next document starts it.
        let waiting = {
            let mut state = self.state();
            state.is_talking = false;
            state.server = None;
            state.sent.clear();
            std::mem::take(&mut state.waiting)
        };
        for waker in waiting.into_values().filter_map(|waiting| waiting.waker) {
            waker.wake();
        }
        ended
    }
}

impl Mini {
    /// The server of the project if it is trusted, otherwise the one that was downloaded. Without any the
    /// user is asked.
    async fn program(&self) -> Result<Option<String>, ApiError> {
        let of_project = self.host.project.read_directory("node_modules/mini".into());
        let has_one = of_project.await.is_ok_and(|entries| !entries.is_empty());
        if has_one && self.host.project.is_trusted() {
            return Ok(Some(SERVER_OF_PROJECT.to_owned()));
        }
        if let Some(directory) = self.host.downloads.find(PACKAGE.into()).await? {
            return Ok(Some(format!("{directory}/server")));
        }
        let language = MessageArgument {
            name: "language".into(),
            value: "TypeScript".into(),
        };
        self.host
            .notifications
            .show(MISSING.into(), vec![language])?;
        Ok(None)
    }

    async fn converse(&self, program: String) -> Result<(), ApiError> {
        let ended = self.talk_to(program).await;
        self.show(Message::new("status.failed"), StatusLevel::Error)?;
        ended
    }

    async fn talk_to(&self, program: String) -> Result<(), ApiError> {
        self.host.notifications.hide(MISSING.into())?;
        self.show(Message::new("status.starting"), StatusLevel::Busy)?;
        let command = ProcessCommand {
            program,
            arguments: vec!["--stdio".into()],
            directory: None,
            environment: Vec::new(),
        };
        let server = self.host.processes.start(SERVER.into(), command).await?;
        self.send(server, "hello")?;
        let mut unread = Vec::new();
        let hello = self.listen(server, &mut unread, |state| state.server.is_some());
        match first(hello, self.host.background.sleep(HELLO)).await {
            Some(hello) => {
                if !hello? {
                    return Ok(()); // it has exited
                }
            }
            None => self.host.processes.kill(server)?,
        }
        self.listen(server, &mut unread, |_| false).await?;
        Ok(())
    }

    /// Reads what the server says until it is enough or the process has exited: then the answer is no.
    async fn listen(
        &self,
        server: u32,
        unread: &mut Vec<u8>,
        is_enough: impl Fn(&State) -> bool,
    ) -> Result<bool, ApiError> {
        while !is_enough(&self.state()) {
            match self.host.processes.read(server).await? {
                ProcessOutput::Standard(bytes) => unread.extend(bytes),
                ProcessOutput::Error(_) => {}
                ProcessOutput::Exited(_) => return Ok(false),
            }
            // A line may come in parts, also a character.
            while let Some(end) = unread.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = unread.drain(..=end).collect();
                self.heard(server, String::from_utf8_lossy(&line).trim())?;
            }
        }
        Ok(true)
    }

    fn heard(&self, server: u32, line: &str) -> Result<(), ApiError> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "hello" {
            self.state().server = Some(server);
            let ready = Message::new("status.ready").with("version", rest);
            self.show(ready, StatusLevel::Normal)?;
            return self.send_everything();
        }
        let mut state = self.state();
        let waiting = word.parse().ok().and_then(|id| state.waiting.get_mut(&id));
        // An answer to a request that was cancelled is for nobody.
        if let Some(waiting) = waiting {
            waiting.answer = Some(rest.to_owned());
            if let Some(waker) = waiting.waker.take() {
                waker.wake();
            }
        }
        Ok(())
    }

    /// Asks the server. Dropping the future cancels the request.
    async fn ask(&self, question: &str) -> Result<String, ApiError> {
        let request = {
            let mut state = self.state();
            let server = state.server.ok_or_else(no_server)?;
            state.last_request += 1;
            let id = state.last_request;
            state.waiting.insert(id, Waiting::default());
            let request = Request {
                mini: self,
                server,
                id,
            };
            drop(state);
            self.send(server, &format!("{question} {id}"))?;
            request
        };
        let answer = poll_fn(|cx| {
            let mut state = self.state();
            let Some(waiting) = state.waiting.get_mut(&request.id) else {
                return Poll::Ready(Err(no_server()));
            };
            match waiting.answer.take() {
                Some(answer) => Poll::Ready(Ok(answer)),
                None => {
                    waiting.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        });
        let answer = answer.await?;
        self.state().waiting.remove(&request.id);
        Ok(answer)
    }
}

/// A request the server may be working on.
struct Request<'a> {
    mini: &'a Mini,
    server: u32,
    id: u64,
}

impl Drop for Request<'_> {
    fn drop(&mut self) {
        // One with an answer does not wait any more.
        if self.mini.state().waiting.remove(&self.id).is_some() {
            let _ = self.mini.send(self.server, &format!("cancel {}", self.id));
        }
    }
}

/// What ends first; `None` if it is the limit.
async fn first<T>(
    future: impl Future<Output = T>,
    mut limit: impl Future<Output = ()> + Unpin,
) -> Option<T> {
    let mut future = pin!(future);
    poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(output) => Poll::Ready(Some(output)),
        Poll::Pending => pin!(&mut limit).poll(cx).map(|()| None),
    })
    .await
}

impl ProjectHandler for Mini {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match event {
                ProjectEvent::TrustChanged(true) => self.talk(),
                ProjectEvent::FilesChanged(files) => {
                    let Some(server) = self.state().server else {
                        return Ok(());
                    };
                    let paths = files.into_iter().map(|file| file.path);
                    let paths = paths.collect::<Vec<_>>().join(" ");
                    self.send(server, &format!("files {paths}"))
                }
                ProjectEvent::TrustChanged(false) | ProjectEvent::Rescan => Ok(()),
            }
        })
    }
}

// The language.

impl LanguageHandler for Mini {
    fn complete(
        &self,
        _provider: String,
        place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<CompletionList, ApiError>> {
        Box::pin(async move {
            let question = format!("complete {} {}", place.document.path, place.position);
            let answer = self.ask(&question).await?;
            let items = answer.split_whitespace().map(|name| CompletionItem {
                label: name.into(),
                kind: SymbolKind::Property,
                detail: None,
                origin: None,
                filter_text: None,
                sort_text: None,
                edit: None,
                preselected: false,
                deprecated: false,
                data: format!("import {name}"),
            });
            Ok(CompletionList {
                items: items.collect(),
                incomplete: false,
            })
        })
    }

    fn resolve_completion(
        &self,
        _provider: String,
        _document: Document,
        data: String,
    ) -> BoxFuture<'_, Result<CompletionDetails, ApiError>> {
        Box::pin(async move {
            let top = Range::at(Position::new(0, 0));
            Ok(CompletionDetails {
                detail: None,
                documentation: Some(format!("`{data}`")),
                additional_edits: vec![TextEdit::new(top, format!("{data};\n"))],
            })
        })
    }

    fn locate(
        &self,
        _provider: String,
        place: Place,
        _target: Target,
    ) -> BoxFuture<'_, Result<Vec<Location>, ApiError>> {
        Box::pin(async move {
            let (word, _) = self.word(&place.document.path, place.position).await?;
            self.usages_of(&word).await
        })
    }

    fn prepare_rename(
        &self,
        _provider: String,
        place: Place,
    ) -> BoxFuture<'_, Result<Option<RenameTarget>, ApiError>> {
        Box::pin(async move {
            let (word, range) = self.word(&place.document.path, place.position).await?;
            Ok((!word.is_empty()).then_some(RenameTarget {
                range,
                placeholder: word,
            }))
        })
    }

    fn rename(
        &self,
        _provider: String,
        place: Place,
        new_name: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move {
            let (word, _) = self.word(&place.document.path, place.position).await?;
            let mut edits = Vec::new();
            for path in self.files_in(String::new()).await? {
                let (version, text) = self.text_of(&path).await?;
                let lines = Lines::new(&text);
                let in_file = text.match_indices(&word).map(|(start, word)| {
                    let range = lines.range(&text, start..start + word.len());
                    TextEdit::new(range, new_name.clone())
                });
                let in_file: Vec<_> = in_file.collect();
                if !in_file.is_empty() {
                    edits.push(DocumentEdits {
                        path,
                        version,
                        edits: in_file,
                    });
                }
            }
            Ok(edits)
        })
    }

    fn hover(
        &self,
        provider: String,
        _place: Place,
    ) -> BoxFuture<'_, Result<Option<HoverText>, ApiError>> {
        Box::pin(async move { Err(unexpected(&provider)) })
    }

    fn signatures(
        &self,
        provider: String,
        _place: Place,
        _trigger: Option<String>,
    ) -> BoxFuture<'_, Result<Option<SignatureHelp>, ApiError>> {
        Box::pin(async move { Err(unexpected(&provider)) })
    }

    fn code_actions(
        &self,
        provider: String,
        _document: Document,
        _range: Range,
        _kind: Option<CodeActionKind>,
    ) -> BoxFuture<'_, Result<Vec<CodeAction>, ApiError>> {
        Box::pin(async move { Err(unexpected(&provider)) })
    }

    fn resolve_code_action(
        &self,
        provider: String,
        _document: Document,
        _data: String,
    ) -> BoxFuture<'_, Result<Vec<DocumentEdits>, ApiError>> {
        Box::pin(async move { Err(unexpected(&provider)) })
    }

    fn format(
        &self,
        provider: String,
        _document: Document,
        _indentation: Indentation,
    ) -> BoxFuture<'_, Result<Option<Vec<TextEdit>>, ApiError>> {
        Box::pin(async move { Err(unexpected(&provider)) })
    }

    fn document_symbols(
        &self,
        provider: String,
        _document: Document,
    ) -> BoxFuture<'_, Result<Vec<DocumentSymbol>, ApiError>> {
        Box::pin(async move { Err(unexpected(&provider)) })
    }
}

impl Mini {
    /// The word at a position and where it is.
    async fn word(&self, path: &str, position: Position) -> Result<(String, Range), ApiError> {
        let text = self.host.documents.read(path.to_owned()).await?;
        let lines = Lines::new(&text);
        let at = lines.offset(&text, position);
        let is_part = |character: char| character.is_alphanumeric() || character == '_';
        let start = text[..at].trim_end_matches(is_part).len();
        let end = text.len() - text[at..].trim_start_matches(is_part).len();
        let range = lines.range(&text, start..end);
        Ok((text[start..end].to_owned(), range))
    }

    /// The text of a file and, if it is open, the version it belongs to: taken together, so that edits made
    /// for it are refused when the user typed meanwhile.
    async fn text_of(&self, path: &str) -> Result<(Option<u32>, String), ApiError> {
        match self.host.documents.text(path.to_owned()) {
            Some(open) => Ok((Some(open.version), open.text)),
            None => Ok((None, self.host.documents.read(path.to_owned()).await?)),
        }
    }

    /// In every file of the project, open or not.
    async fn usages_of(&self, word: &str) -> Result<Vec<Location>, ApiError> {
        let mut usages = Vec::new();
        for path in self.files_in(String::new()).await? {
            let text = self.host.documents.read(path.clone()).await?;
            let lines = Lines::new(&text);
            usages.extend(text.match_indices(word).map(|(start, _)| Location {
                path: path.clone(),
                range: lines.range(&text, start..start + word.len()),
            }));
        }
        Ok(usages)
    }

    /// The paths of the files in a directory, but not in `node_modules`.
    async fn files_in(&self, directory: String) -> Result<Vec<String>, ApiError> {
        let mut files = Vec::new();
        let mut directories = vec![directory];
        while let Some(directory) = directories.pop() {
            let mut entries = self.host.project.read_directory(directory.clone()).await?;
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            for entry in entries {
                let path = match directory.as_str() {
                    "" => entry.name,
                    directory => format!("{directory}/{}", entry.name),
                };
                match entry.kind {
                    EntryKind::File => files.push(path),
                    EntryKind::Directory if path != "node_modules" => directories.push(path),
                    EntryKind::Directory | EntryKind::Other => {}
                }
            }
        }
        Ok(files)
    }
}

// Find Usages.

impl CommandHandler for Mini {
    fn run(&self, command: String, _args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            match command.as_str() {
                FIND_USAGES => self.find_usages().await,
                // A download takes longer than a command may.
                INSTALL => self.host.background.start(INSTALLATION.into()),
                _ => Err(unexpected(&command)),
            }
        })
    }
}

impl Mini {
    async fn find_usages(&self) -> Result<(), ApiError> {
        let Some(active) = self.host.documents.active() else {
            return Ok(());
        };
        let (word, _) = self.word(&active.path, active.caret).await?;
        let usages = self.usages_of(&word).await?;
        self.state().usages = usages;
        self.host.tool_windows.refresh(USAGES.into(), None)?;
        self.host.tool_windows.show(USAGES.into(), true)
    }
}

impl ToolWindowHandler for Mini {
    fn tree_children(
        &self,
        _window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(async move {
            let usages = self.state().usages.clone();
            let Some(file) = parent else {
                return Ok(files(&usages));
            };
            let text = self.host.documents.read(file.clone()).await?;
            Ok(places(&usages, &file, &text))
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let ToolWindowEvent::Activated(node) = event else {
                return Ok(());
            };
            // The id of a place is its number; a file has its path.
            let usage = node
                .parse::<usize>()
                .ok()
                .and_then(|number| self.state().usages.get(number).cloned());
            let arguments = match usage {
                Some(usage) => usage.open_arguments(),
                None => vec![Argument::new("path", node)],
            };
            self.host
                .commands
                .execute("editor.open-file".into(), arguments)
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move { Err(unexpected(&window)) })
    }
}

fn files(usages: &[Location]) -> Vec<TreeNode> {
    let mut counts = BTreeMap::<&str, usize>::new();
    for usage in usages {
        *counts.entry(&usage.path).or_default() += 1;
    }
    let nodes = counts.into_iter().map(|(path, count)| TreeNode {
        detail: Some(count.to_string()),
        icon: Some(Icon::File(path.into())),
        expandable: true,
        expanded: true,
        ..TreeNode::new(path, path)
    });
    nodes.collect()
}

fn places(usages: &[Location], file: &str, text: &str) -> Vec<TreeNode> {
    let lines = Lines::new(text);
    let numbered = usages.iter().enumerate();
    let in_file = numbered.filter(|(_, usage)| usage.path == file);
    let nodes = in_file.map(|(number, usage)| {
        let Range { start, end } = usage.range;
        let line = lines.line(text, start.line as usize).unwrap_or_default();
        TreeNode {
            matches: vec![Span {
                start: start.character,
                end: end.character,
            }],
            detail: Some((start.line + 1).to_string()),
            ..TreeNode::new(number.to_string(), &text[line])
        }
    });
    nodes.collect()
}

// Search Everywhere.

impl SearchHandler for Mini {
    fn search(&self, _source: String, query: SearchQuery) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let wanted = query.text.to_lowercase();
            let files = self.files_in(String::new()).await?;
            for part in files.chunks(2) {
                let found = part.iter().filter_map(|path| found(path, &wanted));
                if !self.host.search.add(query.run, found.collect())? {
                    return Ok(()); // cancelled, or there is enough
                }
                // Gives the thread back: a search that is cancelled ends here.
                self.host.background.sleep(1).await;
            }
            Ok(())
        })
    }
}

fn found(path: &str, wanted: &str) -> Option<SearchResult> {
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    let start = name.to_lowercase().find(wanted)?;
    let before = positions::utf16_len(&name[..start]);
    Some(SearchResult {
        label: name.into(),
        matches: vec![Span {
            start: before,
            end: before + positions::utf16_len(wanted),
        }],
        detail: (!directory.is_empty()).then(|| directory.into()),
        icon: Some(Icon::File(name.into())),
        // The start of the name is better.
        rank: -i32::try_from(before).unwrap_or(i32::MAX),
        target: SearchTarget::File(path.into()),
    })
}

fn no_server() -> ApiError {
    ApiError {
        code: "mini.no-server".into(),
        place: "plugin mini".into(),
        message: "the server is not running".into(),
        expected: "a server that runs".into(),
        fix: "install the server".into(),
    }
}

/// The core calls only what the manifest contributes, so this is a defect of the plugin.
fn unexpected(id: &str) -> ApiError {
    ApiError {
        code: "mini.unexpected-call".into(),
        place: format!("plugin mini, {id}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers agree".into(),
    }
}
