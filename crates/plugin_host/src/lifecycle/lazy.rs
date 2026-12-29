//! A third-party plugin in the registry of a project before and after its code runs (PL-3, docs/decisions/0076).
//!
//! The registry holds [`LazyHandlers`]: nothing of the plugin runs when it is registered. The first call that
//! needs its code — a command, the content of a window, a search, a question to its language provider, a
//! document of the language of its listener — wakes it: the draft is converted and loaded on threads of their
//! own, and the call waits for that within its own limit. An event waits no longer than most of the limit of an
//! event; then it is not delivered, and the plugin hears `document-event.lost` in the turn of its events once a
//! version of it answers (docs/decisions/0090). A change of a setting or of the files of the project does not wake a
//! plugin: one that sleeps is not told, and reads the state when it wakes; one that is woken and has no version yet
//! hears `project-event.rescan`, and the last value of each changed setting, once a version answers.
//!
//! The instance of a plugin runs the code of one call at a time. An event of documents, of the project or of a setting
//! waits for it — its limit counts from the start of its code — at most `Limits::busy`; one whose code has not started
//! by then is owed to the instance in the same words — `lost`, `rescan`, the value of the setting —, and told once a
//! call of the instance ends; the events after it join the debt until then (docs/decisions/0109).
//!
//! One worker per plugin makes its versions, one at a time: the first one when it is woken, a new one when its
//! files change after that. A new version answers the calls that begin after it is loaded; a call that has begun
//! ends with the version it began with. A version that does not convert or load leaves the one before it
//! answering, and the error is told; a plugin that never loaded ends its calls with the error at once, and tries
//! again only when its files change: no loop of loads.
//!
//! A frozen plugin (PL-21, docs/decisions/0079) is made from its snapshot: bytecode from the cache in the data of
//! the application, or compiled from the snapshot when the cache has none for this engine. Edits of its sources
//! make no version. Freezing and unfreezing change what the code is made of: the version before goes at once, and
//! the next call waits for the new one, which may fail — the draft that replaced a frozen version does not fall
//! back to it.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::Duration,
};

use webcyclone_core::{
    Calls, ErrorCode, HandlerClock, Registry, Runtime,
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
        manifest::Permissions,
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
    FRAME_PATIENCE, Gate, Origin, PluginState, RecordingEnds, Statuses,
    activation::{missing_handlers, unheard},
    bytecode::BytecodeCache,
    content::Content,
    draft::{Draft, Drafts, Failed},
    found,
    frozen::{self, Snapshot},
    in_thread,
};
use crate::{
    Code, PluginHost, RunningPlugin,
    code_time::CodeTime,
    instance::Extras,
    lock,
    manifest::ReadManifest,
    permissions::{Caller, ProjectFiles},
    recording::{Ended, Header, Kept, Recorder, RecordingEnd, Where},
};

/// What the plugins of a project share.
pub(crate) struct Context {
    pub(crate) host: PluginHost,
    pub(crate) drafts: Arc<Drafts>,
    /// The bytecode of frozen plugins (docs/decisions/0079).
    pub(crate) bytecode: Arc<BytecodeCache>,
    /// Gives each plugin its own services, the ones that act for one plugin (docs/decisions/0073).
    pub(crate) registry: Registry,
    /// The calls of the plugins of the project: what a plugin did not get while it was loaded, it is told in its turn
    /// among its events (docs/decisions/0090).
    pub(crate) calls: Calls,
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
    /// Who hears that a recording ended (docs/decisions/0095).
    pub(crate) recording_ends: Arc<RecordingEnds>,
    /// For tests: how much later each version is made (`ProjectPlugins::delay_loading`).
    pub(crate) loading_delay: Mutex<Option<Duration>>,
    /// The busiest window of the code of a plugin, in nanoseconds, that the ones who hear of the statuses are told of
    /// (`ProjectPlugins::tell_when_code_reaches`).
    pub(crate) code_level: Arc<std::sync::atomic::AtomicU64>,
    /// The process: its data, where the memory of a fall-back is, and its folder of global plugins, which every project
    /// reads again after one (docs/decisions/0133).
    pub(crate) process: super::ProcessPlugins,
    /// Who hears that a version in Rust fell back (docs/decisions/0133).
    pub(crate) fall_backs: Arc<super::FallBacks>,
}

impl Context {
    /// What follows a fall-back, off the thread that saw it (AR-4): its memory in the data of the application, the
    /// folder read again by every project — each chooses the TypeScript by that memory —, and who listens told once.
    pub(crate) fn fell_back(&self, fell: FellBackOf) {
        let process = self.process.clone();
        let fall_backs = self.fall_backs.clone();
        let spawned = std::thread::Builder::new()
            .name("plugin fall-back".into())
            .spawn(move || {
                if fell.origin == Origin::Global
                    && let Some(data) = process.data()
                {
                    let memory = super::port::FellBack {
                        module: fell.module.clone(),
                        reason: fell.reason.clone(),
                    };
                    let (data, id) = (data.clone(), fell.plugin.clone());
                    let written = webcyclone_core::writes::write(
                        &data.join(super::port::FELL_BACKS),
                        webcyclone_core::writes::Place::Data,
                        webcyclone_core::writes::Kind::Whole,
                        webcyclone_core::writes::Patience::Again,
                        None,
                        move || memory.write(&data, &id),
                    );
                    let _ = futures_lite::future::block_on(written);
                    process.has_fallen_back(&fell.plugin);
                    process.saw(&fell.folder.join(super::port::RUST));
                }
                fall_backs.tell(&fell);
            });
        drop(spawned);
    }

    /// Tells the person errors of a plugin; they are taken back when its status does not have them any more
    /// (review B of stage 5, B3).
    pub(crate) fn tell_about(&self, id: &str, origin: Origin, errors: Vec<ApiError>) {
        self.statuses.told(id, origin, &errors);
        (self.tell)(errors);
    }
}

/// A version in Rust of a plugin fell back to its TypeScript (AG-16, docs/decisions/0133): who hears it tells the
/// person once.
#[derive(Clone, Debug)]
pub struct FellBackOf {
    pub plugin: String,
    pub origin: Origin,
    pub folder: PathBuf,
    /// The SHA-256 of the module that failed.
    pub module: String,
    /// Why: the error of the call it failed in, with its place in `rust/src/`, and what to do.
    pub reason: ApiError,
}

/// A loaded version of the code of a plugin.
pub(crate) struct Version {
    running: RunningPlugin,
    handlers: Handlers,
    fingerprint: String,
    /// The handlers its contributions need that its code does not have.
    missing: Vec<ApiError>,
    /// What a draft was made of, for a freeze; none for a frozen plugin.
    pub(crate) draft: Option<DraftOf>,
    /// The recording it was made with (AG-9).
    recorded: Option<Arc<Recorder>>,
    /// What its instance did not start in time (docs/decisions/0109).
    busy: Mutex<Busy>,
    /// The SHA-256 of the module in Rust it runs; `None`: its TypeScript (docs/decisions/0131, 0133).
    module: Option<String>,
}

/// What the instance of a version owes: the events of documents, of the project and of settings whose code did not
/// start within `Limits::busy`, because the instance ran the code of other calls (docs/decisions/0109). Owed to that
/// instance: a version made since, and the instance made after a trap, read the state at their top level.
#[derive(Default)]
struct Busy {
    owed: Owed,
    /// The instance it is owed to (`RunningPlugin::instances`).
    instance: u64,
    /// A task waits for a call of the instance to end, to tell it.
    paying: bool,
    /// How many times in a row what was told again was not started in time either; from [`BUSY_ROUNDS`] on, it is
    /// told when the instance has no call left (docs/decisions/0109).
    rounds: u32,
}

