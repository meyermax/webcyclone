//! Question 5 (b): the world `engine-async`, `async func` of the component model. The handlers return to
//! the host while the plugin waits for the slow service; the host may call the same instance meanwhile.

use std::time::{Duration, Instant};

use futures_lite::future;
use wasmtime::{
    Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline,
    component::{Accessor, Component, HasSelf, Linker, ResourceTable},
};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::{
    common::{self, Options, Samples, Ticker, block_on, ms, sleep},
    d1,
};

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "../wit",
        world: "engine-async",
        imports: { default: trappable },
        exports: { default: async },
    });
}

use bindings::{
    EngineAsync,
    exports::webcyclone::probe::engine::{Limits, SourceFile},
    webcyclone::probe::{
        engine_host::{self, Level},
        errors::ApiError,
        services_async,
    },
};

struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    soft_deadline: Option<Instant>,
    hard_deadline: Option<Instant>,
    log: Vec<String>,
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
        Ok(self.soft_deadline.is_some_and(|deadline| Instant::now() >= deadline))
    }
}

impl services_async::Host for State {
    fn answer(&mut self, question: String) -> wasmtime::Result<String> {
        Ok(format!("{question}-answer"))
    }
}

impl services_async::HostWithStore<State> for HasSelf<State> {
    async fn slow_read(
        _accessor: &Accessor<State, Self>,
        path: String,
    ) -> wasmtime::Result<Result<String, ApiError>> {
        Ok(Ok(sleep(Duration::from_millis(100)).await.map(|()| format!("the text of {path}")).unwrap_or_default()))
    }
}

impl bindings::webcyclone::probe::errors::Host for State {}
impl bindings::webcyclone::probe::values::Host for State {}
impl bindings::webcyclone::probe::text::Host for State {}
impl bindings::webcyclone::probe::documents::Host for State {}
impl bindings::webcyclone::probe::commands::Host for State {}

