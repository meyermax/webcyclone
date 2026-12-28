//! An instance of the engine module with one plugin in it, and the task that serves its calls.
//!
//! The task owns the store. It loads the plugin first, then takes the calls from a channel and runs them inside
//! one `run_concurrent`: several calls may wait in the instance at once (the async of the component model,
//! docs/decisions/0069). It starts them one at a time: the export of the engine asks `engine-host.started`
//! first, and the call that was started last is the one that asks. So every call has its own limit, and so has
//! the JavaScript that runs for it (docs/decisions/0071).
//!
//! The limit of a call is kept twice. Softly: QuickJS asks `engine-host.interrupted` while JavaScript runs and
//! throws an exception the plugin cannot catch; the instance stays. Hard: `Limits::grace` later the callback of
//! the epoch stops WASM with a trap; the instance is thrown away, and the next call makes a new one with the
//! same code (PL-16, REL-1).
//!
//! The version in Rust of a plugin is a module of the same world with the plugin compiled in ([`Code::Module`],
//! docs/decisions/0126): its SDK does what the engine does — asks `started`, then `interrupted` before its code runs
//! and at every `.await` —, so it has the same limits, checks, recording and account. What the engine did inside for
//! JavaScript the host does for it: the size of what it answers (`call.too-big`), and the place of its panic, read from
//! the line `panicked at` of its stderr.

use std::{
    collections::BTreeMap,
    future::poll_fn,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    task::{Poll, Waker},
    time::{Duration, Instant},
};

use futures_util::{
    Stream, StreamExt as _,
    future::{AbortHandle, AbortRegistration, Abortable},
    stream::FuturesUnordered,
};
use wasmtime::{
    ResourceLimiter, Store, StoreLimits, StoreLimitsBuilder, Trap, UpdateDeadline,
    component::{Accessor, ResourceTable},
};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};
use webcyclone_plugin_api as api;

use crate::{
    bindings::{
        PluginEngine, PluginEnginePre,
        exports::webcyclone::engine::engine::{
            Limits as EngineLimits, Link as EngineLink, SourceFile as EngineFile,
        },
        webcyclone::{
            engine::engine_host::{self, JsException, Level as EngineLevel},
            plugin as wit,
        },
    },
    code_time::CodeTime,
    limits::{Limits, limit_of},
    lock,
    log::{Exception, Level, Log},
    permissions::Caller,
    recording::{
        self, Args, Clock, Hook, InstanceRecording, Opened, Recorder, ToJson, replay::Player,
    },
    runtime::{Busy, Ready, Runtime, TICK, Ticker},
    size::Size,
    stderr::Tail,
};

/// The code of a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    /// JavaScript: the files of the plugin and its entry module; how its modules name each other where that is
    /// not the path they write (what the converter of TypeScript resolved, docs/decisions/0072).
    Source {
        files: Vec<SourceFile>,
        main: String,
        links: Vec<Link>,
    },
    /// What [`PluginHost::compile`](crate::PluginHost::compile) gave: it keeps the links of its modules and their
    /// JavaScript for the places of exceptions.
    Bytecode(Vec<u8>),
    /// The version in Rust of the plugin: a component of the world of the engine module with the plugin compiled in,
    /// built with the SDK (`crates/plugin_sdk`) from the port of its TypeScript (docs/decisions/0126). No engine of
    /// JavaScript runs.
    Module(Module),
}

/// The module of the version in Rust of a plugin and the SHA-256 it was checked with.
#[derive(Clone, PartialEq, Eq)]
pub struct Module {
    sha256: String,
    bytes: Arc<[u8]>,
}

impl Module {
    /// The bytes of a module and the SHA-256 that was checked — by the gate of the port, its record: the host refuses
    /// other bytes (`plugin.module-refused`).
    pub fn new(sha256: &str, bytes: Vec<u8>) -> Self {
        Self {
            sha256: sha256.to_ascii_lowercase(),
            bytes: bytes.into(),
        }
    }

    /// A module whose bytes are what they are: its SHA-256 is computed from them.
    pub fn of(bytes: Vec<u8>) -> Self {
        Self {
            sha256: crate::sha256_hex(&bytes),
            bytes: bytes.into(),
        }
    }

    /// The SHA-256 it was checked with, in hex: the compiled module is kept by it.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl std::fmt::Debug for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Module")
            .field("sha256", &self.sha256)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// An `import` of a module of a plugin and the module it gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The module that imports: `src/main.ts`.
    pub module: String,
    /// As written: `./scan`.
    pub specifier: String,
    /// `src/scan.ts`, or `webcyclone:plugin`.
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    /// Relative to the folder of the plugin, with `/`: `main.js`, `lib/text.js`.
    pub path: String,
    pub text: String,
}

/// The data of the store of an instance.
pub(crate) struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: Limiter,
    /// The services of the core that the plugin got; `generated.rs` calls them.
    pub(crate) services: api::Host,
    /// What checks each call of a service first (PL-14, docs/decisions/0078); `generated.rs` calls it.
    pub(crate) checks: Caller,
    calls: Deadlines,
    log: Arc<Log>,
    /// While the plugin is recorded (AG-9, docs/decisions/0095) or replayed (AG-11, docs/decisions/0098).
    taping: Taping,
}

/// What an instance does with the calls at the border of the contract besides running them.
#[derive(Clone)]
pub(crate) enum Taping {
    Off,
    /// It is recorded.
    Recording(InstanceRecording),
    /// It replays a recording: its calls of services are answered from it, before their checks and services.
    Replaying {
        player: Arc<Player>,
        instance: u32,
    },
}

impl Taping {
    fn recording(&self) -> Option<&InstanceRecording> {
        match self {
            Self::Recording(recording) => Some(recording),
            Self::Off | Self::Replaying { .. } => None,
        }
    }
}

impl State {
    /// A call of a service by the code of the plugin: recorded with the call whose code runs while the plugin is
    /// recorded, answered from the recording while it replays one; else nothing, and `args` is not made: one check
    /// (`generated.rs` calls it before the check of the call).
    #[inline]
    pub(crate) fn record(&self, function: &'static str, args: impl FnOnce() -> Args) -> Hook {
        match &self.taping {
            // Another plugin may be recorded: what this one gets as a secret or the clipboard is kept out of it.
            Taping::Off => recording::seen_by_others(function, args),
            Taping::Recording(recording) => recording
                .service(self.calls.current, function, args())
                .map_or(Hook::Off, Hook::Record),
            Taping::Replaying { player, instance } => {
                Hook::Answer(player.service(*instance, self.calls.current, function, args()))
            }
        }
    }

    /// The engine says that the code of `call` runs.
    fn runs(&mut self, call: u64) {
        self.calls.current = Some(call);
        self.checks.set_origin(self.calls.origin(call));
        self.checks.set_operation(self.calls.operation(call));
        match &self.taping {
            Taping::Off => {}
            Taping::Recording(recording) => recording.runs(call),
            Taping::Replaying { player, instance } => player.runs(*instance, call),
        }
    }
}

