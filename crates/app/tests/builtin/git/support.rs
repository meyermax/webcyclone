//! Repositories in temporary directories, made by the system `git` of the test with a configuration of its own,
//! and the plugin `git` with the real services of the core that it needs: the project, the processes, the
//! background tasks, the watchers of the disk. The service `vcs` is the watcher of the core with a recorder of
//! the statuses and the bases in front of it: their side of the core is step 4.
//!
//! On a pool of threads, not on the executor of GPUI: `gix` and the processes answer from threads of their own.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use tempfile::TempDir;
use webcyclone_builtin_git::{Git, PROVIDER, run::GitRun};
use webcyclone_core::{
    Calls, Limits, LocalProject, NotConnected, NotificationStore, ProjectTrust, ProjectWatcher,
    Registry, Runtime, SystemProcesses, TrustLevel, VcsWatcher,
    api::{
        BoxFuture, Host,
        clipboard::Clipboard,
        errors::ApiError,
        notifications::Notifications,
        storage::{Storage, Store},
        texts::MessageArgument,
        vcs::{FileBase, FileState, FileStatus, Vcs},
        vcs_handler::VcsHandler,
    },
    documents::{DiskChange, DocumentService, DocumentStore, EditorEdits, Editors},
    testing::{Pool, TestHost, wait},
};

/// Temporary repositories and the configuration of the `git` that makes them: not the one of the user.
pub struct Fixture {
    _dir: TempDir,
    /// The temporary directory, without symbolic links.
    pub top: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        fs::create_dir_all(top.join("home")).unwrap();
        fs::write(
            top.join("home/gitconfig"),
            "[user]\n\tname = Tester\n\temail = tester@example.org\n[init]\n\tdefaultBranch = main\n\
             [core]\n\tautocrlf = false\n[protocol \"file\"]\n\tallow = always\n",
        )
        .unwrap();
        Self { _dir: dir, top }
    }

    /// The variables that give `git` the configuration of the test: for the runs of the plugin too.
    pub fn environment(&self) -> Vec<(String, String)> {
        let home = self.top.join("home");
        [
            ("HOME", home.to_str().unwrap().to_owned()),
            ("XDG_CONFIG_HOME", home.to_str().unwrap().to_owned()),
            ("GIT_CONFIG_NOSYSTEM", "1".to_owned()),
            (
                "GIT_CONFIG_GLOBAL",
                home.join("gitconfig").to_str().unwrap().to_owned(),
            ),
        ]
        .map(|(name, value)| (name.to_owned(), value))
        .into()
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.top.join(name)
    }

    /// Runs `git` in `directory`; fails the test when it fails.
    pub fn git(&self, directory: &Path, arguments: &[&str]) -> String {
        let output = self.git_output(directory, arguments);
        assert!(
            output.status.success(),
            "git {arguments:?} in {}: {}{}",
            directory.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub fn git_output(&self, directory: &Path, arguments: &[&str]) -> std::process::Output {
        let mut command = Command::new("git");
        command
            .args(arguments)
            .current_dir(directory)
            .env("LC_ALL", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE");
        for (name, value) in self.environment() {
            command.env(name, value);
        }
        command.output().expect("git is installed")
    }

    /// A repository with one commit of `a.txt` on `main`.
    pub fn repository(&self, name: &str) -> PathBuf {
        let root = self.path(name);
        fs::create_dir_all(&root).unwrap();
        self.git(&root, &["init", "-q", "-b", "main"]);
        write(&root.join("a.txt"), "one\ntwo\nthree\n");
        self.git(&root, &["add", "a.txt"]);
        self.git(&root, &["commit", "-q", "-m", "first"]);
        root
    }

    /// A hook of a repository: a shell script.
    pub fn hook(&self, repository: &Path, name: &str, script: &str) {
        let path = repository.join(".git/hooks").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        executable(&path, &format!("#!/bin/sh\n{script}\n"));
    }
}

pub fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A program file: written, then made executable.
pub fn executable(path: &Path, text: &str) {
    write(path, text);
    let mut permissions = fs::metadata(path).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    fs::set_permissions(path, permissions).unwrap();
}

/// No document is open: the service of the documents reads the disk.
struct NoEditors;

impl Editors for NoEditors {
    fn edit(
        &self,
        _: Vec<EditorEdits>,
        _: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("no document is open")
    }

    fn save(&self, _: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
        unreachable!("no document is open")
    }
}

/// What the plugin told the service `vcs`.
pub struct Recorder {
    watcher: VcsWatcher,
    /// Without it the statuses and the bases are `host.not-connected`, as in the application before step 4.
    connected: bool,
    /// Every snapshot of statuses, in order.
    pub statuses: Mutex<Vec<Vec<FileStatus>>>,
    pub bases_changed: AtomicUsize,
    pub watched: Mutex<Vec<Vec<String>>>,
}

impl Vcs for Recorder {
    fn set_statuses(&self, provider: String, statuses: Vec<FileStatus>) -> Result<(), ApiError> {
        assert_eq!(provider, PROVIDER);
        if !self.connected {
            return NotConnected.set_statuses(provider, statuses);
        }
        self.statuses.lock().unwrap().push(statuses);
        Ok(())
    }

    fn bases_changed(&self, provider: String, paths: Option<Vec<String>>) -> Result<(), ApiError> {
        assert_eq!(paths, None, "the plugin says that every base changed");
        if !self.connected {
            return NotConnected.bases_changed(provider, paths);
        }
        self.bases_changed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn watch(&self, provider: String, directories: Vec<String>) -> Result<(), ApiError> {
        self.watched.lock().unwrap().push(directories.clone());
        self.watcher.watch(&provider, directories)
    }
}

/// What the plugin showed: the notifications go to the store of the core as well.
pub struct Told {
    store: NotificationStore,
    pub shown: Mutex<Vec<(String, Vec<MessageArgument>)>>,
}

impl Notifications for Told {
    fn show(&self, notification: String, arguments: Vec<MessageArgument>) -> Result<(), ApiError> {
        self.shown
            .lock()
            .unwrap()
            .push((notification.clone(), arguments.clone()));
        self.store.show(notification, arguments)
    }

    fn hide(&self, notification: String) -> Result<(), ApiError> {
        self.store.hide(notification)
    }
}

/// What the plugin keeps, in memory.
#[derive(Default)]
struct Memory(Mutex<BTreeMap<(Store, String), String>>);

impl Storage for Memory {
    fn get(&self, store: Store, key: String) -> Result<Option<String>, ApiError> {
        Ok(self.0.lock().unwrap().get(&(store, key)).cloned())
    }

    fn keys(&self, store: Store, prefix: String) -> Result<Vec<String>, ApiError> {
        let kept = self.0.lock().unwrap();
        let keys = kept.keys().filter(|(of, _)| *of == store);
        let keys = keys
            .map(|(_, key)| key)
            .filter(|key| key.starts_with(&prefix));
        Ok(keys.cloned().collect())
    }

    fn set(&self, store: Store, key: String, value: Option<String>) -> Result<(), ApiError> {
        let mut kept = self.0.lock().unwrap();
        match value {
            Some(value) => kept.insert((store, key), value),
            None => kept.remove(&(store, key)),
        };
        Ok(())
    }

    fn flush(&self, _: Store) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Ok(()) })
    }
}

