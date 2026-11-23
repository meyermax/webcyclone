//! The language server as the application sees it: one GPUI entity that owns
//! the client, keeps the open documents in sync, reports into the Log panel
//! and restarts a crashed server a limited number of times (REL-1).
//!
//! Everything here runs on the main thread and only queues work: the client
//! does its I/O in background tasks and the event pump below is an async
//! task, so nothing waits for the server (AR-4).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use async_io::Timer;
use gpui_kit::component::input::{EditorState, InputEditsEvent, Rope};
use gpui_kit::{
    App, Context, Entity, EventEmitter, SharedString, Subscription, Task, WeakEntity, Window,
};
use lsp_types::{
    DidCloseTextDocumentParams, TextDocumentIdentifier, Uri,
    notification::{DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument},
};

use super::{
    absolute,
    client::{ClientConfig, ClientEvent, LspClient, ServerState, Spawner},
    convert::completion_highlight,
    providers::{DocumentProvider, show_document_hook},
    sync::DocumentSync,
    uri::path_to_uri,
};

/// A crashed server is started again at most this many times in a row.
pub const MAX_RESTARTS: u32 = 3;
/// Pause before the first restart; doubles with every further attempt.
const RESTART_DELAY: Duration = Duration::from_millis(500);
/// A server that ran this long before failing gets a fresh set of attempts.
const STABLE_AFTER: Duration = Duration::from_secs(60);

/// Opens a file in a tab and puts the caret at the given position (UTF-16
/// column, as the server sent it). Provided by the workspace.
pub type OpenDocument = Rc<dyn Fn(PathBuf, Option<lsp_types::Position>, &mut Window, &mut App)>;

/// How long a server may take to shut down politely when the application
/// quits, before it is killed. GPUI exits after `SHUTDOWN_TIMEOUT` (200 ms);
/// the rest of it is the margin for a late thread wake-up on a busy machine
/// and for a just-started process that is not signalled yet.
pub const QUIT_GRACE: Duration = Duration::from_millis(50);
const _: () = assert!(QUIT_GRACE.as_millis() * 4 <= gpui_kit::SHUTDOWN_TIMEOUT.as_millis());

/// One line for the Log panel.
pub struct LspLogLine(pub SharedString);

/// LSP language id for a path, or `None` if the TypeScript server does not handle it.
pub fn language_id(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "ts" | "mts" | "cts" => Some("typescript"),
        "tsx" => Some("typescriptreact"),
        "js" | "mjs" | "cjs" => Some("javascript"),
        "jsx" => Some("javascriptreact"),
        _ => None,
    }
}

struct OpenDocumentState {
    sync: DocumentSync,
    editor: WeakEntity<EditorState>,
    _edits: Subscription,
}

pub struct LanguageService {
    /// `None`: the language server is switched off.
    config: Option<ClientConfig>,
    open_document: OpenDocument,
    client: Option<LspClient>,
    /// Counts started servers; events of older ones are ignored.
    generation: u64,
    restarts: u32,
    running_since: Option<Instant>,
    documents: HashMap<PathBuf, OpenDocumentState>,
    _event_pump: Option<Task<()>>,
    _restart: Option<Task<()>>,
}

impl EventEmitter<LspLogLine> for LanguageService {}

impl LanguageService {
    /// `config` is the server to run for this project; `None` switches the
    /// language server off.
    pub fn new(
        config: Option<ClientConfig>,
        open_document: OpenDocument,
        cx: &mut Context<Self>,
    ) -> Self {
        // GPUI waits `SHUTDOWN_TIMEOUT` (200 ms) for this future and then
        // exits. A healthy server answers `shutdown` and leaves in a few
        // milliseconds; a hung or stopped one is killed after `QUIT_GRACE`,
        // by a watchdog thread, so it does not outlive the application.
        cx.on_app_quit(|this: &mut Self, _| {
            let shutdown = this
                .client
                .take()
                .map(|client| client.shutdown_before_exit(QUIT_GRACE));
            async move {
                if let Some(shutdown) = shutdown {
                    shutdown.await;
                }
            }
        })
        .detach();

        Self {
            config,
            open_document,
            client: None,
            generation: 0,
            restarts: 0,
            running_since: None,
            documents: HashMap::new(),
            _event_pump: None,
            _restart: None,
        }
    }

