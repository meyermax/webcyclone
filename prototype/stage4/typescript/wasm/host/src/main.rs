//! Variant T3: the converter of T1 inside WASM (`../guest`, wasm32-wasip1) under wasmtime 51.
//!
//! `host <module.wasm> <runs> <mode> <file.ts>...`: compiles the module once (and once more from the
//! serialized form, as a cache would), then converts each file `runs` times, each time in a new instance
//! with its own memory: a new instance per conversion is what a sandbox gives for every edit.

use std::time::{Duration, Instant};

use wasmtime::{Config, Engine, Linker, Module, Store};
use wasmtime_wasi::{
    WasiCtxBuilder,
    p1::{self, WasiP1Ctx},
    p2::pipe::{MemoryInputPipe, MemoryOutputPipe},
};

fn main() -> wasmtime::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let wasm = std::fs::read(&args[0])?;
    let runs: usize = args[1].parse()?;
    let mode = args[2].clone();

    let engine = Engine::new(&Config::new())?;
    let start = Instant::now();
    let module = Module::new(&engine, &wasm)?;
    let compiled = start.elapsed();
    let serialized = module.serialize()?;
    let start = Instant::now();
    // SAFETY: the bytes were made by `serialize` of this engine a moment ago (what a cache on disk
    // written by the application itself would hold).
    #[allow(unsafe_code)]
    let module = unsafe { Module::deserialize(&engine, &serialized)? };
    let deserialized = start.elapsed();
    println!(
        "module {} bytes: compile {:.0} ms, compiled form {} bytes, load of the compiled form {:.1} ms",
        wasm.len(),
        compiled.as_secs_f64() * 1e3,
        serialized.len(),
        deserialized.as_secs_f64() * 1e3
    );

    let mut linker: Linker<WasiP1Ctx> = Linker::new(&engine);
    p1::add_to_linker_sync(&mut linker, |t| t)?;
    let pre = linker.instantiate_pre(&module)?;

    let convert = |source: &str| -> wasmtime::Result<(Duration, Duration, String, i32, usize)> {
        let start = Instant::now();
        let stdout = MemoryOutputPipe::new(64 << 20);
        let wasi = WasiCtxBuilder::new()
            .stdin(MemoryInputPipe::new(source.to_owned()))
            .stdout(stdout.clone())
            .args(&["guest", mode.as_str()])
            .build_p1();
        let mut store = Store::new(&engine, wasi);
        let instance = pre.instantiate(&mut store)?;
        let instantiated = start.elapsed();
        let run = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
        let code = match run.call(&mut store, ()) {
            Ok(()) => 0,
            Err(error) => match error.downcast_ref::<wasmtime_wasi::I32Exit>() {
                Some(exit) => exit.0,
                None => return Err(error),
            },
        };
        let total = start.elapsed();
        let memory = instance
            .get_memory(&mut store, "memory")
            .map_or(0, |memory| memory.data_size(&store));
        drop(store);
        let out = String::from_utf8_lossy(&stdout.contents()).into_owned();
        Ok((instantiated, total, out, code, memory))
    };

    println!("file\tlines\tinstantiate_median_us\tmedian_us\tmax_us\tout_bytes\texit\tlinear_memory_after_kib");
    for file in &args[3..] {
        let source = std::fs::read_to_string(file)?;
        let (_, _, out, code, memory) = convert(&source)?;
        let mut totals = Vec::new();
        let mut instantiations = Vec::new();
        for _ in 0..runs {
            let (instantiated, total, _, _, _) = convert(&source)?;
            totals.push(total);
            instantiations.push(instantiated);
        }
        totals.sort();
        instantiations.sort();
        println!(
            "{}\t{}\t{:.0}\t{:.0}\t{:.0}\t{}\t{code}\t{}",
            std::path::Path::new(file).file_name().unwrap().to_string_lossy(),
            source.lines().count(),
            instantiations[runs / 2].as_secs_f64() * 1e6,
            totals[runs / 2].as_secs_f64() * 1e6,
            totals[runs - 1].as_secs_f64() * 1e6,
            out.len(),
            memory / 1024,
        );
    }
    Ok(())
}
