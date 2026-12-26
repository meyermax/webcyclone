//! The one watcher of the directory of the project (ED-5, PL-6): what changed on the disk, whoever changed
//! it. Plugins hear it as `files-changed` and `rescan` (`project.wit`), the documents and the
//! `.editorconfig` files of the core through [`ProjectWatcher::subscribe`].
//!
//! The system tells a thread of its own; that thread only writes the path down. A task of the [`Runtime`]
//! takes what was written down after a short pause, so that a burst, such as `npm install` with tens of
//! thousands of files, becomes a few events, looks at the disk and tells the others. The main thread is
//! never told directly and never waits (AR-4).
//!
//! The system tells nothing of what happened before it watches, and it watches a moment after the project is opened:
//! what was read meanwhile is looked at again when the watching begins ([`ProjectChanges::begins`],
//! docs/decisions/0171).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime},
};

use async_channel::{Receiver, Sender};

use crate::{
    api::{
        errors::ApiError,
        project::{ChangeKind, FileChange, ProjectEvent},
    },
    call::Calls,
    documents::{FileId, disk},
    error::ErrorCode,
    lock,
    project_paths::ProjectPaths,
    runtime::Runtime,
    seen::Seen,
};

/// How long the watcher waits for more after the first change.
const PAUSE: Duration = Duration::from_millis(50);

/// What changed on the disk in one go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectChanges {
    pub files: Vec<ChangedFile>,
    /// Directories whose contents may have changed in a way nobody was told. Empty with `everything`.
    pub rescan: Vec<String>,
    /// Nothing that was told can be relied on.
    pub everything: bool,
    /// The system watches since this time, told once: a file read before it may have changed since it was read, and nobody
    /// was told. The plugins do not hear it: it says of no file that it changed.
    pub begins: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// As the documents name it: relative to the root.
    pub path: String,
    pub kind: ChangeKind,
    /// Of what is there now.
    pub id: Option<FileId>,
}

/// The changes since [`ProjectWatcher::subscribe`]. Dropping it ends the subscription.
pub struct WatchedChanges(Receiver<Arc<ProjectChanges>>);

impl WatchedChanges {
    /// The next ones; `None` when the watcher is gone.
    pub async fn next(&mut self) -> Option<Arc<ProjectChanges>> {
        self.0.recv().await.ok()
    }

    pub fn try_next(&mut self) -> Option<Arc<ProjectChanges>> {
        self.0.try_recv().ok()
    }
}

/// See the module. A clone is the same watcher; the watching ends when the last one is dropped.
#[derive(Clone)]
pub struct ProjectWatcher(Arc<Shared>);

struct Shared {
    paths: Arc<ProjectPaths>,
    calls: Calls,
    pending: Mutex<Pending>,
    /// Holds one signal at most.
    signal: Sender<()>,
    subscribers: Mutex<Vec<Sender<Arc<ProjectChanges>>>>,
    /// The watcher of the system, while it watches.
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// What the files the system told about were: the system tells about a file whose extended attribute
    /// changed too, and telling the others about it starts a round that never ends (`crate::seen`). `None` for
    /// the watcher without the system, which is told only what the others are to hear.
    seen: Option<Mutex<Seen>>,
}

#[derive(Default)]
struct Pending {
    /// Absolute paths, and whether the system said that it may be new.
    paths: BTreeMap<PathBuf, bool>,
    rescan: BTreeSet<PathBuf>,
    lost: bool,
    begins: Option<SystemTime>,
}

impl ProjectWatcher {
    /// Starts watching the root in the background. The answer is sent once, when the watching starts or
    /// cannot.
    pub fn start(
        paths: Arc<ProjectPaths>,
        calls: Calls,
        runtime: Arc<dyn Runtime>,
    ) -> (Self, Receiver<Result<(), ApiError>>) {
        let this = Self::new(paths, calls, runtime.clone(), Some(PAUSE));
        let (answer, answers) = async_channel::bounded(1);
        let shared = Arc::downgrade(&this.0);
        let asked = SystemTime::now();
        runtime.spawn(Box::pin(async move {
            let Some(shared) = shared.upgrade() else {
                return;
            };
            // Nobody may be waiting.
            let _ = answer.try_send(watch(&shared, asked));
        }));
        (this, answers)
    }

