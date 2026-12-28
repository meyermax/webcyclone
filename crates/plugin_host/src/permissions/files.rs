//! Files by their real paths (PL-14, docs/decisions/0012, 0078): a symbolic link inside the project that leads out
//! of it is outside, a new file is checked by the real path of its directory, `..` is refused. Finding a real
//! path reads the disk, so it is done on a thread of the project's own, and a call that needs it waits at an
//! `await`: neither the thread that draws nor the threads of the plugins wait for the disk (AR-4).
//!
//! What answers from memory — the open documents, the active editor, the text of a document — is checked by the
//! real path that was found for the document when it was first seen open ([`ProjectFiles::refresh`], before each
//! call of a plugin and before an event about it): the path is not looked at again while it stays open.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::Duration,
};

use webcyclone_core::{
    ProjectPaths,
    api::{
        BoxFuture,
        errors::ApiError,
        manifest::{FileScope, Permissions},
    },
    is_named,
};

use crate::lock;

/// Work for the thread of the disk.
type Job = Box<dyn FnOnce() + Send>;

/// The files of one project as plugins see them. Shared by the plugins of the project.
pub struct ProjectFiles {
    paths: ProjectPaths,
    home: Option<PathBuf>,
    /// Never read or written by a plugin, whatever it is allowed (AG-5, docs/decisions/0084): the data directory
    /// has what a person answered, the trusted projects and the data of every plugin; the directory of the
    /// settings has the settings, the keymap and the global plugins.
    protected: Vec<PathBuf>,
    /// How long the disk takes, besides itself: the seam of a slow disk for the tests.
    delay: Duration,
    disk: OnceLock<async_channel::Sender<Job>>,
    known: Mutex<Known>,
}

/// What was found on the disk and is kept.
#[derive(Default)]
struct Known {
    real_root: Option<PathBuf>,
    /// The real paths of the named places, `~/notes` as written; `None` for one that does not exist.
    places: BTreeMap<String, Option<PathBuf>>,
    /// The real paths of the open documents by their names and the versions they were found at: a document
    /// that has another version by now, such as one read again from the disk, is looked at again
    /// (docs/decisions/0084). `None` for a path that has none (`..`, a directory that does not exist).
    documents: BTreeMap<String, (u32, Option<PathBuf>)>,
    /// The protected directories as given and, once they exist, by their real paths.
    protected: Vec<(PathBuf, Option<PathBuf>)>,
    /// The real paths the last checks of files found, by the names of the files: what a recording of the calls of a
    /// plugin decides `outside` by (AG-10, docs/decisions/0101). At most [`FOUND`].
    found: BTreeMap<String, Option<PathBuf>>,
}

/// How many real paths found by checks are kept: past it they are forgotten all at once, and a recording keeps out
/// the content of a file whose real path it does not know.
const FOUND: usize = 1024;

/// What a check of a file found.
pub(crate) struct Found {
    /// The name the core gives the file: relative to the root for a file of the project.
    pub(crate) name: String,
    pub(crate) real: Result<PathBuf, String>,
}

impl ProjectFiles {
    /// The files of the project at `root`; `protected` are the directories of the application that no plugin
    /// reaches: the one of the data and the one of the settings.
    pub fn new(
        root: &Path,
        protected: impl IntoIterator<Item = PathBuf>,
    ) -> Result<Self, ApiError> {
        Ok(Self {
            paths: ProjectPaths::new(root)?,
            home: std::env::home_dir(),
            protected: protected.into_iter().collect(),
            delay: Duration::ZERO,
            disk: OnceLock::new(),
            known: Mutex::default(),
        })
    }

    /// The disk answers `delay` later: a slow or sleeping disk in the tests of AR-4.
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Another home directory, for the places that start with `~/`.
    pub fn with_home(mut self, home: PathBuf) -> Self {
        self.home = Some(home);
        self
    }

