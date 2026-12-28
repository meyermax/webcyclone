//! The life of third-party plugins (PL-2, PL-3, PL-18, PL-19, PL-20, PL-21, SEC-2, docs/decisions/0076): a folder
//! with `plugin.toml` and TypeScript becomes a plugin in the registry of each project, its code runs when
//! something needs it, and an edit of its files is a new version without a restart.
//!
//! - [`ProcessPlugins`] is what the process has once: the host with the engine, the converter of TypeScript, the
//!   watcher of the folder of the global plugins, `--safe-mode`.
//! - [`ProjectPlugins`] is what a project has: its plugins in its registry — a global plugin has an instance of
//!   its own in each project — the ones of the project while it is trusted, their statuses.
//!
//! Nothing of a plugin runs when it is found and registered: its commands, windows, settings, themes and the
//! initial texts of its status items are data of its manifest. Its code is loaded by what needs it (`lazy`), not
//! before the first frame of the window of the project ([`ProjectPlugins::first_frame`]).
//!
//! A plugin is a draft or frozen (PL-21, docs/decisions/0079): `frozen/` of its folder is the snapshot it runs from
//! ([`frozen`]), its bytecode a cache in the data of the application (`bytecode`). What a person does to a plugin —
//! freeze, unfreeze, reload, turn off and on — [`ProjectPlugins`] does; the built-in plugin `plugins` of the
//! application has the commands and the window Plugins (docs/decisions/0081).
//!
//! A frozen plugin may have a version in Rust (stage 6): [`port`] says where its state comes from.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

mod activation;
mod bytecode;
mod content;
mod decision;
mod draft;
pub mod frozen;
mod global;
mod lazy;
pub mod port;
mod project;
mod replays;
mod status;

pub use crate::code_time::WINDOW as CODE_WINDOW;
pub use activation::ACTIVATION_PLUGIN;
pub use decision::{Answers, Asking, Decision, GrantAsked, LoadDecision};
pub use frozen::FreezeSeam;
pub use global::{AgentWrites, Changed, PAUSE};
pub use lazy::FellBackOf;
pub(crate) use project::describe;
pub use project::{FolderOf, ProjectParts, ProjectPlugins, WeakProjectPlugins};
pub use replays::{MOST_BYTES, MOST_RECORDINGS, ModuleTested, Tested};
pub use status::{Account, Origin, PluginState, PluginStatus, Says, TOLD_HISTORY, Told};

use webcyclone_core::api::errors::ApiError;

use crate::{
    PluginHost, Settings,
    grammar::{GrammarHost, GrammarLimits, GrammarSettings},
    lock,
};
use bytecode::BytecodeCache;
use content::Contents;
use draft::Drafts;
use global::GlobalFolder;
pub(crate) use status::Statuses;

/// How long a call that needs the code of a third-party plugin waits for the first frame of the window of its project
/// (PL-3) before it is refused with what it waits for (docs/decisions/0104): `plugin.not-now`, not the limit of its
/// handler. Twelve times the first frame of a cold start (214–239 ms in a release build, stage 4): a call that comes
/// while the window of a project that opens draws its first frame waits for it.
pub const FRAME_PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);

/// What [`ProcessPlugins::wasm_started`] names: the engine of QuickJS of the plugins, the converter of TypeScript,
/// the engine of the grammars of languages.
pub const WASM_PARTS: [&str; 3] = ["engine", "converter", "grammar"];

/// How the plugins of a process are set up.
#[derive(Clone, Debug)]
pub struct ProcessSettings {
    /// `<configuration directory>/plugins`; `None` without the files of the user.
    pub global: Option<PathBuf>,
    /// The engine and the converter compiled by wasmtime between runs: `Paths::plugin_cache`.
    pub cache: Option<PathBuf>,
    /// `--safe-mode` (PL-19): no third-party plugin is read or run.
    pub safe_mode: bool,
    /// Whether the system tells about the changes of the folder of the global plugins; without it only
    /// [`ProcessPlugins::saw`] does, for tests on the executor of GPUI.
    pub watch_the_disk: bool,
    /// The threads and the limits of the host.
    pub host: Settings,
    /// The data directory of the application: the file of what a person answered about the permissions of the
    /// plugins is there (`Paths::plugin_permissions`), and no plugin reaches it (AG-5, docs/decisions/0078).
    /// `None` without the files of the user: the answers hold until the application quits.
    pub data: Option<PathBuf>,
}

