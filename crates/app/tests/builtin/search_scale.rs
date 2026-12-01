//! The plugin `search` on the project of 100 thousand files (NAV-6, decision 2 of the plan of stage 2): how
//! long the list takes to build, how soon the first results by name come once it is built, how much memory
//! it takes. On the real disk and on real threads, through the registry, the calls and the services:
//!
//! `cargo test --release -p webcyclone-app --test builtin -- --ignored --nocapture search_scale`
//!
//! The project is made by the generator of the benchmark (`crates/app/benchmark/src/large_project.rs`) in
//! a temporary directory and removed after the test. The texts come from the service `documents` of the
//! application and the changes of files from its watcher on the events of the system (step 3).

use std::{
    path::Path,
    process::Command,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use gpui_kit::{BackgroundExecutor, ThreadedDispatcher};
use webcyclone_core::{
    Calls, CoreServices, LocalProject, NotConnected, ProjectWatcher, Registry, Runtime as _,
    SearchResults, SearchUpdate, TrustLevel,
    api::{
        BoxFuture, Host,
        errors::ApiError,
        search::{SearchKind, SearchOptions, SearchTarget},
        settings::Settings,
        tool_windows::ToolWindows,
        values::Value,
    },
};

use webcyclone_core::documents::{
    DiskChange, DocumentService, DocumentStore, EditorEdits, Editors,
};

use self::large_project::{Contents, FILES, QUERIES};
use crate::gpui_runtime::GpuiRuntime;

#[path = "../../benchmark/src/large_project.rs"]
#[allow(dead_code)]
mod large_project;

/// The target of the plan: from the key to the first results.
const TARGET: Duration = Duration::from_millis(100);

/// What the plugin may add to the memory of the process with the list of 100 thousand files, in MiB.
const MEMORY: f64 = 48.;

/// Searches of each query.
const RUNS: usize = 20;

/// Nothing is open: the service of documents reads the disk, as for a file that is not open.
struct NoEditors;

impl Editors for NoEditors {
    fn edit(
        &self,
        _: Vec<EditorEdits>,
        _: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("the search edits nothing")
    }

    fn save(&self, _: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("the search saves nothing")
    }
}

/// The plugin asks for nothing else.
struct Nothing;

impl Settings for Nothing {
    fn get(&self, _: String) -> Result<Value, ApiError> {
        unreachable!()
    }
}

impl ToolWindows for Nothing {
    fn refresh(&self, _: String, _: Option<String>) -> Result<(), ApiError> {
        unreachable!()
    }

    fn show(&self, _: String, _: bool) -> Result<(), ApiError> {
        unreachable!()
    }

    fn toggle(&self, _: String) -> Result<(), ApiError> {
        unreachable!()
    }

    fn select(&self, _: String, _: String) -> Result<(), ApiError> {
        unreachable!()
    }
}

/// The core with the plugin and a project on the disk; the dispatcher has threads and a real clock, as the
/// one of the application.
struct Measured {
    runtime: Arc<GpuiRuntime>,
    search: SearchResults,
    registry: Registry,
    /// The watcher of the project on the events of the system (step 3).
    _watcher: ProjectWatcher,
}

impl Measured {
    fn new(root: &Path) -> Self {
        let (measured, host) = Self::without_the_plugin(root);
        measured.register(host);
        measured
    }

    /// The core and its threads; the plugin comes with [`Measured::register`].
    fn without_the_plugin(root: &Path) -> (Self, Host) {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let runtime = Arc::new(GpuiRuntime(BackgroundExecutor::new(dispatcher)));
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        let project = LocalProject::new(root, runtime.clone()).unwrap();
        let shared: Arc<dyn webcyclone_core::Runtime> = runtime.clone();
        let paths = project.paths().clone();
        let services = CoreServices::new(&calls, &shared, paths.clone());
        // The service of the application, as step 3 made it.
        let documents = DocumentService::new(
            DocumentStore::new(),
            paths.clone(),
            calls.clone(),
            shared.clone(),
            Arc::new(NoEditors),
        );
        let (watcher, watching) = ProjectWatcher::start(paths, calls.clone(), shared.clone());
        let started = watching.recv_blocking().expect("the watcher answers");
        started.expect("the system watches the project");
        let host = Host {
            search: Arc::new(services.search.clone()),
            background: Arc::new(services.background.clone()),
            documents: Arc::new(documents),
            ..NotConnected::host(
                Arc::new(calls.clone()),
                Arc::new(Nothing),
                Arc::new(Nothing),
                Arc::new(project),
            )
        };
        let measured = Self {
            runtime,
            search: services.search,
            registry,
            _watcher: watcher,
        };
        (measured, host)
    }

    /// The list is built from now on.
    fn register(&self, host: Host) {
        let plugin = webcyclone_builtin_search::plugin(host);
        self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    /// The time to the first part of results, to the end, and how many results.
    fn search(
        &self,
        kind: SearchKind,
        query: &str,
        limit: u32,
    ) -> (Duration, Duration, Vec<String>) {
        let options = SearchOptions {
            directory: None,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        let (sender, receiver) = mpsc::channel();
        let started = Instant::now();
        let mut run = self.search.start(kind, query, limit, &options).unwrap();
        self.runtime.spawn(Box::pin(async move {
            let mut first = None;
            let mut found = Vec::new();
            while let Some(update) = run.next().await {
                match update {
                    SearchUpdate::Results { results, .. } => {
                        first.get_or_insert(started.elapsed());
                        found.extend(results.into_iter().map(|result| match result.target {
                            SearchTarget::File(path) => path,
                            SearchTarget::Location(location) => location.path,
                            SearchTarget::Command(command) => command.command,
                        }));
                    }
                    SearchUpdate::Ended { result, .. } => result.unwrap(),
                }
            }
            let _ = sender.send((first.unwrap_or_default(), started.elapsed(), found));
        }));
        receiver.recv().unwrap()
    }
}

impl Measured {
    /// How long it took until a search by name finds the file, or `None` after `limit`.
    fn until_found(&self, query: &str, path: &str, limit: Duration) -> Option<Duration> {
        let started = Instant::now();
        while started.elapsed() < limit {
            let (_, _, found) = self.search(SearchKind::Files, query, 10);
            if found.iter().any(|found| found == path) {
                return Some(started.elapsed());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    fn until_gone(&self, query: &str, path: &str, limit: Duration) -> Option<Duration> {
        let started = Instant::now();
        while started.elapsed() < limit {
            let (_, _, found) = self.search(SearchKind::Files, query, 10);
            if !found.iter().any(|found| found == path) {
                return Some(started.elapsed());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

/// How long the system and the watcher may take to tell about a change.
const WATCHER: Duration = Duration::from_secs(5);

/// NAV-6: the list follows the real watcher of the disk: a new file, a new `.gitignore`, a file that is
/// removed. A small project, with the core of the measurement.
#[test]
fn nav6_the_list_follows_the_real_watcher_of_the_disk() {
    let temporary = tempfile::tempdir().unwrap();
    // The real path: the system names the files by it.
    let root = temporary.path().canonicalize().unwrap();
    for path in ["src/main.ts", "src/components/MainMenu.tsx", "README.md"] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }
    let measured = Measured::new(&root);
    let menu = "src/components/MainMenu.tsx";
    assert!(
        measured.until_found("MainMenu", menu, WATCHER).is_some(),
        "the list"
    );

    std::fs::write(root.join("src/fresh-file.ts"), "").unwrap();
    let came = measured.until_found("freshfile", "src/fresh-file.ts", WATCHER);
    assert!(came.is_some(), "a new file is found");

    std::fs::write(root.join(".gitignore"), "src/components/\n").unwrap();
    assert!(
        measured.until_gone("MainMenu", menu, WATCHER).is_some(),
        "left out"
    );

    std::fs::remove_file(root.join("src/fresh-file.ts")).unwrap();
    let gone = measured.until_gone("freshfile", "src/fresh-file.ts", WATCHER);
    assert!(gone.is_some(), "a removed file is not found");
    let stats = measured.registry.stats("search").unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
}

/// The memory of this process: what the system says it takes, in MiB.
fn footprint() -> f64 {
    let output = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let kib: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap();
    kib / 1024.
}

fn milliseconds(time: Duration) -> String {
    format!("{:.1} ms", time.as_secs_f64() * 1000.)
}

/// The median, and what it says of the rest.
fn report(what: &str, mut times: Vec<Duration>) -> Duration {
    times.sort();
    let at = |part: usize| times[(times.len() - 1) * part / 100];
    println!(
        "{what}: {} runs, median {}, p95 {}, max {}",
        times.len(),
        milliseconds(at(50)),
        milliseconds(at(95)),
        milliseconds(at(100))
    );
    at(50)
}

#[test]
#[ignore = "a measurement: makes 100 thousand files"]
fn nav6_search_scale_of_100_thousand_files() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("project");
    let started = Instant::now();
    let written = large_project::write(&root, Contents::Empty).unwrap();
    // The real path: the system names the files by it.
    let root = root.canonicalize().unwrap();
    println!(
        "project: {} files in {} directories, written in {}",
        written.files,
        written.directories,
        milliseconds(started.elapsed())
    );
    // The core and its threads are there and have worked: what is added is the plugin and its list.
    let (measured, host) = Measured::without_the_plugin(&root);
    let (_, _, none) = measured.search(SearchKind::Files, "main", 10);
    assert!(none.is_empty(), "no source yet");
    let before = footprint();
    let started = Instant::now();
    measured.register(host);
    // A search for what no file has ends when the list is complete.
    let (_, _, nothing) = measured.search(SearchKind::Files, "\u{1}", 10);
    assert!(nothing.is_empty());
    println!("list built: {} (no limit)", milliseconds(started.elapsed()));
    let after = footprint();
    println!(
        "memory of the process: {before:.1} MiB before the plugin, {after:.1} MiB with the list, \
         {:.1} MiB more",
        after - before
    );
    // The list itself is about 14 MiB; a list that is copied whenever it grows takes 80 (step 8).
    assert!(after - before < MEMORY, "{:.1} MiB", after - before);

    // All the files are there, and what git leaves out is not.
    let (_, _, everything) = measured.search(SearchKind::Files, ".", 200_000);
    assert_eq!(everything.len(), FILES, "the list has every file");
    assert!(!everything.iter().any(|path| path.starts_with("dist/")));

    let mut medians = Vec::new();
    for (query, best) in QUERIES
        .iter()
        .copied()
        .chain([("e", ""), ("comp", ""), ("ust", "")])
    {
        let mut first_times = Vec::new();
        let mut end_times = Vec::new();
        for _ in 0..RUNS {
            let (first, end, found) = measured.search(SearchKind::Files, query, 100);
            assert!(!found.is_empty(), "{query}");
            if !best.is_empty() {
                assert_eq!(found[0], best, "{query}");
            }
            first_times.push(first);
            end_times.push(end);
        }
        let median = report(&format!("`{query}`: first results"), first_times);
        report(&format!("`{query}`: all of them"), end_times);
        medians.push((query, median));
    }
    // A file that comes while the application works, through the watcher on the events of the system.
    let fresh = "packages/app/src/fresh-file.ts";
    std::fs::write(root.join(fresh), "").unwrap();
    let came = measured.until_found("freshfile", fresh, WATCHER);
    let came = came.expect("the new file is found");
    println!(
        "a new file is found {} after it is written",
        milliseconds(came)
    );
    let stats = measured.registry.stats("search").unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
    println!("memory after the searches: {:.1} MiB", footprint());
    for (query, median) in medians {
        assert!(
            median <= TARGET,
            "`{query}`: {median:?}, the target is {TARGET:?}"
        );
    }
}

/// Find in Files over the same project with a line in every file: what reading 100 thousand texts through
/// the service costs. No target; a number for the report.
#[test]
#[ignore = "a measurement: makes 100 thousand files with text"]
fn nav7_search_scale_of_text_in_100_thousand_files() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("project");
    large_project::write(&root, Contents::Lines).unwrap();
    let root = root.canonicalize().unwrap();
    let measured = Measured::new(&root);
    let (_, built, _) = measured.search(SearchKind::Files, "\u{1}", 10);
    println!("list built: {}", milliseconds(built));
    for (query, limit) in [
        ("UserProfileCard", 1_000),
        ("export", 1_000),
        ("no such text", 1_000),
    ] {
        let (first, end, found) = measured.search(SearchKind::Text, query, limit);
        println!(
            "text `{query}`: {} lines, first part {}, all {}",
            found.len(),
            milliseconds(first),
            milliseconds(end)
        );
    }
}
