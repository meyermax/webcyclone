//! What the provider of version control gives the core and the interface reads (GIT-1, GIT-6,
//! docs/decisions/0054): the statuses of the files, which color the trees and the tabs, and the news that the
//! bases of files changed, after which the editor asks them again. The bases themselves and the annotations
//! are asked by whoever shows them (`Calls::vcs_base`, `Calls::vcs_annotations`).
//!
//! The directories that the provider watches are another part of the service (`vcs.watch`, step 3 of stage
//! 3): `WatchingVcs` puts the two together, the store is its `rest`.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};

use crate::{
    api::{
        errors::ApiError,
        vcs::{FileState, FileStatus, Vcs, VcsProvider},
    },
    error::ErrorCode,
    lock,
    point::ExtensionPoint,
    project_paths::ProjectPaths,
    registry::{Change, Registry},
    runtime::Runtime,
    updates::{Subscribers, Updates},
};

/// What changed for the readers of the store.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VcsUpdate {
    /// The statuses of the files: there is another snapshot.
    Statuses,
    /// The base of this file, as the documents name it.
    Base(String),
    /// The bases of all the files.
    Bases,
    /// The provider came or went: what it gave is to be asked again, or is gone.
    Provider,
}

/// The statuses of all files, as the provider gave them last. Nothing is in it when there is no provider.
#[derive(Debug, Default)]
pub struct Statuses {
    own: HashMap<String, FileState>,
    /// The directories that have a change inside: a file added, modified, deleted, renamed or with
    /// conflicts. Untracked and ignored files do not count, as in the reference.
    changed: HashSet<String>,
}

impl Statuses {
    fn new(statuses: Vec<(String, FileState)>) -> Self {
        let mut changed = HashSet::new();
        for (path, state) in &statuses {
            if matches!(state, FileState::Untracked | FileState::Ignored) {
                continue;
            }
            let mut path = path.as_str();
            while let Some(parent) = parent(path) {
                if !changed.insert(parent.to_owned()) {
                    break; // its parents are there already
                }
                path = parent;
            }
        }
        Self {
            own: statuses.into_iter().collect(),
            changed,
        }
    }

    /// The color of a file or a directory: its own status; for a directory with a change inside, modified;
    /// otherwise the status of the nearest directory above it that has one, such as an ignored
    /// `node_modules`. A few lookups of a map, whatever the number of statuses.
    pub fn of(&self, path: &str) -> Option<FileState> {
        if let Some(state) = self.own.get(path) {
            return Some(*state);
        }
        if self.changed.contains(path) {
            return Some(FileState::Modified);
        }
        let mut path = path;
        while let Some(parent) = parent(path) {
            if let Some(state) = self.own.get(parent) {
                return Some(*state);
            }
            path = parent;
        }
        None
    }

    /// The files and the directories that have a status of their own, in no particular order.
    pub fn own(&self) -> impl Iterator<Item = (&str, FileState)> {
        self.own.iter().map(|(path, state)| (path.as_str(), *state))
    }

    /// How many files and directories have a status of their own.
    pub fn len(&self) -> usize {
        self.own.len()
    }

    pub fn is_empty(&self) -> bool {
        self.own.is_empty()
    }
}

/// The directory a path is in: `src/a` of `src/a/b.ts`; none at the top.
fn parent(path: &str) -> Option<&str> {
    let (parent, _) = path.rsplit_once('/')?;
    (!parent.is_empty()).then_some(parent)
}

/// The statuses and the news about the bases. A clone is the same store. The methods return at once and
/// may be called on the thread that draws (AR-4).
#[derive(Clone)]
pub struct VcsStore {
    registry: Registry,
    paths: Arc<ProjectPaths>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    statuses: Arc<Statuses>,
    subscribers: Subscribers<VcsUpdate>,
}

