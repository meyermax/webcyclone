//! The directories that the provider of version control watches: `vcs.watch` and `vcs-handler.event`
//! (`vcs.wit`, GIT-1, GIT-7). For git they are the directory of git of the project and, for a `git worktree`,
//! the common one, which is outside of the project. The watcher of the project ([`ProjectWatcher`]) never
//! tells about `.git`: this one is the only way to hear of it.
//!
//! The same way as the watcher of the project: the system tells a thread of its own, which only writes the
//! path down; a task of the [`Runtime`] takes what was written down after a short pause, so that a burst
//! such as a rebase is one event, looks at the disk and tells the provider through [`Calls::vcs_event`],
//! where the events that wait are joined. What the provider does not want to hear (`vcs-provider.ignored`,
//! [`vcs::is_ignored`]) is left out. The main thread is never told and never waits (AR-4): `watch` only
//! writes the list down.
//!
//! A directory that is not there (yet) is watched from the nearest directory above it that is, without
//! what is inside of that one: when it appears or disappears, the provider is told to look at it again
//! (`rescan`). The directory above one that is there is watched the same way, so that its removal and its
//! return are seen. Why so: docs/decisions/0053.
//!
//! The system tells nothing of what happened before it watches, and it watches a moment after `watch`: what changed
//! in a directory between the two is looked for on the disk and told as the rest (docs/decisions/0171).
//!
//! [`ProjectWatcher`]: crate::ProjectWatcher

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime},
};

use async_channel::Sender;

use crate::{
    api::{
        errors::ApiError,
        vcs::{DirectoryChange, FileStatus, Vcs, VcsEvent, VcsProvider},
    },
    call::Calls,
    error::ErrorCode,
    lock,
    point::ExtensionPoint,
    project_paths::ProjectPaths,
    registry::Change,
    runtime::Runtime,
    seen::Seen,
    vcs,
    watcher::changed_since,
};

/// How long the watcher waits for more after the first change: as the watcher of the project.
const PAUSE: Duration = Duration::from_millis(50);

/// See the module. A clone is the same watcher; the watching ends when the last one is dropped.
#[derive(Clone)]
pub struct VcsWatcher(Arc<Shared>);

struct Shared {
    paths: Arc<ProjectPaths>,
    calls: Calls,
    /// Whether the system is asked to watch, or only [`VcsWatcher::saw`] tells.
    with_system: bool,
    /// What the providers asked for, by the id of the provider: the directories as they were named. Only
    /// `watch` and the task touch it, for a moment.
    asked: Mutex<Asked>,
    /// What the thread of the system wrote down. Never held while the system is asked something: the
    /// thread of the system waits for it.
    pending: Mutex<Pending>,
    /// What is watched: only the task touches it.
    watching: Mutex<Watching>,
    /// Holds one signal at most.
    signal: Sender<()>,
    /// What the files the system told about were, as the watcher of the project remembers them
    /// (`crate::seen`): a file of which only an extended attribute changed is not told about.
    seen: Mutex<Seen>,
}

#[derive(Default)]
struct Asked {
    providers: BTreeMap<String, Vec<String>>,
    /// When the list changed first since the task looked at it.
    changed: Option<SystemTime>,
}

#[derive(Default)]
struct Pending {
    /// Absolute paths, as the system writes them.
    paths: BTreeSet<PathBuf>,
    /// The system says that it did not tell everything that happened in these and inside of them.
    rescan: BTreeSet<PathBuf>,
    lost: bool,
}

#[derive(Default)]
struct Watching {
    /// By provider, in the order of `watch`.
    providers: BTreeMap<String, Vec<Directory>>,
    /// The watcher of the system, once there is something to watch.
    system: Option<notify::RecommendedWatcher>,
    /// What the system watches: the path and whether everything inside of it too.
    watched: BTreeMap<PathBuf, bool>,
}

/// A directory that a provider named.
#[derive(Clone, Debug)]
struct Directory {
    /// As `watch` named it: the name in the events.
    name: String,
    /// Where it really is, the way the system writes paths: without symbolic links. Of a directory that is
    /// not there, the real path of the nearest one above it with the rest of the names.
    real: PathBuf,
    /// Whether something is there: a directory, or a file such as the `.git` of a `git worktree` that tells
    /// where its directory is.
    exists: bool,
}

impl VcsWatcher {
    /// One that asks the system to watch, from the first directory a provider names.
    pub fn start(paths: Arc<ProjectPaths>, calls: Calls, runtime: Arc<dyn Runtime>) -> Self {
        Self::new(paths, calls, runtime, true)
    }