/// The clipboard of the test, never the one of the system: what the plugin copied last.
#[derive(Default)]
pub struct Copied(pub Mutex<Option<String>>);

impl Copied {
    /// The text, once.
    pub fn take(&self) -> Option<String> {
        self.0.lock().unwrap().take()
    }
}

impl Clipboard for Copied {
    fn read_text(&self) -> BoxFuture<'_, Result<Option<String>, ApiError>> {
        Box::pin(async { Ok(self.0.lock().unwrap().clone()) })
    }

    fn write_text(&self, text: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            *self.0.lock().unwrap() = Some(text);
            Ok(())
        })
    }
}

/// How the plugin is started.
pub struct Start {
    pub trusted: bool,
    /// The watchers of the system for the project and for the directory of git; without them nothing but the
    /// plugin itself reads the repository again.
    pub watch_the_disk: bool,
    pub limits: Limits,
    /// The value of the setting `git.path`.
    pub git_path: Option<String>,
    /// Whether the core has the statuses and the bases (step 4).
    pub connected: bool,
    /// The documents of the core read the disk, as in the application, instead of a memory of the test: the
    /// commits of step 6 read the files with git and the differences with the documents.
    pub disk_documents: bool,
}

impl Default for Start {
    fn default() -> Self {
        Self {
            trusted: true,
            watch_the_disk: true,
            limits: Limits::default(),
            git_path: None,
            connected: true,
            disk_documents: false,
        }
    }
}

/// The plugin `git` for the project at `root`, registered.
pub struct Running {
    pub git: Arc<Git>,
    pub host: TestHost,
    pub trust: ProjectTrust,
    pub vcs: Arc<Recorder>,
    pub told: Arc<Told>,
    pub copied: Arc<Copied>,
    pub store: NotificationStore,
    /// The processes of the plugin: what is waited for before the project closes (review A).
    pub processes: SystemProcesses,
    _watcher: Option<ProjectWatcher>,
}

