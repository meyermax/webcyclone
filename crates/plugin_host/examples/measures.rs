//! The numbers of the host for the report of step 2 of stage 4 (docs/decisions/0071): run with
//! `cargo run --release -p webcyclone-plugin-host --example measures -- <scratch directory>`.
//!
//! The tests have no thresholds of time (they run in CI under load); this measures, on a quiet machine at best:
//! the first use of the engine without and with the cache of wasmtime, activation from source and from
//! bytecode, a reload (a new plugin with a new text), a call there and back, the interrupt of a loop.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use webcyclone_core::{
    api::tool_windows::ToolWindowEvent,
    testing::{TestHost, ThreadRuntime},
};
use webcyclone_plugin_host::{Code, Limits, PluginHost, RunningPlugin, Settings, SourceFile};

fn files(name: &str) -> Vec<SourceFile> {
    fn walk(root: &Path, directory: &Path, files: &mut Vec<SourceFile>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(directory)
            .expect("a directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, files);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("inside")
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push(SourceFile {
                    path: relative,
                    text: std::fs::read_to_string(&path).expect("text"),
                });
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/plugins")
        .join(name);
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    files
}

fn block_on<F: Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

struct Samples(Vec<Duration>);

impl Samples {
    fn line(&mut self, what: &str) -> String {
        self.0.sort();
        let ms = |duration: Duration| format!("{:.3} ms", duration.as_secs_f64() * 1000.0);
        format!(
            "{what}: median {}, worst {}, best {} ({} runs)",
            ms(self.0[self.0.len() / 2]),
            ms(self.0[self.0.len() - 1]),
            ms(self.0[0]),
            self.0.len()
        )
    }
}

fn time<R>(samples: &mut Samples, work: impl FnOnce() -> R) -> R {
    let began = Instant::now();
    let result = work();
    samples.0.push(began.elapsed());
    result
}

fn command(plugin: &RunningPlugin, name: &str) {
    let handler = plugin.handlers().command_handler.expect("a handler");
    block_on(handler.run(name.to_owned(), Vec::new())).expect("the command");
}

fn main() {
    let scratch = PathBuf::from(std::env::args().nth(1).expect("a scratch directory"));
    let cache = scratch.join("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let settings = |cache: &Path| Settings {
        cache: Some(cache.to_owned()),
        threads: 2,
        limits: Limits::default(),
    };

    for round in ["without the cache", "from the cache"] {
        let host = PluginHost::new(settings(&cache));
        let began = Instant::now();
        block_on(host.prepare()).expect("the engine");
        println!(
            "first use of the engine, {round}: {:.1} ms",
            began.elapsed().as_secs_f64() * 1000.0
        );
    }

    let host = PluginHost::new(settings(&cache));
    block_on(host.prepare()).expect("the engine");
    let source = Code::Source {
        files: files("limits"),
        main: "main.js".into(),
        links: Vec::new(),
    };
    let bytecode = block_on(host.compile(
        "acme.limits",
        test.host(),
        files("limits"),
        "main.js",
        Vec::new(),
    ))
    .expect("bytecode");

    for (what, code) in [
        ("from source", source.clone()),
        ("from bytecode", Code::Bytecode(bytecode)),
    ] {
        let mut activation = Samples(Vec::new());
        for _ in 0..100 {
            let plugin = host.plugin("acme.limits", code.clone(), test.host(), nobody());
            time(&mut activation, || {
                block_on(plugin.activate()).expect("activated")
            });
        }
        println!(
            "{}",
            activation.line(&format!(
                "activation {what} (a new instance, its modules run)"
            ))
        );
    }

    // A reload: the text of the plugin changes, a new plugin is made with it and answers.
    let mut reload = Samples(Vec::new());
    for number in 0..100 {
        let mut files = files("limits");
        files[0].text.push_str(&format!("\n// edit {number}\n"));
        let code = Code::Source {
            files,
            main: "main.js".into(),
            links: Vec::new(),
        };
        time(&mut reload, || {
            let plugin = host.plugin("acme.limits", code, test.host(), nobody());
            command(&plugin, "limits.count");
        });
    }
    println!("{}", reload.line("reload: new text to the first answer"));

    let plugin = host.plugin("acme.limits", source.clone(), test.host(), nobody());
    command(&plugin, "limits.count");
    let mut call = Samples(Vec::new());
    for _ in 0..1000 {
        time(&mut call, || command(&plugin, "limits.count"));
    }
    println!(
        "{}",
        call.line("a command there and back (console.log inside)")
    );

    let mut interrupt = Samples(Vec::new());
    for _ in 0..20 {
        let handler = plugin.handlers().tool_window_handler.expect("a handler");
        let result = time(&mut interrupt, || {
            block_on(handler.event(
                "limits.window".into(),
                ToolWindowEvent::Selected("x".into()),
            ))
        });
        assert_eq!(result.expect_err("stopped").code, "call.timeout");
    }
    println!(
        "{}",
        interrupt.line("an endless loop in an event, limit 50 ms: the call ends after")
    );
    println!(
        "instances of the plugin after the loops: {}",
        plugin.instances()
    );
}

/// The plugin of the measures uses no service that needs a permission.
fn nobody() -> webcyclone_plugin_host::permissions::Caller {
    webcyclone_plugin_host::permissions::Caller::nobody("acme.limits")
}