/// How many times in a row events owed by a busy instance are told again when one of its calls ends, before they wait
/// until the instance has no call left: a plugin that keeps its instance busy makes no loop of events (REL-1, AR-4).
pub(crate) const BUSY_ROUNDS: u32 = 3;

/// What a version of a draft was made of: what a freeze keeps (PL-21).
pub(crate) struct DraftOf {
    /// The TypeScript of the modules of its graph by their paths.
    pub(crate) sources: BTreeMap<String, String>,
    /// The modules in the order of the graph, the entry last.
    pub(crate) order: Vec<String>,
    pub(crate) main: String,
    /// The JavaScript and the links that were loaded.
    pub(crate) code: Code,
}

/// What the code of a plugin is made of.
#[derive(Clone)]
pub(crate) enum Source {
    /// Its TypeScript as its folder has it: every edit is a new version.
    Draft,
    /// Its snapshot (PL-21): edits of its folder do not reach it.
    Frozen(Arc<Snapshot>),
}

impl Source {
    pub(crate) fn is_frozen(&self) -> bool {
        matches!(self, Source::Frozen(_))
    }
}

/// How many events in a row may end by the limit of an event before the person hears that the plugin does not keep
/// up (review B, finding 10).
pub(crate) const SLOW_IN_A_ROW: u32 = 5;

pub(crate) struct Lazy {
    id: String,
    origin: Origin,
    context: Arc<Context>,
    /// Events that ended by their limit one after another, and whether the person heard of it.
    slow: Mutex<(u32, bool)>,
    /// Its services, one host for all its versions: what one version started, the next one may stop.
    services: OnceLock<api::Host>,
    state: Mutex<State>,
    /// A signal to the worker: make a version if the plugin is woken.
    jobs: async_channel::Sender<()>,
    /// What of its manifest the registry did not take while it took the rest: key bindings that cannot be given on
    /// this platform, each at its line (review C, finding C-8).
    refused: Mutex<Vec<ApiError>>,
    /// The content of its folder that what it may do is for; `None`, for any (docs/decisions/0214).
    bound: Mutex<Option<Content>>,
    /// The recording of its calls in the project, while it is recorded (AG-9, docs/decisions/0095).
    recording: Mutex<Option<Arc<Recorder>>>,
    /// See [`Self::told_again`].
    told_again: (std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64),
    /// The time its instances ran, of every version together: see [`Self::code_time`].
    code_time: Arc<CodeTime>,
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
    /// Who waits for a version made from the files as they are now (a freeze): answered by the next step, with
    /// its error also when the version before answers on.
    fresh: Vec<async_channel::Sender<Result<Arc<Version>, ApiError>>>,
    reloads: u64,
    /// A version answered before the one that is made next: its windows show what that version said, and the new
    /// one is asked for them again (review B, finding 9).
    replaced: bool,
    /// The project is closed or the plugin removed.
    closed: bool,
    /// A method of an agent asked for the next version — a reload, a call it started, a change of the files it made:
    /// its load is a call of the agent (AG-5, docs/decisions/0102).
    for_agent: bool,
    source: Source,
    /// The module in Rust that runs it while it is frozen, by the record of the gate (docs/decisions/0131): `None`, its
    /// TypeScript.
    module: Option<crate::Module>,
    /// The SHA-256 of the module a step dropped when it loaded it — the host refused it, or it failed at its load —, until
    /// another module is chosen.
    dropped_module: Option<String>,
    /// What the woken plugin did not get while no version of it answered.
    owed: Owed,
}

/// What a woken plugin did not get while no version of it answered — it was being loaded, made anew, or its code
/// failed —, which it hears from the core in the turn of its events once one answers (docs/decisions/0090). A plugin
/// that sleeps owes nothing: it reads the state from the services when it wakes.
#[derive(Default)]
struct Owed {
    /// Events of documents: it hears `document-event.lost`.
    documents: bool,
    /// Events of the project: it hears `project-event.rescan` of the whole project.
    project: bool,
    /// Changes of its settings: it hears the value of each as it is when that event starts, so an older value never
    /// comes after a newer one (docs/decisions/0109).
    settings: Vec<String>,
}

impl Owed {
    fn is_empty(&self) -> bool {
        !self.documents && !self.project && self.settings.is_empty()
    }
}

/// What an event that did not reach the plugin owes.
#[derive(Clone)]
enum Owe {
    Documents,
    Project,
    Setting(String),
}

impl Owe {
    fn into(self, owed: &mut Owed) {
        match self {
            Self::Documents => owed.documents = true,
            Self::Project => owed.project = true,
            Self::Setting(key) => {
                if !owed.settings.contains(&key) {
                    owed.settings.push(key);
                }
            }
        }
    }
}

