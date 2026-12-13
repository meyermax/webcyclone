//! What the plugins of a host share: the engine of wasmtime with the compiled engine module, the threads their
//! instances run on, and the thread that moves the epoch.
//!
//! Nothing of it exists before the first plugin needs it: then a thread of its own compiles the module, from
//! the cache of wasmtime on the disk when it can (AR-4: never on the thread that asks).

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    thread::{self, Thread},
    time::{Duration, Instant},
};

use async_executor::Executor;
use wasmtime::{
    Cache, CacheConfig, Config, Engine,
    component::{Component, HasSelf, Linker},
};

use crate::{
    bindings::{PluginEngine, PluginEnginePre},
    instance::State,
    limits::Limits,
    lock,
};

/// The engine module, built by `scripts/build-plugin-engine.sh` from `crates/plugin_engine`.
pub const ENGINE_MODULE: &[u8] = include_bytes!("../engine/plugin-engine.wasm");

/// How often the epoch moves while code of a plugin may run: the precision of the hard limit, and how long a
/// plugin that computes keeps a thread before its neighbours get it.
pub(crate) const TICK: Duration = Duration::from_millis(1);

/// The engine ready to make instances.
pub(crate) struct Ready {
    pub(crate) engine: Engine,
    pub(crate) pre: PluginEnginePre<State>,
    pub(crate) executor: Arc<Executor<'static>>,
    pub(crate) ticker: Arc<Ticker>,
}

/// Made once, on the first use.
pub(crate) struct Runtime {
    settings: Settings,
    started: AtomicBool,
    ready: OnceLock<Result<Arc<Ready>, String>>,
    /// Closed when `ready` is set: every waiting `recv` ends then.
    done: (async_channel::Sender<()>, async_channel::Receiver<()>),
    stop: (async_channel::Sender<()>, async_channel::Receiver<()>),
    /// Where the making of the engine is an operation of the process, once the application says (UI-10).
    operations: OnceLock<webcyclone_core::Operations>,
}

/// How the host is set up.
#[derive(Clone, Debug)]
pub struct Settings {
    /// Where wasmtime keeps the compiled engine module between runs: a directory in the data of the application.
    /// `None`: compiled on every first use.
    pub cache: Option<PathBuf>,
    /// How many threads run the code of the plugins. A plugin that computes gives its thread to the next one at
    /// every tick of the epoch.
    pub threads: usize,
    pub limits: Limits,
}

impl Default for Settings {
    fn default() -> Self {
        let processors = thread::available_parallelism().map_or(1, |count| count.get());
        Self {
            cache: None,
            threads: processors.saturating_sub(1).clamp(1, 2),
            limits: Limits::default(),
        }
    }
}

impl Runtime {
    pub(crate) fn new(settings: Settings) -> Self {
        Self {
            settings,
            started: AtomicBool::new(false),
            ready: OnceLock::new(),
            done: async_channel::bounded(1),
            stop: async_channel::bounded(1),
            operations: OnceLock::new(),
        }
    }

    /// The making of the engine is an operation of the process in `operations` (UI-10). Once; later calls do nothing.
    pub(crate) fn set_operations(&self, operations: webcyclone_core::Operations) {
        let _ = self.operations.set(operations);
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Whether the engine was asked for: it is made or being made (the report of the startup, docs/decisions/0083).
    pub(crate) fn is_started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }

    /// The engine; the first call starts the thread that makes it. Does not block.
    pub(crate) async fn ready(self: &Arc<Self>) -> Result<Arc<Ready>, String> {
        if !self.started.swap(true, Ordering::SeqCst) {
            let runtime = self.clone();
            // Compiled the first time on a machine, read from the cache of wasmtime later: shown only when it takes
            // long, and in every window — it is the process's (UI-10).
            let preparing = self.operations.get().map(|operations| {
                operations.begin(webcyclone_core::OperationText::Core(
                    webcyclone_core::CoreText::PreparingPlugins,
                ))
            });
            let thread = thread::Builder::new()
                .name("plugin engine".into())
                .spawn(move || {
                    let _preparing = preparing;
                    let ready =
                        catch_unwind(AssertUnwindSafe(|| runtime.make())).unwrap_or_else(|_| {
                            Err("the engine panicked while it was made".to_owned())
                        });
                    let _ = runtime.ready.set(ready);
                    runtime.done.0.close();
                });
            if let Err(error) = thread {
                let _ = self
                    .ready
                    .set(Err(format!("no thread for the engine: {error}")));
                self.done.0.close();
            }
        }
        if self.ready.get().is_none() {
            // Ends when the channel is closed.
            let _ = self.done.1.recv().await;
        }
        match self.ready.get() {
            Some(ready) => ready.clone(),
            None => Err("the engine was not made".to_owned()),
        }
    }

