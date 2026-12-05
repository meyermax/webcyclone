//! A third-party plugin in the registry of a project before and after its code runs (PL-3, docs/decisions/0076).
//!
//! The registry holds [`LazyHandlers`]: nothing of the plugin runs when it is registered. The first call that
//! needs its code — a command, the content of a window, a search, a question to its language provider, a
//! document of the language of its listener — wakes it: the draft is converted and loaded on threads of their
//! own, and the call waits for that within its own limit. An event waits no longer than most of the limit of an
//! event; then it is dropped, and the plugin, once awake, reads the state from the services. A change of a
//! setting or of the files of the project does not wake a plugin: it is not told until it is awake.
//!
//! One worker per plugin makes its versions, one at a time: the first one when it is woken, a new one when its
//! files change after that. A new version answers the calls that begin after it is loaded; a call that has begun
//! ends with the version it began with. A version that does not convert or load leaves the one before it
//! answering, and the error is told; a plugin that never loaded ends its calls with the error at once, and tries
//! again only when its files change: no loop of loads.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::Duration,
};

use webcyclone_core::{
    Registry, Runtime,
    api::{
        self as api, BoxFuture, Handlers,
        command_handler::CommandHandler,
        commands::Argument,
        document_handler::DocumentHandler,
        documents::{Document, DocumentEdits, DocumentEvent},
        errors::ApiError,
        language_handler::LanguageHandler,
        languages::{
            CodeAction, CodeActionKind, CompletionDetails, CompletionList, DocumentSymbol,
            HoverText, LineMark, Location, Place, RenameAnswer, RenameCheck, SignatureHelp,
            SignatureReason, Target,
        },
        pick_list_handler::PickListHandler,
        pick_lists::PickItem,
        project::ProjectEvent,
        project_handler::ProjectHandler,
        search::SearchQuery,
        search_handler::SearchHandler,
        settings_handler::SettingsHandler,
        text::{Range, TextEdit},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{FormContent, ListItem, TablePage, TableSort, ToolWindowEvent, TreeNode},
        values::Value,
    },
};

use super::{
    Gate, Origin, PluginState, Statuses,
    activation::missing_handlers,
    draft::{Drafts, Failed},
    found,
};
use crate::{
    PluginHost, RunningPlugin, lock,
    manifest::ReadManifest,
    permissions::{Caller, ProjectFiles},
};

/// What the plugins of a project share.
pub(crate) struct Context {
    pub(crate) host: PluginHost,
    pub(crate) drafts: Arc<Drafts>,
    /// Gives each plugin its own services, the ones that act for one plugin (docs/decisions/0073).
    pub(crate) registry: Registry,
    /// The services of the project; a plugin gets them with its own ones from the registry.
    pub(crate) services: api::Host,
    pub(crate) runtime: Arc<dyn Runtime>,
    pub(crate) statuses: Statuses,
    pub(crate) gate: Gate,
    /// Shows errors to the user.
    pub(crate) tell: Arc<dyn Fn(Vec<ApiError>) + Send + Sync>,
    /// How long an event waits for the plugin it wakes.
    pub(crate) event_wait: Duration,
    /// The files of the project by their real paths, for the checks of the calls (PL-14); `None` when the root
    /// is not a path: the plugins may use no files.
    pub(crate) files: Option<Arc<ProjectFiles>>,
}

/// A loaded version of the code of a plugin.
pub(crate) struct Version {
    running: RunningPlugin,
    handlers: Handlers,
    fingerprint: String,
    /// The handlers its contributions need that its code does not have.
    missing: Vec<ApiError>,
}

pub(crate) struct Lazy {
    id: String,
    origin: Origin,
    context: Arc<Context>,
    /// Its services, one host for all its versions: what one version started, the next one may stop.
    services: OnceLock<api::Host>,
    state: Mutex<State>,
    /// A signal to the worker: make a version if the plugin is woken.
    jobs: async_channel::Sender<()>,
}

struct State {
    folder: PathBuf,
    read: ReadManifest,
    version: Option<Arc<Version>>,
    /// Somebody needed its code: a change of its files makes a new version at once.
    woken: bool,
    /// Why its code could not be loaded, while no version answers: the errors, the first one for its calls,
    /// and the fingerprint of the files that failed, which are not tried again (REL-1).
    failed: Option<(Vec<ApiError>, Option<String>)>,
    waiters: Vec<async_channel::Sender<Result<Arc<Version>, ApiError>>>,
    reloads: u64,
    /// The project is closed or the plugin removed.
    closed: bool,
    /// The folder is frozen (step 10): its files do not make new versions.
    frozen: bool,
}