impl VcsStore {
    /// What the provider gave goes away with it: a task on `runtime` sees to it.
    pub fn new(registry: Registry, paths: Arc<ProjectPaths>, runtime: &dyn Runtime) -> Self {
        let mut changes = registry.subscribe();
        let state = Arc::<Mutex<State>>::default();
        let watched: Weak<Mutex<State>> = Arc::downgrade(&state);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(state) = watched.upgrade() else {
                    return;
                };
                let mut state = lock(&state);
                match change {
                    Change::Removed {
                        point: ExtensionPoint::VcsProviders,
                        ..
                    } => {
                        let gone = std::mem::take(&mut state.statuses);
                        state.subscribers.notify([VcsUpdate::Provider]);
                        drop(state);
                        drop(gone); // may be big: not under the lock
                    }
                    Change::Added {
                        point: ExtensionPoint::VcsProviders,
                        ..
                    } => state.subscribers.notify([VcsUpdate::Provider]),
                    _ => {}
                }
            }
        }));
        Self {
            registry,
            paths,
            state,
        }
    }

    /// The last snapshot. Reading it takes no lock.
    pub fn statuses(&self) -> Arc<Statuses> {
        lock(&self.state).statuses.clone()
    }

    /// The provider of the registry, if there is one: its commands are in it.
    pub fn provider(&self) -> Option<VcsProvider> {
        let providers = self.registry.all::<VcsProvider>();
        providers.first().map(|entry| entry.value.clone())
    }

    /// What changes from now on.
    pub fn subscribe(&self) -> Updates<VcsUpdate> {
        lock(&self.state).subscribers.add()
    }

    /// `vcs.set-statuses`.
    pub fn set_statuses(&self, provider: &str, statuses: Vec<FileStatus>) -> Result<(), ApiError> {
        self.check(provider)?;
        let mut named = Vec::with_capacity(statuses.len());
        for FileStatus { path, state } in statuses {
            let path = path.trim_end_matches('/');
            named.push((self.paths.name(path)?, state));
        }
        let statuses = Arc::new(Statuses::new(named));
        let mut state = lock(&self.state);
        // It may have been removed since it was found, and nobody would take back what it gave.
        let replaced = match self.registry.find::<VcsProvider>(provider) {
            Some(_) => std::mem::replace(&mut state.statuses, statuses),
            None => statuses,
        };
        state.subscribers.notify([VcsUpdate::Statuses]);
        drop(state);
        drop(replaced); // may be big: not under the lock
        Ok(())
    }

    /// `vcs.bases-changed`.
    pub fn bases_changed(
        &self,
        provider: &str,
        paths: Option<Vec<String>>,
    ) -> Result<(), ApiError> {
        self.check(provider)?;
        let updates = match paths {
            None => vec![VcsUpdate::Bases],
            Some(paths) => {
                let named = paths.iter().map(|path| self.paths.name(path));
                let named: Result<Vec<_>, _> = named.collect();
                named?.into_iter().map(VcsUpdate::Base).collect()
            }
        };
        lock(&self.state).subscribers.notify(updates);
        Ok(())
    }

    fn check(&self, provider: &str) -> Result<(), ApiError> {
        match self.registry.find::<VcsProvider>(provider) {
            Some(_) => Ok(()),
            None => Err(ErrorCode::ContributionUnknown.error(
                format!("version control {provider}"),
                "there is no such provider of version control",
                "the id of the registered `vcs-provider` of the plugin",
                "pass the id of the contribution, or register it first",
            )),
        }
    }
}

/// The statuses and the bases of the service `vcs` of the host; the watched directories are the part of
/// `WatchingVcs` (step 3 of stage 3, docs/decisions/0053), which gives the rest to the store.
impl Vcs for VcsStore {
    fn set_statuses(&self, provider: String, statuses: Vec<FileStatus>) -> Result<(), ApiError> {
        VcsStore::set_statuses(self, &provider, statuses)
    }

    fn bases_changed(&self, provider: String, paths: Option<Vec<String>>) -> Result<(), ApiError> {
        VcsStore::bases_changed(self, &provider, paths)
    }

