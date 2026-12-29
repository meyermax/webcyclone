//! The life of third-party plugins on real folders with TypeScript (docs/decisions/0076): the folder of the global
//! plugins and the one of a project in temporary directories, the watchers of the system, the converter of
//! TypeScript and the engine. The services are the ones of the core for tests (`TestHost`); what a plugin does
//! is seen in its log of tool windows (`refresh <window>`).
//!
//! No test has a threshold of time: they check the order of what happened. A trace of the top level of a module
//! is how a test sees that code of a plugin ran.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use tempfile::TempDir;
use webcyclone_core::{
    Change, Operations, ProjectPaths, ProjectWatcher, Runtime, StatusItems,
    api::errors::ApiError,
    testing::{TestHost, ThreadRuntime, eventually, wait},
};
use webcyclone_plugin_host::{
    Limits, Settings,
    lifecycle::{
        GrantAsked, LoadDecision, Origin, PluginState, PluginStatus, ProcessPlugins,
        ProcessSettings, ProjectParts, ProjectPlugins,
    },
};

mod activation;
mod agent;
mod busy;
mod folders;
mod freeze;
mod limits;
mod permissions;
mod port;
mod progress;
mod reload;
mod sandbox;
mod shifty;
mod window;
mod withdrawn;

/// What the tests share: the compiled engine and converter are kept between them, each test is a process.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// A process with the folders of a user and a project, and the core of one project.
struct World {
    config: TempDir,
    project: TempDir,
    process: ProcessPlugins,
    test: TestHost,
    plugins: ProjectPlugins,
    /// The operations of the process; the registry of the project puts its own here (UI-10).
    operations: Operations,
    told: Arc<Mutex<Vec<ApiError>>>,
    /// What was taken back of what was told.
    withdrawn: Arc<Mutex<Vec<ApiError>>>,
    watcher: ProjectWatcher,
}

/// What a test writes into the folders of the global plugins and of the project before the project starts.
type Before = Box<dyn FnOnce(&Path, &Path)>;

struct Options {
    safe_mode: bool,
    decision: Arc<dyn LoadDecision>,
    /// The product's decision instead: what a person answers, in the data directory of the test
    /// (docs/decisions/0078).
    person: bool,
    limits: Limits,
    trusted: bool,
    /// Called with the folders before the project starts.
    before: Before,
    /// Whether the engine and the converter are made before the project starts, for the tests whose subject they
    /// are not (each test is a process).
    prepare: bool,
    /// How long the converter stays without a draft to convert; `None`: as in the product.
    converter_idle: Option<Duration>,
    /// The compiled engine and converter kept here instead of the cache the tests share: an empty directory is a
    /// process that compiles them anew.
    cache: Option<PathBuf>,
    /// The limits of the calls of the core; `None`: its own.
    core_limits: Option<webcyclone_core::Limits>,
    /// Whether the system tells about the files of the project; without it only the test does.
    watches_the_project: bool,
    /// The same of the folder of the global plugins.
    watches_the_folder: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            safe_mode: false,
            decision: Arc::new(GrantAsked),
            person: false,
            limits: Limits::default(),
            trusted: true,
            before: Box::new(|_, _| {}),
            prepare: true,
            converter_idle: None,
            cache: None,
            core_limits: None,
            watches_the_project: true,
            watches_the_folder: true,
        }
    }
}

impl World {
    fn new() -> Self {
        Self::with(Options::default())
    }