    fn make(&self) -> Result<Arc<Ready>, String> {
        let limits = &self.settings.limits;
        let mut config = Config::new();
        config.epoch_interruption(true);
        config.max_wasm_stack(limits.wasm_stack_bytes);
        config.async_stack_size(limits.wasm_stack_bytes + (1 << 20));
        if let Some(directory) = &self.settings.cache {
            let mut cache = CacheConfig::new();
            cache.with_directory(directory);
            let cache =
                Cache::new(cache).map_err(|error| format!("the cache of wasmtime: {error:#}"))?;
            config.cache(Some(cache));
        }
        let engine = Engine::new(&config).map_err(|error| format!("wasmtime: {error:#}"))?;
        let component = Component::new(&engine, ENGINE_MODULE)
            .map_err(|error| format!("the engine module: {error:#}"))?;
        let mut linker = Linker::<State>::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker)
            .map_err(|error| format!("WASI: {error:#}"))?;
        PluginEngine::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state)
            .map_err(|error| format!("the world of the engine: {error:#}"))?;
        let pre = linker
            .instantiate_pre(&component)
            .map_err(|error| format!("imports: {error:#}"))?;
        let pre = PluginEnginePre::new(pre).map_err(|error| format!("exports: {error:#}"))?;

        let executor = Arc::new(Executor::new());
        for number in 0..self.settings.threads.max(1) {
            let executor = executor.clone();
            let stop = self.stop.1.clone();
            thread::Builder::new()
                .name(format!("plugins {number}"))
                .spawn(move || futures_lite::future::block_on(executor.run(stop.recv())))
                .map_err(|error| format!("no thread for the plugins: {error}"))?;
        }
        let ticker = Ticker::start(&engine, self.stop.1.clone())?;
        Ok(Arc::new(Ready {
            engine,
            pre,
            executor,
            ticker,
        }))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // The threads of the plugins and the ticker end.
        self.stop.0.close();
        if let Some(Ok(ready)) = self.ready.get() {
            ready.ticker.wake();
        }
    }
}

/// Moves the epoch every [`TICK`] while code of a plugin may run, and says when the limit of a call is over;
/// sleeps otherwise.
pub(crate) struct Ticker {
    /// Instances inside a poll, where their code runs.
    busy: AtomicUsize,
    /// Calls whose limit is watched: when, a number for the order, and the channel closed then.
    alarms: Mutex<BinaryHeap<Reverse<(Instant, u64, Alarm)>>>,
    last: AtomicU64,
    thread: Thread,
}

/// Closed when the time comes.
struct Alarm(async_channel::Sender<()>);

impl PartialEq for Alarm {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Alarm {}

impl PartialOrd for Alarm {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Alarm {
    fn cmp(&self, _: &Self) -> std::cmp::Ordering {
        std::cmp::Ordering::Equal
    }
}

impl Ticker {
    fn start(engine: &Engine, stop: async_channel::Receiver<()>) -> Result<Arc<Ticker>, String> {
        let engine = engine.clone();
        let (sender, receiver) = std::sync::mpsc::channel::<Arc<Ticker>>();
        let thread = thread::Builder::new()
            .name("plugin epoch".into())
            .spawn(move || {
                let Ok(ticker) = receiver.recv() else {
                    return;
                };
                while !stop.is_closed() {
                    let next = ticker.ring();
                    if ticker.busy.load(Ordering::SeqCst) > 0 {
                        thread::sleep(next.map_or(TICK, |next| next.min(TICK)));
                        engine.increment_epoch();
                    } else {
                        match next {
                            Some(next) => thread::park_timeout(next),
                            None => thread::park(),
                        }
                    }
                }
            })
            .map_err(|error| format!("no thread for the epoch: {error}"))?;
        let ticker = Arc::new(Ticker {
            busy: AtomicUsize::new(0),
            alarms: Mutex::default(),
            last: AtomicU64::new(0),
            thread: thread.thread().clone(),
        });
        let _ = sender.send(ticker.clone());
        Ok(ticker)
    }

    /// Closes the channels of the alarms that are due; how long until the next one.
    fn ring(&self) -> Option<Duration> {
        let mut alarms = lock(&self.alarms);
        let now = Instant::now();
        while let Some(Reverse((time, _, _))) = alarms.peek() {
            if *time > now {
                return Some(*time - now);
            }
            if let Some(Reverse((_, _, alarm))) = alarms.pop() {
                alarm.0.close();
            }
        }
        None
    }

    /// A channel that is closed at `time`.
    pub(crate) fn alarm(&self, time: Instant) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        let number = self.last.fetch_add(1, Ordering::SeqCst);
        lock(&self.alarms).push(Reverse((time, number, Alarm(sender))));
        self.wake();
        receiver
    }

    fn wake(&self) {
        self.thread.unpark();
    }
}

/// A future whose polls run code of a plugin: the epoch moves while it is polled, and a panic inside it is
/// caught (REL-1).
pub(crate) struct Busy {
    future: Pin<Box<dyn Future<Output = ()> + Send>>,
    ticker: Arc<Ticker>,
    panicked: Option<Box<dyn FnOnce() + Send>>,
    /// Where the nanoseconds of its polls are added up: the time an instance runs is the time its task is polled, as
    /// a wait for a service is a poll that returns `Pending` (AG-17).
    ran: Option<Arc<AtomicU64>>,
}

impl Busy {
    pub(crate) fn new(
        future: impl Future<Output = ()> + Send + 'static,
        ticker: Arc<Ticker>,
        panicked: impl FnOnce() + Send + 'static,
    ) -> Self {
        Self {
            future: Box::pin(future),
            ticker,
            panicked: Some(Box::new(panicked)),
            ran: None,
        }
    }

    /// Adds the time of each of its polls to `ran`.
    pub(crate) fn counting(mut self, ran: Option<Arc<AtomicU64>>) -> Self {
        self.ran = ran;
        self
    }
}

impl Future for Busy {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.ticker.busy.fetch_add(1, Ordering::SeqCst) == 0 {
            self.ticker.wake();
        }
        let began = self.ran.is_some().then(Instant::now);
        let polled = catch_unwind(AssertUnwindSafe(|| self.future.as_mut().poll(cx)));
        if let (Some(ran), Some(began)) = (&self.ran, began) {
            let nanoseconds = u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
            ran.fetch_add(nanoseconds, Ordering::SeqCst);
        }
        self.ticker.busy.fetch_sub(1, Ordering::SeqCst);
        match polled {
            Ok(poll) => poll,
            Err(_) => {
                if let Some(panicked) = self.panicked.take() {
                    panicked();
                }
                Poll::Ready(())
            }
        }
    }
}