impl Lazy {
    pub(crate) fn new(
        id: &str,
        origin: Origin,
        folder: PathBuf,
        read: ReadManifest,
        source: Source,
        context: Arc<Context>,
    ) -> Arc<Self> {
        let (jobs, received) = async_channel::bounded(1);
        let lazy = Arc::new(Self {
            id: id.to_owned(),
            origin,
            context: context.clone(),
            slow: Mutex::new((0, false)),
            services: OnceLock::new(),
            state: Mutex::new(State {
                folder,
                read,
                version: None,
                woken: false,
                failed: None,
                waiters: Vec::new(),
                fresh: Vec::new(),
                reloads: 0,
                replaced: false,
                closed: false,
                for_agent: false,
                source,
                module: None,
                dropped_module: None,
                owed: Owed::default(),
            }),
            jobs,
            refused: Mutex::default(),
            bound: Mutex::default(),
            recording: Mutex::default(),
            told_again: Default::default(),
            code_time: Arc::new(CodeTime::new(context.code_level.clone(), {
                // The service `plugins` of the application hears that a plugin passed the threshold of a suggested
                // port also in a call that has not ended (AG-17, docs/decisions/0128).
                let statuses = context.statuses.clone();
                move || statuses.touch()
            })),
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
            code_insight_handler: None,
        }
    }

    pub(crate) fn read(&self) -> ReadManifest {
        lock(&self.state).read.clone()
    }

    /// What of the manifest the registry did not take, as it said when it registered the plugin.
    pub(crate) fn set_refused(&self, refused: Vec<ApiError>) {
        *lock(&self.refused) = refused;
    }

    /// The problems of the manifest itself, whatever its code says: what would hear nothing and what the registry
    /// did not take, at the lines of their contributions.
    pub(crate) fn manifest_problems(&self) -> Vec<ApiError> {
        let mut problems = unheard(&self.read());
        problems.extend(lock(&self.refused).iter().cloned());
        problems
    }

    /// The manifest of the plugin changed: the next version starts from its `main`.
    pub(crate) fn set_read(&self, read: ReadManifest) {
        lock(&self.state).read = read;
    }

    /// What its code is made of from now on. From a draft to a frozen plugin and back, the version before goes:
    /// the next call waits for the new one, and its error is the answer when it fails.
    pub(crate) fn set_source(&self, source: Source) {
        let mut state = lock(&self.state);
        let switched = state.source.is_frozen() != source.is_frozen();
        state.source = source;
        if switched {
            if state.version.take().is_some() {
                state.reloads += 1;
                state.replaced = true;
            }
            state.failed = None;
        }
    }

    pub(crate) fn is_frozen(&self) -> bool {
        lock(&self.state).source.is_frozen()
    }

    /// The SHA-256 of the module chosen now.
    fn module_sha(&self) -> Option<String> {
        lock(&self.state)
            .module
            .as_ref()
            .map(|module| module.sha256().to_owned())
    }

    /// The module in Rust that runs it from now on, by the record of the gate (docs/decisions/0131); `None`: its
    /// TypeScript. Another one than before takes the version that answers away first — the next version is made of it
    /// alone, and nothing it starts is answered by the one before (the probe of the guest, section 8).
    pub(crate) fn set_module(&self, module: Option<crate::Module>) {
        let mut state = lock(&self.state);
        // The folder was read before the module failed.
        let falling = self.context.process.falling(&self.id);
        let is_falling = |module: &crate::Module| {
            let falling = falling.as_ref().filter(|_| self.origin == Origin::Global);
            falling.is_some_and(|fell_back| fell_back.module == module.sha256())
        };
        let module = module.filter(|module| !is_falling(module));
        let sha = |module: &Option<crate::Module>| {
            module.as_ref().map(|module| module.sha256().to_owned())
        };
        if sha(&state.module) == sha(&module) {
            return;
        }
        state.module = module;
        state.dropped_module = None;
        if state.version.take().is_some() {
            state.reloads += 1;
            state.replaced = true;
        }
        state.failed = None;
    }

    pub(crate) fn folder(&self) -> PathBuf {
        lock(&self.state).folder.clone()
    }

    /// What answers now, without waking it.
    fn current(&self) -> Option<Arc<Version>> {
        lock(&self.state).version.clone()
    }

    /// What answers now; when nothing does, `owe` writes down what the plugin does not get, if it is woken, and it
    /// hears that when a version answers (docs/decisions/0090). One lock with the step that sets the version: either
    /// the caller gets the version or the step finds the debt.
    fn current_or_owe(&self, owe: impl FnOnce(&mut Owed)) -> Option<Arc<Version>> {
        let mut state = lock(&self.state);
        if let Some(version) = &state.version {
            return Some(version.clone());
        }
        if state.woken && !state.closed {
            owe(&mut state.owed);
        }
        None
    }

    /// Tells the plugin, in the turn of its events, what it did not get before the version that answers now. A setting
    /// is told with its value when that event starts.
    fn pay(&self, owed: Owed) {
        if owed.documents || owed.project {
            let calls = &self.context.calls;
            calls.tell_lost(&self.id, owed.documents, owed.project);
        }
        for key in owed.settings {
            let settings = self.services().settings;
            let named = key.clone();
            let now = move || settings.get(named).ok();
            if let Ok(call) = self.context.calls.setting_told_again(&key, now) {
                call.detach();
            }
        }
    }

    /// The instance of `version` did not start an event in time: it owes it, and is told once a call of it ends — at
    /// once when it has none (docs/decisions/0109). One task waits at a time, and only for a call to end: nothing wakes
    /// the process while the plugin rests (AR-4).
    fn owe_busy(self: &Arc<Self>, version: &Arc<Version>, owe: Owe) {
        let instance = version.running.instances();
        let mut busy = lock(&version.busy);
        if busy.instance != instance {
            busy.owed = Owed::default();
            busy.instance = instance;
        }
        owe.into(&mut busy.owed);
        if std::mem::replace(&mut busy.paying, true) {
            return;
        }
        let idle = busy.rounds >= BUSY_ROUNDS;
        drop(busy);
        let freed = version.running.freed(idle);
        // The version is held until a call of its instance ends — as long as the calls in it hold it anyway —, so
        // that what it owes is never told to another one.
        let (lazy, version) = (Arc::downgrade(self), version.clone());
        self.context.runtime.spawn(Box::pin(async move {
            let alive = freed.await;
            if let Some(lazy) = lazy.upgrade() {
                lazy.pay_busy(&version, alive, idle);
            }
        }));
    }

    /// Whether the instance of `version` owes events and has not been free since: an event joins the debt at once.
    fn owes_busy(version: &Version, owe: &Owe) -> bool {
        let mut busy = lock(&version.busy);
        if busy.owed.is_empty() || busy.instance != version.running.instances() {
            return false;
        }
        owe.clone().into(&mut busy.owed);
        true
    }

    /// A call of the instance of `version` ended: what it owes is told, if it is still the instance of the version that
    /// answers — `alive`: it did not end. A version made since and the instance made after a trap owe nothing: they read
    /// the state at their top level.
    fn pay_busy(&self, version: &Arc<Version>, alive: bool, idle: bool) {
        let owed = {
            let mut busy = lock(&version.busy);
            busy.paying = false;
            let owed = std::mem::take(&mut busy.owed);
            if !alive || busy.instance != version.running.instances() {
                return;
            }
            busy.rounds += 1;
            owed
        };
        let answers = self
            .current()
            .is_some_and(|current| Arc::ptr_eq(&current, version));
        if answers && !owed.is_empty() {
            let counter = match idle {
                true => &self.told_again.1,
                false => &self.told_again.0,
            };
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.pay(owed);
        }
    }

    /// For tests: how many times events that a busy instance owed were told again (docs/decisions/0109) when one of its
    /// calls ended, and when it had no call left.
    pub(crate) fn told_again(&self) -> (u64, u64) {
        let (at_end, idle) = &self.told_again;
        let at_end = at_end.load(std::sync::atomic::Ordering::SeqCst);
        (at_end, idle.load(std::sync::atomic::Ordering::SeqCst))
    }

    pub(crate) fn running(&self) -> Option<RunningPlugin> {
        self.current().map(|version| version.running.clone())
    }

    pub(crate) fn reloads(&self) -> u64 {
        lock(&self.state).reloads
    }

    /// The time its instances ran since it was registered in the project, every version of its code together: its
    /// code and the work of the host at the border, without the waits for services (AG-17, docs/decisions/0124,
    /// decision 6). A replay of its recordings is not in it: that runs another plugin.
    pub(crate) fn code_time(&self) -> Duration {
        self.code_time.total()
    }

    /// The most of [`Self::code_time`] within one window of ten seconds since it was registered in the project
    /// (AG-17, docs/decisions/0128): the measure of the threshold of a suggested port.
    pub(crate) fn busiest_code_time(&self) -> Duration {
        self.code_time.busiest()
    }

    /// Its code, loaded now if it is not: the caller waits until it is or it cannot be — for the first frame of the
    /// window at most [`FRAME_PATIENCE`], then for the version at most the limit `waking` of the host; either ends
    /// with what it waited for, not with the limit of a handler (docs/decisions/0104). The loading goes on.
    /// `by_agent`: an agent's method caused the call, and the load it starts is the agent's (docs/decisions/0102).
    pub(crate) async fn wake_for(
        self: &Arc<Self>,
        by_agent: bool,
    ) -> Result<Arc<Version>, ApiError> {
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
            state.for_agent |= by_agent;
            let (sender, answer) = async_channel::bounded(1);
            state.waiters.push(sender);
            answer
        };
        // Full: the worker has a signal already.
        let _ = self.jobs.try_send(());
        self.made(answer).await
    }

    /// The version a waiter of the worker hears: after the first frame of the window, within the limit `waking`.
    async fn made(
        &self,
        answer: async_channel::Receiver<Result<Arc<Version>, ApiError>>,
    ) -> Result<Arc<Version>, ApiError> {
        if !self.context.gate.is_open() {
            let gate = self.context.gate.clone();
            let opened = async {
                gate.wait().await;
                true
            };
            let timer = self.context.runtime.timer(FRAME_PATIENCE);
            let late = async {
                timer.await;
                false
            };
            if !futures_lite::future::or(opened, late).await {
                return Err(self.waits_for_window());
            }
        }
        let limit = self.context.host.limits().waking;
        let timer = self.context.runtime.timer(limit);
        let made = async { Some(answer.recv().await) };
        let late = async {
            timer.await;
            None
        };
        match futures_lite::future::or(made, late).await {
            Some(answer) => answer.unwrap_or_else(|_| Err(self.gone())),
            None => Err(self.still_loading(limit)),
        }
    }