    fn with(options: Options) -> Self {
        let config = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        (options.before)(&config.path().join("plugins"), &plugins_of(project.path()));
        let settings = ProcessSettings {
            global: Some(config.path().join("plugins")),
            cache: Some(options.cache.clone().unwrap_or_else(cache)),
            safe_mode: options.safe_mode,
            watch_the_disk: options.watches_the_folder,
            host: Settings {
                cache: None,
                threads: 2,
                limits: options.limits,
            },
            data: Some(config.path().join("data")),
        };
        let process = match options.converter_idle {
            Some(idle) => ProcessPlugins::with_converter_idle(settings, idle),
            None => ProcessPlugins::new(settings),
        };
        if !options.safe_mode && options.prepare {
            // Compiled once for all the tests of a run, minutes when they all compile at once in a debug build:
            // the limit is the one of nextest.
            futures_lite::future::block_on(process.prepare())
                .expect("the engine and the converter start");
        }
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = match options.core_limits {
            Some(limits) => TestHost::at_with_limits(project.path(), runtime.clone(), limits),
            None => TestHost::at(project.path(), runtime.clone()),
        };
        test.trust.set(options.trusted);
        let operations = Operations::new(runtime.clone());
        test.registry
            .set_operations(operations.of_project(project.path()));
        let paths = Arc::new(ProjectPaths::new(project.path()).unwrap());
        let watcher = match options.watches_the_project {
            true => {
                let (watcher, started) =
                    ProjectWatcher::start(paths, test.calls.clone(), runtime.clone());
                wait(started.recv()).unwrap().unwrap();
                watcher
            }
            false => ProjectWatcher::without_system(paths, test.calls.clone(), runtime.clone()),
        };
        let told = Arc::<Mutex<Vec<ApiError>>>::default();
        let telling = told.clone();
        let withdrawn = Arc::<Mutex<Vec<ApiError>>>::default();
        let withdrawing = withdrawn.clone();
        let parts = ProjectParts {
            calls: test.calls.clone(),
            services: test.host(),
            runtime,
            root: project.path().to_owned(),
            trust: test.trust.clone(),
            changes: Some(watcher.subscribe()),
            decision: match options.person {
                true => Arc::new(process.answers().clone()),
                false => options.decision,
            },
            tell: Arc::new(move |errors| telling.lock().unwrap().extend(errors)),
            withdraw: Arc::new(move |errors| withdrawing.lock().unwrap().extend(errors)),
        };
        let plugins = ProjectPlugins::start(&process, parts);
        Self {
            config,
            project,
            process,
            test,
            plugins,
            operations,
            told,
            withdrawn,
            watcher,
        }
    }

    fn global(&self) -> PathBuf {
        self.config.path().join("plugins")
    }

    fn of_project(&self) -> PathBuf {
        plugins_of(self.project.path())
    }

    fn status(&self, id: &str, origin: Origin) -> Option<PluginStatus> {
        let mut statuses = self.plugins.statuses().into_iter();
        statuses.rfind(|status| status.id == id && status.origin == origin)
    }

    /// The content of the folder of a global plugin, which an answer of a person is for.
    fn code(&self, id: &str) -> String {
        let status = self.status(id, Origin::Global).unwrap();
        status.code.unwrap()
    }

    /// Waits until the plugin has this state.
    fn wait_for(
        &self,
        id: &str,
        origin: Origin,
        expected: impl Fn(&PluginState) -> bool,
    ) -> PluginStatus {
        eventually(|| {
            self.status(id, origin)
                .is_some_and(|status| expected(&status.state))
        });
        self.status(id, origin).unwrap()
    }

    fn registered(&self, id: &str) -> bool {
        self.test.registry.plugin(id).is_some()
    }

    fn run(&self, command: &str) -> Result<(), ApiError> {
        let call = self.test.calls.run_command(command, Vec::new())?;
        wait(call)
    }

    /// What the plugins did, and empties it.
    fn log(&self) -> Vec<String> {
        self.test.take_log()
    }

    fn told(&self) -> Vec<ApiError> {
        std::mem::take(&mut self.told.lock().unwrap())
    }

    /// What was told, when there are `count` of them, and empties it. The status of a plugin has a problem, and a call has its
    /// error, a moment before the person hears of it.
    fn hears(&self, count: usize) -> Vec<ApiError> {
        eventually(|| self.told.lock().unwrap().len() >= count);
        self.told()
    }

    fn hears_codes(&self, count: usize) -> Vec<String> {
        self.hears(count)
            .into_iter()
            .map(|error| error.code)
            .collect()
    }

