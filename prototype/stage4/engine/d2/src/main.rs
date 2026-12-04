//! `d2 <wit dir> <world> <entry.js> <out.wasm> [sync|async] [stub-wasi]`: one plugin, one component.

use std::{path::Path, time::Instant};

use componentize_qjs::{ComponentizeOpts, Runtime, componentize};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [wit, world, entry, out, rest @ ..] = args.as_slice() else {
        panic!("d2 <wit dir> <world> <entry.js> <out.wasm> [sync|async] [stub-wasi]");
    };
    let sync = rest.iter().any(|arg| arg == "sync");
    let stub_wasi = rest.iter().any(|arg| arg == "stub-wasi");
    let source = std::fs::read_to_string(entry).expect("the entry file");
    let entry = Path::new(entry);
    let start = Instant::now();
    let component = componentize(&ComponentizeOpts {
        wit_path: Path::new(wit),
        js_source: &source,
        js_path: Some(entry),
        module_root: entry.parent(),
        world_name: Some(world),
        stub_wasi,
        disable_gc: false,
        runtime: Runtime::builtin(sync, false),
    })
    .await;
    let component = match component {
        Ok(component) => component,
        Err(error) => {
            eprintln!("componentize failed: {error:?}");
            std::process::exit(1);
        }
    };
    std::fs::write(out, &component).expect("written");
    println!("{out}: {} bytes in {:.1} ms", component.len(), start.elapsed().as_secs_f64() * 1000.0);
}