    /// One that hears only [`ProjectWatcher::saw`], at once: for tests, whose clock it does not need.
    pub fn without_system(
        paths: Arc<ProjectPaths>,
        calls: Calls,
        runtime: Arc<dyn Runtime>,
    ) -> Self {
        Self::new(paths, calls, runtime, None)
    }

    /// `pause`: how long it waits for more after the first change.
    fn new(
        paths: Arc<ProjectPaths>,
        calls: Calls,
        runtime: Arc<dyn Runtime>,
        pause: Option<Duration>,
    ) -> Self {
        let (signal, signals) = async_channel::bounded(1);
        let shared = Arc::new(Shared {
            paths,
            calls,
            pending: Mutex::default(),
            signal,
            subscribers: Mutex::default(),
            watcher: Mutex::default(),
            seen: pause.is_some().then(Mutex::default),
        });
        let weak = Arc::downgrade(&shared);
        let timer = runtime.clone();
        runtime.spawn(Box::pin(async move {
            while signals.recv().await.is_ok() {
                if let Some(pause) = pause {
                    timer.timer(pause).await;
                }
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                shared.tell();
            }
        }));
        Self(shared)
    }

    /// The changes from now on.
    pub fn subscribe(&self) -> WatchedChanges {
        let (sender, receiver) = async_channel::unbounded();
        let mut subscribers = lock(&self.0.subscribers);
        subscribers.retain(|subscriber| !subscriber.is_closed());
        subscribers.push(sender);
        WatchedChanges(receiver)
    }

    /// As if the system said that something happened to a file or a directory, by its absolute path.
    pub fn saw(&self, path: &Path, may_be_new: bool) {
        self.0.saw(path.to_owned(), may_be_new);
    }

    /// As if the system began to watch.
    pub fn begins(&self) {
        lock(&self.0.pending).begins = Some(SystemTime::now());
        let _ = self.0.signal.try_send(());
    }

    /// As if the system said that it lost some events.
    pub fn lost(&self) {
        lock(&self.0.pending).lost = true;
        let _ = self.0.signal.try_send(());
    }
}

/// Begins to watch; `asked`: since when what the others read may be old.
fn watch(shared: &Arc<Shared>, asked: SystemTime) -> Result<(), ApiError> {
    use notify::Watcher as _;

    // The system names the files by their real paths.
    shared.paths.find_real_root();
    let root = shared.paths.real_root().unwrap_or(shared.paths.root());
    let root = root.to_owned();
    if !root.is_dir() {
        return Ok(()); // nothing to watch; the application tells that there is no project
    }
    let weak = Arc::downgrade(shared);
    let watcher = notify::recommended_watcher(move |event| heard(&weak, event));
    let place = || format!("project {}", root.display());
    let cannot = |error: notify::Error| {
        ErrorCode::ProjectUnreadable.error(
            place(),
            format!("the changes of the files cannot be watched: {error}"),
            "a directory the system can watch",
            "changes made by other programs are seen after the project is opened again",
        )
    };
    let mut watcher = watcher.map_err(cannot)?;
    watcher
        .watch(&root, notify::RecursiveMode::Recursive)
        .map_err(cannot)?;
    *lock(&shared.watcher) = Some(watcher);
    let mut pending = lock(&shared.pending);
    pending.begins = Some(SystemTime::now());
    // Something came into the root or went from it meanwhile: whoever listed it hears that it is not what it was.
    if fs::metadata(&root).is_ok_and(|root| changed_since(&root, asked)) {
        pending.rescan.insert(root);
    }
    drop(pending);
    let _ = shared.signal.try_send(());
    Ok(())
}

/// Whether a file or a directory changed at `since` or later, or came to its name then: git writes a file beside the
/// old one and renames it, and the time of its content may be before.
pub(crate) fn changed_since(metadata: &fs::Metadata, since: SystemTime) -> bool {
    metadata.modified().is_ok_and(|at| at >= since) || came_since(metadata, since)
}

#[cfg(unix)]
fn came_since(metadata: &fs::Metadata, since: SystemTime) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    let since = since.duration_since(SystemTime::UNIX_EPOCH);
    let since = since.unwrap_or_default().as_nanos() as i128;
    i128::from(metadata.ctime()) * 1_000_000_000 + i128::from(metadata.ctime_nsec()) >= since
}

#[cfg(not(unix))]
fn came_since(_: &fs::Metadata, _: SystemTime) -> bool {
    false
}

