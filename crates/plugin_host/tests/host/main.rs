//! The host of plugins on plugins that are stubs: JavaScript in `tests/plugins`. The services are the ones of
//! the core for tests (`webcyclone_core::testing::TestHost`).
//!
//! No test here has a threshold of time: they run in CI under load. They check the order of what happened and
//! how it ended; the times are measured by `examples/measures.rs`.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_core::{
    api::{self, errors::ApiError},
    testing::{TestHost, ThreadRuntime},
};
use webcyclone_plugin_host::{Code, Limits, PluginHost, RunningPlugin, Settings, SourceFile};

mod calls;
mod checks;
mod limits;
mod registry;
mod sources;

/// The files of a plugin in `tests/plugins/<name>`, paths relative to it.
fn files(name: &str) -> Vec<SourceFile> {
    fn walk(root: &Path, directory: &Path, files: &mut Vec<SourceFile>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
            .map(|entry| entry.expect("an entry").path())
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
                let text = std::fs::read_to_string(&path).expect("a text file");
                files.push(SourceFile {
                    path: relative,
                    text,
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

fn source(name: &str) -> Code {
    Code::Source {
        files: files(name),
        main: "main.js".to_owned(),
        links: Vec::new(),
    }
}

/// The compiled engine module is kept between the tests of a run: each test is a process of its own.
fn settings(limits: Limits, threads: usize) -> Settings {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-engine-cache");
    Settings {
        cache: Some(cache),
        threads,
        limits,
    }
}

fn new_host() -> PluginHost {
    PluginHost::new(settings(Limits::default(), 2))
}

/// The core for tests and its services for plugins.
fn core() -> (TestHost, api::Host) {
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let services = test.host();
    (test, services)
}

fn block_on<F: Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

fn plugin(host: &PluginHost, id: &str, name: &str) -> (TestHost, RunningPlugin) {
    let (test, services) = core();
    let plugin = host.plugin(id, source(name), services);
    (test, plugin)
}

fn command(plugin: &RunningPlugin, command: &str) -> Result<(), ApiError> {
    let handlers = plugin.handlers();
    let handler = handlers
        .command_handler
        .expect("the host gives every handler");
    block_on(handler.run(command.to_owned(), Vec::new()))
}

fn text(plugin: &RunningPlugin, window: &str) -> Result<String, ApiError> {
    let handlers = plugin.handlers();
    let handler = handlers
        .tool_window_handler
        .expect("the host gives every handler");
    block_on(handler.text(window.to_owned()))
}

/// The lines of the log of a plugin, as `level: text`.
fn log(plugin: &RunningPlugin) -> Vec<String> {
    plugin
        .log()
        .iter()
        .map(|line| format!("{:?}: {}", line.level, line.text))
        .collect()
}