    /// The first frame of the window of the project did not come within [`FRAME_PATIENCE`] (PL-3).
    fn waits_for_window(&self) -> ApiError {
        ErrorCode::PluginNotNow.error(
            format!("plugin {}", self.id),
            format!(
                "the code of the plugin did not start: it waits for the first frame of the window of its project, \
                 which did not come within {} ms, and no code of a third-party plugin runs before it",
                FRAME_PATIENCE.as_millis()
            ),
            "a window of the project that has drawn its first frame",
            "run it again in a moment; if it says so again, the window of the project is not drawn: ask the person \
             to show it. plugins.list says `waits-for-window` until it is drawn",
        )
    }

    /// The code was not made within the limit `waking` of the host: the call ends, the loading goes on.
    fn still_loading(&self, limit: Duration) -> ApiError {
        ErrorCode::PluginLoading.error(
            format!("plugin {}", self.id),
            format!(
                "the code of the plugin is still being loaded — the engine of plugins compiled the first time, its \
                 TypeScript converted, the top level of its modules run —, and the call did not wait longer than {} \
                 ms; the loading goes on",
                limit.as_millis()
            ),
            "a plugin whose code is loaded",
            "run it again in a moment: a call after the loading finds the code loaded",
        )
    }

    /// Wakes it without waiting: an event of `activation` (PL-3). What an agent's method caused is the agent's.
    pub(crate) fn wake_in_background(self: &Arc<Self>) {
        let this = self.clone();
        let by_agent = webcyclone_core::is_for_agent();
        self.context.runtime.spawn(Box::pin(async move {
            let _ = this.wake_for(by_agent).await;
        }));
    }

    /// A version of the draft made from its files as they are now, loaded: what a freeze takes (PL-21). Wakes the
    /// plugin; the error of the draft is the answer, also when the version before answers on.
    pub(crate) async fn fresh_draft(self: &Arc<Self>) -> Result<Arc<Version>, ApiError> {
        let answer = {
            let mut state = lock(&self.state);
            if state.closed {
                return Err(self.gone());
            }
            state.woken = true;
            state.for_agent |= webcyclone_core::is_for_agent();
            let (sender, answer) = async_channel::bounded(1);
            state.fresh.push(sender);
            answer
        };
        // Full: the worker has a signal already; the step after the one that runs answers.
        let _ = self.jobs.try_send(());
        self.made(answer).await
    }

    /// Its files may have changed: a woken plugin gets a new version if they did, also one whose code failed;
    /// the next wake of a sleeping one reads them anyway. A frozen plugin gets one when its snapshot changed.
    pub(crate) fn reload(&self) {
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        let woken = state.woken;
        state.for_agent |= woken && webcyclone_core::is_for_agent();
        drop(state);
        if woken {
            let _ = self.jobs.try_send(());
        }
    }

    /// A person asked for its code again (Reload of the window Plugins, docs/decisions/0081): the version that
    /// answers goes, and so does the error of the files that failed; a woken plugin gets a new instance from its
    /// files or its snapshot at once, also when they did not change, and the next call waits for it. A sleeping
    /// plugin is loaded by the next call anyway.
    pub(crate) fn restart(&self) {
        self.restart_answering(None);
    }

    /// [`Self::restart`], and `answer` hears the version the step it starts makes, or its error, once its status is
    /// told: what `plugins.reload` answers with (item 8 of the fixes of review A, docs/decisions/0102). A sleeping
    /// plugin makes no step: `answer` is dropped.
    pub(crate) fn restart_answering(
        &self,
        answer: Option<async_channel::Sender<Result<Arc<Version>, ApiError>>>,
    ) {
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        if state.version.take().is_some() {
            state.reloads += 1;
            state.replaced = true;
        }
        state.failed = None;
        let woken = state.woken;
        state.for_agent |= woken && webcyclone_core::is_for_agent();
        if woken && let Some(answer) = answer {
            state.fresh.push(answer);
        }
        drop(state);
        if woken {
            let _ = self.jobs.try_send(());
        }
    }

    /// Starts recording its calls (AG-9, docs/decisions/0095): the version that answers goes, so that the recording
    /// starts with a new instance and its entry `activate` (question 9 of docs/decisions/0091).
    pub(crate) fn start_recording(
        self: &Arc<Self>,
        header: Header,
        at: &Where,
        key: [u8; 32],
    ) -> Result<String, ApiError> {
        let name = header.name.clone();
        {
            let mut slot = lock(&self.recording);
            if slot.is_some() {
                return Err(ErrorCode::RecordingAlreadyOn.error(
                    format!("plugin {}", self.id),
                    "the plugin is being recorded in this project already",
                    "a plugin that is not being recorded",
                    "stop the recording first",
                ));
            }
            let typed = text_prompts(&self.read());
            // Told when the recording is full, on whatever thread recorded the last call: it ends on its own.
            let weak = Arc::downgrade(self);
            let on_full = Box::new(move || {
                let weak = weak.clone();
                let _ = std::thread::Builder::new()
                    .name("plugin recording".into())
                    .spawn(move || {
                        if let Some(lazy) = weak.upgrade() {
                            lazy.end_recording(Ended::Full);
                        }
                    });
            });
            *slot = Some(Recorder::new(header, at, key, typed, on_full));
        }
        self.set_recording_status(Some(name.clone()));
        self.restart();
        Ok(name)
    }

    /// Ends the recording of its calls, if one runs, and keeps it: written on a thread of its own (AR-4), then told
    /// to whoever listens to the ends of recordings; the receiver gets where it is kept. `None`: nothing was
    /// recorded.
    pub(crate) fn end_recording(
        &self,
        why: Ended,
    ) -> Option<async_channel::Receiver<Result<Kept, ApiError>>> {
        let recorder = lock(&self.recording).take()?;
        let finished = recorder.finish()?;
        self.set_recording_status(None);
        let (sender, receiver) = async_channel::bounded(1);
        let ends = self.context.recording_ends.clone();
        let plugin = self.id.clone();
        let keep = move || {
            let kept = finished.write();
            ends.tell(&RecordingEnd {
                plugin,
                why,
                kept: kept.clone(),
            });
            let _ = sender.try_send(kept);
        };
        let keep = Arc::new(Mutex::new(Some(keep)));
        let on_thread = keep.clone();
        let spawned = std::thread::Builder::new()
            .name("plugin recording".into())
            .spawn(move || {
                if let Some(keep) = lock(&on_thread).take() {
                    keep();
                }
            });
        // No thread: the recording is not lost.
        if spawned.is_err()
            && let Some(keep) = lock(&keep).take()
        {
            keep();
        }
        Some(receiver)
    }

    /// The name of the recording being made.
    pub(crate) fn recording_name(&self) -> Option<String> {
        lock(&self.recording)
            .as_ref()
            .map(|recorder| recorder.name().to_owned())
    }

    /// The recording being made, and how far.
    pub(crate) fn recording_now(&self) -> Option<crate::recording::RecordingNow> {
        let recording = lock(&self.recording);
        let recorder = recording.as_ref()?;
        let (calls, bytes) = recorder.progress();
        Some(crate::recording::RecordingNow {
            name: recorder.name().to_owned(),
            calls: u32::try_from(calls).unwrap_or(u32::MAX),
            bytes: bytes as u64,
        })
    }

    /// What a person allowed it, from its next call on. `bound`: the content of its folder they allowed it for; `None`,
    /// whatever its folder has (docs/decisions/0214).
    pub(crate) fn allow(&self, granted: Permissions, bound: Option<Content>) {
        let mut before = lock(&self.bound);
        *before = bound;
        self.context.registry.set_granted(&self.id, granted);
    }

    /// Before a line of the draft runs: its files were read after the person's answer was looked up. Code that is not
    /// what they allowed something for has nothing; the look at the folder that its change causes asks them.
    fn compare(&self, draft: &Draft) {
        let bound = lock(&self.bound);
        let texts = draft.sources.values().map(|text| text.as_bytes());
        if bound.as_ref().is_some_and(|content| !content.has(texts)) {
            let registry = &self.context.registry;
            registry.set_granted(&self.id, Permissions::default());
        }
    }

