//! Variant D3: Javy with dynamic linking. A plugin is the shared provider module (QuickJS of Javy, compiled
//! once) plus a small module with the bytecode of the plugin. Core WASM, not components: Javy does not know
//! WIT, the probe has its own protocol (see `../d3/provider`).

use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use wasmtime::{
    Caller, Engine, Extern, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    UpdateDeadline,
};
use wasmtime_wasi::{WasiCtxBuilder, p1::WasiP1Ctx};

use crate::common::{self, Options, Samples, Ticker, block_on, ms, rss_kib};

struct State {
    wasi: WasiP1Ctx,
    limits: StoreLimits,
    hard_deadline: Option<Instant>,
    answer: Vec<u8>,
    log: Vec<String>,
}

fn memory(caller: &mut Caller<'_, State>) -> Memory {
    match caller.get_export("memory") {
        Some(Extern::Memory(memory)) => memory,
        _ => panic!("the provider exports its memory"),
    }
}

fn read(caller: &mut Caller<'_, State>, pointer: i32, length: i32) -> String {
    let memory = memory(caller);
    let mut bytes = vec![0u8; length as usize];
    memory.read(&caller, pointer as usize, &mut bytes).expect("in bounds");
    String::from_utf8_lossy(&bytes).into_owned()
}

fn linker(engine: &Engine) -> Linker<State> {
    let mut linker = Linker::<State>::new(engine);
    wasmtime_wasi::p1::add_to_linker_async(&mut linker, |state| &mut state.wasi).expect("WASI");
    linker
        .func_wrap_async(
            "webcyclone",
            "call",
            |mut caller: Caller<'_, State>, (name, name_length, argument, argument_length): (i32, i32, i32, i32)| {
                Box::new(async move {
                    let name = read(&mut caller, name, name_length);
                    let argument = read(&mut caller, argument, argument_length);
                    let answer = match name.as_str() {
                        "answer" => Ok(format!("{argument}-answer")),
                        "slowRead" => {
                            common::sleep(Duration::from_millis(100)).await;
                            Ok(format!("the text of {argument}"))
                        }
                        _ => Err(format!("no service {name}")),
                    };
                    let (length, bytes) = match answer {
                        Ok(text) => (text.len() as i32, text.into_bytes()),
                        Err(text) => (-(text.len() as i32), text.into_bytes()),
                    };
                    caller.data_mut().answer = bytes;
                    length
                })
            },
        )
        .expect("call");
    linker
        .func_wrap("webcyclone", "answer", |mut caller: Caller<'_, State>, destination: i32| {
            let memory = memory(&mut caller);
            let answer = std::mem::take(&mut caller.data_mut().answer);
            memory.write(&mut caller, destination as usize, &answer).expect("in bounds");
        })
        .expect("answer");
    linker
        .func_wrap("webcyclone", "log", |mut caller: Caller<'_, State>, pointer: i32, length: i32| {
            let message = read(&mut caller, pointer, length);
            caller.data_mut().log.push(message);
        })
        .expect("log");
    linker
}

fn build_tool() -> PathBuf {
    common::root().join("d3/build/target/release/webcyclone-stage4-engine-d3-build")
}

/// The small module of a plugin: `javy-codegen`, dynamic linking. On every edit of the source.
fn generate(version: &str) -> (Vec<u8>, Duration) {
    let directory = common::scratch().join(format!("d3-{version}"));
    std::fs::create_dir_all(&directory).expect("a directory");
    let source = std::fs::read_to_string(common::root().join("plugins/d3/main.js")).expect("the sample");
    let entry = directory.join("main.js");
    std::fs::write(&entry, source.replace("const VERSION = \"v1\"", &format!("const VERSION = \"{version}\"")))
        .expect("written");
    let out = directory.join("plugin.wasm");
    let start = Instant::now();
    let status = Command::new(build_tool())
        .args([
            "module",
            common::root().join("build/d3-provider.wasm").to_str().expect("utf-8"),
            entry.to_str().expect("utf-8"),
            common::root().join("plugins/d3/d3.wit").to_str().expect("utf-8"),
            "plugin",
            out.to_str().expect("utf-8"),
        ])
        .output()
        .expect("the generator of D3 runs");
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    (std::fs::read(&out).expect("generated"), start.elapsed())
}