impl State {
    /// The resources of the instance: the streams of WASI.
    pub(crate) fn table(&mut self) -> &mut ResourceTable {
        &mut self.table
    }
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// The limit of the memory of an instance, which tells the plugin how much it has (PL-18).
struct Limiter {
    limits: StoreLimits,
    /// The memories of the instance together.
    total: usize,
    memory: Arc<AtomicUsize>,
}

impl ResourceLimiter for Limiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let allowed = self.limits.memory_growing(current, desired, maximum)?;
        if allowed {
            self.total = self.total.saturating_add(desired.saturating_sub(current));
            self.memory.store(self.total, Ordering::SeqCst);
        }
        Ok(allowed)
    }

    fn memory_grow_failed(&mut self, error: wasmtime::Error) -> wasmtime::Result<()> {
        self.limits.memory_grow_failed(error)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.limits.table_growing(current, desired, maximum)
    }

    fn table_grow_failed(&mut self, error: wasmtime::Error) -> wasmtime::Result<()> {
        self.limits.table_grow_failed(error)
    }

    fn instances(&self) -> usize {
        self.limits.instances()
    }

    fn tables(&self) -> usize {
        self.limits.tables()
    }

    fn memories(&self) -> usize {
        self.limits.memories()
    }
}

/// The limits of the calls that run in an instance.
#[derive(Default)]
struct Deadlines {
    /// `Limits::grace` in ticks of the epoch.
    grace_ticks: u64,
    /// The call that was started and whose export has not asked `started` yet.
    starting: Option<u64>,
    /// Whether the task of `starting` was handed to wasmtime — the first poll of the future of its call does that.
    /// From then on it asks `started` whatever becomes of that future (wasmtime 51 does not cancel the task of a call
    /// whose future is dropped), so the next call waits for it: else a task of a call the core gave up on would ask
    /// `started` in place of the next one and run as that one (review A of stage 5, finding 7; docs/decisions/0101).
    staged: bool,
    /// The task that waits until it has.
    waker: Option<Waker>,
    active: BTreeMap<u64, Deadline>,
    /// Calls the instance gave up: their caller is gone or their limit is over while they waited. wasmtime does
    /// not cancel the task of a call whose future is dropped, so its code may still run: the ticks that find it
    /// running are counted against `grace_ticks`.
    abandoned: BTreeMap<u64, u64>,
    /// The call whose JavaScript runs, as far as the engine said.
    current: Option<u64>,
    /// Where each active call is in a chain of commands that the plugin starts, and whether an agent started it
    /// (docs/decisions/0084, 0097).
    origins: BTreeMap<u64, webcyclone_core::CallOrigin>,
    /// The operation of each active call of the core that is one: what its code reports reaches it (UI-10).
    operations: BTreeMap<u64, Arc<webcyclone_core::CallOperation>>,
    /// The entries in a recording of the calls whose code has not run yet: one is placed when the engine first asks
    /// whether its call may run JavaScript and it may — so the entries follow the order the code of the plugin ran
    /// in; a call whose code never ran has none (docs/decisions/0101).
    unplaced: BTreeMap<u64, Opened>,
}

/// How many abandoned calls an instance remembers.
const ABANDONED: usize = 64;

struct Deadline {
    /// When QuickJS has to stop the code of the call; `None`: never, or not yet for a call whose limit counts from the
    /// start of its code.
    soft: Option<Instant>,
    /// The ticks of the epoch that found code of the instance running for the call after `soft`.
    overtime: u64,
    /// For a call of the core whose limit counts from the start of its code (docs/decisions/0109): its limit, what
    /// tells the core that the code starts, and who arms the alarm of the call then.
    code: Option<Pending>,
}

/// What a call whose code has not started does when it starts.
struct Pending {
    limit: Option<Duration>,
    start: CodeStart,
    started: async_channel::Sender<Instant>,
}

/// Tells the core that the code of a call starts: its limit counts from then (docs/decisions/0104, 0109). The bridge
/// holds the limit of the call from when it asks the instance until then: the instance runs the code of one call at
/// a time, and the wait for the calls before it is not the time of this one.
pub(crate) struct CodeStart {
    clock: webcyclone_core::HandlerClock,
    waiting: Option<webcyclone_core::ClockWait>,
    /// The operation of the call, if it is one (UI-10).
    operation: Option<Arc<webcyclone_core::CallOperation>>,
}

impl CodeStart {
    /// The clock of the call of the core that runs on this thread, held from now; `None` outside a call of the core.
    fn of_this_call() -> Option<Self> {
        let clock = webcyclone_core::handler_clock()?;
        let waiting = Some(clock.waits());
        let operation = webcyclone_core::call_operation();
        Some(Self {
            clock,
            waiting,
            operation,
        })
    }

    /// Whether the code may start: not when the caller gave it up before.
    fn starts(mut self) -> bool {
        let may = self.clock.code_starts();
        self.waiting.take();
        may
    }
}

impl Deadlines {
    fn begin(&mut self, call: u64, limit: Option<Duration>, origin: webcyclone_core::CallOrigin) {
        self.begin_from(call, limit, origin, None);
    }

    /// [`Self::begin`]; with `code`, the limit counts from the start of its code, and `started` hears when.
    fn begin_from(
        &mut self,
        call: u64,
        limit: Option<Duration>,
        origin: webcyclone_core::CallOrigin,
        code: Option<(CodeStart, async_channel::Sender<Instant>)>,
    ) {
        if let Some(operation) = code.as_ref().and_then(|(start, _)| start.operation.clone()) {
            self.operations.insert(call, operation);
        }
        let (soft, code) = match code {
            Some((start, started)) => (
                None,
                Some(Pending {
                    limit,
                    start,
                    started,
                }),
            ),
            None => (
                limit.and_then(|limit| Instant::now().checked_add(limit)),
                None,
            ),
        };
        self.active.insert(
            call,
            Deadline {
                soft,
                overtime: 0,
                code,
            },
        );
        self.origins.insert(call, origin);
        self.starting = Some(call);
        self.staged = false;
    }

    /// The code of `call` starts now: its limit counts from here. `false`: its caller gave it up, it must not run.
    fn code_begins(&mut self, call: u64) -> bool {
        let Some(deadline) = self.active.get_mut(&call) else {
            return false;
        };
        let Some(pending) = deadline.code.take() else {
            return true;
        };
        if !pending.start.starts() {
            return false;
        }
        let now = Instant::now();
        deadline.soft = pending.limit.and_then(|limit| now.checked_add(limit));
        let _ = pending.started.try_send(now);
        true
    }

    /// The task of `call` goes to wasmtime now.
    fn stage(&mut self, call: u64) {
        if self.starting == Some(call) {
            self.staged = true;
        }
    }

    /// The origin of a call: 0 deep and of no agent for one that is not known.
    fn origin(&self, call: u64) -> webcyclone_core::CallOrigin {
        self.origins.get(&call).copied().unwrap_or_default()
    }

    /// The operation of a call, if it is one.
    fn operation(&self, call: u64) -> Option<Arc<webcyclone_core::CallOperation>> {
        self.operations.get(&call).cloned()
    }