    /// One that hears only [`VcsWatcher::saw`] and [`VcsWatcher::lost`], at once: for tests on the executor of
    /// GPUI, whose order of tasks a thread of the system would break.
    pub fn without_system(
        paths: Arc<ProjectPaths>,
        calls: Calls,
        runtime: Arc<dyn Runtime>,
    ) -> Self {
        Self::new(paths, calls, runtime, false)
    }

    fn new(
        paths: Arc<ProjectPaths>,
        calls: Calls,
        runtime: Arc<dyn Runtime>,
        with_system: bool,
    ) -> Self {
        let (signal, signals) = async_channel::bounded(1);
        let mut changes = calls.registry().subscribe();
        let shared = Arc::new(Shared {
            paths,
            calls,
            with_system,
            asked: Mutex::default(),
            pending: Mutex::default(),
            watching: Mutex::default(),
            signal,
            seen: Mutex::default(),
        });
        let weak = Arc::downgrade(&shared);
        let timer = runtime.clone();
        runtime.spawn(Box::pin(async move {
            while signals.recv().await.is_ok() {
                if with_system {
                    timer.timer(PAUSE).await;
                }
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                shared.tell();
            }
        }));
        // A provider that is removed watches nothing any more.
        let weak = Arc::downgrade(&shared);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                if let Change::Removed {
                    point: ExtensionPoint::VcsProviders,
                    ..
                } = change
                {
                    lock(&shared.asked)
                        .changed
                        .get_or_insert_with(SystemTime::now);
                    let _ = shared.signal.try_send(());
                }
            }
        }));
        Self(shared)
    }

    /// `vcs.watch`: the directories of the provider from now on, instead of the ones it named before.
    /// Returns at once: the disk is looked at by the task.
    pub fn watch(&self, provider: &str, directories: Vec<String>) -> Result<(), ApiError> {
        let place = format!("version control {provider}");
        if self
            .0
            .calls
            .registry()
            .find::<VcsProvider>(provider)
            .is_none()
        {
            return Err(ErrorCode::ContributionUnknown.error(
                place,
                "there is no provider of version control with this id",
                "the id of a registered vcs-provider contribution",
                "correct the id or register the plugin that has the provider",
            ));
        }
        let mut names = Vec::new();
        for directory in directories {
            // A path of the project or an absolute one, without `..`.
            self.0.paths.absolute(&directory)?;
            if !names.contains(&directory) {
                names.push(directory);
            }
        }
        let mut asked = lock(&self.0.asked);
        match names.is_empty() {
            true => asked.providers.remove(provider),
            false => asked.providers.insert(provider.to_owned(), names),
        };
        asked.changed.get_or_insert_with(SystemTime::now);
        drop(asked);
        let _ = self.0.signal.try_send(());
        Ok(())
    }

    /// As if the system said that something happened to a file or a directory, by its absolute path.
    pub fn saw(&self, path: &Path) {
        self.0.saw(path.to_owned());
    }

    /// As if the system said that it lost some events.
    pub fn lost(&self) {
        self.0.lose();
    }

    /// What the system watches now, and whether with everything inside: for the tests.
    pub fn watched(&self) -> Vec<(PathBuf, bool)> {
        let watching = lock(&self.0.watching);
        watching.watched.clone().into_iter().collect()
    }
}

/// On the thread of the system.
fn heard(shared: &Weak<Shared>, event: notify::Result<notify::Event>) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let event = match event {
        Ok(event) => event,
        Err(_) => return shared.lose(),
    };
    if matches!(event.kind, notify::EventKind::Access(_)) {
        return;
    }
    let mut pending = lock(&shared.pending);
    match event.need_rescan() {
        true => pending.rescan.extend(event.paths),
        false => pending.paths.extend(event.paths),
    }
    drop(pending);
    let _ = shared.signal.try_send(());
}

impl Shared {
    fn saw(&self, path: PathBuf) {
        lock(&self.pending).paths.insert(path);
        let _ = self.signal.try_send(());
    }

    fn lose(&self) {
        lock(&self.pending).lost = true;
        let _ = self.signal.try_send(());
    }