impl Lazy {
    pub(crate) fn new(
        id: &str,
        origin: Origin,
        folder: PathBuf,
        read: ReadManifest,
        frozen: bool,
        context: Arc<Context>,
    ) -> Arc<Self> {
        let (jobs, received) = async_channel::bounded(1);
        let lazy = Arc::new(Self {
            id: id.to_owned(),
            origin,
            context: context.clone(),
            services: OnceLock::new(),
            state: Mutex::new(State {
                folder,
                read,
                version: None,
                woken: false,
                failed: None,
                waiters: Vec::new(),
                reloads: 0,
                closed: false,
                frozen,
            }),
            jobs,
        });
        let weak = Arc::downgrade(&lazy);
        context.runtime.spawn(Box::pin(work(weak, received)));
        lazy
    }

    pub(crate) fn handlers(self: &Arc<Self>) -> Handlers {
        let handlers = Arc::new(LazyHandlers(self.clone()));
        Handlers {
            command_handler: Some(handlers.clone()),
            settings_handler: Some(handlers.clone()),
            tool_window_handler: Some(handlers.clone()),
            document_handler: Some(handlers.clone()),
            project_handler: Some(handlers.clone()),
            language_handler: Some(handlers.clone()),
            search_handler: Some(handlers.clone()),
            pick_list_handler: Some(handlers),
            // Closed to third-party plugins (AR-5): the registry refuses their contributions first.
            background_handler: None,
            vcs_handler: None,
            terminal_handler: None,
        }
    }

    pub(crate) fn read(&self) -> ReadManifest {
        lock(&self.state).read.clone()
    }

    /// The manifest of the plugin changed: the next version starts from its `main`.
    pub(crate) fn set_read(&self, read: ReadManifest) {
        lock(&self.state).read = read;
    }

    pub(crate) fn set_frozen(&self, frozen: bool) {
        lock(&self.state).frozen = frozen;
    }

    /// What answers now, without waking it.
    fn current(&self) -> Option<Arc<Version>> {
        lock(&self.state).version.clone()
    }

    pub(crate) fn running(&self) -> Option<RunningPlugin> {
        self.current().map(|version| version.running.clone())
    }

    pub(crate) fn reloads(&self) -> u64 {
        lock(&self.state).reloads
    }

    /// Its code, loaded now if it is not: the caller waits until it is or it cannot be.
    pub(crate) async fn wake(self: &Arc<Self>) -> Result<Arc<Version>, ApiError> {
        let answer = {
            let mut state = lock(&self.state);
            if let Some(version) = &state.version {
                return Ok(version.clone());
            }
            if let Some((errors, _)) = &state.failed {
                return Err(errors[0].clone());
            }
            if state.closed {
                return Err(self.gone());
            }
            state.woken = true;
            let (sender, answer) = async_channel::bounded(1);
            state.waiters.push(sender);
            answer
        };
        // Full: the worker has a signal already.
        let _ = self.jobs.try_send(());
        answer.recv().await.unwrap_or_else(|_| Err(self.gone()))
    }

    /// Wakes it without waiting: an event of `activation` (PL-3).
    pub(crate) fn wake_in_background(self: &Arc<Self>) {
        let this = self.clone();
        self.context.runtime.spawn(Box::pin(async move {
            let _ = this.wake().await;
        }));
    }

    /// Its files may have changed: a woken plugin gets a new version if they did, also one whose code failed;
    /// the next wake of a sleeping one reads them anyway.
    pub(crate) fn reload(&self) {
        let state = lock(&self.state);
        if state.frozen || state.closed {
            return;
        }
        let woken = state.woken;
        drop(state);
        if woken {
            let _ = self.jobs.try_send(());
        }
    }

    /// The plugin is gone from the registry: its calls end, its instances go with the last of them.
    pub(crate) fn close(&self) {
        let mut state = lock(&self.state);
        state.closed = true;
        state.version = None;
        let waiters = std::mem::take(&mut state.waiters);
        drop(state);
        for waiter in waiters {
            let _ = waiter.try_send(Err(self.gone()));
        }
        self.jobs.close();
    }

    fn gone(&self) -> ApiError {
        ApiError::new(
            "call.cancelled",
            format!("plugin {}", self.id),
            "the plugin is removed",
            "a plugin that is registered",
            "add the plugin again",
        )
    }

