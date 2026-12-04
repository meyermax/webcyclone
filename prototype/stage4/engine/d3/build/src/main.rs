//! `d3-build init <provider.wasm> <out.wasm>`: what `javy init-plugin` does (Wizer over `initialize-runtime`).
//! `d3-build module <initialized provider.wasm> <entry.js> <wit> <world> <out.wasm>`: the small module of a
//! plugin, dynamically linked to the provider.

use std::{borrow::Cow, path::PathBuf, time::Instant};

use javy_codegen::{Generator, JS, LinkingKind, Plugin, WitOptions};
use wasmtime::{Engine, Linker, Store};
use wasmtime_wasi::WasiCtxBuilder;
use wasmtime_wizer::Wizer;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = Instant::now();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["init", provider, out] => {
            let bytes = std::fs::read(provider).expect("the provider");
            let engine = Engine::default();
            let mut store = Store::new(&engine, WasiCtxBuilder::new().build_p1());
            let wasm = Wizer::new()
                .init_func("initialize-runtime")
                .keep_init_func(true)
                .run(&mut store, &bytes, async |store, module| {
                    let mut linker = Linker::new(store.engine());
                    wasmtime_wasi::p1::add_to_linker_async(&mut linker, |context| context)?;
                    linker.define_unknown_imports_as_traps(module)?;
                    linker.instantiate_async(store, module).await
                })
                .await
                .expect("Wizer");
            std::fs::write(out, &wasm).expect("written");
            println!("{out}: {} bytes in {:.1} ms", wasm.len(), start.elapsed().as_secs_f64() * 1000.0);
        }
        ["module", provider, entry, wit, world, out] => {
            let plugin = Plugin::new(Cow::Owned(std::fs::read(provider).expect("the provider"))).expect("a plugin");
            let mut generator = Generator::new(plugin);
            generator
                .linking(LinkingKind::Dynamic)
                .wit_opts(WitOptions::from_tuple((Some(PathBuf::from(wit)), Some(world.to_string()))).expect("WIT"));
            let js = JS::from_file(std::path::Path::new(entry)).expect("the entry");
            let wasm = generator.generate(&js).await.expect("generated");
            std::fs::write(out, &wasm).expect("written");
            println!("{out}: {} bytes in {:.1} ms", wasm.len(), start.elapsed().as_secs_f64() * 1000.0);
        }
        _ => panic!("d3-build init <provider> <out> | module <provider> <entry.js> <wit> <world> <out>"),
    }
}