    fn end(&mut self, call: u64, abandoned: bool) {
        self.active.remove(&call);
        self.origins.remove(&call);
        self.operations.remove(&call);
        if abandoned {
            self.abandoned.insert(call, 0);
            while self.abandoned.len() > ABANDONED {
                self.abandoned.pop_first();
            }
        }
        // The task of a call the instance gave up on after its job was first polled may be in wasmtime yet: it asks
        // `started` still, and the next call waits for that. A call that ended by itself asked it already or had no
        // task (`engine.activate`); one given up before its job was polled never had one. A job hands the export it
        // calls to wasmtime at its first poll, or ends there.
        if self.starting == Some(call) && !(abandoned && self.staged) {
            self.starting = None;
        }
        // Its code never ran, and it never will: it is not active, so the engine runs none of it.
        self.unplaced.remove(&call);
        if self.current == Some(call) {
            self.current = None;
        }
    }

    fn is_over(&self, call: u64) -> bool {
        match self.active.get(&call) {
            Some(deadline) => deadline.soft.is_some_and(|soft| Instant::now() >= soft),
            // A call that ended or that the host dropped: nobody waits for it.
            None => true,
        }
    }

    /// At a tick of the epoch, while code of the instance runs: whether to stop it with a trap. It is the call that
    /// runs, as far as the engine said, or else the one with the latest limit; it is stopped when its code has run
    /// for `grace` after its limit. Only ticks that find the code running count: a thread that the system does
    /// not run under load does not use up the time the interrupt of QuickJS has.
    fn tick(&mut self) -> bool {
        if let Some(overtime) = self.current.and_then(|call| self.abandoned.get_mut(&call)) {
            *overtime += 1;
            return *overtime > self.grace_ticks;
        }
        let now = Instant::now();
        let current = self.current.filter(|call| self.active.contains_key(call));
        let call = current.or_else(|| {
            let latest = self
                .active
                .iter()
                .max_by_key(|(_, deadline)| deadline.soft.unwrap_or(now));
            latest.map(|(call, _)| *call)
        });
        let Some(deadline) = call.and_then(|call| self.active.get_mut(&call)) else {
            return false;
        };
        if !deadline.soft.is_some_and(|soft| now >= soft) {
            return false;
        }
        deadline.overtime += 1;
        deadline.overtime > self.grace_ticks
    }
}

impl engine_host::Host for State {
    fn log(&mut self, level: EngineLevel, message: String) -> wasmtime::Result<()> {
        let level = match level {
            EngineLevel::Debug => Level::Debug,
            EngineLevel::Info => Level::Info,
            EngineLevel::Warn => Level::Warn,
            EngineLevel::Error => Level::Error,
        };
        self.log.push(level, message);
        Ok(())
    }

    fn started(&mut self) -> wasmtime::Result<u64> {
        let call = self.calls.starting.take().unwrap_or(0);
        self.calls.staged = false;
        self.runs(call);
        if let Some(waker) = self.calls.waker.take() {
            waker.wake();
        }
        Ok(call)
    }

    fn interrupted(&mut self, call: u64) -> wasmtime::Result<bool> {
        self.runs(call);
        // The engine asks this before any JavaScript of a call runs (`enter`): the first `false` of a call is where
        // its code begins — its limit counts from here (docs/decisions/0109) —, and its entry in a recording is placed
        // there. A call its caller gave up before its code began runs none of it.
        let over = self.calls.is_over(call) || !self.calls.code_begins(call);
        if !over && let Some(opened) = self.calls.unplaced.remove(&call) {
            match &self.taping {
                Taping::Off => {}
                Taping::Recording(recording) => opened.place(recording.instance(), call),
                Taping::Replaying { instance, .. } => opened.place(*instance, call),
            }
        }
        Ok(over)
    }

    fn exception(&mut self, _call: u64, exception: JsException) -> wasmtime::Result<()> {
        let JsException {
            message,
            file,
            line,
            column,
            stack,
        } = exception;
        self.log.exception(Exception {
            message,
            file,
            line,
            column,
            stack,
        });
        Ok(())
    }
}

/// What a call does in the instance: starts the export and gives its result to the one who waits. An error is
/// a trap: the instance is lost.
pub(crate) type Job = Box<
    dyn for<'a> FnOnce(
            &'a Accessor<State>,
            &'a PluginEngine,
        ) -> api::BoxFuture<'a, wasmtime::Result<()>>
        + Send,
>;

pub(crate) struct Request {
    /// `<interface>.<function>`.
    name: &'static str,
    /// Where the call is in a chain of commands that the plugin starts from its calls, and whether an agent started
    /// it (docs/decisions/0084, 0097).
    origin: webcyclone_core::CallOrigin,
    job: Job,
    abort: AbortRegistration,
    /// Set when the instance ends the call itself: its limit is over while it waits.
    ended: Arc<OnceLock<api::errors::ApiError>>,
    /// Its entry in the recording of the plugin, placed when its code begins.
    recorded: Opened,
    /// For a call of the core: tells it when the code starts (docs/decisions/0109).
    code: Option<CodeStart>,
}

/// What makes the instances of a plugin and starts its calls. The handlers of the plugin hold it.
pub(crate) struct Plugin {
    pub(crate) id: String,
    code: Option<Code>,
    /// The links of the modules for the engine before anything is loaded or compiled.
    links: Vec<Link>,
    pub(crate) services: api::Host,
    /// Who calls the services: what it may do.
    pub(crate) caller: Caller,
    runtime: Arc<Runtime>,
    pub(crate) log: Arc<Log>,
    instance: Mutex<Option<Instance>>,
    /// Why the plugin could not be loaded: its calls end with it without a new instance.
    failed: Arc<OnceLock<api::errors::ApiError>>,
    /// Why the first of its instances that ended ended — a trap, the epoch, memory, the stack, a load —: a version in
    /// Rust falls back to its TypeScript at its first (docs/decisions/0133). Kept here, not read from the instance of
    /// now: a call after the end makes a new one.
    died: Arc<OnceLock<api::errors::ApiError>>,
    pub(crate) instances: AtomicU64,
    /// The methods of its handlers, once it is loaded.
    pub(crate) methods: Arc<Mutex<Option<Vec<String>>>>,
    /// The memory of its last instance, in bytes.
    pub(crate) memory: Arc<AtomicUsize>,
    /// The recording of its calls, of each of its instances (AG-9, docs/decisions/0095).
    pub(crate) recording: Option<Arc<Recorder>>,
    /// The recording it replays: its instances answer their calls of services from it (AG-11, docs/decisions/0098).
    pub(crate) replay: Option<Arc<Player>>,
    /// Where its instances read the time and their random bytes instead of the system.
    clock: Option<Arc<dyn Clock>>,
    /// Where the time its instances run is added up (AG-17).
    code_time: Option<Arc<CodeTime>>,
}

/// What a plugin is made with besides its code, services and checks.
#[derive(Clone, Default)]
pub(crate) struct Extras {
    pub(crate) recording: Option<Arc<Recorder>>,
    pub(crate) clock: Option<Arc<dyn Clock>>,
    pub(crate) replay: Option<Arc<Player>>,
    /// The account of the time its instances run, which the versions of a plugin in a project share: each poll of the
    /// task of an instance adds how long it took (AG-17, docs/decisions/0124, decision 6).
    pub(crate) code_time: Option<Arc<CodeTime>>,
}

