//! Variant D1: our engine module, world `engine-sync`. The host calls it with async wasmtime on fibers:
//! the slow service is an `async fn` of the host, the guest sees a plain function.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use wasmtime::{
    Engine, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline,
    component::{Component, HasSelf, Linker, ResourceTable},
};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::common::{self, Options, Ticker, ms};

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "../wit",
        world: "engine-sync",
        imports: {
            "webcyclone:probe/services.slow-read": async | trappable,
            default: trappable,
        },
        exports: { default: async },
    });
}

use bindings::{
    EngineSync, EngineSyncPre,
    exports::webcyclone::probe::engine::{CallError, Limits, SourceFile},
    webcyclone::probe::{
        commands::Argument,
        documents::DocumentEvent,
        engine_host::{self, Level},
        errors::{self, ApiError},
        services,
    },
};

/// The engine module that `scripts/build.sh` builds.
pub fn module_path(world: &str) -> PathBuf {
    common::root().join(format!("build/engine-{world}.wasm"))
}

pub struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    /// The deadline of the call: `interrupted()` says yes after it, QuickJS throws.
    pub soft_deadline: Option<Instant>,
    /// When the epoch callback stops the code with a trap, if QuickJS did not stop it.
    pub hard_deadline: Option<Instant>,
    /// Yield to the executor at every tick of the epoch (the thread of the host is free between ticks).
    pub yield_on_tick: bool,
    pub log: Vec<String>,
    pub slow: Duration,
    pub interrupt_checks: u64,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl engine_host::Host for State {
    fn log(&mut self, level: Level, message: String) -> wasmtime::Result<()> {
        self.log.push(format!("{level:?}: {message}"));
        Ok(())
    }

    fn interrupted(&mut self) -> wasmtime::Result<bool> {
        self.interrupt_checks += 1;
        Ok(self.soft_deadline.is_some_and(|deadline| Instant::now() >= deadline))
    }
}

impl services::Host for State {
    fn answer(&mut self, question: String) -> wasmtime::Result<String> {
        Ok(format!("{question}-answer"))
    }

    async fn slow_read(&mut self, path: String) -> wasmtime::Result<Result<String, ApiError>> {
        // A disk: the work is on another thread, the fiber of the plugin waits, the thread of the host does not.
        let (sender, receiver) = async_channel::bounded(1);
        let slow = self.slow;
        std::thread::spawn(move || {
            std::thread::sleep(slow);
            let _ = sender.send_blocking(format!("the text of {path}"));
        });
        Ok(Ok(receiver.recv().await.unwrap_or_default()))
    }
}

impl errors::Host for State {}
impl bindings::webcyclone::probe::values::Host for State {}
impl bindings::webcyclone::probe::text::Host for State {}
impl bindings::webcyclone::probe::documents::Host for State {}
impl bindings::webcyclone::probe::commands::Host for State {}

pub struct D1 {
    pub engine: Engine,
    pub component: Component,
    pre: EngineSyncPre<State>,
    _ticker: Ticker,
    pub compile_time: Duration,
    fuel: bool,
}

/// What a call ended with.
#[derive(Debug)]
pub enum Outcome<T> {
    Done(T),
    Failed(CallError),
    /// A trap: the instance is not used any more.
    Trap(String),
}

impl<T: std::fmt::Debug> Outcome<T> {
    pub fn text(&self) -> String {
        match self {
            Outcome::Done(value) => {
                let text = format!("{value:?}");
                if text.len() > 160 { format!("{}… ({} bytes)", &text[..160], text.len()) } else { text }
            }
            Outcome::Failed(error) => format!("error {error:?}"),
            Outcome::Trap(trap) => format!("trap {trap}"),
        }
    }
}

impl D1 {
    pub fn new(options: Options, tick: Duration, module: &Path) -> D1 {
        let engine = common::engine(options);
        let bytes = std::fs::read(module).unwrap_or_else(|_| panic!("{} is built", module.display()));
        let start = Instant::now();
        let component = Component::new(&engine, &bytes).expect("the engine module compiles");
        let compile_time = start.elapsed();
        let mut linker = Linker::<State>::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI");
        EngineSync::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("the world");
        let pre = EngineSyncPre::new(linker.instantiate_pre(&component).expect("imports")).expect("exports");
        let ticker = Ticker::start(&engine, tick);
        D1 { engine, component, pre, _ticker: ticker, compile_time, fuel: options.fuel }
    }

    /// A store and an instance of the engine module: one plugin.
    pub async fn instance(&self, memory: usize, limits: Limits) -> Instance {
        let state = State {
            wasi: WasiCtx::builder().build(),
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(memory).instances(4).build(),
            soft_deadline: None,
            hard_deadline: None,
            yield_on_tick: false,
            log: Vec::new(),
            slow: Duration::from_millis(100),
            interrupt_checks: 0,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.limits);
        if self.fuel {
            store.set_fuel(u64::MAX).expect("fuel");
        }
        store.epoch_deadline_callback(|context| {
            let state = context.data();
            if state.hard_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Ok(UpdateDeadline::Interrupt);
            }
            Ok(if state.yield_on_tick { UpdateDeadline::Yield(1) } else { UpdateDeadline::Continue(1) })
        });
        store.set_epoch_deadline(1);
        let bindings = self.pre.instantiate_async(&mut store).await.expect("an instance");
        let mut instance = Instance { store, bindings, broken: false };
        instance.call(Duration::from_secs(5), async |bindings, store| {
            bindings.webcyclone_probe_engine().call_configure(store, limits).await
        })
        .await
        .expect("configure");
        instance
    }
}

