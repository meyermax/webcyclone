//! Variant D2: `componentize-qjs` makes a component of each plugin (QuickJS + the plugin, Wizer snapshot).
//! The builder is the package `../d2`; this host loads what it makes, world `plugin-sync`.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use wasmtime::{
    Engine, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline,
    component::{Component, HasSelf, Linker, ResourceTable},
};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::common::{self, Options, Samples, Ticker, block_on, ms, rss_kib};

pub mod bindings_async {
    wasmtime::component::bindgen!({
        path: "../wit",
        world: "plugin-async",
        imports: { default: trappable },
        exports: { default: async },
        // The interfaces both worlds share are taken from the other `bindgen!`: one set of types.
        with: {
            "webcyclone:probe/errors": super::bindings::webcyclone::probe::errors,
            "webcyclone:probe/values": super::bindings::webcyclone::probe::values,
            "webcyclone:probe/text": super::bindings::webcyclone::probe::text,
            "webcyclone:probe/documents": super::bindings::webcyclone::probe::documents,
            "webcyclone:probe/commands": super::bindings::webcyclone::probe::commands,
            "webcyclone:probe/engine-host": super::bindings::webcyclone::probe::engine_host,
        },
    });
}

pub mod bindings {
    wasmtime::component::bindgen!({
        path: "../wit",
        world: "plugin-sync",
        imports: {
            "webcyclone:probe/services.slow-read": async | trappable,
            default: trappable,
        },
        exports: { default: async },
    });
}

use bindings::{
    PluginSync, PluginSyncPre,
    webcyclone::probe::{
        commands::Argument,
        engine_host::{self, Level},
        errors::ApiError,
        services,
        values::Value,
    },
};

pub struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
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
        Ok(false)
    }
}

impl services::Host for State {
    fn answer(&mut self, question: String) -> wasmtime::Result<String> {
        Ok(format!("{question}-answer"))
    }

    async fn slow_read(&mut self, path: String) -> wasmtime::Result<Result<String, ApiError>> {
        common::sleep(Duration::from_millis(100)).await;
        Ok(Ok(format!("the text of {path}")))
    }
}

impl bindings::webcyclone::probe::errors::Host for State {}
impl bindings::webcyclone::probe::values::Host for State {}
impl bindings::webcyclone::probe::text::Host for State {}
impl bindings::webcyclone::probe::documents::Host for State {}
impl bindings::webcyclone::probe::commands::Host for State {}

fn builder() -> PathBuf {
    common::root().join("d2/target/release/webcyclone-stage4-engine-d2")
}

/// The sample in the conventions of componentize-qjs: imports are interfaces of WIT, exports are objects.
fn write_sources(directory: &Path, version: &str, sync: bool) -> PathBuf {
    let sample = common::root().join("plugins/sample");
    std::fs::create_dir_all(directory.join("lib")).expect("a directory");
    std::fs::copy(sample.join("lib/text.js"), directory.join("lib/text.js")).expect("copied");
    let main = std::fs::read_to_string(sample.join("main.js")).expect("the sample");
    let main = main
        .replace(
            "import { answer, slowRead } from \"webcyclone\";",
            "import engineHost from \"webcyclone:probe/engine-host@0.1.0\";\n\
             import services from \"webcyclone:probe/SERVICES@0.1.0\";\n\
             const answer = (question) => services.answer(question);\n\
             const slowRead = (path) => services.slowRead(path);\n\
             const text = (value) => typeof value === \"string\" ? value : JSON.stringify(value);\n\
             globalThis.console = { log: (...values) => engineHost.log(\"info\", values.map(text).join(\" \")),\n\
               warn: (...values) => engineHost.log(\"warn\", values.map(text).join(\" \")) };",
        )
        .replace("const VERSION = \"v1\"", &format!("const VERSION = \"{version}\""))
        .replace("SERVICES", if sync { "services" } else { "services-async" });
    // With the sync runtime a handler that returns a promise traps: the handlers are plain functions there,
    // and the service answers at once.
    let main = if sync {
        main.replace("export async function ", "export function ").replace("await slowRead(", "slowRead(")
    } else {
        main
    };
    let suffix = if sync { "" } else { "Async" };
    let main = format!(
        "{main}\nexport const pluginCommandHandler{suffix} = {{ run }};\nexport const pluginDocumentHandler{suffix} = {{ event }};\n"
    );
    let entry = directory.join("main.js");
    std::fs::write(&entry, main).expect("written");
    entry
}