    /// Its folder has the content `now`; `None`: nobody can say. When a person allowed it something for another one, it has
    /// nothing from now on, until they are asked: `false`.
    pub(super) fn is_what_was_allowed(&self, now: Option<&Content>) -> bool {
        let bound = lock(&self.bound);
        let is_so = bound
            .as_ref()
            .is_none_or(|bound| now.is_some_and(|now| now.fingerprint == bound.fingerprint));
        if !is_so {
            let registry = &self.context.registry;
            registry.set_granted(&self.id, Permissions::default());
        }
        is_so
    }

    /// What it may do changed: a recording of what it did with the permissions before ends.
    pub(crate) fn permissions_changed(&self, granted: &[String]) {
        let differs = lock(&self.recording)
            .as_ref()
            .is_some_and(|recorder| recorder.granted() != granted);
        if differs {
            self.end_recording(Ended::PermissionsChanged);
        }
    }

    /// What a version made from the code with this fingerprint is made with: the account of the time of its code, and
    /// the recording that runs, unless the code is another one than the recording is of — then the recording ends.
    fn extras_for(&self, fingerprint: &str) -> Extras {
        let recorder = lock(&self.recording).clone();
        let recording = match recorder {
            Some(recorder) if recorder.version(fingerprint) => Some(recorder),
            Some(_) => {
                self.end_recording(Ended::CodeChanged);
                None
            }
            None => None,
        };
        Extras {
            recording,
            code_time: Some(self.code_time.clone()),
            ..Extras::default()
        }
    }

    fn set_recording_status(&self, name: Option<String>) {
        let (id, origin) = (self.id.as_str(), self.origin);
        let folder = self.folder();
        self.context.statuses.change(
            id,
            origin,
            || found(id, origin, folder),
            |status| status.recording = name,
        );
    }