pub fn start(root: &Path, how: Start) -> Running {
    let runtime: Arc<dyn Runtime> = Pool::new(4);
    let registry = Registry::new();
    let calls = Calls::with_limits(registry, runtime.clone(), how.limits);
    let host = TestHost::with_calls(calls.clone(), runtime.clone());
    let trust = host.trust.clone();
    trust.set(how.trusted);
    let project = LocalProject::new(root, runtime.clone()).unwrap();
    let project = Arc::new(project.with_trust(trust.clone()));
    let paths = project.paths().clone();
    let processes = SystemProcesses::new(
        host.registry.clone(),
        paths.clone(),
        trust.clone(),
        &*runtime,
    );
    let watcher = match how.watch_the_disk {
        true => VcsWatcher::start(paths.clone(), calls.clone(), runtime.clone()),
        false => VcsWatcher::without_system(paths.clone(), calls.clone(), runtime.clone()),
    };
    let vcs = Arc::new(Recorder {
        watcher,
        connected: how.connected,
        statuses: Mutex::default(),
        bases_changed: AtomicUsize::new(0),
        watched: Mutex::default(),
    });
    let store = host.services.notifications.clone();
    let told = Arc::new(Told {
        store: store.clone(),
        shown: Mutex::default(),
    });
    let copied = Arc::new(Copied::default());
    let system_processes = processes.clone();
    let mut services = Host {
        project,
        processes: Arc::new(processes),
        vcs: vcs.clone(),
        notifications: told.clone(),
        clipboard: copied.clone(),
        storage: Arc::new(Memory::default()),
        ..host.host()
    };
    if how.disk_documents {
        let documents = DocumentService::new(
            DocumentStore::new(),
            paths.clone(),
            calls.clone(),
            runtime.clone(),
            Arc::new(NoEditors),
        );
        services.documents = Arc::new(documents);
    }
    let (plugin, git) = webcyclone_builtin_git::with_handle(services);
    host.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    if let Some(path) = how.git_path {
        host.settings.set("git.path", path);
    }
    let project_watcher = how.watch_the_disk.then(|| {
        let (watcher, started) = ProjectWatcher::start(paths, calls, runtime);
        wait(started.recv()).unwrap().unwrap();
        watcher
    });
    Running {
        git,
        host,
        trust,
        vcs,
        told,
        copied,
        store,
        processes: system_processes,
        _watcher: project_watcher,
    }
}

impl Running {
    /// Waits until the plugin has told the core what the repository is now.
    pub fn settled(&self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut idle_since = None;
        loop {
            match (self.git.is_idle(), idle_since) {
                (true, Some(since)) if Instant::now() - since > Duration::from_millis(150) => {
                    return;
                }
                (true, None) => idle_since = Some(Instant::now()),
                (false, _) => idle_since = None,
                (true, Some(_)) => {}
            }
            assert!(Instant::now() < deadline, "the plugin is still busy");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The statuses the core got last, as `path state`.
    pub fn statuses(&self) -> Vec<String> {
        let statuses = self.vcs.statuses.lock().unwrap();
        statuses
            .last()
            .map(|last| described(last))
            .unwrap_or_default()
    }

    /// Waits until the core got these statuses.
    pub fn statuses_become(&self, expected: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.statuses() != expected {
            assert!(
                Instant::now() < deadline,
                "the statuses are {:?}, expected {expected:?}; the last error: {:?}",
                self.statuses(),
                self.git.last_error()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits until the core is told that the bases changed `count` times in all.
    pub fn bases_changed_reach(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.vcs.bases_changed.load(Ordering::SeqCst) < count {
            assert!(Instant::now() < deadline, "the bases did not change");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// `vcs-handler.base`, as the core asks it.
    pub fn base(&self, path: &str) -> Result<Option<FileBase>, ApiError> {
        wait(self.git.base(PROVIDER.into(), path.into()))
    }

    /// A run of the queue of the plugin with the configuration of the test.
    pub fn run(
        &self,
        fixture: &Fixture,
        run: GitRun,
    ) -> Result<webcyclone_builtin_git::run::Output, webcyclone_builtin_git::failure::Failure> {
        let target = self.git.target().expect("a repository");
        let run = GitRun {
            environment: fixture.environment(),
            ..run
        };
        wait(self.git.queue().run(&target, run))
    }

    /// The notifications the plugin showed, by id.
    pub fn shown(&self) -> BTreeMap<String, usize> {
        let mut shown = BTreeMap::new();
        for (id, _) in self.told.shown.lock().unwrap().iter() {
            *shown.entry(id.clone()).or_default() += 1;
        }
        shown
    }
}

pub fn described(statuses: &[FileStatus]) -> Vec<String> {
    statuses
        .iter()
        .map(|status| {
            let state = match status.state {
                FileState::Added => "added",
                FileState::Modified => "modified",
                FileState::Deleted => "deleted",
                FileState::Renamed => "renamed",
                FileState::Untracked => "untracked",
                FileState::Ignored => "ignored",
                FileState::Conflicted => "conflicted",
            };
            format!("{} {state}", status.path)
        })
        .collect()
}