    /// Makes a version, if the plugin is woken, and answers the ones who wait.
    async fn step(self: &Arc<Self>) {
        let (folder, main, unchanged) = {
            let state = lock(&self.state);
            if !state.woken || state.closed {
                return;
            }
            let main = state.read.manifest.main.clone().unwrap_or_default();
            let failed = state.failed.as_ref().and_then(|(_, files)| files.clone());
            let version = state.version.as_ref();
            let unchanged = version
                .map(|version| version.fingerprint.clone())
                .or(failed);
            (state.folder.clone(), main, unchanged)
        };
        // Nothing of a third-party plugin runs before the first frame of the window (PL-3).
        self.context.gate.wait().await;
        let made = self.make(folder.clone(), main, unchanged).await;
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        let waiters = std::mem::take(&mut state.waiters);
        let mut told = Vec::new();
        let answer = match made {
            Ok(Some(version)) => {
                if state.version.is_some() {
                    state.reloads += 1;
                }
                state.version = Some(version.clone());
                state.failed = None;
                told.clone_from(&version.missing);
                let missing = version.missing.clone();
                self.status(&folder, PluginState::Running, missing, state.reloads);
                Ok(version)
            }
            // The files that answer, or that failed, again: what was said of them stands.
            Ok(None) => match (&state.version, &state.failed) {
                (Some(version), _) => {
                    let missing = version.missing.clone();
                    self.status(&folder, PluginState::Running, missing, state.reloads);
                    Ok(version.clone())
                }
                (None, Some((errors, _))) => {
                    let failed = PluginState::Failed(errors[0].clone());
                    self.status(&folder, failed, errors.clone(), state.reloads);
                    Err(errors[0].clone())
                }
                (None, None) => Err(self.gone()),
            },
            Err(Failed {
                fingerprint,
                errors,
            }) => {
                told.clone_from(&errors);
                match &state.version {
                    // The version before answers on (hot reload).
                    Some(version) => {
                        self.status(&folder, PluginState::Running, errors, state.reloads);
                        Ok(version.clone())
                    }
                    None => {
                        let first = errors[0].clone();
                        let failed = PluginState::Failed(first.clone());
                        self.status(&folder, failed, errors.clone(), state.reloads);
                        state.failed = Some((errors, fingerprint));
                        Err(first)
                    }
                }
            }
        };
        drop(state);
        for waiter in waiters {
            let _ = waiter.try_send(answer.clone());
        }
        if !told.is_empty() {
            (self.context.tell)(told);
        }
    }

    /// A new version from the files, loaded, with the handlers its contributions need that its code does not
    /// have. `None` when the files are the ones of `unchanged`.
    async fn make(
        &self,
        folder: PathBuf,
        main: String,
        unchanged: Option<String>,
    ) -> Result<Option<Arc<Version>>, Failed> {
        let draft = self
            .context
            .drafts
            .make(&self.id, folder, main, unchanged)
            .await?;
        let Some(draft) = draft else {
            return Ok(None);
        };
        // Its store, secrets and marks are its own (docs/decisions/0073), what it names is checked to be its own,
        // and each call is checked against what a person allowed it (docs/decisions/0078).
        let services = self.services.get_or_init(|| {
            let registry = &self.context.registry;
            registry.host_of(&self.context.services, &self.id)
        });
        let caller = match &self.context.files {
            Some(files) => Caller::new(&self.id, self.context.registry.clone(), files.clone()),
            None => Caller::nobody(&self.id),
        };
        let running = self
            .context
            .host
            .plugin(&self.id, draft.code, services.clone(), caller);
        if let Err(error) = running.activate().await {
            return Err(Failed {
                fingerprint: Some(draft.fingerprint),
                errors: vec![error],
            });
        }
        let read = self.read();
        let missing = missing_handlers(&read, running.methods().unwrap_or_default());
        let version = Version {
            handlers: running.handlers(),
            running,
            fingerprint: draft.fingerprint,
            missing,
        };
        Ok(Some(Arc::new(version)))
    }

    /// Not under the lock of the statuses: they never call the plugin.
    fn status(&self, folder: &Path, state: PluginState, problems: Vec<ApiError>, reloads: u64) {
        let (id, origin) = (self.id.as_str(), self.origin);
        self.context.statuses.change(
            id,
            origin,
            || found(id, origin, folder.to_owned()),
            |status| {
                status.state = state;
                status.problems = problems;
                status.account.reloads = reloads;
            },
        );
    }
}

/// The worker of a plugin; ends when the plugin is dropped or closed.
async fn work(lazy: Weak<Lazy>, jobs: async_channel::Receiver<()>) {
    while jobs.recv().await.is_ok() {
        let Some(lazy) = lazy.upgrade() else {
            return;
        };
        lazy.step().await;
    }
}

/// The handlers of a third-party plugin in the registry.
struct LazyHandlers(Arc<Lazy>);

impl LazyHandlers {
    fn missing(&self, handler: &str) -> ApiError {
        ApiError::new(
            "plugin.missing-handler",
            format!("plugin {}, {handler}", self.0.id),
            "the host has no such handler",
            "a handler of the world",
            "report it as a defect of WebCyclone",
        )
    }

