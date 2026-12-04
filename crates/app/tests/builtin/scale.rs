//! Risk 1 of the plan of stage 1: the declarative tree on a big project. A measurement on the real
//! disk and on real threads, through the registry, the calls and the service `project`:
//!
//! `cargo test --release -p webcyclone-app --test builtin -- --ignored --nocapture scale`
//!
//! The projects are made in a temporary directory. `WEBCYCLONE_SCALE_DIR` names a directory to make
//! them in, or to take them from if they are there: after it was mounted again nothing of it is in the
//! cache of the system.

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    task::{Context, Waker},
    time::{Duration, Instant},
};

use gpui_kit::{BackgroundExecutor, ThreadedDispatcher};
use webcyclone_core::{
    Calls, Limits, LocalProject, NotConnected, Registry, Runtime as _, TrustLevel,
    api::{
        BoxFuture,
        errors::ApiError,
        project::Project as _,
        settings::Settings,
        texts::Label,
        tool_windows::{ToolWindows, TreeNode},
        values::Value,
    },
};

use crate::{gpui_runtime::GpuiRuntime, support::HeldTasks};

const FILES: usize = 100_000;

/// Files in one directory.
const FLAT: [usize; 2] = [10_000, FILES];

/// What a user does not notice.
const UNNOTICED: Duration = Duration::from_millis(100);

/// 50 packages with 2 directories of 20 directories of 50 files: 4 levels, 2151 directories.
fn make_project(root: &Path) {
    for package in 0..50 {
        for part in ["src", "tests"] {
            for feature in 0..20 {
                let directory =
                    format!("packages/package-{package:02}/{part}/feature-{feature:02}");
                let directory = root.join(directory);
                fs::create_dir_all(&directory).unwrap();
                for file in 0..50 {
                    let name = format!("component-{file:02}.tsx");
                    fs::write(directory.join(name), "").unwrap();
                }
            }
        }
    }
}

/// A directory for each of [`FLAT`], named after it.
fn make_flat_directories(root: &Path) {
    for files in FLAT {
        let directory = root.join(files.to_string());
        fs::create_dir_all(&directory).unwrap();
        for file in 0..files {
            let name = format!("component-{file:06}.tsx");
            fs::write(directory.join(name), "").unwrap();
        }
    }
}

struct Fixtures {
    project: PathBuf,
    flat: PathBuf,
    _temporary: Option<tempfile::TempDir>,
}

fn fixtures() -> Fixtures {
    let (root, temporary) = match env::var_os("WEBCYCLONE_SCALE_DIR") {
        Some(root) => (PathBuf::from(root), None),
        None => {
            let temporary = tempfile::tempdir().unwrap();
            (temporary.path().to_owned(), Some(temporary))
        }
    };
    let (project, flat) = (root.join("project"), root.join("flat"));
    for (root, make) in [
        (&project, make_project as fn(&Path)),
        (&flat, make_flat_directories),
    ] {
        if !root.exists() {
            make(root);
        }
    }
    Fixtures {
        project,
        flat,
        _temporary: temporary,
    }
}

/// The tree asks for nothing but the project.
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

struct Tree {
    calls: Calls,
    runtime: Arc<GpuiRuntime>,
    project: Arc<LocalProject>,
}

impl Tree {
    /// The dispatcher does what the one of the application does: threads and a real clock.
    fn new(root: &Path) -> Self {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let runtime = Arc::new(GpuiRuntime(BackgroundExecutor::new(dispatcher)));
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        let project = Arc::new(LocalProject::new(root, runtime.clone()).unwrap());
        let host = NotConnected::host(
            Arc::new(calls.clone()),
            Arc::new(Nothing),
            Arc::new(Nothing),
            project.clone(),
        );
        let plugin = webcyclone_builtin_project_tree::plugin(host);
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        Self {
            calls,
            runtime,
            project,
        }
    }

    fn wait<T: Send + 'static>(&self, future: BoxFuture<'static, T>) -> T {
        let (sender, receiver) = mpsc::channel();
        self.runtime.spawn(Box::pin(async move {
            sender.send(future.await).unwrap();
        }));
        receiver.recv().unwrap()
    }

    /// The answer of the plugin and the time from the request to the answer.
    fn children(&self, parent: &str) -> (Vec<TreeNode>, Duration) {
        let started = Instant::now();
        let parent = Some(parent).filter(|parent| !parent.is_empty());
        let call = self.calls.tree_children("project-tree.project", parent);
        let nodes = self.wait(Box::pin(call.unwrap())).unwrap();
        (nodes, started.elapsed())
    }

    /// Only the service, without the plugin.
    fn read(&self, path: &str) -> Duration {
        let started = Instant::now();
        let (project, path) = (self.project.clone(), path.to_owned());
        let read = async move { project.read_directory(path).await };
        self.wait(Box::pin(read)).unwrap();
        started.elapsed()
    }
}