    /// Looks at what was written down and at the disk, and tells the providers.
    fn tell(self: &Arc<Self>) {
        let mut pending = std::mem::take(&mut *lock(&self.pending));
        if self.with_system {
            let mut seen = lock(&self.seen);
            pending
                .paths
                .retain(|path| seen.is_news(path, std::fs::symlink_metadata(path).ok().as_ref()));
        }
        let asked = {
            let mut asked = lock(&self.asked);
            // A provider that is gone watches nothing, also when one with its id comes again.
            let registry = self.calls.registry();
            asked
                .providers
                .retain(|provider, _| registry.find::<VcsProvider>(provider).is_some());
            let changed = asked.changed.take();
            changed.map(|since| (since, asked.providers.clone()))
        };
        let mut watching = lock(&self.watching);
        let mut again: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let since = asked.as_ref().map(|(since, _)| *since);
        if let Some((_, asked)) = asked {
            self.take(&mut watching, asked);
        }
        // Whether a directory appeared or disappeared: the provider looks at it again.
        for (provider, directories) in &mut watching.providers {
            for directory in directories {
                let exists = directory.real.exists();
                if exists != directory.exists {
                    directory.exists = exists;
                    directory.real = real_path(&directory.real);
                    again
                        .entry(provider.clone())
                        .or_default()
                        .push(directory.name.clone());
                }
            }
        }
        if self.with_system {
            let new = self.watch_what_is_named(&mut watching);
            if let Some(since) = since {
                self.look_for_changes(&watching, &new, since, &mut pending.paths);
            }
        }
        let mut changes: BTreeMap<String, Vec<DirectoryChange>> = BTreeMap::new();
        for (provider, directories) in &watching.providers {
            let ignored = match self.calls.registry().find::<VcsProvider>(provider) {
                Some(entry) => entry.value.ignored.clone(),
                None => continue,
            };
            for directory in directories {
                let is_about_it = |path: &PathBuf| {
                    path.starts_with(&directory.real) || directory.real.starts_with(path)
                };
                if pending.lost || pending.rescan.iter().any(is_about_it) {
                    let names = again.entry(provider.clone()).or_default();
                    if !names.contains(&directory.name) {
                        names.push(directory.name.clone());
                    }
                }
                let inside = pending.paths.iter().filter_map(|path| {
                    let relative = path.strip_prefix(&directory.real).ok()?;
                    let relative = relative_name(relative)?;
                    (!vcs::is_ignored(&ignored, &relative)).then_some(relative)
                });
                let paths: Vec<String> = inside.collect();
                if !paths.is_empty() {
                    changes
                        .entry(provider.clone())
                        .or_default()
                        .push(DirectoryChange {
                            directory: directory.name.clone(),
                            paths,
                        });
                }
            }
        }
        let providers: Vec<String> = watching.providers.keys().cloned().collect();
        drop(watching);
        for provider in providers {
            if let Some(changes) = changes.remove(&provider) {
                self.calls.vcs_event(&provider, VcsEvent::Changed(changes));
            }
            if pending.lost {
                self.calls
                    .vcs_event(&provider, VcsEvent::Rescan(Vec::new()));
            } else if let Some(directories) = again.remove(&provider) {
                self.calls
                    .vcs_event(&provider, VcsEvent::Rescan(directories));
            }
        }
    }

    /// The directories that the providers named now: the ones that were named before keep what is known of
    /// them, the others are looked at.
    fn take(&self, watching: &mut Watching, asked: BTreeMap<String, Vec<String>>) {
        let mut providers = BTreeMap::new();
        for (provider, names) in asked {
            if self
                .calls
                .registry()
                .find::<VcsProvider>(&provider)
                .is_none()
            {
                continue;
            }
            let before = watching.providers.remove(&provider).unwrap_or_default();
            let directories = names.into_iter().filter_map(|name| {
                if let Some(known) = before.iter().find(|known| known.name == name) {
                    return Some(known.clone());
                }
                let absolute = self.paths.absolute(&name).ok()?;
                let real = real_path(&absolute);
                let exists = real.exists();
                Some(Directory { name, real, exists })
            });
            providers.insert(provider, directories.collect());
        }
        watching.providers = providers;
    }