/// What the plugins of a process share. A clone is the same.
#[derive(Clone)]
pub struct ProcessPlugins(Arc<ProcessShared>);

struct ProcessShared {
    settings: ProcessSettings,
    host: PluginHost,
    /// The grammars of the languages of plugins (docs/decisions/0080).
    grammars: GrammarHost,
    drafts: Arc<Drafts>,
    /// What a person answered about the permissions of the plugins of every project of the process.
    answers: Answers,
    /// The bytecode of frozen plugins: `<cache>/bytecode`.
    bytecode: Arc<BytecodeCache>,
    /// The folders of the plugins as they were read last (docs/decisions/0214).
    contents: Contents,
    /// For tests: between the files a freeze writes.
    freeze_seam: Mutex<Option<FreezeSeam>>,
    /// Started by the first project that looks for global plugins.
    folder: OnceLock<GlobalFolder>,
    /// The versions in Rust that failed and whose memory is being written, by the ids of the plugins: who reads the folder
    /// meanwhile does not start them again.
    falling: Mutex<BTreeMap<String, port::FellBack>>,
}

impl ProcessPlugins {
    /// Returns at once: nothing is read or compiled before a plugin needs it.
    pub fn new(mut settings: ProcessSettings) -> Self {
        let cache = settings.cache.clone();
        settings.host.cache = cache.as_ref().map(|cache| cache.join("engine"));
        let host = PluginHost::new(settings.host.clone());
        let drafts = Arc::new(Drafts::new(
            cache.as_ref().map(|cache| cache.join("typescript")),
        ));
        let grammars = GrammarHost::new(GrammarSettings {
            cache: cache.as_ref().map(|cache| cache.join("grammar")),
            limits: GrammarLimits::default(),
        });
        let bytecode = Arc::new(BytecodeCache::new(
            cache.map(|cache| cache.join("bytecode")),
        ));
        let answers = Answers::new(
            settings
                .data
                .as_ref()
                .map(|data| data.join(webcyclone_core::GRANTS_FILE)),
        );
        Self(Arc::new(ProcessShared {
            settings,
            host,
            grammars,
            drafts,
            answers,
            bytecode,
            contents: Contents::default(),
            freeze_seam: Mutex::default(),
            folder: OnceLock::new(),
            falling: Mutex::default(),
        }))
    }

    /// For tests: as if the engine module were another build. The bytecode of frozen plugins in the cache is bound
    /// to the SHA-256 of the engine module; with another one it is made again from the snapshots (PL-21).
    pub fn pretend_engine(&self, sha256: &str) {
        self.0.bytecode.pretend_engine(sha256);
    }

    /// For tests: `seam` is called after each file a freeze writes into its hidden folder, with its path in
    /// `frozen/`; an error stops the freeze there, as a failed write would.
    pub fn between_frozen_files(&self, seam: Option<FreezeSeam>) {
        *lock(&self.0.freeze_seam) = seam;
    }

    pub(crate) fn freeze_seam(&self) -> Option<FreezeSeam> {
        lock(&self.0.freeze_seam).clone()
    }

    pub(crate) fn bytecode(&self) -> &Arc<BytecodeCache> {
        &self.0.bytecode
    }

    pub(crate) fn contents(&self) -> &Contents {
        &self.0.contents
    }

    pub fn is_safe_mode(&self) -> bool {
        self.0.settings.safe_mode
    }

    pub fn host(&self) -> &PluginHost {
        &self.0.host
    }

    /// The grammars of the languages of plugins, one engine for the process (PL-11, docs/decisions/0080).
    pub fn grammars(&self) -> &GrammarHost {
        &self.0.grammars
    }

