//! The price of the check of a call (docs/decisions/0078), a measure for the report, not a check of CI:
//!
//!   cargo test --release -p webcyclone-plugin-host --lib measure -- --ignored --nocapture
//!
//! For a file by its real path, a command and a setting: the service alone, as a built-in plugin calls it; the
//! check and the service, as the bridge of a third-party plugin calls them; and the whole call from JavaScript in
//! the engine, the check included.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use webcyclone_core::{
    TrustLevel,
    api::{
        Plugin,
        manifest::{FileScope, Permissions},
    },
    testing::{TestHost, ThreadRuntime, command, handlers, plugin, setting},
};

use super::{Caller, ProjectFiles};
use crate::{Code, Limits, PluginHost, Settings, SourceFile, generated::Checks as _};

const CALLS: usize = 2000;

fn block_on<F: Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

/// Median and 95th percentile of the times of `work`, in microseconds.
fn measure(mut work: impl FnMut()) -> (f64, f64) {
    for _ in 0..100 {
        work();
    }
    let mut times: Vec<Duration> = (0..CALLS)
        .map(|_| {
            let began = Instant::now();
            work();
            began.elapsed()
        })
        .collect();
    times.sort();
    let micros = |time: Duration| time.as_secs_f64() * 1e6;
    (micros(times[CALLS / 2]), micros(times[CALLS * 95 / 100]))
}

#[test]
#[ignore = "a measure for the report: run it with --release"]
fn measure_the_price_of_the_checks() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("src/deep/er/still")).unwrap();
    std::fs::write(root.join("src/deep/er/still/a.ts"), "let a;\n").unwrap();
    let test = TestHost::at(&root, Arc::new(ThreadRuntime));
    test.documents
        .add_file("src/deep/er/still/a.ts", "let a;\n");
    let mut measured: Plugin = plugin(
        "acme.measure",
        vec![
            command("acme.measure.go").into(),
            setting("acme.measure.mode", "split").into(),
        ],
    );
    measured.handlers = handlers(|_| async { Ok(()) });
    test.registry
        .register(measured, TrustLevel::ThirdParty)
        .unwrap();
    let mut granted = Permissions::default();
    granted.files.read.push(FileScope::Project);
    test.registry.set_granted("acme.measure", granted);
    let services = test.registry.host_of(&test.host(), "acme.measure");
    let files = Arc::new(ProjectFiles::new(&root, None).unwrap());
    let caller = Caller::new("acme.measure", test.registry.clone(), files);
    let path = "src/deep/er/still/a.ts";

    println!("the price of the check of a call, µs: median / p95 of {CALLS} calls");
    /// Median and p95 without the check, and with it.
    type Row<'a> = (&'a str, (f64, f64), (f64, f64));
    let rows: Vec<Row> = vec![
        (
            "documents.read, a file by its real path (depth 4)",
            measure(|| drop(block_on(services.documents.read(path.into())).unwrap())),
            measure(|| {
                block_on(caller.documents_read(path)).unwrap();
                drop(block_on(services.documents.read(path.into())).unwrap());
            }),
        ),
        (
            "commands.execute, a command of its own",
            measure(|| {
                services
                    .commands
                    .execute("acme.measure.go".into(), Vec::new())
                    .unwrap()
            }),
            measure(|| {
                caller.commands_execute("acme.measure.go", &[]).unwrap();
                services
                    .commands
                    .execute("acme.measure.go".into(), Vec::new())
                    .unwrap();
            }),
        ),
        (
            "settings.get, a setting of its own",
            measure(|| drop(services.settings.get("acme.measure.mode".into()).unwrap())),
            measure(|| {
                caller.settings_get("acme.measure.mode").unwrap();
                drop(services.settings.get("acme.measure.mode".into()).unwrap());
            }),
        ),
    ];
    for (what, without, with) in rows {
        println!(
            "{what}: without the check {:.2} / {:.2}, with it {:.2} / {:.2}",
            without.0, without.1, with.0, with.1
        );
    }

    // The whole call from JavaScript, the check included: 1000 calls in a loop of the plugin.
    let cache = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/plugin-engine-cache");
    let host = PluginHost::new(Settings {
        cache: Some(cache),
        threads: 2,
        limits: Limits::default(),
    });
    let main = "import { documents, commands, settings } from \"webcyclone:plugin\";\n\
                const calls = {\n  \
                read: () => documents.read(\"src/deep/er/still/a.ts\"),\n  \
                command: () => commands.execute(\"acme.measure.go\", []),\n  \
                setting: () => settings.get(\"acme.measure.mode\"),\n};\n\
                export default { toolWindowHandler: { async text(what) {\n  \
                const call = calls[what];\n  \
                for (let i = 0; i < 100; i++) await call();\n  \
                const began = Date.now();\n  \
                for (let i = 0; i < 1000; i++) await call();\n  \
                return String(Date.now() - began);\n} } };\n";
    let code = Code::Source {
        files: vec![SourceFile {
            path: "main.js".into(),
            text: main.into(),
        }],
        main: "main.js".into(),
        links: Vec::new(),
    };
    let running = host.plugin("acme.measure", code, services, caller);
    let windows = running.handlers().tool_window_handler.unwrap();
    for what in ["read", "command", "setting"] {
        let millis = block_on(windows.text(what.into())).unwrap();
        let micros = millis.parse::<f64>().unwrap();
        println!("from JavaScript, {what}: {micros:.1} µs a call (1000 calls, the check included)");
    }
}