    /// Not here: a host without a watcher of the system says so.
    fn watch(&self, provider: String, directories: Vec<String>) -> Result<(), ApiError> {
        crate::services::NotConnected.watch(provider, directories)
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, path::Path};

    use futures_lite::future::{block_on, poll_once};

    use super::*;
    use crate::{
        api::Plugin,
        point::TrustLevel,
        testing::{ManualRuntime, handlers, plugin, vcs_provider, wait},
        vcs_watcher::{VcsWatcher, WatchingVcs},
    };

    struct Repository {
        runtime: Arc<ManualRuntime>,
        registry: Registry,
        store: VcsStore,
    }

    impl Repository {
        /// With the provider `a.git`.
        fn new() -> Self {
            let runtime = ManualRuntime::new();
            let registry = Registry::new();
            let store = VcsStore::new(
                registry.clone(),
                Arc::new(ProjectPaths::new(Path::new("/project")).unwrap()),
                &*runtime,
            );
            let repository = Self {
                runtime,
                registry,
                store,
            };
            repository.register();
            repository
        }

        fn register(&self) {
            let plugin = Plugin {
                handlers: handlers(|_| std::future::ready(Ok(()))),
                ..plugin("a", vec![vcs_provider("a.git").into()])
            };
            self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
            self.runtime.run();
        }

        fn set(&self, statuses: &[(&str, FileState)]) {
            let statuses = statuses.iter().map(|(path, state)| FileStatus {
                path: (*path).into(),
                state: *state,
            });
            self.store
                .set_statuses("a.git", statuses.collect())
                .unwrap();
        }

        fn of(&self, path: &str) -> Option<FileState> {
            self.store.statuses().of(path)
        }
    }

    /// GIT-1: a file has its own status; a directory with a change inside is modified; what is in an
    /// ignored directory is ignored, unless it has a status of its own.
    #[test]
    fn git1_files_and_directories_have_the_colors_of_their_statuses() {
        let repository = Repository::new();
        repository.set(&[
            ("src/a/b.ts", FileState::Modified),
            ("src/new.ts", FileState::Added),
            ("docs/draft.md", FileState::Untracked),
            ("node_modules/", FileState::Ignored),
            ("node_modules/kept/index.js", FileState::Modified),
            ("/elsewhere/c.ts", FileState::Conflicted),
            ("/project/lib/d.ts", FileState::Deleted),
        ]);
        let of = |path| repository.of(path);
        assert_eq!(of("src/a/b.ts"), Some(FileState::Modified));
        assert_eq!(of("src/new.ts"), Some(FileState::Added));
        assert_eq!(of("src/a"), Some(FileState::Modified), "a change inside");
        assert_eq!(of("src"), Some(FileState::Modified));
        assert_eq!(of("src/other.ts"), None);
        assert_eq!(
            of("docs"),
            None,
            "an untracked file is not a change of the directory"
        );
        assert_eq!(of("docs/draft.md"), Some(FileState::Untracked));
        assert_eq!(of("node_modules"), Some(FileState::Ignored));
        assert_eq!(of("node_modules/x/y.js"), Some(FileState::Ignored));
        assert_eq!(of("node_modules/kept"), Some(FileState::Modified));
        assert_eq!(of("node_modules/kept/index.js"), Some(FileState::Modified));
        assert_eq!(
            of("lib/d.ts"),
            Some(FileState::Deleted),
            "named as the documents name it"
        );
        assert_eq!(of("lib"), Some(FileState::Modified));
        assert_eq!(of("/elsewhere/c.ts"), Some(FileState::Conflicted));
        assert_eq!(repository.store.statuses().len(), 7);
    }

    /// GIT-1: a snapshot replaces the one before; the readers hear of it.
    #[test]
    fn git1_a_snapshot_replaces_the_last_one() {
        let repository = Repository::new();
        let mut updates = repository.store.subscribe();
        repository.set(&[("a.ts", FileState::Modified)]);
        repository.set(&[("b.ts", FileState::Added)]);
        assert_eq!(repository.of("a.ts"), None);
        assert_eq!(repository.of("b.ts"), Some(FileState::Added));
        assert_eq!(updates.try_next(), BTreeSet::from([VcsUpdate::Statuses]));
        repository.set(&[]);
        assert!(repository.store.statuses().is_empty());
    }

