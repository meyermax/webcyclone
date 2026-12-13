//! Numbers of the report of step 5 of stage 6 (`docs/plans/stage-6/report-step-5.md`, section 7), printed by the tests
//! marked `ignore`: `cargo test -p webcyclone-plugin-host --test rust_guest measure -- --ignored --nocapture`. In the
//! build of the tests, not of the release.

use std::time::Instant;

use super::*;

/// The compilation of a module by wasmtime: the first instance without the cache of wasmtime, the next plugin with the
/// same bytes, and a host of its own that reads the compiled module from the cache on the disk.
#[test]
#[ignore = "a measure"]
fn measure_the_compilation_of_a_module() {
    let cache = tempfile::tempdir().expect("a directory");
    for (name, bytes) in [("acme_todo", TODO), ("faults", FAULTS)] {
        let made = |cache: Option<PathBuf>| {
            let host = PluginHost::new(Settings {
                cache,
                threads: 2,
                limits: Limits::default(),
            });
            block_on(host.prepare()).expect("the engine");
            host
        };
        let test = core();
        let host = made(None);
        let started = Instant::now();
        let first = running(&host, &test, "acme.one", module(bytes));
        let _ = block_on(first.activate());
        let cold = started.elapsed();
        let started = Instant::now();
        let second = running(&host, &test, "acme.two", module(bytes));
        let _ = block_on(second.activate());
        let kept = started.elapsed();
        let writer = made(Some(cache.path().join(name)));
        let _ = block_on(running(&writer, &test, "acme.one", module(bytes)).activate());
        let reader = made(Some(cache.path().join(name)));
        let started = Instant::now();
        let _ = block_on(running(&reader, &test, "acme.one", module(bytes)).activate());
        let from_disk = started.elapsed();
        println!(
            "{name}: {} bytes; first instance with the compilation {cold:?}, next plugin of the same bytes {kept:?}, \
             another host with the cache of wasmtime {from_disk:?}",
            bytes.len()
        );
    }
}