    /// The name of a file as the core names it, or why it is not one.
    pub(crate) fn name(&self, path: &str) -> Result<String, String> {
        if Path::new(path)
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err("the path has `..`".to_owned());
        }
        self.paths.name(path).map_err(|error| error.message)
    }

    /// Runs `work` on the thread of the disk and waits for it at an `await`.
    fn on_disk<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> BoxFuture<'static, Option<T>> {
        let (answer, answered) = async_channel::bounded(1);
        let this = self.clone();
        let job: Job = Box::new(move || {
            if !this.delay.is_zero() {
                thread::sleep(this.delay);
            }
            let _ = answer.try_send(work(&this));
        });
        let sent = self.disk().try_send(job);
        Box::pin(async move {
            sent.ok()?;
            answered.recv().await.ok()
        })
    }

    /// The thread, started by the first job; it ends when the files of the project are dropped.
    fn disk(&self) -> &async_channel::Sender<Job> {
        self.disk.get_or_init(|| {
            let (jobs, received) = async_channel::unbounded::<Job>();
            let started = thread::Builder::new()
                .name("plugin-files".into())
                .spawn(move || {
                    while let Ok(job) = received.recv_blocking() {
                        job();
                    }
                });
            if started.is_err() {
                // Every job is dropped: its call is refused as a file that cannot be found.
                jobs.close();
            }
            jobs
        })
    }

    /// Finds on the disk the real paths of these files, of the root and of the named places of `granted`.
    pub(crate) fn find(
        self: &Arc<Self>,
        paths: Vec<String>,
        granted: Arc<Permissions>,
    ) -> BoxFuture<'static, Vec<Found>> {
        let names: Vec<(String, Result<String, String>)> = paths
            .into_iter()
            .map(|path| {
                let name = self.name(&path);
                (path, name)
            })
            .collect();
        let work = self.on_disk(move |files| {
            files.learn(&granted);
            let found = names.into_iter().map(|(path, name)| match name {
                Ok(name) => {
                    let real = files
                        .paths
                        .absolute(&name)
                        .map_err(|error| error.message)
                        .and_then(|absolute| {
                            real_path(&absolute).map_err(|error| error.to_string())
                        });
                    Found { name, real }
                }
                Err(why) => Found {
                    name: path,
                    real: Err(why),
                },
            });
            let found = found.collect::<Vec<_>>();
            let mut known = lock(&files.known);
            if known.found.len() + found.len() > FOUND {
                known.found.clear();
            }
            for file in &found {
                known
                    .found
                    .insert(file.name.clone(), file.real.as_ref().ok().cloned());
            }
            drop(known);
            found
        });
        Box::pin(async move { work.await.unwrap_or_default() })
    }

    /// The root and the named places of `granted`, found on the disk if they are not known: on the thread of the
    /// disk.
    fn learn(&self, granted: &Permissions) {
        let places: BTreeSet<String> = granted
            .files
            .read
            .iter()
            .chain(&granted.files.write)
            .filter_map(|scope| match scope {
                FileScope::Path(path) => Some(path.clone()),
                FileScope::Project => None,
            })
            .collect();
        let (has_root, unknown): (bool, Vec<String>) = {
            let known = lock(&self.known);
            // A place that was not there is looked for again: the plugin may have made it since, or the person.
            let unknown = places
                .into_iter()
                .filter(|place| known.places.get(place).is_none_or(Option::is_none));
            (known.real_root.is_some(), unknown.collect())
        };
        let root = (!has_root)
            .then(|| fs::canonicalize(self.paths.root()).ok())
            .flatten();
        // A protected directory that did not exist before may by now: its real path is looked for until found.
        let unresolved: Vec<PathBuf> = {
            let known = lock(&self.known);
            let resolved: Vec<&PathBuf> = known
                .protected
                .iter()
                .filter(|(_, real)| real.is_some())
                .map(|(given, _)| given)
                .collect();
            let missing = self
                .protected
                .iter()
                .filter(|place| !resolved.contains(place));
            missing.cloned().collect()
        };
        let protected: Vec<(PathBuf, Option<PathBuf>)> = unresolved
            .into_iter()
            .map(|place| {
                let real = fs::canonicalize(&place).ok();
                (place, real)
            })
            .collect();
        let found: Vec<(String, Option<PathBuf>)> = unknown
            .into_iter()
            .map(|place| {
                let path = match place.strip_prefix("~/") {
                    Some(rest) => self.home.as_ref().map(|home| home.join(rest)),
                    None => Some(PathBuf::from(&place)),
                };
                let real = path.and_then(|path| fs::canonicalize(path).ok());
                (place, real)
            })
            .collect();
        let mut known = lock(&self.known);
        if let Some(root) = root {
            known.real_root = Some(root);
        }
        for (given, real) in protected {
            known.protected.retain(|(known, _)| *known != given);
            known.protected.push((given, real));
        }
        known.places.extend(found);
    }

    /// Before a call of a plugin: the real paths of the open documents that are not known yet or have another
    /// version by now, found now; the ones of the documents that are closed, forgotten.
    pub(crate) fn refresh(
        self: &Arc<Self>,
        open: Vec<(String, u32)>,
        granted: Arc<Permissions>,
    ) -> BoxFuture<'static, ()> {
        let versions: BTreeMap<String, u32> = open
            .iter()
            .filter_map(|(path, version)| Some((self.name(path).ok()?, *version)))
            .collect();
        let unknown: Vec<String> = {
            let mut known = lock(&self.known);
            known
                .documents
                .retain(|name, _| versions.contains_key(name));
            let new = versions.iter().filter(|(name, version)| {
                known
                    .documents
                    .get(*name)
                    .is_none_or(|(known, _)| known != *version)
            });
            new.map(|(name, _)| name.clone()).collect()
        };
        let needs_places = {
            let known = lock(&self.known);
            let named = granted.files.read.iter().chain(&granted.files.write);
            known.real_root.is_none()
                || named.into_iter().any(|scope| match scope {
                    FileScope::Path(path) => !known.places.contains_key(path),
                    FileScope::Project => false,
                })
        };
        if unknown.is_empty() && !needs_places {
            return Box::pin(async {});
        }
        let found = self.find(unknown, granted);
        let this = self.clone();
        Box::pin(async move {
            let found = found.await;
            let mut known = lock(&this.known);
            for Found { name, real } in found {
                let version = versions.get(&name).copied().unwrap_or_default();
                known.documents.insert(name, (version, real.ok()));
            }
        })
    }

    /// The real path that was found for an open document at `version`; `None` while it is not known at that
    /// version.
    pub(crate) fn document(&self, path: &str, version: u32) -> Option<Option<PathBuf>> {
        let name = self.name(path).ok()?;
        let known = lock(&self.known);
        let (found_at, real) = known.documents.get(&name)?;
        (*found_at == version).then(|| real.clone())
    }

    /// The real path found for a document at whatever version it was last seen: for a document that was closed.
    pub(crate) fn last_known(&self, path: &str) -> Option<Option<PathBuf>> {
        let name = self.name(path).ok()?;
        let known = lock(&self.known);
        known.documents.get(&name).map(|(_, real)| real.clone())
    }

    /// Whether `plugin` may reach a real path through `scopes`: it is in one of them — the project by its real root,
    /// a named place by its real path — and not in a place that is closed to plugins ([`Self::closed`]).
    pub(crate) fn allows(
        &self,
        scopes: &[&FileScope],
        real: &Path,
        write: bool,
        plugin: &str,
    ) -> bool {
        self.closed(real, write, plugin).is_none() && self.covers(scopes, real)
    }

    /// Why no plugin reaches `real` (to write it when `write`), whatever it is allowed (AG-5, SEC-1,
    /// docs/decisions/0084):
    /// - the directories of the data and of the settings of WebCyclone: the answers of a person, the trusted
    ///   projects, the data of the plugins, the settings, the keymap, the global plugins;
    /// - a directory `.git` anywhere: its configuration and hooks are programs that git runs, its configuration may
    ///   keep tokens;
    /// - to write: a directory `.webcyclone` anywhere — the settings and the plugins of a project;
    /// - to read: the folder of another plugin in `.webcyclone/plugins`.
    pub(crate) fn closed(&self, real: &Path, write: bool, plugin: &str) -> Option<&'static str> {
        if self.is_protected(real) {
            return Some(
                "is in a directory of WebCyclone — its settings, its plugins, its data — which no plugin reaches",
            );
        }
        let names: Vec<&std::ffi::OsStr> = real
            .components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name),
                _ => None,
            })
            .collect();
        // As the disk compares names, not as they are written: `.GIT` is the same directory on a Mac.
        if names.iter().any(|name| is_named(name, GIT)) {
            return Some(
                "is in a directory of git, whose configuration and hooks are programs that git runs, which no \
                 plugin reaches",
            );
        }
        let in_settings = names.iter().position(|name| is_named(name, SETTINGS))?;
        if write {
            return Some(
                "is in `.webcyclone`, the settings and the plugins of a project, which no plugin changes",
            );
        }
        let rest = &names[in_settings + 1..];
        match rest {
            [folder, owner, ..] if is_named(folder, PLUGINS) && *owner != plugin => {
                Some("is in the folder of another plugin, which no plugin reads")
            }
            _ => None,
        }
    }

    /// The path that `project.absolute-path` is asked for, with the home directory in place of `~/`: the check is of the file
    /// that the answer names. `None`: there is no home directory.
    pub(crate) fn at_home(&self, path: &str) -> Option<String> {
        let absolute = self.paths.at_home(path, self.home.as_deref()).ok()?;
        Some(absolute.to_string_lossy().into_owned())
    }

    /// Why no permission lets the plugin name the file `path`, by its name only: it is in a closed place.
    pub(crate) fn closed_by_name(&self, path: &str, plugin: &str) -> Option<&'static str> {
        let name = self.name(path).ok()?;
        let absolute = self.paths.absolute(&name).ok()?;
        self.closed(&absolute, false, plugin)
    }

    /// Whether a path is in a place of `scopes` and not closed, by its name alone, without the disk: for what only
    /// adds to what the editor shows about a file, such as diagnostics (docs/decisions/0084). A relative name is
    /// in the project; an absolute one in a named place as written, with `~/` for the home directory, or by its
    /// real path once it is known.
    pub(crate) fn covers_by_name(&self, scopes: &[&FileScope], path: &str, plugin: &str) -> bool {
        let Ok(name) = self.name(path) else {
            return false;
        };
        let name = Path::new(&name);
        let absolute = match self.paths.absolute(&name.to_string_lossy()) {
            Ok(absolute) => absolute,
            Err(_) => return false,
        };
        if self.closed(&absolute, false, plugin).is_some() {
            return false;
        }
        let known = lock(&self.known);
        scopes.iter().any(|scope| match scope {
            FileScope::Project => name.is_relative(),
            FileScope::Path(place) => {
                let written = match place.strip_prefix("~/") {
                    Some(rest) => self.home.as_ref().map(|home| home.join(rest)),
                    None => Some(PathBuf::from(place)),
                };
                let real = known.places.get(place).cloned().flatten();
                written.is_some_and(|written| name.starts_with(&written))
                    || real.is_some_and(|real| name.starts_with(&real))
            }
        })
    }

    /// Whether a real path is in a place of `scopes`: the project by its real root, a named place by its real path.
    /// Nothing is in the protected directories.
    fn covers(&self, scopes: &[&FileScope], real: &Path) -> bool {
        if self.is_protected(real) {
            return false;
        }
        let known = lock(&self.known);
        scopes.iter().any(|scope| match scope {
            FileScope::Project => known
                .real_root
                .as_ref()
                .is_some_and(|root| real.starts_with(root)),
            FileScope::Path(place) => known
                .places
                .get(place)
                .and_then(Option::as_ref)
                .is_some_and(|named| real.starts_with(named)),
        })
    }

    /// Whether the file a call names is in the project by its real path, as far as it is known without the disk: the
    /// real path found for an open document — at whatever version it was found —, else the one the last check of a
    /// file of that name found. `None`: not known, or the file has no real path. A link in the project that leads
    /// out of it is outside, as for the checks (AG-10, docs/decisions/0101).
    pub(crate) fn known_in_project(&self, path: &str) -> Option<bool> {
        let name = self.name(path).ok()?;
        let known = lock(&self.known);
        let root = known.real_root.as_ref()?;
        let real = match known.documents.get(&name) {
            Some((_, real)) => real.as_ref(),
            None => known.found.get(&name)?.as_ref(),
        }?;
        Some(real.starts_with(root))
    }

    /// Whether the real path is in the project.
    pub(crate) fn is_in_project(&self, real: &Path) -> bool {
        let known = lock(&self.known);
        known
            .real_root
            .as_ref()
            .is_some_and(|root| real.starts_with(root))
    }

    /// Whether the real path is in a directory no plugin reaches: by the path given, and by its real one.
    pub(crate) fn is_protected(&self, real: &Path) -> bool {
        if self.protected.iter().any(|place| real.starts_with(place)) {
            return true;
        }
        let known = lock(&self.known);
        let reals = known.protected.iter().filter_map(|(_, real)| real.as_ref());
        reals.into_iter().any(|place| real.starts_with(place))
    }
}

/// The directory of git of a repository.
const GIT: &str = ".git";

/// The directory of the settings and the plugins of a project (`core::Paths::project_plugins`).
const SETTINGS: &str = ".webcyclone";

/// The folder of the plugins in it.
const PLUGINS: &str = "plugins";

/// The real path of a file, or of its directory and its name when the file does not exist yet.
pub(crate) fn real_path(path: &Path) -> io::Result<PathBuf> {
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(io::Error::other("the path has `..`"));
    }
    match fs::canonicalize(path) {
        Ok(real) => Ok(real),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(error);
            };
            match fs::symlink_metadata(path) {
                // A symbolic link whose target does not exist: where it leads is not known.
                Ok(_) => Err(io::Error::other("a symbolic link that leads nowhere")),
                Err(_) => Ok(fs::canonicalize(parent)?.join(name)),
            }
        }
        Err(error) => Err(error),
    }
}