    /// State of the current server, `None` before the first start.
    #[cfg(test)]
    pub fn state(&self) -> Option<ServerState> {
        self.client.as_ref().map(LspClient::state)
    }

    /// The current server, `None` before the first start. The bench mode
    /// reads its state and process id.
    pub fn client(&self) -> Option<&LspClient> {
        self.client.as_ref()
    }

    #[cfg(test)]
    pub fn restarts(&self) -> u32 {
        self.restarts
    }

    /// Connects an editor to the server: `didOpen` now, `didChange` on every
    /// edit, completion and definition providers on the editor. Does nothing
    /// for files the server does not handle. Starts the server on first use.
    pub fn attach(&mut self, path: &Path, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let Some(language_id) = language_id(path) else {
            return;
        };
        if self.config.is_none() {
            return;
        }
        let path = absolute(path);
        let Some(uri) = path_to_uri(&path) else {
            self.log(format!("no file URI for {}", path.display()), cx);
            return;
        };
        if self.client.is_none() {
            self.start(cx);
        }

        // The same file opened again (its tab was closed): the old copy goes first.
        self.close(&path);

        let sync = DocumentSync::new(uri, language_id, editor.read(cx).text().clone());
        if let Some(client) = &self.client {
            client.notify_lazy::<DidOpenTextDocument, _>(sync.did_open());
        }
        let edits = cx.subscribe(editor, {
            let path = path.clone();
            move |this, _, event: &InputEditsEvent, _| this.on_edits(&path, event)
        });
        self.documents.insert(
            path.clone(),
            OpenDocumentState {
                sync,
                editor: editor.downgrade(),
                _edits: edits,
            },
        );

        let provider = Rc::new(DocumentProvider::new(cx.weak_entity(), path));
        let show_document = show_document_hook(self.open_document.clone());
        editor.update(cx, |state, cx| {
            let lsp = state.lsp_mut();
            lsp.completion_provider = Some(provider.clone());
            lsp.definition_provider = Some(provider);
            lsp.show_document = Some(show_document);
            lsp.set_completion_highlighter(Rc::new(completion_highlight));
            cx.notify();
        });
    }

    /// The client and document URI for a request about `path`, or `None`
    /// when the request should not be sent: no usable server, or the request
    /// is stale.
    ///
    /// `request_text` is the text the editor had when it asked. The editor
    /// does not cancel an outdated provider call before our task runs (its
    /// own task holding ours is dropped later), so by now the user may have
    /// typed on. Such a request is skipped: its answer would be discarded by
    /// the editor anyway, and its positions belong to a text that is gone.
    ///
    /// The server's copy normally equals the editor's text already. If an
    /// edit event was missed, the editor's current text is sent in full
    /// before the request; the request's own text is never used for that.
    pub fn client_for(
        &mut self,
        path: &Path,
        request_text: &Rope,
        cx: &App,
    ) -> Option<(LspClient, Uri)> {
        let client = self.client.clone()?;
        if client.state().is_terminal() {
            return None;
        }
        let document = self.documents.get_mut(path)?;
        let editor = document.editor.upgrade()?;
        let current = editor.read(cx).text();
        // Comparing lengths is O(1) and catches typing; comparing whole ropes
        // on every keystroke of a large file is not worth it.
        if current.len() != request_text.len() {
            return None;
        }
        if document.sync.server_len() != current.len() {
            client.notify::<DidChangeTextDocument>(document.sync.resync(current));
        }
        Some((client, document.sync.uri().clone()))
    }

    fn on_edits(&mut self, path: &Path, event: &InputEditsEvent) {
        let Some(document) = self.documents.get_mut(path) else {
            return;
        };
        // The tracked text advances even without a server, so a later
        // restart opens the document with what the editor really has.
        if let Some(change) = document.sync.did_change(event.edits())
            && let Some(client) = &self.client
        {
            client.notify::<DidChangeTextDocument>(change);
        }
    }