/// Runs the builder: the cost of a build of a plugin in D2 (on every edit of the source).
fn build(version: &str, sync: bool) -> (PathBuf, Duration) {
    let directory = common::scratch().join(format!("d2-{version}"));
    let entry = write_sources(&directory, version, sync);
    let out = directory.join("plugin.wasm");
    let start = Instant::now();
    let status = Command::new(builder())
        .args([
            common::root().join("wit").to_str().expect("utf-8"),
            if sync { "plugin-sync" } else { "plugin-async" },
            entry.to_str().expect("utf-8"),
            out.to_str().expect("utf-8"),
            if sync { "sync" } else { "async" },
        ])
        .status()
        .expect("the builder of D2 runs");
    assert!(status.success(), "componentize failed");
    (out, start.elapsed())
}

struct Plugin {
    store: Store<State>,
    bindings: PluginSync,
}

fn linker(engine: &Engine) -> Linker<State> {
    let mut linker = Linker::<State>::new(engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI");
    PluginSync::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("the world");
    linker
}

async fn instantiate(engine: &Engine, pre: &PluginSyncPre<State>) -> Plugin {
    let state = State {
        wasi: WasiCtx::builder().build(),
        table: ResourceTable::new(),
        limits: StoreLimitsBuilder::new().memory_size(256 << 20).build(),
        hard_deadline: None,
        log: Vec::new(),
    };
    let mut store = Store::new(engine, state);
    store.limiter(|state| &mut state.limits);
    store.epoch_deadline_callback(|context| {
        if context.data().hard_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(UpdateDeadline::Interrupt);
        }
        Ok(UpdateDeadline::Continue(1))
    });
    store.set_epoch_deadline(1);
    let bindings = pre.instantiate_async(&mut store).await.expect("an instance");
    Plugin { store, bindings }
}

impl Plugin {
    async fn run(&mut self, command: &str, args: &[Argument], limit: Duration) -> String {
        self.store.data_mut().hard_deadline = Some(Instant::now() + limit);
        let result = self
            .bindings
            .webcyclone_probe_plugin_command_handler()
            .call_run(&mut self.store, command, args)
            .await;
        self.store.data_mut().hard_deadline = None;
        let text = match result {
            Ok(Ok(text)) => format!("{text:?}"),
            Ok(Err(error)) => format!("error {error:?}"),
            Err(error) => format!("trap {}", crate::d1::trap_text(&error)),
        };
        if text.len() > 200 { format!("{}… ({} bytes)", &text[..200], text.len()) } else { text }
    }
}