struct Plugin {
    store: Store<State>,
    provider: Instance,
    /// The small module: every export copies the bytecode and drops its data segment, so an instance of it
    /// serves one call. Javy is made for "an instance per run".
    module: Module,
}

async fn instantiate(engine: &Engine, linker: &Linker<State>, provider: &Module, module: &Module) -> Plugin {
    let state = State {
        wasi: WasiCtxBuilder::new().build_p1(),
        limits: StoreLimitsBuilder::new().memory_size(256 << 20).build(),
        hard_deadline: None,
        answer: Vec::new(),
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
    let provider_instance = linker.instantiate_async(&mut store, provider).await.expect("the provider");
    // The imports of the plugin module, in its order: cabi_realloc, invoke, memory.
    let mut plugin = Plugin { store, provider: provider_instance, module: module.clone() };
    let instance = plugin.module_instance().await;
    let start = instance.get_typed_func::<(), ()>(&mut plugin.store, "_start").expect("_start");
    start.call_async(&mut plugin.store, ()).await.expect("the plugin evaluates");
    plugin
}

impl Plugin {
    async fn module_instance(&mut self) -> Instance {
        let imports: Vec<Extern> = self
            .module
            .imports()
            .map(|import| self.provider.get_export(&mut self.store, import.name()).expect("the provider has it"))
            .collect();
        Instance::new_async(&mut self.store, &self.module, &imports).await.expect("the plugin")
    }

    async fn run(&mut self, command: &str, limit: Duration) -> String {
        let input = format!("{{\"command\":{command:?},\"args\":[]}}");
        let buffer = self.provider.get_typed_func::<u32, u32>(&mut self.store, "webcyclone-input").expect("input");
        let pointer = buffer.call_async(&mut self.store, input.len() as u32).await.expect("a buffer");
        let memory = self.provider.get_memory(&mut self.store, "memory").expect("memory");
        memory.write(&mut self.store, pointer as usize, input.as_bytes()).expect("written");
        self.store.data_mut().hard_deadline = Some(Instant::now() + limit);
        let instance = self.module_instance().await;
        let run = instance.get_typed_func::<(), ()>(&mut self.store, "run").expect("run");
        let result = run.call_async(&mut self.store, ()).await;
        self.store.data_mut().hard_deadline = None;
        if let Err(error) = result {
            return format!("trap {}", crate::d1::trap_text(&error));
        }
        let output = self.provider.get_typed_func::<(), u32>(&mut self.store, "webcyclone-output").expect("output");
        let length =
            self.provider.get_typed_func::<(), u32>(&mut self.store, "webcyclone-output-length").expect("length");
        let pointer = output.call_async(&mut self.store, ()).await.expect("output");
        let length = length.call_async(&mut self.store, ()).await.expect("length");
        let mut bytes = vec![0u8; length as usize];
        memory.read(&self.store, pointer as usize, &mut bytes).expect("in bounds");
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if text.len() > 300 { format!("{}… ({} bytes)", &text[..300], text.len()) } else { text }
    }
}

pub fn run() {
    let options = Options { cache: true, fuel: false, epochs: true, wasm_stack: 2 << 20 };
    let provider_bytes = std::fs::read(common::root().join("build/d3-provider.wasm")).expect("built");
    println!("provider (initialized by Wizer): {} bytes", provider_bytes.len());
    let mut cold = Samples::default();
    for _ in 0..3 {
        let engine = common::engine(Options { cache: false, ..options });
        cold.time(|| Module::new(&engine, &provider_bytes).expect("compiles"));
    }
    println!("{}", cold.line("Module::new of the provider, no cache"));
    let engine = common::engine(options);
    let start = Instant::now();
    let provider = Module::new(&engine, &provider_bytes).expect("compiles");
    println!("Module::new of the provider, cache: {}", ms(start.elapsed()));
    let (plugin_bytes, generated) = generate("v1");
    println!("plugin module: {} bytes, generated by javy-codegen in {}", plugin_bytes.len(), ms(generated));
    let start = Instant::now();
    let module = Module::new(&engine, &plugin_bytes).expect("compiles");
    println!("Module::new of the plugin module: {}", ms(start.elapsed()));
    let linker = linker(&engine);
    let _ticker = Ticker::start(&engine, Duration::from_millis(1));

    let mut activation = Samples::default();
    for _ in 0..100 {
        activation.time(|| drop(block_on(instantiate(&engine, &linker, &provider, &module))));
    }
    println!("{}", activation.line("ACTIVATION (provider instance + plugin instance + _start)"));

    block_on(async {
        let mut plugin = instantiate(&engine, &linker, &provider, &module).await;
        plugin.store.data_mut().limits = StoreLimitsBuilder::new().memory_size(256 << 20).instances(100_000).build();
        let pages = plugin.provider.get_memory(&mut plugin.store, "memory").expect("memory").size(&plugin.store);
        println!("memory of the provider after activation: {pages} pages of 64 KiB");
        for command in ["hello", "count", "count", "version", "log", "throw", "recurse-catch"] {
            let start = Instant::now();
            let answer = plugin.run(command, Duration::from_secs(5)).await;
            println!("{command}: {answer} after {}", ms(start.elapsed()));
        }
        println!("log: {:?}", plugin.store.data().log);
        // After a trap a core instance is not locked like a component one: it goes on with broken state.
        let mut plugin = instantiate(&engine, &linker, &provider, &module).await;
        plugin.store.data_mut().limits = StoreLimitsBuilder::new().memory_size(256 << 20).instances(100_000).build();
        let mut noop = Samples::default();
        let memory = plugin.provider.get_memory(&mut plugin.store, "memory").expect("memory");
        let before = memory.size(&plugin.store);
        for _ in 0..4_000 {
            let start = Instant::now();
            let _ = plugin.run("noop", Duration::from_secs(5)).await;
            noop.add(start.elapsed());
        }
        println!(
            "memory of the provider after 4000 more calls: {} pages (was {before}); every call leaves an instance in the store",
            memory.size(&plugin.store)
        );
        println!("{}", noop.line("run(noop) with the protocol (the module is evaluated on every call)"));
        let mut bare_samples = Samples::default();
        for _ in 0..4_000 {
            let start = Instant::now();
            let instance = plugin.module_instance().await;
            let bare = instance.get_typed_func::<(), ()>(&mut plugin.store, "noop").expect("noop");
            bare.call_async(&mut plugin.store, ()).await.expect("noop");
            bare_samples.add(start.elapsed());
        }
        println!("{}", bare_samples.line("export noop() without the protocol"));
        let start = Instant::now();
        println!("loop, 50 ms: {} after {}", plugin.run("loop", Duration::from_millis(50)).await, ms(start.elapsed()));
        println!("  next call: {}", plugin.run("count", Duration::from_secs(5)).await);
        let mut plugin = instantiate(&engine, &linker, &provider, &module).await;
        plugin.store.data_mut().limits = StoreLimitsBuilder::new().memory_size(64 << 20).build();
        println!("alloc-catch, 64 MiB: {}", plugin.run("alloc-catch", Duration::from_secs(5)).await);
        println!("  next call: {}", plugin.run("count", Duration::from_secs(5)).await);
    });

    block_on(async { drop(instantiate(&engine, &linker, &provider, &module).await) });
    let base = rss_kib();
    let mut plugins = Vec::new();
    for target in [1usize, 10, 50] {
        while plugins.len() < target {
            let mut plugin = block_on(instantiate(&engine, &linker, &provider, &module));
            let _ = block_on(plugin.run("count", Duration::from_secs(5)));
            plugins.push(plugin);
        }
        let now = rss_kib();
        println!("{target} plugins: RSS +{} KiB, {:.0} KiB each", now - base, (now - base) as f64 / target as f64);
    }
    drop(plugins);

    let mut reload = Samples::default();
    for round in 0..5 {
        let start = Instant::now();
        let version = format!("r{round}");
        let (bytes, _) = generate(&version);
        let module = Module::new(&engine, &bytes).expect("compiles");
        let answer = block_on(async {
            let mut plugin = instantiate(&engine, &linker, &provider, &module).await;
            plugin.run("version", Duration::from_secs(5)).await
        });
        reload.add(start.elapsed());
        assert!(answer.contains(&version), "{answer}");
    }
    println!("{}", reload.line("hot reload: new text → javy-codegen → compile → run(version)"));
}