    fn close(&mut self, path: &Path) {
        if let Some(document) = self.documents.remove(path)
            && let Some(client) = &self.client
        {
            client.notify::<DidCloseTextDocument>(DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier {
                    uri: document.sync.uri().clone(),
                },
            });
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.config.clone() else {
            return;
        };
        self.generation += 1;
        let generation = self.generation;

        let executor = cx.background_executor().clone();
        let spawner: Spawner = Arc::new(move |task| executor.spawn(task).detach());
        let (client, events) = LspClient::start(config, spawner);
        self.client = Some(client);
        self.running_since = None;

        // Forwards client events to this entity. `recv` is awaited by the
        // executor; the main thread is never parked on it.
        self._event_pump = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let alive = this
                    .update(cx, |this, cx| this.on_client_event(generation, event, cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));
    }

    fn on_client_event(&mut self, generation: u64, event: ClientEvent, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        match event {
            ClientEvent::Log(line) => self.log(line, cx),
            ClientEvent::State(state) => {
                self.log(describe(&state), cx);
                match state {
                    ServerState::Running => {
                        self.running_since.get_or_insert_with(Instant::now);
                    }
                    ServerState::Failed { restartable, .. } => self.on_failure(restartable, cx),
                    _ => {}
                }
            }
        }
    }

    fn on_failure(&mut self, restartable: bool, cx: &mut Context<Self>) {
        if !restartable {
            self.log(
                "language server will not be restarted; if its binary is missing, \
                 run prototype/stage0/scripts/fetch-ts-lsp.sh"
                    .into(),
                cx,
            );
            return;
        }
        if self
            .running_since
            .is_some_and(|since| since.elapsed() >= STABLE_AFTER)
        {
            self.restarts = 0;
        }
        if self.restarts >= MAX_RESTARTS {
            self.log(
                format!("language server failed {MAX_RESTARTS} times in a row; giving up"),
                cx,
            );
            return;
        }
        self.restarts += 1;
        let delay = RESTART_DELAY * 2u32.pow(self.restarts - 1);
        self.log(
            format!(
                "restarting the language server in {} ms (attempt {} of {MAX_RESTARTS})",
                delay.as_millis(),
                self.restarts
            ),
            cx,
        );
        self._restart = Some(cx.spawn(async move |this, cx| {
            Timer::after(delay).await;
            this.update(cx, |this, cx| this.restart(cx)).ok();
        }));
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.start(cx);
        let Some(client) = self.client.clone() else {
            return;
        };
        // The new server knows nothing: open every document again with the
        // editor's current text.
        let mut reopened = 0;
        self.documents.retain(|_, document| {
            let Some(editor) = document.editor.upgrade() else {
                return false;
            };
            document.sync = DocumentSync::new(
                document.sync.uri().clone(),
                document.sync.language_id(),
                editor.read(cx).text().clone(),
            );
            client.notify_lazy::<DidOpenTextDocument, _>(document.sync.did_open());
            reopened += 1;
            true
        });
        self.log(format!("reopened {reopened} document(s)"), cx);
    }

    fn log(&mut self, line: String, cx: &mut Context<Self>) {
        cx.emit(LspLogLine(format!("lsp: {line}").into()));
    }
}

fn describe(state: &ServerState) -> String {
    match state {
        ServerState::Starting => "state: starting".into(),
        ServerState::Running => "state: running".into(),
        ServerState::NotResponding => "state: not responding".into(),
        ServerState::Stopping => "state: stopping".into(),
        ServerState::Stopped => "state: stopped".into(),
        ServerState::Failed { reason, .. } => format!("state: failed: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_2_language_ids_cover_typescript_and_javascript_files() {
        let cases = [
            ("src/main.ts", Some("typescript")),
            ("src/types.d.mts", Some("typescript")),
            ("src/App.tsx", Some("typescriptreact")),
            ("index.js", Some("javascript")),
            ("Button.JSX", Some("javascriptreact")),
            ("package.json", None),
            ("styles.css", None),
            ("Makefile", None),
        ];
        for (path, expected) in cases {
            assert_eq!(language_id(Path::new(path)), expected, "{path}");
        }
    }

    #[test]
    fn rel_1_states_are_described_for_the_log() {
        assert_eq!(describe(&ServerState::Running), "state: running");
        assert_eq!(
            describe(&ServerState::NotResponding),
            "state: not responding"
        );
        assert_eq!(
            describe(&ServerState::Failed {
                reason: "server exited unexpectedly (exit status: 3)".into(),
                restartable: true,
            }),
            "state: failed: server exited unexpectedly (exit status: 3)"
        );
    }
}