struct Instance {
    requests: async_channel::Sender<Request>,
    death: Arc<Death>,
    activity: Arc<Activity>,
}

/// The calls an instance has taken and not ended, and who waits until one ends (docs/decisions/0109).
#[derive(Default)]
struct Activity {
    active: AtomicUsize,
    /// The task of the instance ended.
    over: std::sync::atomic::AtomicBool,
    waiting: Mutex<Vec<async_channel::Sender<()>>>,
}

impl Activity {
    fn began(&self) {
        self.active.fetch_add(1, Ordering::SeqCst);
    }

    fn ended(&self) {
        let _ = self
            .active
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |active| {
                active.checked_sub(1)
            });
        self.tell();
    }

    fn tell(&self) {
        for waiting in std::mem::take(&mut *lock(&self.waiting)) {
            let _ = waiting.try_send(());
        }
    }
}

/// Why the task of an instance ended, known when it has ended.
#[derive(Default)]
struct Death {
    error: OnceLock<api::errors::ApiError>,
    /// Closed when the task has ended.
    done: Done,
    /// The first end of an instance of the plugin, [`Plugin::died`].
    first: Arc<OnceLock<api::errors::ApiError>>,
}

struct Done(async_channel::Sender<()>, async_channel::Receiver<()>);

impl Default for Done {
    fn default() -> Self {
        let (sender, receiver) = async_channel::bounded(1);
        Done(sender, receiver)
    }
}

impl Death {
    fn set(&self, error: api::errors::ApiError) {
        let _ = self.first.set(error.clone());
        let _ = self.error.set(error);
    }

    fn is_dead(&self) -> bool {
        self.error.get().is_some() || self.done.0.is_closed()
    }

    /// Waits until the task has ended and says why.
    async fn wait(&self) -> Option<api::errors::ApiError> {
        let _ = self.done.1.recv().await;
        self.error.get().cloned()
    }
}

/// Closes [`Death::done`] when the task of the instance ends, after its reason is set, whatever the way out; who waits
/// for a call of it to end hears it.
struct Ending(Arc<Death>, Arc<Activity>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.done.0.close();
        self.1.over.store(true, Ordering::SeqCst);
        self.1.tell();
    }
}

impl Plugin {
    /// `links`: for a plugin without code, which only compiles; a plugin of [`Code::Source`] has its own.
    pub(crate) fn new(
        id: &str,
        code: Option<Code>,
        links: Vec<Link>,
        services: api::Host,
        caller: Caller,
        runtime: Arc<Runtime>,
        extras: Extras,
    ) -> Self {
        let links = match &code {
            Some(Code::Source { links, .. }) => links.clone(),
            _ => links,
        };
        Self {
            id: id.to_owned(),
            code,
            links,
            services,
            caller,
            runtime,
            log: Arc::default(),
            instance: Mutex::new(None),
            failed: Arc::new(OnceLock::new()),
            died: Arc::new(OnceLock::new()),
            instances: AtomicU64::new(0),
            methods: Arc::default(),
            memory: Arc::default(),
            recording: extras.recording,
            replay: extras.replay,
            clock: extras.clock,
            code_time: extras.code_time,
        }
    }

    /// The instance goes: the next call makes a new one, whose memory is empty — the entry `reload` of a replay.
    pub(crate) fn renew(&self) {
        lock(&self.instance).take();
    }

    /// Ends when a call of the instance ends — `idle`: when it has no call left — or the instance does; at once when it
    /// has no call (docs/decisions/0109). Says whether the instance is the one it was: `false` when it ended — a trap —
    /// or there is none. Holds nothing of the plugin while it waits; nothing wakes it but the end of a call.
    pub(crate) fn freed(&self, idle: bool) -> impl Future<Output = bool> + Send + 'static {
        let activity = lock(&self.instance)
            .as_ref()
            .filter(|instance| !instance.death.is_dead())
            .map(|instance| instance.activity.clone());
        async move {
            let Some(activity) = activity else {
                return false;
            };
            let over = || activity.over.load(Ordering::SeqCst);
            let free = || activity.active.load(Ordering::SeqCst) == 0;
            loop {
                if over() || free() {
                    return !over();
                }
                let (sender, receiver) = async_channel::bounded(1);
                lock(&activity.waiting).push(sender);
                // A call that ended meanwhile told the ones before.
                if over() || free() {
                    return !over();
                }
                let _ = receiver.recv().await;
                if over() || !idle {
                    return !over();
                }
            }
        }
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.runtime.settings().limits
    }

    /// Whether its code is a module in Rust.
    /// Why its first instance that ended ended, once one has.
    pub(crate) fn died(&self) -> Option<api::errors::ApiError> {
        self.died.get().cloned()
    }

    pub(crate) fn is_module(&self) -> bool {
        matches!(self.code, Some(Code::Module(_)))
    }

    /// Sends a call to the instance, which is made if there is none: its load — the top level of the module — has the
    /// origin of that call (docs/decisions/0102).
    async fn submit(&self, request: Request) -> Result<Arc<Death>, api::errors::ApiError> {
        if let Some(error) = self.failed.get() {
            return Err(error.clone());
        }
        let ready = self.runtime.ready().await.map_err(|message| {
            host_error(
                &self.id,
                "plugin.engine",
                message,
                "fix the installation of the application",
            )
        })?;
        // A module in Rust is compiled before its first instance, on a thread of its own; one the host does not take
        // ends every call of the plugin with why, as a load that failed (docs/decisions/0126).
        let pre = match &self.code {
            Some(Code::Module(module)) => {
                let operations = self.runtime.operations();
                match ready.module(module, &self.id, operations).await {
                    Ok(pre) => pre,
                    Err(refused) => {
                        let error = refused.error(&self.id);
                        let _ = self.failed.set(error.clone());
                        return Err(self.failed.get().cloned().unwrap_or(error));
                    }
                }
            }
            _ => ready.pre.clone(),
        };
        let (requests, death) = {
            let mut slot = lock(&self.instance);
            let alive = slot.as_ref().is_some_and(|instance| {
                !instance.death.is_dead() && !instance.requests.is_closed()
            });
            if !alive {
                // What ended the instance before: a recording says that the memory of the plugin is gone here.
                let after = slot.as_ref().map(|instance| {
                    let error = instance.death.error.get();
                    error.map_or_else(|| "plugin.trap".to_owned(), |error| error.code.clone())
                });
                *slot = Some(self.spawn(&ready, pre, after, request.origin));
            }
            let instance = slot.as_ref().expect("an instance was made");
            (instance.requests.clone(), instance.death.clone())
        };
        if requests.try_send(request).is_err() {
            return Err(death.wait().await.unwrap_or_else(|| self.lost()));
        }
        Ok(death)
    }

    fn lost(&self) -> api::errors::ApiError {
        if let Some(error) = self.failed.get() {
            return error.clone();
        }
        host_error(
            &self.id,
            "plugin.trap",
            "the instance of the plugin ended",
            "reload the plugin",
        )
    }

    fn spawn(
        &self,
        ready: &Arc<Ready>,
        pre: PluginEnginePre<State>,
        after: Option<String>,
        load_origin: webcyclone_core::CallOrigin,
    ) -> Instance {
        let (requests, receiver) = async_channel::unbounded();
        let death = Arc::new(Death {
            first: self.died.clone(),
            ..Death::default()
        });
        let activity = Arc::new(Activity::default());
        self.instances.fetch_add(1, Ordering::SeqCst);
        let taping = match (&self.recording, &self.replay) {
            (Some(recorder), _) => Taping::Recording(recorder.instance(after)),
            (None, Some(player)) => Taping::Replaying {
                player: player.clone(),
                instance: player.instance(),
            },
            (None, None) => Taping::Off,
        };
        let setup = Setup {
            id: self.id.clone(),
            code: self.code.clone(),
            links: self.links.clone(),
            services: self.services.clone(),
            caller: self.caller.clone(),
            limits: *self.limits(),
            log: self.log.clone(),
            failed: self.failed.clone(),
            methods: self.methods.clone(),
            memory: self.memory.clone(),
            taping,
            clock: self.clock.clone(),
            load_origin,
            activity: activity.clone(),
        };
        let driver = drive(setup, ready.clone(), pre, receiver, death.clone());
        let on_panic = {
            let death = death.clone();
            let id = self.id.clone();
            move || {
                death.set(host_error(
                    &id,
                    "plugin.trap",
                    "the host panicked in a call of the plugin",
                    "reload the plugin",
                ))
            }
        };
        ready
            .executor
            .spawn(
                Busy::new(driver, ready.ticker.clone(), on_panic).counting(self.code_time.clone()),
            )
            .detach();
        Instance {
            requests,
            death,
            activity,
        }
    }
}

