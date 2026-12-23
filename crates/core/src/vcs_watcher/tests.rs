//! The watcher of the directories of version control on the real disk, with the watcher of the system and
//! without it, and the provider as a plugin that writes down what it hears.

use std::{
    fs,
    time::{Duration, Instant},
};

use super::*;
use crate::{
    api::{Plugin, vcs::VcsProvider},
    point::TrustLevel,
    registry::Registry,
    testing::{ThreadRuntime, eventually, handlers, plugin, vcs_provider},
};

/// The patterns of the provider of git (`docs/plans/stage-3/report-step-1-git.md`, 1.6).
fn noise() -> Vec<String> {
    [
        "*.lock",
        "objects/",
        "!objects/info/commit-graph",
        "logs/",
        "!logs/refs/stash",
    ]
    .map(str::to_owned)
    .into()
}

/// A project in a temporary directory with the provider `a.git`, whose plugin writes down every event it
/// hears: `vcs a.git changed .git:HEAD,index`, `vcs a.git rescan .git`.
struct Watched {
    _dir: tempfile::TempDir,
    root: PathBuf,
    registry: Registry,
    watcher: VcsWatcher,
    heard: Arc<Mutex<Vec<String>>>,
}

impl Watched {
    fn new(with_system: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let registry = Registry::new();
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let calls = Calls::new(registry.clone(), runtime.clone());
        let heard = Arc::<Mutex<Vec<String>>>::default();
        let log = heard.clone();
        let provider = VcsProvider {
            ignored: noise(),
            ..vcs_provider("a.git")
        };
        let plugin = Plugin {
            handlers: handlers(move |call| {
                lock(&log).push(call);
                std::future::ready(Ok(()))
            }),
            ..plugin("a", vec![provider.into()])
        };
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        // Through the path the project was opened with, which is not the real one on macOS
        // (`/var` is `/private/var`): the system writes the real paths.
        let paths = Arc::new(ProjectPaths::new(dir.path()).unwrap());
        let watcher = match with_system {
            true => VcsWatcher::start(paths, calls, runtime),
            false => VcsWatcher::without_system(paths, calls, runtime),
        };
        Self {
            _dir: dir,
            root,
            registry,
            watcher,
            heard,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn write(&self, name: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }

    /// Waits until the system watches these, and only these.
    fn watching(&self, expected: &[(PathBuf, bool)]) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let watched = self.watcher.watched();
            if watched == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the system watches {watched:?}, expected {expected:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until one of the events the provider heard is `expected`; returns all it heard and forgets them.
    fn heard(&self, expected: &str) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let heard = lock(&self.heard).clone();
            if heard.iter().any(|event| event == expected) {
                lock(&self.heard).clear();
                return heard;
            }
            assert!(
                Instant::now() < deadline,
                "the provider heard {heard:?}, expected {expected:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the provider heard of every one of these paths, by any event; returns all it heard and
    /// forgets them.
    fn heard_of(&self, directory: &str, paths: &[&str]) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let heard = lock(&self.heard).clone();
            let told = told(&heard, directory);
            if paths.iter().all(|path| told.contains(*path)) {
                lock(&self.heard).clear();
                return heard;
            }
            assert!(
                Instant::now() < deadline,
                "the provider heard {heard:?}, expected {paths:?} in {directory}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Nothing is heard for a while.
    fn hears_nothing(&self) {
        std::thread::sleep(Duration::from_millis(300));
        let heard = lock(&self.heard).clone();
        assert!(heard.is_empty(), "the provider heard {heard:?}");
    }
}

/// The paths in `directory` that the events tell.
fn told(heard: &[String], directory: &str) -> BTreeSet<String> {
    let changes = heard
        .iter()
        .filter_map(|event| event.strip_prefix("vcs a.git changed "));
    let directories = changes.flat_map(|changes| changes.split(' '));
    let paths = directories.filter_map(|change| {
        let (name, paths) = change.rsplit_once(':')?;
        (name == directory).then_some(paths)
    });
    paths
        .flat_map(|paths| paths.split(','))
        .map(str::to_owned)
        .collect()
}

/// GIT-1: the state of git changes in its directory; the provider hears what, relative to the directory,
/// without the noise it does not want to hear: locks, objects, journals.
#[test]
fn git1_what_changes_in_a_watched_directory_is_told_relative_to_it() {
    let watched = Watched::new(true);
    fs::create_dir_all(watched.path(".git/refs/heads")).unwrap();
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watching(&[(watched.root.clone(), false), (watched.path(".git"), true)]);
    for name in [
        ".git/index.lock",
        ".git/objects/ab/cdef",
        ".git/logs/HEAD",
        ".git/HEAD",
        ".git/refs/heads/main",
        ".git/logs/refs/stash",
    ] {
        watched.write(name);
    }
    let heard = watched.heard_of(".git", &["HEAD", "refs/heads/main", "logs/refs/stash"]);
    let told = told(&heard, ".git");
    for noise in ["index.lock", "objects/ab/cdef", "objects/ab", "logs/HEAD"] {
        assert!(!told.contains(noise), "{noise} was told: {heard:?}");
    }
    // The watcher of the project tells nothing of this: crate::watcher, `pl6_git_and_the_temporary_files…`.
}

/// AR-4: a file of the directory of git of which only an extended attribute changed, as a program of data
/// protection writes it on a file that is read, is not told about (`crate::seen`): the status it would start
/// reads the index again. A file that is written is told about.
#[cfg(target_os = "macos")]
#[test]
fn ar4_a_file_of_which_only_an_extended_attribute_changed_is_not_told_about() {
    let watched = Watched::new(true);
    fs::create_dir_all(watched.path(".git/refs/heads")).unwrap();
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watching(&[(watched.root.clone(), false), (watched.path(".git"), true)]);
    watched.write(".git/index");
    watched.heard_of(".git", &["index"]);
    for value in 0..20 {
        let written = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "dev.webcyclone.test", &value.to_string()])
            .arg(watched.path(".git/index"))
            .status()
            .unwrap();
        assert!(written.success());
        std::thread::sleep(Duration::from_millis(20));
    }
    // The system told about the attributes before it tells about this file.
    watched.write(".git/HEAD");
    let heard = watched.heard_of(".git", &["HEAD"]);
    assert!(!told(&heard, ".git").contains("index"), "{heard:?}");
    fs::write(watched.path(".git/index"), "another index").unwrap();
    watched.heard_of(".git", &["index"]);
}

/// GIT-1: the common directory of a `git worktree` is outside of the project; the provider names it by its
/// absolute path and hears it by that name.
/// GIT-1 (docs/decisions/0171): the system watches a moment after the provider asked for it. A commit made between the
/// two is told: else what the provider read before it would stay until the next change.
#[test]
fn sa_git1_what_changes_before_the_system_watches_is_told() {
    let watched = Watched::new(true);
    watched.write(".git/HEAD");
    watched.write(".git/objects/aa/bb");
    watched.write(".git/index.lock");
    std::thread::sleep(Duration::from_millis(20));
    let names = vec![".git".to_owned()];
    watched.watcher.watch("a.git", names).unwrap();
    // Within the pause of the task: nobody watches yet.
    watched.write(".git/refs/heads/main");
    watched.write(".git/objects/aa/cc");
    // Written before, in its place after: as git does.
    fs::rename(watched.path(".git/index.lock"), watched.path(".git/index")).unwrap();
    assert_eq!(watched.watcher.watched(), []);
    let expected = ["index", "refs/heads/main"];
    let heard = watched.heard_of(".git", &expected);
    let expected = expected.map(str::to_owned);
    assert_eq!(told(&heard, ".git"), BTreeSet::from(expected));
    watched.hears_nothing();
}

#[test]
fn git1_a_directory_outside_of_the_project_is_told_by_the_name_it_was_given() {
    let watched = Watched::new(true);
    let outside = tempfile::tempdir().unwrap();
    let common = outside.path().join("main.git");
    fs::create_dir_all(common.join("refs/heads")).unwrap();
    // As the provider names it: not the real path on macOS.
    let name = common.to_str().unwrap().to_owned();
    watched.watcher.watch("a.git", vec![name.clone()]).unwrap();
    let real = common.canonicalize().unwrap();
    watched.watching(&[
        (real.parent().unwrap().to_owned(), false),
        (real.clone(), true),
    ]);
    fs::write(common.join("packed-refs"), "x").unwrap();
    fs::write(common.join("refs/heads/feature"), "x").unwrap();
    watched.heard_of(&name, &["packed-refs", "refs/heads/feature"]);
}

/// GIT-1: a project without a repository watches the directory of git that is not there yet; `git init`
/// makes the provider look at it, and from then on it hears what changes inside.
#[test]
fn git1_a_directory_that_is_not_there_is_watched_once_it_appears() {
    let watched = Watched::new(true);
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watching(&[(watched.root.clone(), false)]);
    watched.write(".git/HEAD");
    watched.heard("vcs a.git rescan .git");
    watched.watching(&[(watched.root.clone(), false), (watched.path(".git"), true)]);
    watched.write(".git/index");
    watched.heard_of(".git", &["index"]);
}

/// GIT-1, REL-1: the repository is removed while the project is open, and comes back: each time the
/// provider looks at it again.
#[test]
fn git1_a_directory_that_disappears_and_comes_back_is_looked_at_again() {
    let watched = Watched::new(true);
    watched.write(".git/HEAD");
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watching(&[(watched.root.clone(), false), (watched.path(".git"), true)]);
    fs::remove_dir_all(watched.path(".git")).unwrap();
    watched.heard("vcs a.git rescan .git");
    watched.watching(&[(watched.root.clone(), false)]);
    watched.write(".git/HEAD");
    watched.heard("vcs a.git rescan .git");
    watched.watching(&[(watched.root.clone(), false), (watched.path(".git"), true)]);
    watched.write(".git/ORIG_HEAD");
    watched.heard_of(".git", &["ORIG_HEAD"]);
}

/// AR-4: a rebase changes tens of paths at once (38 in the probe); the provider hears a few events, not one
/// for each path. How many depends on how long writing them takes on a busy machine: the bound is counted
/// from it, as for the watcher of the project.
#[test]
fn ar4_a_burst_of_changes_is_a_few_events() {
    let watched = Watched::new(true);
    fs::create_dir_all(watched.path(".git/rebase-merge")).unwrap();
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watching(&[(watched.root.clone(), false), (watched.path(".git"), true)]);
    let began = Instant::now();
    let names: Vec<String> = (0..40)
        .map(|number| format!("rebase-merge/file-{number}"))
        .collect();
    for name in &names {
        watched.write(&format!(".git/{name}"));
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let heard = watched.heard_of(".git", &names);
    let took = began.elapsed();
    let most = (took.as_millis() / PAUSE.as_millis()) as usize + 2;
    assert!(
        heard.len() <= most,
        "{} events in {took:?}, at most {most}: {heard:?}",
        heard.len()
    );
}

/// REL-1: the system lost events: every directory is looked at again.
#[test]
fn rel1_lost_events_are_a_rescan_of_every_directory() {
    let watched = Watched::new(false);
    watched.write(".git/HEAD");
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watcher.lost();
    watched.heard("vcs a.git rescan");
}

/// GIT-1: `watch` replaces what the provider named before; nothing is told about the directories it does not
/// name any more, and nothing at all after an empty list.
#[test]
fn git1_watch_replaces_the_directories_named_before() {
    let watched = Watched::new(false);
    watched.write(".git/HEAD");
    watched.write("other/HEAD");
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.watcher.saw(&watched.path(".git/HEAD"));
    watched.heard("vcs a.git changed .git:HEAD");
    watched
        .watcher
        .watch("a.git", vec!["other".into()])
        .unwrap();
    watched.watcher.saw(&watched.path(".git/HEAD"));
    watched.watcher.saw(&watched.path("other/HEAD"));
    let heard = watched.heard("vcs a.git changed other:HEAD");
    assert_eq!(heard, ["vcs a.git changed other:HEAD"]);
    watched.watcher.watch("a.git", Vec::new()).unwrap();
    watched.watcher.saw(&watched.path("other/HEAD"));
    watched.hears_nothing();
}

/// GIT-1: the directory of a `git worktree` is inside the common one; a change there is told for both, each
/// relative to its own directory.
#[test]
fn git1_a_change_in_two_named_directories_is_told_for_each() {
    let watched = Watched::new(false);
    watched.write("main/.git/worktrees/feature/HEAD");
    let common = watched.path("main/.git").to_str().unwrap().to_owned();
    let own = watched
        .path("main/.git/worktrees/feature")
        .to_str()
        .unwrap()
        .to_owned();
    watched
        .watcher
        .watch("a.git", vec![own.clone(), common.clone()])
        .unwrap();
    watched
        .watcher
        .saw(&watched.path("main/.git/worktrees/feature/HEAD"));
    let expected = format!("vcs a.git changed {own}:HEAD {common}:worktrees/feature/HEAD");
    watched.heard(&expected);
}

/// AG-6: a provider that is not there is an error; one that is removed is told nothing any more.
#[test]
fn git1_only_a_registered_provider_watches() {
    let watched = Watched::new(false);
    watched.write(".git/HEAD");
    let error = watched
        .watcher
        .watch("a.nope", vec![".git".into()])
        .unwrap_err();
    assert_eq!(error.code, "contribution.unknown", "{error}");
    let error = watched
        .watcher
        .watch("a.git", vec!["../elsewhere".into()])
        .unwrap_err();
    assert!(error.code.starts_with("project."), "{error}");
    watched.watcher.watch("a.git", vec![".git".into()]).unwrap();
    watched.registry.unregister("a").unwrap();
    watched.watcher.saw(&watched.path(".git/HEAD"));
    watched.hears_nothing();
}

/// GIT-1: the service `vcs` watches through the watcher and leaves the statuses and the bases to the rest.
#[test]
fn git1_the_service_watches_and_leaves_the_rest_to_another() {
    let watched = Watched::new(false);
    watched.write(".git/HEAD");
    let service = WatchingVcs {
        watcher: watched.watcher.clone(),
        rest: Arc::new(crate::NotConnected),
    };
    service.watch("a.git".into(), vec![".git".into()]).unwrap();
    watched.watcher.saw(&watched.path(".git/HEAD"));
    watched.heard("vcs a.git changed .git:HEAD");
    let error = service
        .set_statuses("a.git".into(), Vec::new())
        .unwrap_err();
    assert_eq!(error.code, "host.not-connected");
    eventually(|| lock(&watched.heard).is_empty());
}