pub fn run() {
    let options = Options { cache: true, fuel: false, epochs: true, wasm_stack: 2 << 20 };
    let (module, build_time) = build("v1", true);
    println!("componentize (sync runtime): {} bytes in {}", common::size(&module), ms(build_time));
    let (module_async, build_async) = build("v1-async", false);
    println!("componentize (async runtime): {} bytes in {}", common::size(&module_async), ms(build_async));
    let bytes = std::fs::read(&module).expect("built");
    let mut cold = Samples::default();
    for _ in 0..3 {
        let engine = common::engine(Options { cache: false, ..options });
        cold.time(|| Component::new(&engine, &bytes).expect("compiles"));
    }
    println!("{}", cold.line("Component::new of the plugin component, no cache"));
    let engine = common::engine(options);
    let start = Instant::now();
    let component = Component::new(&engine, &bytes).expect("compiles");
    println!("Component::new with the cache: {}", ms(start.elapsed()));
    let native = Engine::default().precompile_component(&bytes).expect("precompiles");
    println!("native code of one plugin: {} bytes", native.len());
    let linker = linker(&engine);
    let pre = PluginSyncPre::new(linker.instantiate_pre(&component).expect("imports")).expect("exports");
    let _ticker = Ticker::start(&engine, Duration::from_millis(1));

    // Activation: the snapshot of Wizer has run the plugin already, an instance is all.
    let mut activation = Samples::default();
    let mut first = Samples::default();
    for _ in 0..100 {
        block_on(async {
            let start = Instant::now();
            let mut plugin = instantiate(&engine, &pre).await;
            activation.add(start.elapsed());
            let start = Instant::now();
            let _ = plugin.run("noop", &[], Duration::from_secs(5)).await;
            first.add(start.elapsed());
        });
    }
    println!("{}", activation.line("ACTIVATION (instance of the snapshot)"));
    println!("{}", first.line("first call run(noop)"));

    block_on(async {
        let mut plugin = instantiate(&engine, &pre).await;
        for command in ["hello", "count", "count", "log", "throw", "throw-api", "version"] {
            let start = Instant::now();
            let answer = plugin.run(command, &[], Duration::from_secs(5)).await;
            println!("{command}: {answer} after {}", ms(start.elapsed()));
        }
        println!("log: {:?}", plugin.store.data().log);
        // `throw` kills the instance: the rest on a new one.
        let mut plugin = instantiate(&engine, &pre).await;
        let args = vec![Argument { name: "a".into(), value: Value::Text("x".into()) }];
        println!("echo: {}", plugin.run("echo", &args, Duration::from_secs(5)).await);
        let mut noop = Samples::default();
        for _ in 0..10_000 {
            let start = Instant::now();
            let _ = plugin.run("noop", &[], Duration::from_secs(5)).await;
            noop.add(start.elapsed());
        }
        println!("{}", noop.line("run(noop)"));
        let mut echo = Samples::default();
        for _ in 0..10_000 {
            let start = Instant::now();
            let _ = plugin.run("echo", &args, Duration::from_secs(5)).await;
            echo.add(start.elapsed());
        }
        println!("{}", echo.line("run(echo, 1 argument)"));
        let start = Instant::now();
        println!("loop, 50 ms, epoch: {} after {}", plugin.run("loop", &[], Duration::from_millis(50)).await, ms(start.elapsed()));
        println!("  next call: {}", plugin.run("count", &[], Duration::from_secs(5)).await);
        let mut plugin = instantiate(&engine, &pre).await;
        println!("recurse: {}", plugin.run("recurse-catch", &[], Duration::from_secs(5)).await);
        let mut plugin = instantiate(&engine, &pre).await;
        plugin.store.data_mut().limits = StoreLimitsBuilder::new().memory_size(64 << 20).build();
        println!("alloc-catch, 64 MiB: {}", plugin.run("alloc-catch", &[], Duration::from_secs(5)).await);
        println!("  next call: {}", plugin.run("count", &[], Duration::from_secs(5)).await);
        let mut plugin = instantiate(&engine, &pre).await;
        let start = Instant::now();
        println!("big: {} after {}", plugin.run("big", &[], Duration::from_secs(5)).await, ms(start.elapsed()));
    });

    // Memory: instances of one plugin component.
    block_on(async { drop(instantiate(&engine, &pre).await) });
    let base = rss_kib();
    let mut plugins = Vec::new();
    for target in [1usize, 10, 50] {
        while plugins.len() < target {
            let mut plugin = block_on(instantiate(&engine, &pre));
            let _ = block_on(plugin.run("count", &[], Duration::from_secs(5)));
            plugins.push(plugin);
        }
        let now = rss_kib();
        println!("{target} instances of one plugin: RSS +{} KiB, {:.0} KiB each", now - base, (now - base) as f64 / target as f64);
    }
    drop(plugins);

    // Ten different plugins: ten components, each compiled, each with its own code.
    let base = rss_kib();
    let mut different = Vec::new();
    let mut builds = Samples::default();
    let mut compiles = Samples::default();
    for index in 0..10 {
        let (module, build_time) = build(&format!("p{index}"), true);
        builds.add(build_time);
        let bytes = std::fs::read(&module).expect("built");
        let start = Instant::now();
        let component = Component::new(&engine, &bytes).expect("compiles");
        compiles.add(start.elapsed());
        let pre = PluginSyncPre::new(linker.instantiate_pre(&component).expect("imports")).expect("exports");
        let mut plugin = block_on(instantiate(&engine, &pre));
        let _ = block_on(plugin.run("count", &[], Duration::from_secs(5)));
        different.push((component, plugin));
    }
    let now = rss_kib();
    println!("10 different plugins: RSS +{} KiB, {:.0} KiB each", now - base, (now - base) as f64 / 10.0);
    println!("{}", builds.line("componentize of a plugin"));
    println!("{}", compiles.line("Component::new of a new plugin"));

    // Hot reload: new text → componentize → compile → instance → the new version answers.
    let mut reload = Samples::default();
    for round in 0..5 {
        let start = Instant::now();
        let (module, _) = build(&format!("r{round}"), true);
        let bytes = std::fs::read(&module).expect("built");
        let component = Component::new(&engine, &bytes).expect("compiles");
        let pre = PluginSyncPre::new(linker.instantiate_pre(&component).expect("imports")).expect("exports");
        let answer = block_on(async {
            let mut plugin = instantiate(&engine, &pre).await;
            plugin.run("version", &[], Duration::from_secs(5)).await
        });
        reload.add(start.elapsed());
        assert_eq!(answer, format!("{:?}", format!("r{round}")));
    }
    println!("{}", reload.line("hot reload: new text → componentize → compile → run(version)"));
}

impl bindings_async::webcyclone::probe::services_async::Host for State {
    fn answer(&mut self, question: String) -> wasmtime::Result<String> {
        Ok(format!("{question}-answer"))
    }
}