/// On the thread of the system.
fn heard(shared: &Weak<Shared>, event: notify::Result<notify::Event>) {
    use notify::{EventKind, event::ModifyKind, event::RenameMode};

    let Some(shared) = shared.upgrade() else {
        return;
    };
    let event = match event {
        Ok(event) => event,
        Err(_) => return shared.lose(),
    };
    if event.need_rescan() {
        let mut pending = lock(&shared.pending);
        pending.rescan.extend(event.paths);
        drop(pending);
        let _ = shared.signal.try_send(());
        return;
    }
    let may_be_new = matches!(
        event.kind,
        EventKind::Create(_)
            | EventKind::Modify(ModifyKind::Name(
                RenameMode::To | RenameMode::Any | RenameMode::Both
            ))
    );
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    for path in event.paths {
        shared.saw(path, may_be_new);
    }
}

impl Shared {
    fn saw(&self, path: PathBuf, may_be_new: bool) {
        let mut pending = lock(&self.pending);
        *pending.paths.entry(path).or_default() |= may_be_new;
        drop(pending);
        // Full when a signal is there already.
        let _ = self.signal.try_send(());
    }

    fn lose(&self) {
        lock(&self.pending).lost = true;
        let _ = self.signal.try_send(());
    }

    /// Looks at what was written down and tells everybody.
    fn tell(&self) {
        let pending = std::mem::take(&mut *lock(&self.pending));
        let changes = self.look_at(pending);
        if changes == ProjectChanges::default() {
            return;
        }
        let files = changes.files.iter().map(|file| FileChange {
            path: file.path.clone(),
            kind: file.kind,
        });
        let files: Vec<_> = files.collect();
        if !files.is_empty() {
            self.calls.project_event(ProjectEvent::FilesChanged(files));
        }
        if changes.everything {
            self.calls.project_event(ProjectEvent::Rescan(Vec::new()));
        } else if !changes.rescan.is_empty() {
            let again = ProjectEvent::Rescan(changes.rescan.clone());
            self.calls.project_event(again);
        }
        let changes = Arc::new(changes);
        let mut subscribers = lock(&self.subscribers);
        subscribers.retain(|subscriber| subscriber.try_send(changes.clone()).is_ok());
    }

    /// Reads the disk.
    fn look_at(&self, pending: Pending) -> ProjectChanges {
        // The system names the files by their real paths.
        self.paths.find_real_root();
        let mut files = Vec::new();
        for (path, may_be_new) in pending.paths {
            // The system tells about the root itself too: it is no file of the project.
            let Some(name) = self.name(&path).filter(|name| !name.is_empty()) else {
                continue;
            };
            let metadata = fs::symlink_metadata(&path);
            // Only what nobody reads changed, such as an extended attribute: nobody is told.
            if let Some(seen) = &self.seen
                && !lock(seen).is_news(&path, metadata.as_ref().ok())
            {
                continue;
            }
            let (kind, id) = match metadata {
                Err(_) => (ChangeKind::Deleted, None),
                Ok(_) => {
                    let id = disk::stamp(&path).ok().and_then(|stamp| stamp.id);
                    let kind = match may_be_new {
                        true => ChangeKind::Created,
                        false => ChangeKind::Changed,
                    };
                    (kind, id)
                }
            };
            files.push(ChangedFile {
                path: name,
                kind,
                id,
            });
        }
        let rescan = pending.rescan.iter();
        let rescan: Vec<_> = rescan.filter_map(|path| self.name(path)).collect();
        // The root itself is the whole project.
        let everything = pending.lost || rescan.iter().any(String::is_empty);
        ProjectChanges {
            files,
            rescan: if everything { Vec::new() } else { rescan },
            everything,
            begins: pending.begins,
        }
    }

    /// The name of a path of the project that is told about: not inside `.git`, not a temporary file of the
    /// application.
    fn name(&self, path: &Path) -> Option<String> {
        let name = self.paths.name(path.to_str()?).ok()?;
        if Path::new(&name).is_absolute() {
            return None; // outside of the project
        }
        let mut names = name.split('/');
        if names.clone().any(|name| name == ".git") {
            return None;
        }
        let last = names.next_back().unwrap_or_default();
        (!disk::is_temporary(last)).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::{
        api::{
            BoxFuture, Handlers, Plugin, listeners::ProjectListener, project::ProjectEvent,
            project_handler::ProjectHandler,
        },
        point::TrustLevel,
        registry::Registry,
        testing::{ManualRuntime, ThreadRuntime, eventually},
    };

    /// A plugin that writes down what it hears.
    struct Listener(Arc<Mutex<Vec<ProjectEvent>>>);

    impl ProjectHandler for Listener {
        fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
            lock(&self.0).push(event);
            Box::pin(std::future::ready(Ok(())))
        }
    }