    /// The plugin is gone from the registry: its calls end, its instances go with the last of them.
    pub(crate) fn close(&self) {
        self.end_recording(Ended::Removed);
        let mut state = lock(&self.state);
        state.closed = true;
        state.version = None;
        let mut waiters = std::mem::take(&mut state.waiters);
        waiters.append(&mut state.fresh);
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

    /// The operation of making a version, named by the plugin (UI-10); `None` without a store of operations.
    fn loading_operation(&self) -> Option<webcyclone_core::Operation> {
        let registry = &self.context.registry;
        let operations = registry.operations()?;
        // The names of the operations of the core are English, as the interface of the first release (QA-4).
        let name = registry.plugin_name(&self.id, "en");
        let name = name.unwrap_or_else(|| self.id.clone());
        let title = webcyclone_core::CoreText::LoadingPlugin { name };
        Some(operations.begin(webcyclone_core::OperationText::Core(title)))
    }

    /// Makes a version, if the plugin is woken, and answers the ones who wait.
    async fn step(self: &Arc<Self>) {
        let (folder, main, unchanged, source, fresh, for_agent) = {
            let mut state = lock(&self.state);
            if !state.woken || state.closed {
                return;
            }
            let for_agent = std::mem::take(&mut state.for_agent);
            let main = state.read.manifest.main.clone().unwrap_or_default();
            let failed = state.failed.as_ref().and_then(|(_, files)| files.clone());
            let version = state.version.as_ref();
            let unchanged = version
                .map(|version| version.fingerprint.clone())
                .or(failed);
            let fresh = std::mem::take(&mut state.fresh);
            let source = state.source.clone();
            (
                state.folder.clone(),
                main,
                unchanged,
                source,
                fresh,
                for_agent,
            )
        };
        let chosen = self.module_sha();
        // Nothing of a third-party plugin runs before the first frame of the window (PL-3).
        self.context.gate.wait().await;
        // What the person waits for: an operation of the project, which ends with the making however it ends (UI-10).
        let mut loading = self.loading_operation();
        let delay = *lock(&self.context.loading_delay);
        if let Some(delay) = delay {
            self.context.runtime.timer(delay).await;
        }
        let making = async {
            match source {
                Source::Draft => self.make(folder.clone(), main, unchanged).await,
                Source::Frozen(snapshot) => self.make_frozen(snapshot, unchanged).await,
            }
        };
        // The load of a version an agent's method asked for — the top level of its module — is a call of the agent:
        // the request that makes the instance carries it (docs/decisions/0102).
        let made = match for_agent {
            true => webcyclone_core::ForAgent::new(making).await,
            false => making.await,
        };
        // A version that failed is told by a notification: the indicator does not keep it.
        if made.is_err()
            && let Some(loading) = loading.take()
        {
            loading.fail();
        }
        drop(loading);
        // Before the lock of the state: reading the manifest takes it.
        let unheard = self.manifest_problems();
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        // The record of the gate chose another code while this version was made — the module turned on or off,
        // `set_module` —: it is not the code that runs now, and nobody waiting is answered by it; the next step makes
        // the one that is (docs/decisions/0131). A module the host refused in this step is no other choice.
        let now = state
            .module
            .as_ref()
            .map(|module| module.sha256().to_owned());
        let refused_here =
            now.is_none() && state.dropped_module.is_some() && state.dropped_module == chosen;
        if now != chosen && !refused_here {
            state.fresh.extend(fresh);
            drop(state);
            let _ = self.jobs.try_send(());
            return;
        }
        // The version went while this one was made (Reload, a switch between the draft and the snapshot), and the
        // files are the ones of the version that went: a version is made anew, and whoever waits waits for it
        // instead of hearing that the plugin is removed (review B, finding 7). The next step has nothing to
        // compare with, so it makes one.
        if matches!(made, Ok(None)) && state.version.is_none() && state.failed.is_none() {
            state.fresh.extend(fresh);
            drop(state);
            let _ = self.jobs.try_send(());
            return;
        }
        let waiters = std::mem::take(&mut state.waiters);
        // A freeze takes the version of the files as they are now, or their error.
        let fresh_answer = match &made {
            Ok(Some(version)) => Ok(version.clone()),
            Ok(None) => match (&state.version, &state.failed) {
                (Some(version), _) => Ok(version.clone()),
                (None, Some((errors, _))) => Err(errors[0].clone()),
                (None, None) => Err(self.gone()),
            },
            Err(Failed { errors, .. }) => Err(errors[0].clone()),
        };
        let mut told = Vec::new();
        let mut refresh = false;
        // A recording started while this version was made without it: it starts with a version of its own.
        if let Ok(Some(version)) = &made {
            let recording = lock(&self.recording).clone();
            let without = recording.is_some_and(|recording| {
                !version
                    .recorded
                    .as_ref()
                    .is_some_and(|recorded| Arc::ptr_eq(recorded, &recording))
            });
            if without {
                state.fresh.extend(fresh);
                drop(state);
                let _ = self.jobs.try_send(());
                return;
            }
        }
        let answer = match made {
            Ok(Some(version)) => {
                if state.version.is_some() {
                    state.reloads += 1;
                }
                // A new version starts keeping up anew; the person heard of the plugin once.
                lock(&self.slow).0 = 0;
                refresh = state.version.is_some() || std::mem::take(&mut state.replaced);
                state.version = Some(version.clone());
                state.failed = None;
                told.clone_from(&version.missing);
                let mut missing = version.missing.clone();
                missing.extend(unheard.iter().cloned());
                self.status(&folder, PluginState::Running, missing, state.reloads);
                Ok(version)
            }
            // The files that answer, or that failed, again: what was said of them stands.
            Ok(None) => match (&state.version, &state.failed) {
                (Some(version), _) => {
                    let mut missing = version.missing.clone();
                    missing.extend(unheard.iter().cloned());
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
        // A version answers: it hears what the plugin did not get before it.
        let owed = match &answer {
            Ok(_) => std::mem::take(&mut state.owed),
            Err(_) => Owed::default(),
        };
        drop(state);
        self.pay(owed);
        for waiter in waiters {
            let _ = waiter.try_send(answer.clone());
        }
        for waiter in fresh {
            let _ = waiter.try_send(fresh_answer.clone());
        }
        if !told.is_empty() {
            self.context.tell_about(&self.id, self.origin, told);
        }
        if refresh {
            self.refresh_windows();
        }
    }

    /// A new version replaced the one before: the core asks it for what its open windows show, which the version
    /// before said and the new one may not know (review B, finding 9). A hidden window is not asked.
    fn refresh_windows(&self) {
        let read = self.read();
        let services = self.services();
        for contribution in &read.manifest.contributions {
            if let api::manifest::Contribution::ToolWindow(window) = contribution {
                let _ = services.tool_windows.refresh(window.id.clone(), None);
            }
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
            .make(&self.id, folder, main.clone(), unchanged)
            .await?;
        let Some(draft) = draft else {
            return Ok(None);
        };
        self.compare(&draft);
        let extras = self.extras_for(&draft.fingerprint);
        let recorded = extras.recording.clone();
        let running = self.context.host.plugin_with(
            &self.id,
            draft.code.clone(),
            self.services(),
            self.caller(),
            extras,
        );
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
            busy: Mutex::default(),
            draft: Some(DraftOf {
                sources: draft.sources,
                order: draft.order,
                main,
                code: draft.code,
            }),
            recorded,
            module: None,
        };
        Ok(Some(Arc::new(version)))
    }

    /// A version of a frozen plugin from its bytecode: from the cache when it has the bytecode of this snapshot for
    /// this engine, else compiled from the snapshot and kept there (PL-21). Bytecode of the cache that the engine
    /// refuses or that traps is made again once from the snapshot (PL-16, REL-1). `None` when it is the snapshot
    /// of `unchanged`.
    async fn make_frozen(
        &self,
        snapshot: Arc<Snapshot>,
        unchanged: Option<String>,
    ) -> Result<Option<Arc<Version>>, Failed> {
        // The module the record of the gate turned on (docs/decisions/0131), another code than the bytecode of the same
        // snapshot.
        let module = lock(&self.state).module.clone();
        let fingerprint = match &module {
            Some(module) => format!(
                "module {} frozen {}",
                &module.sha256()[..16],
                snapshot.fingerprint
            ),
            None => format!("frozen {}", snapshot.fingerprint),
        };
        if unchanged.as_ref() == Some(&fingerprint) {
            return Ok(None);
        }
        let failed = |errors: Vec<ApiError>| Failed {
            fingerprint: Some(fingerprint.clone()),
            errors,
        };
        if let Some(module) = module {
            let chosen = module.sha256().to_owned();
            let extras = self.extras_for(&fingerprint);
            let recorded = extras.recording.clone();
            let running = self.context.host.plugin_with(
                &self.id,
                Code::Module(module),
                self.services(),
                self.caller(),
                extras,
            );
            match running.activate().await {
                Ok(()) => {
                    let version = self.frozen_version(running, fingerprint, recorded, Some(chosen));
                    return Ok(Some(version));
                }
                // The host did not take the module — not the bytes checked, not a module of a plugin, another contract —:
                // its TypeScript runs, and the state of its port says why (docs/decisions/0131).
                Err(error) if is_refused_module(&error) => self.module_refused(&chosen, error),
                // It failed at its load — a trap of its top level, memory, the epoch —: it falls back, and its
                // TypeScript is made in the same step (docs/decisions/0133).
                Err(error) => self.fall_back(&chosen, error, false),
            }
        }
        let Some(main) = snapshot.main.clone() else {
            return Err(failed(vec![ApiError::new(
                "plugin.missing-file",
                format!(
                    "plugin {}, {}",
                    self.id,
                    frozen::in_snapshot(crate::manifest::MANIFEST)
                ),
                "the frozen plugin has no code",
                "`implementation` and `main` in the manifest of a plugin with code",
                "unfreeze the plugin",
            )]));
        };
        let services = self.services();
        let (cache, id, key) = (
            self.context.bytecode.clone(),
            self.id.clone(),
            snapshot.fingerprint.clone(),
        );
        let cached = in_thread("plugin bytecode", move || cache.read(&id, &key))
            .await
            .flatten();
        if let Some(bytecode) = cached {
            let extras = self.extras_for(&fingerprint);
            let recorded = extras.recording.clone();
            let running = self.context.host.plugin_with(
                &self.id,
                Code::Bytecode(bytecode),
                services.clone(),
                self.caller(),
                extras,
            );
            match running.activate().await {
                Ok(()) => {
                    return Ok(Some(self.frozen_version(
                        running,
                        fingerprint,
                        recorded,
                        None,
                    )));
                }
                // What the plugin did at its top level, not what the cache did.
                Err(error) if !is_broken(&error) => return Err(failed(vec![error])),
                Err(_) => {}
            }
        }
        let code = self
            .context
            .drafts
            .snapshot(&self.id, snapshot.modules.clone(), main)
            .await
            .map_err(&failed)?;
        let Some((files, main, links)) = frozen::snapshot_code(&code) else {
            let error = ApiError::new(
                "plugin.converter-failed",
                format!("plugin {}", self.id),
                "the converter gave no JavaScript",
                "JavaScript of the snapshot",
                "report it as a defect of WebCyclone",
            );
            return Err(failed(vec![error]));
        };
        let bytecode = self
            .context
            .host
            .compile(&self.id, services.clone(), files, &main, links)
            .await
            .map_err(|error| failed(vec![error]))?;
        let (cache, id, key, kept) = (
            self.context.bytecode.clone(),
            self.id.clone(),
            snapshot.fingerprint.clone(),
            bytecode.clone(),
        );
        in_thread("plugin bytecode", move || cache.write(&id, &key, &kept)).await;
        let extras = self.extras_for(&fingerprint);
        let recorded = extras.recording.clone();
        let running = self.context.host.plugin_with(
            &self.id,
            Code::Bytecode(bytecode),
            services,
            self.caller(),
            extras,
        );
        running
            .activate()
            .await
            .map_err(|error| failed(vec![error]))?;
        Ok(Some(self.frozen_version(
            running,
            fingerprint,
            recorded,
            None,
        )))
    }

    /// Its services, one host for all its versions, draft or frozen: its store, secrets and marks are its own
    /// (docs/decisions/0073), and what it names is checked to be its own (docs/decisions/0078).
    fn services(&self) -> api::Host {
        let services = self.services.get_or_init(|| {
            let registry = &self.context.registry;
            // A plugin of the project keeps its data and secrets apart from one of another project with the same
            // id (docs/decisions/0084).
            let of_project = self.origin == Origin::Project;
            registry.host_of_placed(&self.context.services, &self.id, of_project)
        });
        services.clone()
    }

    /// What checks each of its calls against what a person allowed it (docs/decisions/0078).
    fn caller(&self) -> Caller {
        match &self.context.files {
            Some(files) => Caller::new(&self.id, self.context.registry.clone(), files.clone()),
            None => Caller::nobody(&self.id),
        }
    }

    fn frozen_version(
        &self,
        running: RunningPlugin,
        fingerprint: String,
        recorded: Option<Arc<Recorder>>,
        module: Option<String>,
    ) -> Arc<Version> {
        let read = self.read();
        let missing = missing_handlers(&read, running.methods().unwrap_or_default());
        Arc::new(Version {
            handlers: running.handlers(),
            running,
            fingerprint,
            missing,
            draft: None,
            recorded,
            busy: Mutex::default(),
            module,
        })
    }

    /// An event of the plugin ended: by its limit (`slow`) or not. Events that keep ending by the limit are a problem
    /// of the plugin in the window Plugins, said once to the person: what the plugin shows falls behind the edits
    /// (review B, finding 10). One that keeps up again takes the problem back.
    fn event_ended(&self, handler: &str, slow: bool) {
        let mut state = lock(&self.slow);
        let (in_a_row, told) = *state;
        if !slow {
            *state = (0, told);
            drop(state);
            if in_a_row >= SLOW_IN_A_ROW {
                self.change_problems(|problems| {
                    problems.retain(|problem| problem.code != TOO_SLOW)
                });
            }
            return;
        }
        let now = in_a_row + 1;
        *state = (now, told || now == SLOW_IN_A_ROW);
        drop(state);
        if now != SLOW_IN_A_ROW {
            return;
        }
        let error = ApiError::new(
            TOO_SLOW,
            format!("plugin {}, {handler}", self.id),
            format!(
                "the plugin does not keep up: {SLOW_IN_A_ROW} events in a row ended by the limit of an event \
                 ({} ms), so what it shows falls behind",
                self.context.host.limits().event.as_millis()
            ),
            "a handler of an event that ends within its limit",
            "handle only what the event changed — the lines of its edits — and leave long work to a command that the \
             event starts; the examples acme.todo and acme.no-console show how",
        );
        let problem = error.clone();
        self.change_problems(move |problems| {
            problems.retain(|known| known.code != TOO_SLOW);
            problems.push(problem);
        });
        if !told {
            self.context.tell_about(&self.id, self.origin, vec![error]);
        }
    }

    fn change_problems(&self, change: impl FnOnce(&mut Vec<ApiError>)) {
        let (id, origin) = (self.id.as_str(), self.origin);
        let folder = self.folder();
        self.context.statuses.change(
            id,
            origin,
            || found(id, origin, folder),
            |status| change(&mut status.problems),
        );
    }

    /// A call of the version `version` ended with an error. A version in Rust whose instance ended — a trap, a panic, a
    /// loop the epoch stopped, memory, the stack — falls back to its frozen TypeScript at the first (AG-16,
    /// docs/decisions/0133). One that waited past its limit at an `.await` lives on, as a TypeScript would: no
    /// fall-back.
    fn after_error(&self, version: &Version) {
        let Some(module) = &version.module else {
            return;
        };
        if let Some(died) = version.running.died() {
            self.fall_back(module, died, true);
        }
    }

    /// The module `sha` failed with `error`: it is dropped — once, by the first call that sees it —, the port is
    /// `fell-back` with why, the version that answers goes (`in_work`: a running version; else the step that loads makes
    /// the TypeScript itself), and the next call waits for the one made from the bytecode of the snapshot, as after a
    /// reload. The memory of the fall-back is written in the data of the application, the other projects read the
    /// folder again, and who listens hears of it once (the notification of the person).
    fn fall_back(&self, sha: &str, error: ApiError, in_work: bool) {
        let reason = super::port::fell_back_reason(&self.id, error);
        {
            let mut state = lock(&self.state);
            if !state
                .module
                .as_ref()
                .is_some_and(|module| module.sha256() == sha)
            {
                return;
            }
            state.module = None;
            state.dropped_module = Some(sha.to_owned());
            if self.origin == Origin::Global {
                let memory = super::port::FellBack {
                    module: sha.to_owned(),
                    reason: reason.clone(),
                };
                self.context.process.falls_back(&self.id, memory);
            }
        }
        let (id, origin) = (self.id.as_str(), self.origin);
        let folder = self.folder();
        let port = webcyclone_core::api::plugins::PortState::FellBack(reason.clone());
        self.context.statuses.change(
            id,
            origin,
            || found(id, origin, folder.clone()),
            |status| status.port = port,
        );
        if in_work {
            self.restart();
        }
        self.context.fell_back(FellBackOf {
            plugin: self.id.clone(),
            origin,
            folder,
            module: sha.to_owned(),
            reason,
        });
    }

    /// The module the gate turned on was refused by the host when it was loaded: it is dropped, its TypeScript runs, and
    /// its port is `stale` with the refusal.
    fn module_refused(&self, sha: &str, error: ApiError) {
        {
            let mut state = lock(&self.state);
            // Another module chosen meanwhile is not the one refused.
            if state
                .module
                .as_ref()
                .is_some_and(|module| module.sha256() == sha)
            {
                state.module = None;
                state.dropped_module = Some(sha.to_owned());
            }
        }
        let (id, origin) = (self.id.as_str(), self.origin);
        let folder = self.folder();
        self.context.statuses.change(
            id,
            origin,
            || found(id, origin, folder),
            |status| status.port = webcyclone_core::api::plugins::PortState::Stale(error),
        );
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

/// The code of the problem of a plugin whose events keep ending by their limit.
const TOO_SLOW: &str = "plugin.too-slow";

/// The commands of the text prompts of a plugin, each with its argument `text`: what a person types there is kept
/// out of a recording (AG-10, question 6 of docs/decisions/0091).
fn text_prompts(read: &ReadManifest) -> BTreeMap<String, BTreeSet<String>> {
    let prompts =
        read.manifest
            .contributions
            .iter()
            .filter_map(|contribution| match contribution {
                api::manifest::Contribution::TextPrompt(prompt) => Some(prompt.command.clone()),
                _ => None,
            });
    prompts
        .map(|command| (command, BTreeSet::from(["text".to_owned()])))
        .collect()
}

/// Says that an event did not end in time when it is dropped first: the core drops the handler of an event past its
/// limit. Not one whose code had not started: it waited for its instance, which is not slowness of its code.
struct Watched<'a> {
    lazy: &'a Lazy,
    handler: &'static str,
    clock: Option<&'a HandlerClock>,
    ended: bool,
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        let started = self.clock.is_none_or(HandlerClock::has_started);
        if !self.ended && started {
            self.lazy.event_ended(self.handler, true);
        }
    }
}

/// An event of documents that waits for its plugin to be loaded. Dropped while it waits — the core ended the call at
/// its limit before the event gave up waiting — it is not delivered: the plugin hears `lost`, now if a version answers
/// already, else when one does (docs/decisions/0090).
struct Waiting<'a> {
    lazy: &'a Lazy,
    armed: bool,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let lazy = self.lazy;
        if lazy.current_or_owe(|owed| owed.documents = true).is_some() {
            lazy.context.calls.tell_lost(&lazy.id, true, false);
        }
    }
}

/// Bytecode the engine refused, that QuickJS could not read (`SyntaxError: checksum error`, with no place in the
/// plugin) or that broke its instance: of the cache, not of the plugin.
fn is_broken(error: &ApiError) -> bool {
    let unread = error.code == "plugin.exception"
        && error.source.is_none()
        && error.place.ends_with("engine.load-bytecode");
    unread
        || matches!(
            error.code.as_str(),
            "plugin.broken-bytecode" | "plugin.trap" | "plugin.stack-overflow"
        )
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

    /// An event of documents: delivered to the plugin that is awake; one that wakes it waits for that most of its
    /// limit. An event the plugin does not get — it is not loaded in time, or its code failed — is not lost silently:
    /// the plugin hears `document-event.lost` in the turn of its events when a version answers (docs/decisions/0090).
    async fn event_of<F>(
        &self,
        handler: &'static str,
        origin: webcyclone_core::CallOrigin,
        clock: Option<HandlerClock>,
        loss: bool,
        deliver: F,
    ) -> Result<(), ApiError>
    where
        F: AsyncFnOnce(Arc<Version>) -> Result<(), ApiError>,
    {
        let deliver_to = async |version: Arc<Version>| {
            if Lazy::owes_busy(&version, &Owe::Documents) {
                return Ok(());
            }
            let delivered = deliver(version.clone());
            let watched = Some((handler, loss));
            self.delivered(watched, &version, clock.as_ref(), Owe::Documents, delivered)
                .await
        };
        if let Some(version) = self.0.current() {
            return deliver_to(version).await;
        }
        let timer = self.0.context.runtime.timer(self.0.context.event_wait);
        let waking = async { Some(self.0.wake_for(origin.by_agent).await) };
        let late = async {
            timer.await;
            None
        };
        // The core may end the call while it waits, at its limit on a busy machine: the event is owed then too.
        let mut waiting = Waiting {
            lazy: &self.0,
            armed: true,
        };
        let woke = futures_lite::future::or(waking, late).await;
        waiting.armed = false;
        match woke {
            Some(Ok(version)) => deliver_to(version).await,
            // The error of its code is the one of its status and was told: an event is not a question to it. It is
            // still being loaded: it goes on loading. Either way it gets the event now if a version answered
            // meanwhile, or hears that it lost it.
            Some(Err(_)) | None => match self.0.current_or_owe(|owed| owed.documents = true) {
                Some(version) => deliver_to(version).await,
                None => Ok(()),
            },
        }
    }
}

impl LazyHandlers {
    /// An event given to the instance of `version`: its limit counts from the start of its code. One whose code has
    /// not started within `Limits::busy` — the instance runs the code of other calls — is given up before it starts
    /// and owed to the instance as `owe` says (docs/decisions/0109); one whose code started ends by its limit, and is
    /// not told again (docs/decisions/0090). `watched`: the name under which an event that ends by its limit counts as
    /// slow (review B, finding 10), and whether the event says that events were lost — `lost`, `rescan` —: one that
    /// ends in time says nothing of whether the plugin keeps up, it came because it did not; `None` for a setting.
    async fn delivered(
        &self,
        watched: Option<(&'static str, bool)>,
        version: &Arc<Version>,
        clock: Option<&HandlerClock>,
        owe: Owe,
        delivered: impl Future<Output = Result<(), ApiError>>,
    ) -> Result<(), ApiError> {
        let loss = watched.is_some_and(|(_, loss)| loss);
        let mut watched = watched.map(|(handler, _)| Watched {
            lazy: &self.0,
            handler,
            clock,
            ended: false,
        });
        let mut delivered = std::pin::pin!(delivered);
        let result = match clock {
            Some(clock) => {
                let patience = self
                    .0
                    .context
                    .runtime
                    .timer(self.0.context.host.limits().busy);
                let answered = async { Some((&mut delivered).await) };
                let late = async {
                    patience.await;
                    None
                };
                let first = futures_lite::future::or(answered, late).await;
                if clock.has_started() {
                    // The instance started it: what it owes is told when a call ends again.
                    lock(&version.busy).rounds = 0;
                }
                match first {
                    Some(result) => result,
                    None if clock.give_up() => {
                        if let Some(watched) = &mut watched {
                            watched.ended = true;
                        }
                        self.0.owe_busy(version, owe);
                        return Ok(());
                    }
                    None => delivered.await,
                }
            }
            None => delivered.await,
        };
        if result.is_err() {
            self.0.after_error(version);
        }
        if let Some(mut watched) = watched {
            watched.ended = true;
            let slow = matches!(&result, Err(error) if error.code == "call.timeout");
            if slow || !loss {
                self.0.event_ended(watched.handler, slow);
            }
        }
        result
    }
}

/// Handlers whose calls wake the plugin and wait for it.
macro_rules! waking {
    ($handler:ident: $( fn $method:ident(&self $(, $arg:ident: $type:ty)*) -> $out:ty; )*) => {
        $(
            fn $method(&self $(, $arg: $type)*) -> BoxFuture<'_, Result<$out, ApiError>> {
                // The origin of the call goes with it to the version that wakes (docs/decisions/0084, 0097).
                let origin = webcyclone_core::call_origin();
                // The limit of the handler counts from the start of its code — the instance says when —: the first
                // frame, the loading and the calls the instance runs before it have limits of their own
                // (docs/decisions/0104, 0109).
                let _ = webcyclone_core::handler_clock();
                Box::pin(async move {
                    let version = self.0.wake_for(origin.by_agent).await?;
                    let handler = version.handlers.$handler.clone();
                    let handler = handler.ok_or_else(|| self.missing(stringify!($handler)))?;
                    let call =
                        webcyclone_core::with_call_origin(origin, || handler.$method($($arg),*));
                    let answer = call.await;
                    if answer.is_err() {
                        self.0.after_error(&version);
                    }
                    answer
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
        // The origin of the event goes with it to the version that hears it: an event an agent's method caused is the
        // agent's (docs/decisions/0097, 0102).
        let origin = webcyclone_core::call_origin();
        // Its limit counts from the start of its code (docs/decisions/0109).
        let clock = webcyclone_core::handler_clock();
        let loss = matches!(event, DocumentEvent::Lost);
        Box::pin(self.event_of(
            "documentHandler.event",
            origin,
            clock,
            loss,
            async move |version: Arc<Version>| {
                let handler = version.handlers.document_handler.clone();
                let handler = handler.ok_or_else(|| self.missing("document_handler"))?;
                let call = webcyclone_core::with_call_origin(origin, || handler.event(event));
                call.await
            },
        ))
    }
}

/// A change of a setting does not wake the plugin: it reads its settings when it is awake. A woken plugin that has no
/// version yet gets the change again when one answers (docs/decisions/0090).
impl SettingsHandler for LazyHandlers {
    fn changed(&self, key: String, value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        // A setting an agent's method changed is told by the agent (docs/decisions/0102).
        let origin = webcyclone_core::call_origin();
        // Its limit counts from the start of its code (docs/decisions/0109).
        let clock = webcyclone_core::handler_clock();
        Box::pin(async move {
            let owe = Owe::Setting(key.clone());
            let version = self.0.current_or_owe(|owed| owe.clone().into(owed));
            let Some(version) = version else {
                return Ok(());
            };
            if Lazy::owes_busy(&version, &owe) {
                return Ok(());
            }
            let handler = version.handlers.settings_handler.clone();
            let handler = handler.ok_or_else(|| self.missing("settings_handler"))?;
            let call = webcyclone_core::with_call_origin(origin, || handler.changed(key, value));
            self.delivered(None, &version, clock.as_ref(), owe, call)
                .await
        })
    }
}

/// A change of the project does not wake the plugin: a listener is told while it is awake. A woken plugin that has no
/// version yet hears `rescan` when one answers (docs/decisions/0090).
impl ProjectHandler for LazyHandlers {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        // A change an agent's method caused is told by the agent (docs/decisions/0102).
        let origin = webcyclone_core::call_origin();
        // Its limit counts from the start of its code (docs/decisions/0109).
        let clock = webcyclone_core::handler_clock();
        Box::pin(async move {
            let Some(version) = self.0.current_or_owe(|owed| owed.project = true) else {
                return Ok(());
            };
            if Lazy::owes_busy(&version, &Owe::Project) {
                return Ok(());
            }
            let handler = version.handlers.project_handler.clone();
            let handler = handler.ok_or_else(|| self.missing("project_handler"))?;
            let loss = matches!(event, ProjectEvent::Rescan(_));
            let call = webcyclone_core::with_call_origin(origin, || handler.event(event));
            let watched = Some(("projectHandler.event", loss));
            self.delivered(watched, &version, clock.as_ref(), Owe::Project, call)
                .await
        })
    }
}

/// A refusal of a module by the host before any of its code ran (docs/decisions/0126, section 4).
fn is_refused_module(error: &ApiError) -> bool {
    error.code == webcyclone_core::ErrorCode::PluginModuleRefused.as_str()
        || error.code == webcyclone_core::ErrorCode::PortOtherContract.as_str()
}
