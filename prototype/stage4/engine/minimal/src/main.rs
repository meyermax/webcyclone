//! The smallest host: compile the engine module (from the cache of wasmtime), make a plugin, call it.
//! `minimal <engine-sync.wasm> <plugin dir>`; prints the resident memory at each step.

#[cfg(feature = "host")]
mod host {
    use std::time::Instant;

    use wasmtime::{
        Cache, CacheConfig, Config, Engine, Store, UpdateDeadline,
        component::{Component, HasSelf, Linker, ResourceTable},
    };
    use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

    wasmtime::component::bindgen!({
        path: "../wit",
        world: "engine-sync",
        imports: { default: async | trappable },
        exports: { default: async },
    });

    use exports::webcyclone::probe::engine::{Limits, SourceFile};
    use webcyclone::probe::{engine_host, errors::ApiError, services};

    struct State {
        wasi: WasiCtx,
        table: ResourceTable,
    }

    impl WasiView for State {
        fn ctx(&mut self) -> WasiCtxView<'_> {
            WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
        }
    }

    impl engine_host::Host for State {
        async fn log(&mut self, _level: engine_host::Level, _message: String) -> wasmtime::Result<()> {
            Ok(())
        }
        async fn interrupted(&mut self) -> wasmtime::Result<bool> {
            Ok(false)
        }
    }

    impl services::Host for State {
        async fn answer(&mut self, question: String) -> wasmtime::Result<String> {
            Ok(question)
        }
        async fn slow_read(&mut self, path: String) -> wasmtime::Result<Result<String, ApiError>> {
            Ok(Ok(path))
        }
    }

    impl webcyclone::probe::errors::Host for State {}
    impl webcyclone::probe::values::Host for State {}
    impl webcyclone::probe::text::Host for State {}
    impl webcyclone::probe::documents::Host for State {}
    impl webcyclone::probe::commands::Host for State {}

    fn rss() -> String {
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .expect("ps");
        format!("{} KiB", String::from_utf8_lossy(&output.stdout).trim())
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [module, plugin, cache] = args.as_slice() else { panic!("minimal <engine.wasm> <plugin dir> <cache dir>") };
        println!("start: RSS {}", rss());
        let start = Instant::now();
        let mut config = Config::new();
        config.epoch_interruption(true);
        let mut cache_config = CacheConfig::new();
        cache_config.with_directory(cache);
        config.cache(Some(Cache::new(cache_config).expect("cache")));
        let engine = Engine::new(&config).expect("engine");
        let component = Component::from_file(&engine, module).expect("compiled");
        let mut linker = Linker::<State>::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker).expect("WASI");
        EngineSync::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state).expect("world");
        let pre = EngineSyncPre::new(linker.instantiate_pre(&component).expect("imports")).expect("exports");
        println!("engine ready (first use): {:.3} ms, RSS {}", start.elapsed().as_secs_f64() * 1000.0, rss());
        let files: Vec<SourceFile> = ["main.js", "lib/text.js"]
            .iter()
            .map(|path| SourceFile {
                path: path.to_string(),
                text: std::fs::read_to_string(std::path::Path::new(plugin).join(path)).expect("a file"),
            })
            .collect();
        let start = Instant::now();
        let answer = futures_lite::future::block_on(async {
            let mut store = Store::new(&engine, State { wasi: WasiCtx::builder().build(), table: ResourceTable::new() });
            store.epoch_deadline_callback(|_| Ok(UpdateDeadline::Continue(1)));
            store.set_epoch_deadline(1);
            let instance = pre.instantiate_async(&mut store).await.expect("instance");
            let engine_exports = instance.webcyclone_probe_engine();
            engine_exports
                .call_configure(&mut store, Limits { heap_bytes: 0, stack_bytes: 256 << 10, response_bytes: 1 << 20 })
                .await
                .expect("configure");
            engine_exports.call_load_source(&mut store, &files, "main.js").await.expect("load").expect("loaded");
            instance.webcyclone_probe_command_handler().call_run(&mut store, "hello", &[]).await.expect("run")
        });
        println!(
            "first plugin activated and called: {:.3} ms, RSS {}; answer {answer:?}",
            start.elapsed().as_secs_f64() * 1000.0,
            rss()
        );
    }
}

fn main() {
    #[cfg(feature = "host")]
    host::main();
    #[cfg(not(feature = "host"))]
    println!("no host");
}