    /// An event: delivered to the plugin that is awake; one that wakes it waits for that most of its limit.
    async fn event<F>(&self, deliver: F) -> Result<(), ApiError>
    where
        F: AsyncFnOnce(Arc<Version>) -> Result<(), ApiError>,
    {
        if let Some(version) = self.0.current() {
            return deliver(version).await;
        }
        let timer = self.0.context.runtime.timer(self.0.context.event_wait);
        let waking = async { Some(self.0.wake().await) };
        let late = async {
            timer.await;
            None
        };
        match futures_lite::future::or(waking, late).await {
            Some(Ok(version)) => deliver(version).await,
            // The error is the one of its status and was told; an event is not a question to it.
            Some(Err(_)) => Ok(()),
            // It wakes on its own and reads the state from the services.
            None => Ok(()),
        }
    }
}

/// Handlers whose calls wake the plugin and wait for it.
macro_rules! waking {
    ($handler:ident: $( fn $method:ident(&self $(, $arg:ident: $type:ty)*) -> $out:ty; )*) => {
        $(
            fn $method(&self $(, $arg: $type)*) -> BoxFuture<'_, Result<$out, ApiError>> {
                Box::pin(async move {
                    let version = self.0.wake().await?;
                    let handler = version.handlers.$handler.clone();
                    let handler = handler.ok_or_else(|| self.missing(stringify!($handler)))?;
                    handler.$method($($arg),*).await
                })
            }
        )*
    };
}

impl CommandHandler for LazyHandlers {
    waking! { command_handler:
        fn run(&self, command: String, args: Vec<Argument>) -> ();
    }
}

impl ToolWindowHandler for LazyHandlers {
    waking! { tool_window_handler:
        fn tree_children(&self, window: String, parent: Option<String>) -> Vec<TreeNode>;
        fn list_items(&self, window: String) -> Vec<ListItem>;
        fn text(&self, window: String) -> String;
        fn table_rows(&self, window: String, sort: Option<TableSort>, first: u32, count: u32) -> TablePage;
        fn form(&self, window: String) -> FormContent;
        fn event(&self, window: String, event: ToolWindowEvent) -> ();
    }
}

impl LanguageHandler for LazyHandlers {
    waking! { language_handler:
        fn complete(&self, provider: String, place: Place, trigger: Option<String>) -> CompletionList;
        fn resolve_completion(&self, provider: String, document: Document, data: String) -> CompletionDetails;
        fn hover(&self, provider: String, place: Place) -> Option<HoverText>;
        fn signatures(&self, provider: String, place: Place, reason: SignatureReason) -> Option<SignatureHelp>;
        fn locate(&self, provider: String, place: Place, target: Target) -> Vec<Location>;
        fn prepare_rename(&self, provider: String, place: Place) -> Option<RenameCheck>;
        fn rename(&self, provider: String, place: Place, new_name: String) -> RenameAnswer;
        fn code_actions(&self, provider: String, document: Document, range: Range, kind: Option<CodeActionKind>) -> Vec<CodeAction>;
        fn resolve_code_action(&self, provider: String, document: Document, data: String) -> Vec<DocumentEdits>;
        fn format(&self, provider: String, document: Document, range: Option<Range>) -> Option<Vec<TextEdit>>;
        fn document_symbols(&self, provider: String, document: Document) -> Vec<DocumentSymbol>;
        fn line_marks(&self, provider: String, document: Document, lines: Range) -> Vec<LineMark>;
    }
}

impl SearchHandler for LazyHandlers {
    waking! { search_handler:
        fn search(&self, source: String, query: SearchQuery) -> ();
    }
}

impl PickListHandler for LazyHandlers {
    waking! { pick_list_handler:
        fn items(&self, list: String, context: Option<String>) -> Vec<PickItem>;
    }
}

/// A document of the language of its listener wakes the plugin (PL-3).
impl DocumentHandler for LazyHandlers {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(self.event(async |version: Arc<Version>| {
            let handler = version.handlers.document_handler.clone();
            let handler = handler.ok_or_else(|| self.missing("document_handler"))?;
            handler.event(event).await
        }))
    }
}

/// A change of a setting does not wake the plugin: it reads its settings when it is awake.
impl SettingsHandler for LazyHandlers {
    fn changed(&self, key: String, value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let Some(version) = self.0.current() else {
                return Ok(());
            };
            let handler = version.handlers.settings_handler.clone();
            let handler = handler.ok_or_else(|| self.missing("settings_handler"))?;
            handler.changed(key, value).await
        })
    }
}

/// A change of the project does not wake the plugin: a listener is told while it is awake.
impl ProjectHandler for LazyHandlers {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let Some(version) = self.0.current() else {
                return Ok(());
            };
            let handler = version.handlers.project_handler.clone();
            let handler = handler.ok_or_else(|| self.missing("project_handler"))?;
            handler.event(event).await
        })
    }
}