    /// GIT-1: news about the bases name the files as the documents do.
    #[test]
    fn git1_the_readers_hear_which_bases_changed() {
        let repository = Repository::new();
        let mut updates = repository.store.subscribe();
        let store = &repository.store;
        store
            .bases_changed(
                "a.git",
                Some(vec!["/project/src/a.ts".into(), "b.ts".into()]),
            )
            .unwrap();
        store.bases_changed("a.git", None).unwrap();
        assert_eq!(
            wait(updates.next()),
            Some(BTreeSet::from([
                VcsUpdate::Base("src/a.ts".into()),
                VcsUpdate::Base("b.ts".into()),
                VcsUpdate::Bases
            ]))
        );
        let error = store
            .bases_changed("a.git", Some(vec!["../x.ts".into()]))
            .unwrap_err();
        assert_eq!(error.code, "project.outside-root", "{error}");
    }

    /// AG-6: a provider that is not registered is told so; nothing changes.
    #[test]
    fn git1_an_unknown_provider_is_refused() {
        let repository = Repository::new();
        repository.set(&[("a.ts", FileState::Modified)]);
        let store = &repository.store;
        let error = store.set_statuses("b.git", Vec::new());
        let error = error.expect_err("b.git is not registered: its statuses are refused");
        assert_eq!(error.code, "contribution.unknown", "{error}");
        assert_eq!(
            store.bases_changed("b.git", None).unwrap_err().code,
            "contribution.unknown"
        );
        assert_eq!(repository.of("a.ts"), Some(FileState::Modified));
    }

    /// GIT-1: the provider that goes takes its colors with it; the readers hear it come and go.
    #[test]
    fn git1_the_statuses_go_with_the_provider() {
        let repository = Repository::new();
        repository.set(&[("a.ts", FileState::Modified)]);
        let mut updates = repository.store.subscribe();
        repository.registry.unregister("a").unwrap();
        repository.runtime.run();
        assert_eq!(repository.of("a.ts"), None);
        assert_eq!(repository.store.provider(), None);
        assert_eq!(updates.try_next(), BTreeSet::from([VcsUpdate::Provider]));
        repository.register();
        assert_eq!(updates.try_next(), BTreeSet::from([VcsUpdate::Provider]));
        assert_eq!(
            repository
                .store
                .provider()
                .map(|provider| provider.id)
                .as_deref(),
            Some("a.git")
        );
        assert_eq!(block_on(poll_once(updates.next())), None);
    }

    /// The service of the host: statuses and bases here, the watched directories in the watcher of step 3.
    #[test]
    fn git1_the_service_puts_the_store_and_the_watching_together() {
        let repository = Repository::new();
        let calls =
            crate::call::Calls::new(repository.registry.clone(), repository.runtime.clone());
        let paths = Arc::new(ProjectPaths::new(Path::new("/project")).unwrap());
        let watcher = VcsWatcher::without_system(paths, calls, repository.runtime.clone());
        let service = WatchingVcs {
            watcher,
            rest: Arc::new(repository.store.clone()),
        };
        let status = FileStatus {
            path: "a.ts".into(),
            state: FileState::Added,
        };
        service.set_statuses("a.git".into(), vec![status]).unwrap();
        assert_eq!(repository.of("a.ts"), Some(FileState::Added));
        let mut updates = repository.store.subscribe();
        service.bases_changed("a.git".into(), None).unwrap();
        assert_eq!(updates.try_next(), BTreeSet::from([VcsUpdate::Bases]));
        service.watch("a.git".into(), vec![".git".into()]).unwrap();
        let alone = repository
            .store
            .watch("a.git".into(), Vec::new())
            .expect_err("the store alone does not watch: it says that it is not connected");
        assert_eq!(alone.code, "host.not-connected");
    }
}