/// What the task of an instance needs; not the plugin itself, which holds the channel to the task.
struct Setup {
    id: String,
    code: Option<Code>,
    links: Vec<Link>,
    services: api::Host,
    caller: Caller,
    limits: Limits,
    log: Arc<Log>,
    failed: Arc<OnceLock<api::errors::ApiError>>,
    methods: Arc<Mutex<Option<Vec<String>>>>,
    memory: Arc<AtomicUsize>,
    taping: Taping,
    clock: Option<Arc<dyn Clock>>,
    /// The origin of the call that made the instance: the one of its load.
    load_origin: webcyclone_core::CallOrigin,
    activity: Arc<Activity>,
}

fn host_error(
    id: &str,
    code: &str,
    message: impl Into<String>,
    fix: &str,
) -> api::errors::ApiError {
    api::errors::ApiError {
        code: code.to_owned(),
        place: format!("plugin {id}"),
        message: message.into(),
        expected: "a plugin that runs in its sandbox".to_owned(),
        fix: fix.to_owned(),
        source: None,
    }
}

/// What a trap says. Of the engine of JavaScript, with what it wrote to its stderr (a panic of its Rust code). Of a
/// module in Rust, with the line of its panic and its place in `source` (docs/decisions/0126): only that, not the rest
/// of its stderr, which the plugin writes as it likes.
fn trap_error(
    id: &str,
    error: &wasmtime::Error,
    stderr: &Tail,
    module: bool,
) -> api::errors::ApiError {
    let wrote = String::from_utf8_lossy(&stderr.contents())
        .trim()
        .to_owned();
    let mut message = format!("{error:#}");
    let mut source = None;
    let mut out_of_memory = false;
    if module {
        if let Some(panic) = crate::stderr::panic_of(&wrote) {
            message = format!("{message}; the plugin wrote: {}", panic.line());
            source = panic.source();
        } else if let Some(line) = crate::stderr::out_of_memory(&wrote) {
            message = format!("{message}; the plugin wrote: {line}");
            out_of_memory = true;
        }
    } else if !wrote.is_empty() {
        message = format!(
            "{message}; the engine wrote: {}",
            wrote.chars().take(2000).collect::<String>()
        );
    }
    let (code, fix) = match error.downcast_ref::<Trap>() {
        // As the engine says it for JavaScript that took all its heap (PL-18).
        _ if out_of_memory => (
            "plugin.out-of-memory",
            "keep less data in the plugin; read it from the services when it is needed",
        ),
        Some(Trap::Interrupt) => (
            "call.timeout",
            "the plugin was stopped past its limit; do long work in parts that wait for services in between",
        ),
        Some(Trap::StackOverflow) => (
            "plugin.stack-overflow",
            "make the recursion of the plugin less deep",
        ),
        _ => (
            "plugin.trap",
            "the instance of the plugin was thrown away; the next call makes a new one",
        ),
    };
    let mut error = host_error(id, code, message, fix);
    error.source = source;
    error
}