    /// What a person answered about the permissions of the plugins (PL-15): the product's decision, and where the
    /// window writes the answers.
    pub fn answers(&self) -> &Answers {
        &self.0.answers
    }

    /// The data directory of the application, which no plugin reaches.
    pub fn data(&self) -> Option<&PathBuf> {
        self.0.settings.data.as_ref()
    }

    /// The folder of the global plugins.
    pub fn global(&self) -> Option<&PathBuf> {
        self.0.settings.global.as_ref()
    }

    /// Makes the engine and the converter of TypeScript now, in the background, so that the first plugin that
    /// is woken does not wait for them. A project does it after its first frame when it has a plugin with code.
    pub async fn prepare(&self) -> Result<(), ApiError> {
        let engine = self.0.host.prepare();
        let converter = self.0.drafts.prepare();
        let (engine, converter) = futures_lite::future::zip(engine, converter).await;
        engine.map_err(|message| {
            ApiError::new(
                "plugin.engine",
                "engine",
                message,
                "an engine that starts",
                "report it as a defect of WebCyclone",
            )
        })?;
        converter
    }

    /// Whether the engine of the plugins and the converter of TypeScript are in memory now: a plugin with code
    /// that sleeps costs neither (review B, finding 4).
    pub fn made(&self) -> (bool, bool) {
        (self.0.host.is_made(), self.0.drafts.is_started())
    }

    /// The same with the answers of the process, which the product reads when the process starts
    /// (docs/decisions/0108); [`ProcessPlugins::new`] makes them from `settings.data`, read by the first decision.
    pub fn with_answers(settings: ProcessSettings, answers: Answers) -> Self {
        let made = Self::new(settings);
        let mut shared = Arc::try_unwrap(made.0).unwrap_or_else(|_| unreachable!("just made"));
        shared.answers = answers;
        Self(Arc::new(shared))
    }

    /// For tests: a process whose converter is let go after `idle` without a draft to convert.
    pub fn with_converter_idle(settings: ProcessSettings, idle: std::time::Duration) -> Self {
        let made = Self::new(settings);
        let cache = made.0.settings.cache.clone();
        let mut shared = Arc::try_unwrap(made.0).unwrap_or_else(|_| unreachable!("just made"));
        shared.drafts = Arc::new(Drafts::with_idle(
            cache.map(|cache| cache.join("typescript")),
            idle,
        ));
        Self(Arc::new(shared))
    }

    /// The modules of WASM the process started to make so far, in the order of [`WASM_PARTS`]. Each one is made
    /// when a third-party plugin needs it, never for a process without one (PL-3, docs/decisions/0083): the report
    /// of the startup says it.
    pub fn wasm_started(&self) -> Vec<&'static str> {
        let started = [
            self.0.host.runtime.is_started(),
            self.0.drafts.is_started(),
            self.0.grammars.has_engine(),
        ];
        let parts = WASM_PARTS.into_iter().zip(started);
        parts
            .filter(|(_, started)| *started)
            .map(|(name, _)| name)
            .collect()
    }

    /// An operation of an agent that may write the folder of the global plugins begins: until the guard drops, what
    /// changes there loads as the agent's, also when the system tells of it first (docs/decisions/0102). `None` when
    /// nothing watches the folder.
    pub fn agent_writes(&self) -> Option<AgentWrites> {
        self.watcher().map(GlobalFolder::agent_writes)
    }

    /// As if the system said that something happened at `path`, in the folder of the global plugins.
    pub fn saw(&self, path: &std::path::Path) {
        if let Some(folder) = self.watcher() {
            folder.saw(path);
        }
    }

    /// The version in Rust of a global plugin failed: it does not run from now on, though its memory is not on the disk yet.
    pub(crate) fn falls_back(&self, id: &str, memory: port::FellBack) {
        lock(&self.0.falling).insert(id.to_owned(), memory);
    }

    /// The memory is written, or cannot be.
    pub(crate) fn has_fallen_back(&self, id: &str) {
        lock(&self.0.falling).remove(id);
    }

    /// What fails now, until its memory is written.
    pub(crate) fn falling(&self, id: &str) -> Option<port::FellBack> {
        lock(&self.0.falling).get(id).cloned()
    }

    fn watcher(&self) -> Option<&GlobalFolder> {
        let global = self.0.settings.global.clone()?;
        if self.0.settings.safe_mode {
            return None;
        }
        let watch = self.0.settings.watch_the_disk;
        Some(
            self.0
                .folder
                .get_or_init(|| GlobalFolder::start(global, watch)),
        )
    }
}