impl bindings_async::webcyclone::probe::services_async::HostWithStore<State> for HasSelf<State> {
    async fn slow_read(
        _accessor: &wasmtime::component::Accessor<State, Self>,
        path: String,
    ) -> wasmtime::Result<Result<String, ApiError>> {
        common::sleep(Duration::from_millis(100)).await;
        Ok(Ok(format!("the text of {path}")))
    }
}

/// D2 with the async runtime and `async func` handlers: `await` of the slow service, two calls at once.
pub fn run_async() {
    let options = Options { cache: true, fuel: false, epochs: true, wasm_stack: 2 << 20 };
    let (module, _) = build("a1", false);
    let engine = common::engine(options);
    let component = Component::new(&engine, std::fs::read(&module).expect("built")).expect("compiles");
    let mut linker = Linker::<State>::new(&engine);
    wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI");
    bindings_async::PluginAsync::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("world");
    let pre = bindings_async::PluginAsyncPre::new(linker.instantiate_pre(&component).expect("imports")).expect("exports");
    let _ticker = Ticker::start(&engine, Duration::from_millis(1));
    let fresh = || {
        let state = State {
            wasi: WasiCtx::builder().build(),
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(256 << 20).build(),
            hard_deadline: None,
            log: Vec::new(),
        };
        let mut store = Store::new(&engine, state);
        store.limiter(|state| &mut state.limits);
        store.epoch_deadline_callback(|context| {
            if context.data().hard_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Ok(UpdateDeadline::Interrupt);
            }
            Ok(UpdateDeadline::Continue(1))
        });
        store.set_epoch_deadline(1);
        let plugin = block_on(pre.instantiate_async(&mut store)).expect("an instance");
        let commands = plugin.webcyclone_probe_plugin_command_handler_async().clone();
        (store, commands)
    };
    let (mut store, commands) = fresh();
    let result = block_on(store.run_concurrent(async |accessor| {
        let start = Instant::now();
        let hello = async {
            let result = commands.call_run(accessor, "hello".into(), vec![]).await;
            (format!("{result:?}"), start.elapsed())
        };
        let count = async {
            common::sleep(Duration::from_millis(20)).await;
            let result = commands.call_run(accessor, "count".into(), vec![]).await;
            (format!("{result:?}"), start.elapsed())
        };
        futures_lite::future::zip(hello, count).await
    }));
    match result {
        Ok(((hello, at), (count, count_at))) => {
            println!("D2 async: hello {hello} at {}, count {count} at {}", ms(at), ms(count_at))
        }
        Err(error) => println!("D2 async: trap {}", crate::d1::trap_text(&error)),
    }
    for command in ["throw", "throw-api", "version", "log"] {
        let (mut store, commands) = fresh();
        let result = block_on(store.run_concurrent(async |accessor| {
            format!("{:?}", commands.call_run(accessor, command.into(), vec![]).await.map_err(|error| crate::d1::trap_text(&error)))
        }));
        println!("D2 async {command}: {}", format!("{result:?}").lines().last().unwrap_or_default());
        if command == "log" {
            println!("  log: {:?}", store.data().log);
        }
    }
    let (mut store, commands) = fresh();
    store.data_mut().hard_deadline = Some(Instant::now() + Duration::from_millis(50));
    let start = Instant::now();
    let result = block_on(store.run_concurrent(async |accessor| {
        format!("{:?}", commands.call_run(accessor, "loop".into(), vec![]).await.map_err(|error| crate::d1::trap_text(&error)))
    }));
    println!("D2 async loop, 50 ms: {result:?} after {}", ms(start.elapsed()));
}

/// Question 1: does componentize-qjs take the whole world of the contract as it is?
pub fn full_world() {
    let directory = common::scratch().join("d2-full");
    std::fs::create_dir_all(&directory).expect("a directory");
    let entry = directory.join("main.js");
    std::fs::write(
        &entry,
        "export const commandHandler = { async run(command, args) {} };\n\
         export const settingsHandler = { async changed() {} };\n",
    )
    .expect("written");
    let start = Instant::now();
    let output = Command::new(builder())
        .args([
            common::root().join("../../../crates/plugin_api/wit").to_str().expect("utf-8"),
            "plugin",
            entry.to_str().expect("utf-8"),
            directory.join("plugin.wasm").to_str().expect("utf-8"),
        ])
        .output()
        .expect("the builder of D2 runs");
    println!(
        "componentize of the whole world of 0.3.0 with two handlers: {} after {}\n{}{}",
        output.status,
        ms(start.elapsed()),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr).lines().take(8).collect::<Vec<_>>().join("\n")
    );
}
