//! The plugin `search` on the project of 100 thousand files (NAV-6, decision 2 of the plan of stage 2): how
//! long the list takes to build, how soon the first results by name come once it is built, how much memory
//! it takes. On the real disk and on real threads, through the registry, the calls and the services:
//!
//! `cargo test --release -p webcyclone-app --test builtin -- --ignored --nocapture search_scale`
//!
//! The project is made by the generator of the benchmark (`crates/app/benchmark/src/large_project.rs`) in
//! a temporary directory and removed after the test.

use std::{
    io::ErrorKind,
    path::PathBuf,
    process::Command,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use gpui_kit::{BackgroundExecutor, ThreadedDispatcher};
use webcyclone_core::{
    Calls, CoreServices, LocalProject, NotConnected, Registry, Runtime as _, SearchResults,
    SearchUpdate, TrustLevel,
    api::{
        BoxFuture, Host,
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText, Documents},
        errors::ApiError,
        search::{SearchKind, SearchOptions, SearchTarget},
        settings::Settings,
        tool_windows::ToolWindows,
        values::Value,
    },
};

use self::large_project::{Contents, FILES, QUERIES};
use crate::gpui_runtime::GpuiRuntime;

#[path = "../../benchmark/src/large_project.rs"]
#[allow(dead_code)]
mod large_project;

/// The target of the plan: from the key to the first results.
const TARGET: Duration = Duration::from_millis(100);

/// Searches of each query.
const RUNS: usize = 20;

/// The texts of the files from the disk, in place of the service of step 3.
struct DiskDocuments(PathBuf);

impl Documents for DiskDocuments {
    fn open_documents(&self) -> Vec<Document> {
        Vec::new()
    }

    fn active(&self) -> Option<ActiveEditor> {
        None
    }

    fn text(&self, _: String) -> Option<DocumentText> {
        None
    }

    fn read(&self, path: String) -> BoxFuture<'_, Result<String, ApiError>> {
        let file = self.0.join(&path);
        Box::pin(async move {
            std::fs::read_to_string(file).map_err(|error| ApiError {
                code: match error.kind() {
                    ErrorKind::NotFound => "documents.not-found".into(),
                    _ => "documents.unreadable".into(),
                },
                place: path,
                message: error.to_string(),
                expected: String::new(),
                fix: String::new(),
            })
        })
    }

    fn apply(&self, _: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        unreachable!()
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
}

/// The core with the plugin and a project on the disk; the dispatcher has threads and a real clock, as the
/// one of the application.
struct Measured {
    runtime: Arc<GpuiRuntime>,
    search: SearchResults,
    registry: Registry,
}

impl Measured {
    fn new(root: &std::path::Path) -> Self {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let runtime = Arc::new(GpuiRuntime(BackgroundExecutor::new(dispatcher)));
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        let project = LocalProject::new(root, runtime.clone()).unwrap();
        let shared: Arc<dyn webcyclone_core::Runtime> = runtime.clone();
        let services = CoreServices::new(&calls, &shared, project.paths().clone());
        let host = Host {
            search: Arc::new(services.search.clone()),
            background: Arc::new(services.background.clone()),
            documents: Arc::new(DiskDocuments(root.to_owned())),
            ..NotConnected::host(
                Arc::new(calls.clone()),
                Arc::new(Nothing),
                Arc::new(Nothing),
                Arc::new(project),
            )
        };
        let plugin = webcyclone_builtin_search::plugin(host);
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        Self {
            runtime,
            search: services.search,
            registry,
        }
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
    println!(
        "project: {} files in {} directories, written in {}",
        written.files,
        written.directories,
        milliseconds(started.elapsed())
    );
    let before = footprint();
    let measured = Measured::new(&root);
    // A search for what no file has ends when the list is complete.
    let (_, built, nothing) = measured.search(SearchKind::Files, "\u{1}", 10);
    assert!(nothing.is_empty());
    println!("list built: {} (no limit)", milliseconds(built));
    let after = footprint();
    println!(
        "memory of the process: {before:.0} MiB before, {after:.0} MiB after, the plugin {:.0} MiB",
        after - before
    );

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
    let stats = measured.registry.stats("search").unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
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