/// Who hears that a recording of the calls of a plugin of a project ended and where it is kept: the window of the
/// project tells the person (docs/decisions/0095).
#[derive(Default)]
pub(crate) struct RecordingEnds(Mutex<Vec<async_channel::Sender<crate::recording::RecordingEnd>>>);

impl RecordingEnds {
    pub(crate) fn subscribe(&self) -> async_channel::Receiver<crate::recording::RecordingEnd> {
        let (sender, receiver) = async_channel::unbounded();
        let mut subscribers = lock(&self.0);
        subscribers.retain(|subscriber| !subscriber.is_closed());
        subscribers.push(sender);
        receiver
    }

    pub(crate) fn tell(&self, end: &crate::recording::RecordingEnd) {
        lock(&self.0).retain(|subscriber| subscriber.try_send(end.clone()).is_ok());
    }
}

/// Who hears that a version in Rust of a plugin of a project fell back to its TypeScript: the window of the project
/// tells the person (docs/decisions/0133).
#[derive(Default)]
pub(crate) struct FallBacks(Mutex<Vec<async_channel::Sender<lazy::FellBackOf>>>);

impl FallBacks {
    pub(crate) fn subscribe(&self) -> async_channel::Receiver<lazy::FellBackOf> {
        let (sender, receiver) = async_channel::unbounded();
        let mut subscribers = lock(&self.0);
        subscribers.retain(|subscriber| !subscriber.is_closed());
        subscribers.push(sender);
        receiver
    }

    pub(crate) fn tell(&self, fell: &lazy::FellBackOf) {
        lock(&self.0).retain(|subscriber| subscriber.try_send(fell.clone()).is_ok());
    }
}

/// `work` on a thread of its own (AR-4): the disk is never read on the thread that asks. `None` when no thread
/// could be made.
pub(crate) async fn in_thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, receiver) = async_channel::bounded(1);
    let spawned = thread::Builder::new().name(name.into()).spawn(move || {
        let _ = sender.send_blocking(work());
    });
    spawned.ok()?;
    receiver.recv().await.ok()
}

/// Opened once: before it, nothing of a third-party plugin runs.
#[derive(Clone)]
pub(crate) struct Gate(Arc<GateState>);

struct GateState {
    open: AtomicBool,
    /// Closed when the gate opens.
    done: (async_channel::Sender<()>, async_channel::Receiver<()>),
}

impl Gate {
    pub(crate) fn new() -> Self {
        Self(Arc::new(GateState {
            open: AtomicBool::new(false),
            done: async_channel::bounded(1),
        }))
    }

    /// Whether it was closed.
    pub(crate) fn open(&self) -> bool {
        let was_open = self.0.open.swap(true, Ordering::SeqCst);
        self.0.done.0.close();
        !was_open
    }

    pub(crate) fn is_open(&self) -> bool {
        self.0.open.load(Ordering::SeqCst)
    }

    pub(crate) async fn wait(&self) {
        if !self.is_open() {
            // Ends when the channel is closed.
            let _ = self.0.done.1.recv().await;
        }
    }
}

/// The status of a plugin when its folder is found.
pub(crate) fn found(id: &str, origin: Origin, folder: PathBuf) -> PluginStatus {
    PluginStatus {
        id: id.to_owned(),
        origin,
        folder,
        state: PluginState::Found,
        version: None,
        problems: Vec::new(),
        frozen: false,
        draft_differs: false,
        granted: None,
        name: None,
        author: None,
        requested: None,
        says: Says::default(),
        programs: Vec::new(),
        place: None,
        code: None,
        asking: None,
        account: Account::default(),
        recording: None,
        port: webcyclone_core::api::plugins::PortState::None,
    }
}