    struct Project {
        dir: tempfile::TempDir,
        root: PathBuf,
        watcher: ProjectWatcher,
        heard: Arc<Mutex<Vec<ProjectEvent>>>,
        changes: WatchedChanges,
    }

    impl Project {
        fn new(with_system: bool) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let registry = Registry::new();
            let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
            let calls = Calls::new(registry.clone(), runtime.clone());
            let heard = Arc::<Mutex<Vec<ProjectEvent>>>::default();
            let listener = ProjectListener { file_changes: true }.into();
            let plugin = Plugin {
                handlers: Handlers {
                    project_handler: Some(Arc::new(Listener(heard.clone()))),
                    ..Handlers::default()
                },
                ..crate::testing::plugin("listener", vec![listener])
            };
            registry.register(plugin, TrustLevel::BuiltIn).unwrap();
            // Through a link to the root: the system names the real paths.
            let link = dir.path().join("..").join(format!(
                "{}-link",
                dir.path().file_name().unwrap().to_string_lossy()
            ));
            #[cfg(unix)]
            std::os::unix::fs::symlink(&root, &link).unwrap();
            #[cfg(not(unix))]
            let link = root.clone();
            let paths = Arc::new(ProjectPaths::new(&link).unwrap());
            let watcher = match with_system {
                true => {
                    let (watcher, started) = ProjectWatcher::start(paths, calls, runtime);
                    crate::testing::wait(started.recv()).unwrap().unwrap();
                    watcher
                }
                false => ProjectWatcher::without_system(paths, calls, runtime),
            };
            let changes = watcher.subscribe();
            Self {
                dir,
                root,
                watcher,
                heard,
                changes,
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.root.join(name)
        }

        /// Waits until the plugin heard about every one of these, and returns all it heard.
        fn heard_of(&self, names: &[&str]) -> Vec<FileChange> {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let heard = self.files();
                let all = names
                    .iter()
                    .all(|name| heard.iter().any(|file| file.path == *name));
                if all {
                    return heard;
                }
                assert!(Instant::now() < deadline, "heard only {heard:?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn files(&self) -> Vec<FileChange> {
            let heard = lock(&self.heard);
            let files = heard.iter().flat_map(|event| match event {
                ProjectEvent::FilesChanged(files) => files.clone(),
                _ => Vec::new(),
            });
            files.collect()
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let link = self.dir.path().join("..").join(format!(
                "{}-link",
                self.dir.path().file_name().unwrap().to_string_lossy()
            ));
            let _ = fs::remove_file(link);
        }
    }

    fn kind_of(files: &[FileChange], name: &str) -> ChangeKind {
        let file = files.iter().rev().find(|file| file.path == name);
        file.unwrap_or_else(|| panic!("{name} in {files:?}")).kind
    }

    #[test]
    fn pl6_the_system_tells_about_changes_of_files_of_the_project() {
        let project = Project::new(true);
        fs::create_dir(project.path("src")).unwrap();
        fs::write(project.path("src/main.ts"), "let a;").unwrap();
        fs::write(project.path("README.md"), "# readme").unwrap();
        let heard = project.heard_of(&["src/main.ts", "README.md"]);
        assert_eq!(kind_of(&heard, "src/main.ts"), ChangeKind::Created);

        fs::rename(project.path("README.md"), project.path("READ.md")).unwrap();
        fs::remove_file(project.path("src/main.ts")).unwrap();
        let heard = project.heard_of(&["READ.md"]);
        eventually(|| kind_of(&project.files(), "README.md") == ChangeKind::Deleted);
        eventually(|| kind_of(&project.files(), "src/main.ts") == ChangeKind::Deleted);
        assert_eq!(kind_of(&heard, "READ.md"), ChangeKind::Created);
    }