fn milliseconds(time: Duration) -> String {
    format!("{:.2} ms", time.as_secs_f64() * 1000.)
}

/// The median.
fn report(what: &str, mut times: Vec<Duration>) -> Duration {
    let first = milliseconds(times[0]);
    times.sort();
    let at = |part: usize| times[(times.len() - 1) * part / 100];
    println!(
        "{what}: {} requests, first {first}, median {}, p95 {}, max {}",
        times.len(),
        milliseconds(at(50)),
        milliseconds(at(95)),
        milliseconds(at(100)),
    );
    at(50)
}

/// What the answer takes in memory: the list and the texts.
fn size(nodes: &[TreeNode]) -> usize {
    let texts = nodes.iter().map(|node| match &node.label {
        Label::Data(label) => node.id.capacity() + label.capacity(),
        Label::Message(_) => node.id.capacity(),
    });
    size_of_val(nodes) + texts.sum::<usize>()
}

#[test]
#[ignore = "a measurement: makes 200 thousand files"]
fn ar4_scale_of_the_project_tree() {
    let limit = Limits::default().command;
    let fixtures = fixtures();

    // What was not read since it was made or mounted is read here for the first time.
    let tree = Tree::new(&fixtures.project);
    let (root, root_time) = tree.children("");
    println!("project of {FILES} files");
    println!("root: {} nodes, {}", root.len(), milliseconds(root_time));
    assert!(root_time < UNNOTICED, "the root: {root_time:?}");
    let mut level = vec!["packages".to_owned()];
    let mut files = 0;
    while !level.is_empty() {
        let mut next = Vec::new();
        let mut times = Vec::new();
        let mut nodes_count = 0;
        for directory in &level {
            let (nodes, time) = tree.children(directory);
            times.push(time);
            nodes_count += nodes.len();
            files += nodes.iter().filter(|node| !node.expandable).count();
            let directories = nodes.into_iter().filter(|node| node.expandable);
            next.extend(directories.map(|node| node.id));
        }
        let nodes = nodes_count / level.len();
        let what = format!("directories of {nodes} nodes, such as {}", level[0]);
        let median = report(&what, times);
        assert!(median < UNNOTICED, "{what}: {median:?}");
        level = next;
    }
    assert_eq!(files, FILES);

    let tree = Tree::new(&fixtures.flat);
    let mut read = Duration::ZERO;
    for files in FLAT {
        println!("directory of {files} files");
        let directory = files.to_string();
        let (nodes, first) = tree.children(&directory);
        assert_eq!(nodes.len(), files);
        let bytes = size(&nodes);
        println!(
            "answer: {:.1} MB, {} bytes per node",
            bytes as f64 / 1e6,
            bytes / files
        );
        let repeated = (0..20).map(|_| tree.children(&directory).1);
        let times: Vec<_> = [first].into_iter().chain(repeated).collect();
        let longest = times.iter().max().copied().unwrap();
        report("answer of the plugin", times);
        let reads = (0..20).map(|_| tree.read(&directory)).collect();
        read = report("of this the reading", reads);
        assert!(longest < limit, "the longest answer: {longest:?}");
    }
    println!("limit of a request: {limit:?}, unnoticed: {UNNOTICED:?}");

    // A reading nobody waits for any more stops.
    let held = Arc::new(HeldTasks::default());
    let project = LocalProject::new(&fixtures.flat, held.clone()).unwrap();
    let mut abandoned = project.read_directory(FILES.to_string());
    let mut context = Context::from_waker(Waker::noop());
    assert!(abandoned.as_mut().poll(&mut context).is_pending());
    drop(abandoned);
    let task = held.0.lock().unwrap().pop().unwrap();
    let started = Instant::now();
    tree.wait(task);
    let stopped = started.elapsed();
    println!("abandoned reading: {}", milliseconds(stopped));
    assert!(stopped * 4 < read, "{stopped:?} of {read:?}");
}