    /// Waits until this error is told, and empties what was.
    fn hears_of(&self, code: &str) {
        eventually(|| {
            self.told
                .lock()
                .unwrap()
                .iter()
                .any(|told| told.code == code)
        });
        self.told();
    }

    /// What was taken back, as [`World::hears`].
    fn takes_back(&self, count: usize) -> Vec<ApiError> {
        eventually(|| self.withdrawn.lock().unwrap().len() >= count);
        self.withdrawn()
    }

    /// What was taken back of what was told, and empties it.
    fn withdrawn(&self) -> Vec<ApiError> {
        std::mem::take(&mut self.withdrawn.lock().unwrap())
    }

    fn told_codes(&self) -> Vec<String> {
        self.told().into_iter().map(|error| error.code).collect()
    }
}

fn plugins_of(project: &Path) -> PathBuf {
    project.join(".webcyclone").join("plugins")
}

/// The folder `<folder>/<id>` with `plugin.toml` (the manifest after its first lines), `strings/en.toml` and
/// `src/main.ts`. The plugin has the command `<id>.go` and the tool window `<id>.list`.
fn write_plugin(folder: &Path, id: &str, manifest: &str, main: &str) -> PathBuf {
    let plugin = folder.join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let toml = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{manifest}"
    );
    write(&plugin.join("plugin.toml"), &toml);
    write(
        &plugin.join("strings/en.toml"),
        "name = \"Test\"\ngo = \"Go\"\nlist = \"List\"\nidle = \"Idle\"\n",
    );
    write(&plugin.join("src/main.ts"), main);
    plugin
}

/// The command `<id>.go`.
fn command(id: &str) -> String {
    format!("[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n")
}

/// A plugin whose top level leaves a trace and whose command says `ran <marker>`; it has a list and listens to
/// the project too.
fn tracing(id: &str, marker: &str) -> String {
    format!(
        "import {{ toolWindows, type Plugin }} from \"webcyclone:plugin\";\n\
         toolWindows.refresh(\"top {id}\", undefined);\n\
         export default {{\n  commandHandler: {{\n    run(command: string): void {{\n      \
         toolWindows.refresh(`ran ${{command}} {marker}`, undefined);\n    }},\n  }},\n  \
         toolWindowHandler: {{ listItems: () => [] }},\n  projectHandler: {{ event(): void {{}} }},\n\
         }} satisfies Plugin;\n"
    )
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

/// PL-3: the items of the status bar that a sleeping plugin shows come from its manifest.
fn status_items(world: &World) -> Vec<String> {
    let items = StatusItems::new(world.test.registry.clone());
    // The store of the services is the one the plugins update; the initial texts need no update.
    items
        .items("en")
        .into_iter()
        .map(|item| item.text)
        .collect()
}

#[test]
fn pl15_the_product_loads_only_a_plugin_that_asks_for_nothing() {
    let world = World::with(Options {
        person: true,
        before: Box::new(|global, _| {
            write_plugin(
                global,
                "acme.free",
                &command("acme.free"),
                &tracing("acme.free", "1"),
            );
            let asks = format!("[permissions]\nsecrets = true\n{}", command("acme.asks"));
            write_plugin(global, "acme.asks", &asks, &tracing("acme.asks", "1"));
        }),
        ..Options::default()
    });
    world.wait_for("acme.free", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.wait_for("acme.asks", Origin::Global, |state| {
        *state == PluginState::WaitsForPermissions
    });
    assert!(world.registered("acme.free"));
    assert!(
        !world.registered("acme.asks"),
        "not in the registry until a person answers"
    );
    world.plugins.first_frame();
    let error = world.run("acme.asks.go").unwrap_err();
    assert_eq!(error.code, "commands.unknown", "{error}");
    world.run("acme.free.go").unwrap();
    assert_eq!(
        world.log(),
        ["refresh top acme.free", "refresh ran acme.free.go 1"]
    );
}