    #[test]
    fn pl6_git_and_the_temporary_files_of_the_application_are_left_out() {
        let project = Project::new(true);
        fs::create_dir_all(project.path(".git/objects")).unwrap();
        fs::write(project.path(".git/objects/ab"), "object").unwrap();
        fs::write(project.path(".git/index"), "index").unwrap();
        disk::write(&project.path("saved.ts"), b"saved", "saved.ts").unwrap();
        fs::write(project.path("last.ts"), "last").unwrap();
        let heard = project.heard_of(&["last.ts", "saved.ts"]);
        let names: BTreeSet<_> = heard.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(names, BTreeSet::from(["last.ts", "saved.ts"]), "{heard:?}");
    }

    /// A burst of thousands of files is a few events, not one a file (AR-4): the watcher tells at most once a
    /// pause, whatever came meanwhile. How long writing them takes depends on the machine — 0.3 s when it is
    /// free, 8.9 s at a load of 73 in CI, 17 s with 32 copies of the test at once — and so does how many
    /// pauses there are: the bound is counted from it (docs/plans/stage-2a/report-step-4-flaky-2.md).
    #[test]
    fn ar4_many_changes_at_once_are_a_few_events() {
        let project = Project::new(true);
        let began = Instant::now();
        let modules = project.path("node_modules");
        for package in 0..30 {
            let directory = modules.join(format!("package-{package}"));
            fs::create_dir_all(&directory).unwrap();
            for file in 0..100 {
                fs::write(directory.join(format!("{file}.js")), "x").unwrap();
            }
        }
        project.heard_of(&["node_modules/package-29/99.js"]);
        let took = began.elapsed();
        let heard = lock(&project.heard).clone();
        let events = heard
            .iter()
            .filter(|event| matches!(event, ProjectEvent::FilesChanged(_)));
        let events = events.count();
        let files = project.files().len();
        assert!(files >= 3000, "{files}");
        // A go a pause at most, and one more on each side.
        let most = (took.as_millis() / PAUSE.as_millis()) as usize + 2;
        assert!(
            events <= most,
            "{events} events for {files} files in {took:?}: at most {most}"
        );
    }