/// The task of an instance.
async fn drive(
    setup: Setup,
    ready: Arc<Ready>,
    pre: PluginEnginePre<State>,
    requests: async_channel::Receiver<Request>,
    death: Arc<Death>,
) {
    // Dropped last: the reason is set by then.
    let _ending = Ending(death.clone(), setup.activity.clone());
    // The calls that wait in the channel when the task ends get no answer: they end, and their callers see why.
    let _close = CloseOnDrop(requests.clone());
    let module = matches!(setup.code, Some(Code::Module(_)));
    // The end of what the instance writes to its stderr: the line of a panic is the last, whatever came before.
    let stderr = Tail::new(16 << 10);
    let mut wasi = WasiCtx::builder();
    // WASI is the host's, whatever its defaults are (SEC-1, docs/decisions/0124, decision 8): no directory, no
    // variable, no argument, no stream of the process; no socket, no lookup of names. Files and sockets are not even
    // linked (`runtime::link_wasi`).
    wasi.stdin(wasmtime_wasi::p2::pipe::ClosedInputStream)
        .stdout(wasmtime_wasi::p2::pipe::SinkOutputStream)
        .stderr(stderr.clone())
        .allow_tcp(false)
        .allow_udp(false)
        .allow_ip_name_lookup(false)
        .socket_addr_check(|_, _| Box::pin(async { false }));
    recording::configure_clocks(&mut wasi, setup.taping.recording(), setup.clock.as_ref());
    let limits = setup.limits;
    let state = State {
        wasi: wasi.build(),
        table: ResourceTable::new(),
        limits: Limiter {
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory_bytes)
                .build(),
            total: 0,
            memory: setup.memory.clone(),
        },
        services: setup.services.clone(),
        checks: setup.caller.clone(),
        calls: Deadlines {
            grace_ticks: grace_ticks(limits.grace),
            ..Deadlines::default()
        },
        log: setup.log.clone(),
        taping: setup.taping.clone(),
    };
    let mut store = Store::new(&ready.engine, state);
    store.limiter(|state| &mut state.limits);
    store.epoch_deadline_callback(|mut state| {
        let over = state.data_mut().calls.tick();
        // Yield: the thread goes to the next instance at every tick, so a plugin that computes does not keep it.
        Ok(if over {
            UpdateDeadline::Interrupt
        } else {
            UpdateDeadline::Yield(1)
        })
    });
    store.set_epoch_deadline(1);

    let fail = |error: api::errors::ApiError| death.set(error);
    let engine = match pre.instantiate_async(&mut store).await {
        Ok(engine) => engine,
        Err(error) => return fail(trap_error(&setup.id, &error, &stderr, module)),
    };
    let engine_limits = EngineLimits {
        heap_bytes: limits.heap_bytes,
        stack_bytes: limits.stack_bytes,
        response_bytes: limits.response_bytes,
    };
    if let Err(error) = engine
        .webcyclone_engine_engine()
        .call_configure(&mut store, engine_limits)
        .await
    {
        return fail(trap_error(&setup.id, &error, &stderr, module));
    }
    // For the source and for `compile`; bytecode has the links it was compiled with.
    if !setup.links.is_empty() {
        let links = setup.links.iter().map(|link| EngineLink {
            module: link.module.clone(),
            specifier: link.specifier.clone(),
            target: link.target.clone(),
        });
        let links: Vec<EngineLink> = links.collect();
        let linked = engine
            .webcyclone_engine_engine()
            .call_links(&mut store, &links)
            .await;
        if let Err(error) = linked {
            return fail(trap_error(&setup.id, &error, &stderr, module));
        }
    }

    let id = setup.id.clone();
    let served = store
        .run_concurrent(async |accessor| -> Result<(), Ended> {
            if let Some(code) = &setup.code {
                let alarm = ready
                    .ticker
                    .alarm(Instant::now() + limits.load + limits.grace);
                // What the top level of the module does is the entry `activate` of a recording; at a replay, the one
                // being replayed.
                match &setup.taping {
                    Taping::Off => {}
                    Taping::Recording(recording) => recording.activate(),
                    Taping::Replaying { player, instance } => {
                        if let Some(entry) = player.dispatched() {
                            player.place(entry, *instance, recording::LOAD_CALL);
                        }
                    }
                }
                let loading = async {
                    Some(
                        load(
                            accessor,
                            &engine,
                            code,
                            limits.load,
                            &setup.methods,
                            setup.load_origin,
                        )
                        .await,
                    )
                };
                let over = async {
                    let _ = alarm.recv().await;
                    None
                };
                let loaded = match futures_lite::future::or(loading, over).await {
                    Some(loaded) => loaded,
                    None => Err(Ended::Load(timeout_error(&setup.id, "engine.load").into())),
                };
                if let Some(recording) = setup.taping.recording() {
                    recording.activated(loaded_answer(&setup.id, &loaded, module));
                }
                loaded?;
            }
            let stopped = serve(
                accessor,
                &engine,
                requests,
                &limits,
                &ready.ticker,
                &setup.id,
                &setup.activity,
            )
            .await;
            // Before the calls that run are dropped: their callers read it.
            if let Err(Ended::Trap(trap)) = &stopped {
                death.set(trap_error(&setup.id, trap, &stderr, module));
            }
            stopped
        })
        .await;
    match served {
        Ok(Ok(())) => {}
        Ok(Err(Ended::Load(error))) => {
            let error = in_place(&id, error.into());
            let _ = setup.failed.set(error.clone());
            fail(error);
        }
        Ok(Err(Ended::Trap(error))) | Err(error) => fail(trap_error(&id, &error, &stderr, module)),
    }
}

/// What a recording says the load of the module answered.
fn loaded_answer(
    id: &str,
    loaded: &Result<(), Ended>,
    module: bool,
) -> Result<(), api::errors::ApiError> {
    match loaded {
        Ok(()) => Ok(()),
        Err(Ended::Load(error)) => Err(in_place(id, error.clone().into())),
        Err(Ended::Trap(trap)) => Err(trap_error(id, trap, &Tail::new(0), module)),
    }
}

/// Closes the channel of the calls of an instance and drops the calls in it.
struct CloseOnDrop(async_channel::Receiver<Request>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
        while self.0.try_recv().is_ok() {}
    }
}

/// Why the task of an instance ended.
enum Ended {
    Load(wit::errors::ApiError),
    Trap(wasmtime::Error),
}

/// The first call of an instance: its plugin is loaded before any other call starts; then the methods of its
/// handlers are read.
async fn load(
    accessor: &Accessor<State>,
    engine: &PluginEngine,
    code: &Code,
    limit: Duration,
    methods: &Mutex<Option<Vec<String>>>,
    origin: webcyclone_core::CallOrigin,
) -> Result<(), Ended> {
    const LOAD: u64 = 1;
    accessor.with(|mut access| access.get().calls.begin(LOAD, Some(limit), origin));
    let exports = engine.webcyclone_engine_engine();
    let loaded = match code {
        Code::Source { files, main, .. } => {
            let files = files.iter().map(|file| EngineFile {
                path: file.path.clone(),
                text: file.text.clone(),
            });
            exports
                .call_load_source(accessor, files.collect(), main.clone())
                .await
        }
        Code::Bytecode(bytes) => exports.call_load_bytecode(accessor, bytes.clone()).await,
        // The plugin is in the module: its SDK runs its top level, no file is given (docs/decisions/0126).
        Code::Module(_) => {
            exports
                .call_load_source(accessor, Vec::new(), String::new())
                .await
        }
    };
    accessor.with(|mut access| access.get().calls.end(LOAD, false));
    match loaded {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(Ended::Load(error)),
        Err(trap) => return Err(Ended::Trap(trap)),
    }
    // The same call: one more export of the engine that may run code of the plugin, within the same limit.
    accessor.with(|mut access| access.get().calls.begin(LOAD, Some(limit), origin));
    let found = exports.call_handlers(accessor).await;
    accessor.with(|mut access| access.get().calls.end(LOAD, false));
    match found {
        Ok(Ok(found)) => {
            *lock(methods) = Some(found);
            Ok(())
        }
        Ok(Err(error)) => Err(Ended::Load(error)),
        Err(trap) => Err(Ended::Trap(trap)),
    }
}