    /// Asks the system to watch what the providers named: a directory that is there with everything inside,
    /// the nearest directory above it that is there without. The directories that are watched with everything inside
    /// from now on.
    fn watch_what_is_named(self: &Arc<Self>, watching: &mut Watching) -> Vec<PathBuf> {
        use notify::Watcher as _;

        let mut wanted: BTreeMap<PathBuf, bool> = BTreeMap::new();
        for directory in watching.providers.values().flatten() {
            if directory.exists {
                wanted.insert(directory.real.clone(), true);
            }
            let above = directory
                .real
                .ancestors()
                .skip(1)
                .find(|path| path.is_dir());
            if let Some(above) = above {
                wanted.entry(above.to_owned()).or_insert(false);
            }
        }
        // What a directory with everything inside covers is not watched again.
        let recursive: Vec<PathBuf> = wanted
            .iter()
            .filter(|(_, recursive)| **recursive)
            .map(|(path, _)| path.clone())
            .collect();
        wanted.retain(|path, _| {
            !recursive
                .iter()
                .any(|outer| path != outer && path.starts_with(outer))
        });
        if wanted == watching.watched {
            return Vec::new();
        }
        if watching.system.is_none() {
            let weak = Arc::downgrade(self);
            match notify::recommended_watcher(move |event| heard(&weak, event)) {
                Ok(system) => watching.system = Some(system),
                // The system cannot watch: the provider hears nothing and reads the state when it reads it
                // anyway, as after its own commands. Tried again with the next change of the list.
                Err(_) => return Vec::new(),
            }
        }
        let Some(system) = watching.system.as_mut() else {
            return Vec::new();
        };
        let mut new = Vec::new();
        let before = std::mem::take(&mut watching.watched);
        for (path, recursive) in &before {
            if wanted.get(path) != Some(recursive) {
                let _ = system.unwatch(path);
            }
        }
        for (path, recursive) in &wanted {
            if before.get(path) == Some(recursive) {
                watching.watched.insert(path.clone(), *recursive);
                continue;
            }
            let mode = match recursive {
                true => notify::RecursiveMode::Recursive,
                false => notify::RecursiveMode::NonRecursive,
            };
            // A directory that is gone meanwhile is not watched; the event of its removal, seen from the one
            // above it, makes the task look again.
            if system.watch(path, mode).is_ok() {
                watching.watched.insert(path.clone(), *recursive);
                if *recursive {
                    new.push(path.clone());
                }
            }
        }
        new
    }

    /// What changed in the directories that are watched only from now since the provider asked for them: `found` gets
    /// the files. What the provider does not want to hear is not looked at, with everything inside: in the directory
    /// of git those are the objects.
    fn look_for_changes(
        &self,
        watching: &Watching,
        new: &[PathBuf],
        since: SystemTime,
        found: &mut BTreeSet<PathBuf>,
    ) {
        for (provider, directories) in &watching.providers {
            let Some(provider) = self.calls.registry().find::<VcsProvider>(provider) else {
                continue;
            };
            let is_new =
                |directory: &&Directory| new.iter().any(|new| directory.real.starts_with(new));
            for directory in directories.iter().filter(is_new) {
                let mut inside = vec![directory.real.clone()];
                while let Some(path) = inside.pop() {
                    let Ok(entries) = std::fs::read_dir(&path) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        let (path, Ok(metadata)) = (entry.path(), entry.metadata()) else {
                            continue;
                        };
                        let relative = path.strip_prefix(&directory.real).ok();
                        let relative = relative.and_then(relative_name);
                        if relative
                            .is_none_or(|name| vcs::is_ignored(&provider.value.ignored, &name))
                        {
                            continue;
                        }
                        if metadata.is_dir() {
                            inside.push(path);
                        } else if changed_since(&metadata, since) {
                            found.insert(path);
                        }
                    }
                }
            }
        }
    }
}

/// The path without symbolic links, the way the system writes the paths in its events. Of a path that is
/// not there, the real path of the nearest directory above it with the rest of the names.
fn real_path(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    for above in path.ancestors() {
        if let Ok(real) = above.canonicalize() {
            return rest.iter().rev().fold(real, |path, name| path.join(name));
        }
        if let Some(name) = above.file_name() {
            rest.push(name.to_owned());
        }
    }
    path.to_owned()
}

/// `/` between the names; `None` for the directory itself and for a name that is not Unicode.
fn relative_name(relative: &Path) -> Option<String> {
    let names: Option<Vec<&str>> = relative
        .components()
        .map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    let names = names?;
    (!names.is_empty()).then(|| names.join("/"))
}

/// The service `vcs`: the directories are watched here, the rest is done by `rest` (the statuses and the
/// bases, step 4 of stage 3).
pub struct WatchingVcs {
    pub watcher: VcsWatcher,
    pub rest: Arc<dyn Vcs>,
}

impl Vcs for WatchingVcs {
    fn set_statuses(&self, provider: String, statuses: Vec<FileStatus>) -> Result<(), ApiError> {
        self.rest.set_statuses(provider, statuses)
    }

    fn bases_changed(&self, provider: String, paths: Option<Vec<String>>) -> Result<(), ApiError> {
        self.rest.bases_changed(provider, paths)
    }

    fn watch(&self, provider: String, directories: Vec<String>) -> Result<(), ApiError> {
        self.watcher.watch(&provider, directories)
    }
}

#[cfg(test)]
mod tests;