pub struct Instance {
    pub store: Store<State>,
    pub bindings: EngineSync,
    /// After a trap the instance is thrown away.
    pub broken: bool,
}

/// How long the epoch callback waits for QuickJS to stop by itself before the trap.
pub const GRACE: Duration = Duration::from_millis(20);

pub fn default_limits() -> Limits {
    Limits { heap_bytes: 0, stack_bytes: 256 * 1024, response_bytes: 16 * 1024 * 1024 }
}

pub fn sample_files(directory: &Path) -> Vec<SourceFile> {
    common::plugin_files(directory)
        .into_iter()
        .map(|(path, text)| SourceFile { path, text })
        .collect()
}

impl Instance {
    /// A call with a limit: QuickJS is asked to stop at `limit`, the epoch stops it `GRACE` later.
    pub async fn call<R>(
        &mut self,
        limit: Duration,
        call: impl AsyncFnOnce(&EngineSync, &mut Store<State>) -> wasmtime::Result<R>,
    ) -> Result<R, String> {
        let start = Instant::now();
        self.store.data_mut().soft_deadline = Some(start + limit);
        self.store.data_mut().hard_deadline = Some(start + limit + GRACE);
        let result = call(&self.bindings, &mut self.store).await;
        self.store.data_mut().soft_deadline = None;
        self.store.data_mut().hard_deadline = None;
        result.map_err(|error| {
            self.broken = true;
            trap_text(&error)
        })
    }

    pub async fn load_source(&mut self, files: &[SourceFile], main: &str) -> Outcome<()> {
        let result = self
            .call(Duration::from_secs(5), async |bindings, store| {
                bindings.webcyclone_probe_engine().call_load_source(store, files, main).await
            })
            .await;
        outcome(result)
    }

    pub async fn compile(&mut self, files: &[SourceFile], main: &str) -> Outcome<Vec<u8>> {
        let result = self
            .call(Duration::from_secs(5), async |bindings, store| {
                bindings.webcyclone_probe_engine().call_compile(store, files, main).await
            })
            .await;
        outcome(result)
    }

    pub async fn load_bytecode(&mut self, bytecode: &[u8]) -> Outcome<()> {
        let result = self
            .call(Duration::from_secs(5), async |bindings, store| {
                bindings.webcyclone_probe_engine().call_load_bytecode(store, bytecode).await
            })
            .await;
        outcome(result)
    }

    pub async fn eval(&mut self, script: &str, limit: Duration) -> Outcome<String> {
        let result = self
            .call(limit, async |bindings, store| bindings.webcyclone_probe_engine().call_eval(store, script).await)
            .await;
        outcome(result)
    }

    pub async fn run(&mut self, command: &str, args: &[Argument], limit: Duration) -> Outcome<String> {
        let result = self
            .call(limit, async |bindings, store| {
                bindings.webcyclone_probe_command_handler().call_run(store, command, args).await
            })
            .await;
        outcome(result)
    }

    pub async fn event(&mut self, event: &DocumentEvent, limit: Duration) -> Outcome<()> {
        let result = self
            .call(limit, async |bindings, store| {
                bindings.webcyclone_probe_document_handler().call_event(store, event).await
            })
            .await;
        outcome(result)
    }
}

/// The kind of a trap, or the first line of another error.
pub fn trap_text(error: &wasmtime::Error) -> String {
    match error.downcast_ref::<wasmtime::Trap>() {
        Some(trap) => format!("{trap:?} ({trap})"),
        None => format!("{error}").lines().next().unwrap_or_default().to_string(),
    }
}

fn outcome<T>(result: Result<Result<T, CallError>, String>) -> Outcome<T> {
    match result {
        Ok(Ok(value)) => Outcome::Done(value),
        Ok(Err(error)) => Outcome::Failed(error),
        Err(trap) => Outcome::Trap(trap),
    }
}

/// A plugin ready to be called: an instance with the sample loaded from source.
pub async fn ready(d1: &D1, files: &[SourceFile]) -> Instance {
    let mut instance = d1.instance(256 << 20, default_limits()).await;
    match instance.load_source(files, "main.js").await {
        Outcome::Done(()) => instance,
        other => panic!("the sample does not load: {}", other.text()),
    }
}

pub fn print_compile(d1: &D1, module: &Path) {
    println!(
        "engine module {}: {} bytes, compiled by wasmtime in {}",
        module.display(),
        common::size(module),
        ms(d1.compile_time)
    );
}