/// Takes the calls and runs them until the plugin is dropped or a call traps.
async fn serve(
    accessor: &Accessor<State>,
    engine: &PluginEngine,
    requests: async_channel::Receiver<Request>,
    limits: &Limits,
    ticker: &Arc<Ticker>,
    id: &str,
    activity: &Activity,
) -> Result<(), Ended> {
    /// How a call ended: `None` when its limit was over while it waited and the instance dropped it.
    type Outcome = Option<Result<wasmtime::Result<()>, futures_util::future::Aborted>>;
    enum Event {
        Ended(u64, Outcome),
        Request(Request),
        Closed,
    }
    let mut running = FuturesUnordered::new();
    let mut requests = std::pin::pin!(requests);
    let mut last = 1;
    // The commands whose code has begun and has not ended, each at an `await` (docs/decisions/0087).
    let mut commands = std::collections::BTreeSet::new();
    loop {
        let event = poll_fn(|context| {
            if let Poll::Ready(Some((call, ended))) = running.poll_next_unpin(context) {
                return Poll::Ready(Event::Ended(call, ended));
            }
            // The next call starts when the last one has asked `started`.
            let starting = accessor.with(|mut access| {
                let calls = &mut access.get().calls;
                let starting = calls.starting.is_some();
                if starting {
                    calls.waker = Some(context.waker().clone());
                }
                starting
            });
            if starting {
                return Poll::Pending;
            }
            match requests.as_mut().poll_next(context) {
                Poll::Ready(Some(request)) => Poll::Ready(Event::Request(request)),
                Poll::Ready(None) => Poll::Ready(Event::Closed),
                Poll::Pending => Poll::Pending,
            }
        })
        .await;
        match event {
            Event::Ended(call, ended) => {
                commands.remove(&call);
                // A trap ends the instance: who waits for a call of it to end hears that it is over, not that it is
                // free (docs/decisions/0109).
                if matches!(ended, Some(Ok(Err(_)))) {
                    activity.over.store(true, Ordering::SeqCst);
                }
                // After the state of the call is gone: who waits for the instance finds it as it is.
                let _told = TellOnDrop(activity);
                // The task of a call whose future is dropped goes on in the instance.
                let abandoned = !matches!(ended, Some(Ok(_)));
                accessor.with(|mut access| {
                    let state = access.get();
                    state.calls.end(call, abandoned);
                    if let Some(recording) = state.taping.recording() {
                        recording.ended(call);
                    }
                });
                if let Some(Ok(Err(trap))) = ended {
                    return Err(Ended::Trap(trap));
                }
            }
            Event::Request(Request {
                name,
                origin,
                job,
                abort,
                ended,
                recorded,
                code,
            }) => {
                // A command begins here, when its code is about to run: one that waited for its turn — for the
                // events before it, for the calls the instance has — was not in flight (docs/decisions/0087).
                let is_command = name == COMMAND_RUN;
                if is_command && commands.len() >= webcyclone_core::MAX_COMMANDS_IN_FLIGHT {
                    let _ = ended.set(too_many_in_flight(id, commands.len()));
                    continue;
                }
                last += 1;
                let call = last;
                if is_command {
                    commands.insert(call);
                }
                activity.began();
                let limit = limit_of(limits, name).unwrap_or(Some(limits.command));
                // A call of the core counts its limit from the start of its code, here as in the core: the instance
                // runs the code of one call at a time (docs/decisions/0109).
                let (started, starts) = async_channel::bounded(1);
                let from_its_code = code.map(|code| (code, started));
                let clocked = from_its_code.is_some();
                accessor.with(|mut access| {
                    let state = access.get();
                    state.calls.begin_from(call, limit, origin, from_its_code);
                    // Its entry is placed when its code begins (`interrupted`), after the ones whose code began
                    // before it — not here: the core may give it up before its code runs, and its task may run
                    // after the ones of calls taken later (docs/decisions/0101).
                    if !recorded.is_off() {
                        state.calls.unplaced.insert(call, recorded);
                    }
                });
                // The code of a call that runs past its limit is stopped by the engine and the epoch; a call that
                // waits past it, for a promise that never settles, is dropped here — counted from the start of its
                // code for a call of the core.
                let alarm = limit.map(|limit| {
                    let ticker = ticker.clone();
                    let grace = limits.grace;
                    let now = Instant::now();
                    async move {
                        let from = match clocked {
                            true => match starts.recv().await {
                                Ok(from) => from,
                                Err(_) => return futures_lite::future::pending().await,
                            },
                            false => now,
                        };
                        let _ = ticker.alarm(from + limit + grace).recv().await;
                    }
                });
                let staged = async move {
                    // The first poll hands the task of the call to wasmtime.
                    accessor.with(|mut access| access.get().calls.stage(call));
                    job(accessor, engine).await
                };
                let job = Abortable::new(staged, abort);
                let timeout = timeout_error(id, name);
                running.push(async move {
                    let outcome = match alarm {
                        Some(alarm) => {
                            let job = async { Some(job.await) };
                            let over = async {
                                alarm.await;
                                // Before the call is dropped: its caller reads it when the answer does not come.
                                let _ = ended.set(timeout);
                                None
                            };
                            futures_lite::future::or(job, over).await
                        }
                        None => Some(job.await),
                    };
                    (call, outcome)
                });
            }
            // Nobody can call the plugin any more.
            Event::Closed => return Ok(()),
        }
    }
}

/// The export that runs a command of the plugin.
const COMMAND_RUN: &str = "command-handler.run";

/// Says that a call of the instance ended when it is dropped.
struct TellOnDrop<'a>(&'a Activity);

impl Drop for TellOnDrop<'_> {
    fn drop(&mut self) {
        self.0.ended();
    }
}

/// A command that would begin while `MAX_COMMANDS_IN_FLIGHT` of the plugin wait at their `await`.
fn too_many_in_flight(id: &str, in_flight: usize) -> api::errors::ApiError {
    api::errors::ApiError {
        code: "call.too-many".to_owned(),
        place: format!("plugin {id}, {COMMAND_RUN}"),
        message: format!(
            "{in_flight} commands of the plugin have begun and have not ended: each waits at an `await`"
        ),
        expected: format!(
            "at most {} commands of a plugin in flight at once",
            webcyclone_core::MAX_COMMANDS_IN_FLIGHT
        ),
        fix: webcyclone_core::TOO_MANY_COMMANDS_FIX.to_owned(),
        source: None,
    }
}

/// `grace` in ticks of the epoch, at least one.
fn grace_ticks(grace: Duration) -> u64 {
    (grace.as_micros() / TICK.as_micros()).max(1) as u64
}

/// What a module in Rust answered is more than `limits.response-bytes`: the error the engine gives for JavaScript.
fn too_big(name: &str, bytes: u64, limit: u64) -> wit::errors::ApiError {
    wit::errors::ApiError {
        code: "call.too-big".to_owned(),
        place: name.to_owned(),
        message: format!("the value is {bytes} bytes or more"),
        expected: format!("at most {limit} bytes"),
        fix: "give the host less at once: fewer items, shorter texts".to_owned(),
        source: None,
    }
}

/// A call that waited past its limit.
fn timeout_error(id: &str, name: &str) -> api::errors::ApiError {
    api::errors::ApiError {
        code: "call.timeout".to_owned(),
        place: format!("plugin {id}, {name}"),
        message: "the call waited past its limit for something that did not come".to_owned(),
        expected: "a handler that ends within its limit".to_owned(),
        fix: "check that every promise the handler waits for is settled".to_owned(),
        source: None,
    }
}

/// An error of the plugin or of its engine says which plugin it is. What a plugin throws may be megabytes, and an error is
/// shown in the messages, in the window of the plugin and to an agent: it is cut here for all of them (PL-16,
/// docs/decisions/0216).
fn in_place(id: &str, mut error: api::errors::ApiError) -> api::errors::ApiError {
    use webcyclone_core::{SHOWN_TEXT, SHOWN_TITLE, cut};

    cut(&mut error.code, SHOWN_TITLE);
    let words = [
        &mut error.place,
        &mut error.message,
        &mut error.expected,
        &mut error.fix,
    ];
    words.into_iter().for_each(|words| cut(words, SHOWN_TEXT));
    if let Some(source) = &mut error.source {
        cut(&mut source.path, SHOWN_TEXT);
    }
    let prefix = format!("plugin {id}");
    if !error.place.starts_with(&prefix) {
        error.place = match error.place.is_empty() {
            true => prefix,
            false => format!("{prefix}, {}", error.place),
        };
    }
    error
}

/// The handlers of the core that call a plugin of the host (`generated.rs` implements them).
#[derive(Clone)]
pub struct Bridge {
    pub(crate) plugin: Arc<Plugin>,
}