pub fn run() {
    let module = d1::module_path("async");
    let options = Options { cache: true, fuel: false, epochs: true, wasm_stack: 2 << 20 };
    let engine = common::engine(options);
    let bytes = std::fs::read(&module).expect("built");
    let start = Instant::now();
    let component = Component::new(&engine, &bytes).expect("compiles");
    println!("engine-async: {} bytes, Component::new {}", bytes.len(), ms(start.elapsed()));
    let mut linker = Linker::<State>::new(&engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI");
    EngineAsync::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("the world");
    let pre = linker.instantiate_pre(&component).expect("imports");
    let _ticker = Ticker::start(&engine, Duration::from_millis(1));
    let files: Vec<SourceFile> = common::plugin_files(&common::root().join("plugins/sample"))
        .into_iter()
        .map(|(path, text)| SourceFile { path, text })
        .collect();

    let new_instance = || {
        block_on(async {
            let state = State {
                // The panics of the engine module go to stderr of the probe: nothing else is granted.
                wasi: WasiCtx::builder().inherit_stderr().build(),
                table: ResourceTable::new(),
                limits: StoreLimitsBuilder::new().memory_size(256 << 20).build(),
                soft_deadline: None,
                hard_deadline: None,
                log: Vec::new(),
            };
            let mut store = Store::new(&engine, state);
            store.limiter(|state| &mut state.limits);
            store.epoch_deadline_callback(|context| {
                let state = context.data();
                if state.hard_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    return Ok(UpdateDeadline::Interrupt);
                }
                Ok(UpdateDeadline::Continue(1))
            });
            store.set_epoch_deadline(1);
            let instance = pre.instantiate_async(&mut store).await.expect("an instance");
            let instance = EngineAsync::new(&mut store, &instance).expect("exports");
            let engine_exports = instance.webcyclone_probe_engine();
            engine_exports
                .call_configure(&mut store, Limits { heap_bytes: 0, stack_bytes: 900 << 10, response_bytes: 16 << 20 })
                .await
                .expect("configure");
            let loaded = engine_exports.call_load_source(&mut store, &files, "main.js").await.expect("load");
            assert!(loaded.is_ok(), "{loaded:?}");
            (store, instance)
        })
    };

    // Activation of the async world, for comparison with the sync one.
    let mut activation = Samples::default();
    for _ in 0..50 {
        activation.time(|| drop(new_instance()));
    }
    println!("{}", activation.line("activation, world engine-async"));

    let (mut store, instance) = new_instance();
    let commands = instance.webcyclone_probe_command_handler_async().clone();

    // One call of `hello`: the plugin awaits the slow service.
    let result = block_on(store.run_concurrent(async |accessor| {
        let start = Instant::now();
        let result = commands.call_run(accessor, "hello".into(), vec![]).await;
        (result.map_err(|error| d1::trap_text(&error)), start.elapsed())
    }))
    .expect("run_concurrent");
    println!("hello: {:?} after {}", result.0, ms(result.1));

    // While `hello` waits for the service, the host calls `count` on the same instance.
    let result = block_on(store.run_concurrent(async |accessor| {
        let start = Instant::now();
        let hello = async {
            let result = commands.call_run(accessor, "hello".into(), vec![]).await;
            (result.map_err(|error| d1::trap_text(&error)), start.elapsed())
        };
        let count = async {
            sleep(Duration::from_millis(20)).await;
            let result = commands.call_run(accessor, "count".into(), vec![]).await;
            (result.map_err(|error| d1::trap_text(&error)), start.elapsed())
        };
        future::zip(hello, count).await
    }))
    .expect("run_concurrent");
    println!("hello and count together: hello {:?} at {}, count {:?} at {}", result.0.0, ms(result.0.1), result.1.0, ms(result.1.1));

    // Ten `hello` at once on one instance.
    let result = block_on(store.run_concurrent(async |accessor| {
        let start = Instant::now();
        let calls = (0..10).map(|_| commands.call_run(accessor, "hello".into(), vec![]));
        let results = futures::future::join_all(calls).await;
        (results.iter().filter(|result| matches!(result, Ok(Ok(_)))).count(), start.elapsed())
    }))
    .unwrap_or_else(|error| panic!("{}", d1::trap_text(&error)));
    println!("ten hello at once on one instance: {} answered in {}", result.0, ms(result.1));

    // The host drops a call by timeout while the plugin waits for the service.
    let result = block_on(store.run_concurrent(async |accessor| {
        let start = Instant::now();
        let call = async { Some(commands.call_run(accessor, "hello".into(), vec![]).await) };
        let timeout = async {
            sleep(Duration::from_millis(30)).await;
            None
        };
        let first = future::or(call, timeout).await;
        (first.map(|result| result.map_err(|error| d1::trap_text(&error))), start.elapsed())
    }));
    println!("hello dropped at 30 ms: {:?}", result.map(|(result, elapsed)| (result, ms(elapsed))).map_err(|error| d1::trap_text(&error)));
    let after = block_on(store.run_concurrent(async |accessor| {
        commands.call_run(accessor, "count".into(), vec![]).await.map_err(|error| d1::trap_text(&error))
    }));
    println!("  next call on the same instance: {:?}", after.map_err(|error| d1::trap_text(&error)));
    // Let the dropped subtask end and see whether the instance still works.
    std::thread::sleep(Duration::from_millis(150));
    let after = block_on(store.run_concurrent(async |accessor| {
        commands.call_run(accessor, "hello".into(), vec![]).await.map_err(|error| d1::trap_text(&error))
    }));
    println!("  hello on it 150 ms later: {:?}", after.map_err(|error| d1::trap_text(&error)));

    // An endless loop: the interrupt handler of QuickJS, then the epoch.
    let (mut store, instance) = new_instance();
    let commands = instance.webcyclone_probe_command_handler_async().clone();
    let start = Instant::now();
    store.data_mut().soft_deadline = Some(start + Duration::from_millis(50));
    store.data_mut().hard_deadline = Some(start + Duration::from_millis(70));
    let result = block_on(store.run_concurrent(async |accessor| {
        commands.call_run(accessor, "loop".into(), vec![]).await.map_err(|error| d1::trap_text(&error))
    }));
    println!("loop, 50 ms: {:?} after {}", result.map_err(|error| d1::trap_text(&error)), ms(start.elapsed()));
    store.data_mut().soft_deadline = None;
    store.data_mut().hard_deadline = Some(Instant::now() + Duration::from_millis(50));
    let start = Instant::now();
    let result = block_on(store.run_concurrent(async |accessor| {
        commands.call_run(accessor, "loop".into(), vec![]).await.map_err(|error| d1::trap_text(&error))
    }));
    println!("loop, epoch only, 50 ms: {:?} after {}", result.map_err(|error| d1::trap_text(&error)), ms(start.elapsed()));
    store.data_mut().hard_deadline = None;
    let result = block_on(store.run_concurrent(async |accessor| {
        commands.call_run(accessor, "count".into(), vec![]).await.map_err(|error| d1::trap_text(&error))
    }));
    println!("  next call after the trap: {:?}", result.map_err(|error| d1::trap_text(&error)));

    // A plain `func` export (`engine.eval`) that blocks on the `async func` import `slow-read`.
    let (mut store, instance) = new_instance();
    let result = block_on(instance.webcyclone_probe_engine().call_eval(&mut store, "block-on-slow-read"));
    println!("sync export waits for an async import: {:?}", result.map_err(|error| d1::trap_text(&error)));
    let (mut store, instance) = new_instance();
    let result = block_on(
        instance.webcyclone_probe_engine().call_eval(&mut store, "String(globalThis.__webcyclone.slowRead('x'))"),
    );
    println!("sync export, JS starts slowRead without waiting: {:?}", result.map_err(|error| d1::trap_text(&error)));

    // The price of a call there and back.
    let (mut store, instance) = new_instance();
    let commands = instance.webcyclone_probe_command_handler_async().clone();
    let mut noop = Samples::default();
    for _ in 0..10_000 {
        let _ = noop.time(|| {
            block_on(store.run_concurrent(async |accessor| commands.call_run(accessor, "noop".into(), vec![]).await))
        });
    }
    println!("{}", noop.line("run(noop), run_concurrent each"));
    let result = block_on(store.run_concurrent(async |accessor| {
        let mut samples = Samples::default();
        for _ in 0..10_000 {
            let start = Instant::now();
            let _ = commands.call_run(accessor, "noop".into(), vec![]).await;
            samples.add(start.elapsed());
        }
        samples
    }))
    .expect("run_concurrent");
    println!("{}", result.line("run(noop), inside one run_concurrent"));
    println!("log of the plugin: {:?}", store.data().log);
}
