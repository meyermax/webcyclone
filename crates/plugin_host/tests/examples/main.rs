//! QA-2: the host of plugins on the examples of the SDK (docs/decisions/0082) — the folders of `plugins/examples`
//! and `plugin-sdk/template` as they are in the repository, copied into the folder of the global plugins of a
//! temporary configuration, with the watcher of the system, the converter of TypeScript and the engine. The
//! services are the ones of the core for tests (`TestHost`); the scenarios of the examples in the window are the
//! tests `examples` of the application (`crates/app/tests/application/examples.rs`).
//!
//! No test has a threshold of time: they check the order of what happened. The time from an edit to the new
//! behaviour is printed (`--no-capture`) and measured in a real window by `crates/app/examples/plugin_examples`.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tempfile::TempDir;
use webcyclone_core::{
    ProjectPaths, ProjectWatcher, Runtime,
    api::errors::ApiError,
    testing::{TestHost, ThreadRuntime, eventually, wait},
};
use webcyclone_plugin_host::{
    Limits, Settings,
    lifecycle::{
        GrantAsked, Origin, PluginState, PluginStatus, ProcessPlugins, ProcessSettings,
        ProjectParts, ProjectPlugins,
    },
};

mod folders;
mod headings;
mod lines;
mod port;
mod readmes;
mod reload;
mod threshold;
mod waking;

/// The id of the template of a new plugin (`plugin-sdk/template/plugin.toml`).
const TEMPLATE: &str = "author.my-plugin";
/// The examples, by their ids, which are the names of their folders.
const EXAMPLES: [&str; 4] = [
    "acme.hello",
    "acme.todo",
    "acme.no-console",
    "acme.headings",
];

/// The root of the repository.
fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2);
    root.expect("the crate is in crates/plugin_host").to_owned()
}

/// The folder of an example or, for [`TEMPLATE`], of the template, in the repository.
fn source_of(id: &str) -> PathBuf {
    match id {
        TEMPLATE => repository().join("plugin-sdk/template"),
        id => repository().join("plugins/examples").join(id),
    }
}

/// Copies a folder of the repository, as a user does who installs a plugin by copying its folder.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            write(&target, &std::fs::read_to_string(entry.path()).unwrap());
        }
    }
}

/// Writes a file whole; a program of data protection may refuse the first write into a new file once.
fn write(path: &Path, text: &str) {
    for attempt in 0..3 {
        match std::fs::write(path, text) {
            Ok(()) => return,
            Err(error) if attempt < 2 => {
                eprintln!("{}: {error}, again", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

/// What the tests share: the compiled engine and converter are kept between them, each test is a process.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// A process with the folder of the global plugins of a user, where the plugins `ids` are copied, and a project.
struct World {
    config: TempDir,
    /// The directory of the project, there as long as the world.
    _project: TempDir,
    _process: ProcessPlugins,
    test: TestHost,
    plugins: ProjectPlugins,
    told: Arc<Mutex<Vec<ApiError>>>,
    _watcher: ProjectWatcher,
}

impl World {
    /// The project has the files `files` on the disk and in the documents of the test.
    fn with(ids: &[&str], files: &[(&str, &str)]) -> Self {
        Self::with_opened(ids, files, &[])
    }

    /// The same, with the documents `opened` open before the first frame of the window: their events wake the
    /// plugins after it, and wait for them no longer than an event does.
    fn with_opened(ids: &[&str], files: &[(&str, &str)], opened: &[&str]) -> Self {
        let config = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let global = config.path().join("plugins");
        for id in ids {
            copy_folder(&source_of(id), &global.join(id));
        }
        for (path, text) in files {
            let file = project.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            write(&file, text);
        }
        let process = ProcessPlugins::new(ProcessSettings {
            global: Some(global),
            cache: Some(cache()),
            safe_mode: false,
            watch_the_disk: true,
            host: Settings {
                cache: None,
                threads: 2,
                limits: Limits::default(),
            },
            data: Some(config.path().join("data")),
        });
        // Compiled once for all the tests of a run, minutes when they all compile at once in a debug build.
        futures_lite::future::block_on(process.prepare())
            .expect("the engine and the converter start");
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(project.path(), runtime.clone());
        test.trust.set(true);
        for (path, text) in files {
            test.documents.add_file(path, text);
        }
        let paths = Arc::new(ProjectPaths::new(project.path()).unwrap());
        let (watcher, started) = ProjectWatcher::start(paths, test.calls.clone(), runtime.clone());
        wait(started.recv()).unwrap().unwrap();
        let told = Arc::<Mutex<Vec<ApiError>>>::default();
        let telling = told.clone();
        let parts = ProjectParts {
            calls: test.calls.clone(),
            services: test.host(),
            runtime,
            root: project.path().to_owned(),
            trust: test.trust.clone(),
            changes: Some(watcher.subscribe()),
            // The examples that ask for permissions get them: what a person answers is the subject of the tests
            // of the application.
            decision: Arc::new(GrantAsked),
            tell: Arc::new(move |errors| telling.lock().unwrap().extend(errors)),
            withdraw: Arc::new(|_| {}),
        };
        let plugins = ProjectPlugins::start(&process, parts);
        let world = Self {
            config,
            _project: project,
            _process: process,
            test,
            plugins,
            told,
            _watcher: watcher,
        };
        for id in ids {
            world.wait_until(id, "registered", |status| {
                status.state == PluginState::Registered
            });
        }
        for path in opened {
            world.test.documents.open(path);
        }
        if !opened.is_empty() {
            // Longer than an event waits for a plugin it wakes: the events of the documents are over before the
            // frame lets the plugins load.
            std::thread::sleep(Duration::from_millis(300));
        }
        world.plugins.first_frame();
        world
    }

    /// The folder of a plugin in the folder of the global plugins.
    fn folder(&self, id: &str) -> PathBuf {
        self.config.path().join("plugins").join(id)
    }

    fn status(&self, id: &str) -> Option<PluginStatus> {
        let mut statuses = self.plugins.statuses().into_iter();
        statuses.rfind(|status| status.id == id && status.origin == Origin::Global)
    }

    /// Waits until the status of the plugin is `what`; else fails with the last status and what was told.
    fn wait_until(
        &self,
        id: &str,
        what: &str,
        expected: impl Fn(&PluginStatus) -> bool,
    ) -> PluginStatus {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match self.status(id) {
                Some(status) if expected(&status) => return status,
                status if Instant::now() > deadline => {
                    panic!("{id} is not {what}: {status:#?}\ntold: {:?}", self.told())
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn run(&self, command: &str) -> Result<(), ApiError> {
        let call = self.test.calls.run_command(command, Vec::new())?;
        wait(call)
    }

    /// The texts of the notifications on the screen.
    fn notifications(&self) -> Vec<String> {
        let shown = self.test.services.notifications.shown("en").into_iter();
        shown.map(|shown| shown.text).collect()
    }

    /// The texts of the items of the status bar.
    fn status_items(&self) -> Vec<String> {
        let items = self.test.services.status_items.items("en").into_iter();
        items.map(|item| item.text).collect()
    }

    fn told(&self) -> Vec<ApiError> {
        std::mem::take(&mut self.told.lock().unwrap())
    }
}