/// Aborts the call in the instance when the one who waits for it is gone: the core ended it by its limit.
struct AbortOnDrop(Option<AbortHandle>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

/// Records a call of a handler as cancelled when the core stops waiting for its answer.
struct Answering(Opened);

impl Drop for Answering {
    fn drop(&mut self) {
        self.0.dropped();
    }
}

impl Bridge {
    /// A call of a handler, while the plugin is recorded; else nothing, and `args` is not made: one check of an
    /// `Option` (`generated.rs` calls it before the call).
    #[inline]
    pub(crate) fn record(&self, function: &'static str, args: impl FnOnce() -> Args) -> Opened {
        match (&self.plugin.recording, &self.plugin.replay) {
            (Some(recorder), _) => recorder.handler(function, args()),
            (None, Some(player)) => match player.dispatched() {
                Some(entry) => Opened::Replayed(player.clone(), entry),
                None => Opened::none(),
            },
            (None, None) => Opened::none(),
        }
    }

    /// Calls an export of the instance: `start` gives the future of the call, `convert` the value for the core;
    /// `recorded` is its entry in the recording of the plugin.
    pub(crate) fn call<W, R>(
        &self,
        name: &'static str,
        recorded: Opened,
        start: impl for<'a> FnOnce(
            &'a Accessor<State>,
            &'a PluginEngine,
        ) -> api::BoxFuture<
            'a,
            wasmtime::Result<Result<W, wit::errors::ApiError>>,
        > + Send
        + 'static,
        convert: impl FnOnce(W) -> R + Send + 'static,
    ) -> api::BoxFuture<'static, Result<R, api::errors::ApiError>>
    where
        W: Size + Send + 'static,
        R: ToJson + Send + 'static,
    {
        let plugin = self.plugin.clone();
        // What a module in Rust answers is counted by the host; the engine counts what JavaScript answers itself
        // (PL-16, docs/decisions/0126).
        let counted = plugin
            .is_module()
            .then(|| u64::from(plugin.limits().response_bytes));
        // Made in the core while it starts the call: the origin of the call is the one of the thread now; a call made
        // while the core does what a method of an agent asked is the agent's (docs/decisions/0102).
        let mut origin = webcyclone_core::call_origin();
        origin.by_agent |= webcyclone_core::is_for_agent();
        // The limit of the call of the core does not count until its code starts in the instance: the files a
        // plugin may read are checked first, and the instance runs the code of one call at a time
        // (docs/decisions/0109).
        let code = CodeStart::of_this_call();
        Box::pin(async move {
            let answering = Answering(recorded.clone());
            // What answers from memory is checked by the real paths of the open documents: known before the
            // code of the plugin runs (docs/decisions/0078). A replay checks nothing and calls no service.
            if plugin.replay.is_none() {
                let open = plugin.services.documents.open_documents();
                plugin.caller.prepare(open).await;
            }
            let (sender, receiver) = async_channel::bounded(1);
            let job: Job = Box::new(move |accessor, engine| {
                Box::pin(async move {
                    let result = start(accessor, engine).await?;
                    let result = match (counted, result) {
                        (Some(limit), Ok(value)) if value.size() > limit => {
                            Err(too_big(name, value.size(), limit))
                        }
                        (_, result) => result.map(convert),
                    };
                    let _ = sender.try_send(result);
                    Ok(())
                })
            });
            let (handle, abort) = AbortHandle::new_pair();
            let mut guard = AbortOnDrop(Some(handle));
            let ended = Arc::new(OnceLock::new());
            let request = Request {
                name,
                origin,
                job,
                abort,
                ended: ended.clone(),
                recorded,
                code,
            };
            let answer = async {
                let death = plugin.submit(request).await?;
                let received = receiver.recv().await;
                guard.0 = None;
                match received {
                    Ok(result) => result.map_err(|error| in_place(&plugin.id, error.into())),
                    Err(_) => match ended.get() {
                        Some(error) => Err(error.clone()),
                        None => Err(death.wait().await.unwrap_or_else(|| plugin.lost())),
                    },
                }
            };
            let answer = answer.await;
            answering.0.answer(&answer);
            answer
        })
    }

    /// Calls an export of the engine itself.
    pub(crate) fn call_engine<R: ToJson + Size + Send + 'static>(
        &self,
        name: &'static str,
        start: impl for<'a> FnOnce(
            &'a Accessor<State>,
            &'a PluginEngine,
        ) -> api::BoxFuture<
            'a,
            wasmtime::Result<Result<R, wit::errors::ApiError>>,
        > + Send
        + 'static,
    ) -> api::BoxFuture<'static, Result<R, api::errors::ApiError>> {
        self.call(name, Opened::none(), start, |value| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PL-16 (docs/decisions/0216): an error with megabytes in any part of it comes out of the host short, and one of a
    /// usual length as it is.
    #[test]
    fn s7_pl16_an_error_of_a_plugin_is_short_in_every_part() {
        let error = |words: &str| api::errors::ApiError {
            code: words.to_owned(),
            place: words.to_owned(),
            message: words.to_owned(),
            expected: words.to_owned(),
            fix: words.to_owned(),
            source: None,
        };
        let usual = in_place("acme.long", error("a word"));
        let place = "plugin acme.long, a word".to_owned();
        assert_eq!(
            usual,
            api::errors::ApiError {
                place,
                ..error("a word")
            }
        );
        let long = in_place("acme.long", error(&"ж".repeat(1 << 20)));
        assert!(long.place.starts_with("plugin acme.long, ж"));
        for part in [long.code, long.place, long.message, long.expected, long.fix] {
            assert!(part.ends_with('…') && part.chars().count() < 2_100);
        }
    }

    /// AG-9, AG-11 (review A, Н7; docs/decisions/0101): the next call of an instance starts only when the one before
    /// asked `started`, or when it never will. A call the instance gave up on after its job was first polled has its
    /// task in wasmtime, which asks `started` yet: the gate stays shut for it, and `started` gives that task its own
    /// number — not the one of a call taken after it. A call given up before its job was polled, and one that ended
    /// by itself without asking (`engine.activate`), open the gate.
    #[test]
    fn ag9_ag11_a_call_given_up_after_its_task_went_to_wasmtime_keeps_the_gate_until_it_starts() {
        let mut calls = Deadlines::default();
        let origin = webcyclone_core::CallOrigin::default();
        calls.begin(2, Some(Duration::from_millis(50)), origin);
        calls.stage(2);
        calls.end(2, true);
        assert_eq!(calls.starting, Some(2), "its task asks `started` yet");
        assert!(calls.is_over(2), "and runs none of its code");
        // What `started` does: the task of call 2 gets 2.
        assert_eq!(calls.starting.take(), Some(2));
        calls.staged = false;

        calls.begin(3, None, origin);
        calls.end(3, true);
        assert_eq!(
            calls.starting, None,
            "given up before its job was polled: no task"
        );

        calls.begin(4, None, origin);
        calls.stage(4);
        calls.end(4, false);
        assert_eq!(
            calls.starting, None,
            "ended by itself without a task: `engine.activate`"
        );
    }
}