    /// Writes an extended attribute of a file, as a program of data protection does when the file is read.
    #[cfg(target_os = "macos")]
    fn write_attribute(path: &Path, value: &str) {
        let written = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "dev.webcyclone.test", value])
            .arg(path)
            .status()
            .unwrap();
        assert!(written.success());
    }

    /// AR-4, found on the machine of the owner: a program of data protection wrote its extended attribute
    /// on two empty files each time the status of git read them; the system told that the files changed, the
    /// plugin read the status again, 18 times a second for as long as the project was open. A file of which
    /// only an attribute changed is not told about; its content and its mode are.
    #[cfg(target_os = "macos")]
    #[test]
    fn ar4_a_file_of_which_only_an_extended_attribute_changed_is_not_told_about() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = Project::new(true);
        fs::write(project.path("empty.ts"), "").unwrap();
        fs::write(project.path("full.ts"), "let a;").unwrap();
        project.heard_of(&["empty.ts", "full.ts"]);
        let mention = |name: &str, first: &str| {
            fs::write(project.path(first), "first").unwrap();
            project.heard_of(&[first]);
            lock(&project.heard).clear();
            for value in 0..20 {
                write_attribute(&project.path(name), &value.to_string());
                std::thread::sleep(Duration::from_millis(20));
            }
            // The system told about the attributes before it tells about this file.
            let last = format!("after-{first}");
            fs::write(project.path(&last), "last").unwrap();
            let heard = project.heard_of(&[&last]);
            heard.iter().filter(|file| file.path == name).count()
        };
        assert_eq!(mention("empty.ts", "one.ts"), 0, "an attribute of a file");
        // The system keeps saying «modified» about a file that was written lately, with every attribute.
        fs::write(project.path("full.ts"), "let b;").unwrap();
        project.heard_of(&["full.ts"]);
        assert_eq!(
            mention("full.ts", "two.ts"),
            0,
            "an attribute of a file written lately"
        );

        // What somebody reads is told: the content, and the mode git keeps.
        lock(&project.heard).clear();
        fs::write(project.path("empty.ts"), "let c;").unwrap();
        project.heard_of(&["empty.ts"]);
        lock(&project.heard).clear();
        let run = fs::Permissions::from_mode(0o755);
        fs::set_permissions(project.path("full.ts"), run).unwrap();
        project.heard_of(&["full.ts"]);
    }

    /// ED-5 (docs/decisions/0171): the system begins to watch a moment after the project is opened. Whoever read a file
    /// before hears that it may have changed meanwhile; the plugins hear it only when something came into the root.
    #[test]
    fn sa_ed5_what_was_read_before_the_watching_is_looked_at_when_it_begins() {
        for comes in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("a.ts"), "one").unwrap();
            let runtime = ManualRuntime::new();
            let registry = Registry::new();
            let heard = Arc::<Mutex<Vec<ProjectEvent>>>::default();
            let listener = ProjectListener { file_changes: true }.into();
            let plugin = Plugin {
                handlers: Handlers {
                    project_handler: Some(Arc::new(Listener(heard.clone()))),
                    ..Handlers::default()
                },
                ..crate::testing::plugin("listener", vec![listener])
            };
            registry.register(plugin, TrustLevel::BuiltIn).unwrap();
            let calls = Calls::new(registry, runtime.clone());
            let paths = Arc::new(ProjectPaths::new(dir.path()).unwrap());
            let (watcher, _started) = ProjectWatcher::start(paths, calls, runtime.clone());
            let mut changes = watcher.subscribe();
            // The system does not watch yet.
            fs::write(dir.path().join("a.ts"), "two").unwrap();
            if comes {
                fs::write(dir.path().join("b.ts"), "new").unwrap();
            }
            let written = SystemTime::now();
            runtime.run();
            runtime.advance(PAUSE);
            let told = changes.try_next().expect("the watching began");
            assert!(told.begins.is_some_and(|begins| begins >= written));
            assert_eq!(told.everything, comes);
            let rescans = lock(&heard).contains(&ProjectEvent::Rescan(Vec::new()));
            assert_eq!(rescans, comes);
        }
    }

    #[test]
    fn rel1_lost_changes_are_a_rescan_of_everything() {
        let mut project = Project::new(false);
        project.watcher.lost();
        eventually(|| !lock(&project.heard).is_empty());
        assert_eq!(*lock(&project.heard), [ProjectEvent::Rescan(Vec::new())]);
        let changes = crate::testing::wait(project.changes.next()).unwrap();
        assert!(changes.everything);

        // A directory the system says to look at again.
        lock(&project.heard).clear();
        let src = project.path("src");
        lock(&project.watcher.0.pending).rescan.insert(src);
        let _ = project.watcher.0.signal.try_send(());
        eventually(|| !lock(&project.heard).is_empty());
        assert_eq!(
            *lock(&project.heard),
            [ProjectEvent::Rescan(vec!["src".into()])]
        );
    }

    #[test]
    fn ed5_the_documents_learn_which_file_is_where_now() {
        let mut project = Project::new(false);
        fs::write(project.path("a.ts"), "a").unwrap();
        let id = disk::stamp(&project.path("a.ts")).unwrap().id;
        fs::rename(project.path("a.ts"), project.path("b.ts")).unwrap();
        project.watcher.saw(&project.path("a.ts"), false);
        project.watcher.saw(&project.path("b.ts"), true);
        // In one go or in two: this watcher tells as soon as it can, the one of the system 50 ms after the
        // first change, and a rename on the edge of a go comes in two there as well. The documents know a
        // rename either way (ED-5, `editor/tests/documents/disk.rs`).
        let mut files: Vec<ChangedFile> = Vec::new();
        let heard = |files: &[ChangedFile], name: &str| files.iter().any(|file| file.path == name);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !(heard(&files, "a.ts") && heard(&files, "b.ts")) {
            assert!(Instant::now() < deadline, "heard only {files:?}");
            match project.changes.try_next() {
                Some(changes) => files.extend(changes.files.iter().cloned()),
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        assert_eq!(
            files,
            [
                ChangedFile {
                    path: "a.ts".into(),
                    kind: ChangeKind::Deleted,
                    id: None
                },
                ChangedFile {
                    path: "b.ts".into(),
                    kind: ChangeKind::Created,
                    id
                },
            ]
        );
        // Outside of the project: nobody is told.
        project.watcher.saw(Path::new("/elsewhere/c.ts"), true);
        project.watcher.saw(&project.path("d.ts"), true);
        let changes = crate::testing::wait(project.changes.next()).unwrap();
        let names: Vec<_> = changes
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(names, ["d.ts"]);
    }
}
