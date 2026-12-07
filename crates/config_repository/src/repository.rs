//! The repository of the configuration (AG-4): a commit for every change of an agent, the edits found before it in
//! a commit of their own, a rollback by a reverse commit, the list of the changes. Everything here waits for the
//! disk and for `git`: it runs on the thread of the queue ([`crate::Changes`]), never on the main thread (AR-4).
//!
//! The rule that keeps the edits of a person out of a rollback (report of the probe of the repository, section 4;
//! docs/decisions/0091, decision 8):
//!
//! 1. **Everything on the disk is committed before anything changes it.** Every operation — a change of an
//!    agent, `changes.commit`, a rollback — first commits what it finds changed (configuration only, `rules`) as
//!    `found`: the edits of a person, of another program, or of an agent that never called `changes.commit`.
//!    A `found` commit is never rolled back here; its edits are in the history whatever happens next.
//! 2. **A change of an agent is only what the agent made.** An action method stages exactly the bytes it wrote
//!    (`hash-object` of its own copy, `update-index`), not the file as it is on the disk a moment later.
//!    `changes.commit` takes the files of the scope the agent names (a plugin or paths); everything else changed
//!    is `found` before it, and so is a file of the scope that a person saved in WebCyclone since the last commit
//!    ([`Repository::saved_by_person`]).
//! 3. **A rollback writes no file a person changed.** It is computed without touching the working tree
//!    (`merge-tree` against the parent of the change); lines of the change that were changed later are a
//!    conflict, refused with the paths and the later changes, and nothing is written. The files are written by
//!    a two-tree `read-tree -m -u`, which refuses to overwrite a file that changed after the `found` commit.
//! 4. **Never** `reset --hard`, `checkout -- .`, `clean`, `stash`, a rewrite of the history.
//!
//! What the rule cannot see: a person who edits the same file of the scope as the agent in another editor
//! between two commits — the bytes are one file, and the agent's `changes.commit` takes them. Their edit is in
//! the history then, but a rollback of the agent's change takes it along.
//!
//! The history is read only as far as an operation needs: the list — the latest N commits; a rollback — the
//! commits from its target to `HEAD` (the probe read the whole history: 636 ms with 1000 changes).

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File},
    io::{self, Read as _},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime},
};

use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors::{self, short},
    git::{Git, Output, Run},
    layout::Layout,
    message::{self, Actor, Kind, Marks},
    rules, saves,
};

/// The file in the directory of git that says the repository is ours.
pub const MARK: &str = "webcyclone";
/// The lock between processes of WebCyclone, in the directory of git.
pub const LOCK: &str = "webcyclone.lock";
/// The copies of what an action method wrote, for `hash-object`.
const BLOBS: &str = "webcyclone-blobs";
/// How many commits a rollback of the last change reads at a time.
const PAGE: usize = 100;
/// The largest settings file read for `git.path`.
const SETTINGS_LIMIT: u64 = 1024 * 1024;

/// What a found commit made: its id, its paths, the paths left out.
type Found = (Option<String>, Vec<String>, Vec<String>);

/// The limits of one operation.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// A file bigger than this is not committed: an agent's change with one is refused, a found one is left out.
    pub file: u64,
    /// How long an operation waits for another process of WebCyclone.
    pub wait: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file: 32 * 1024 * 1024,
            wait: Duration::from_secs(10),
        }
    }
}

/// What the directory of git is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No repository yet: the next change makes one.
    Missing,
    Ready,
    /// `.git` in the directory of the settings that WebCyclone did not make.
    Foreign,
    /// An operation of somebody else is not finished: its name.
    InTheMiddle(&'static str),
    /// `index.lock` is there, this old.
    IndexLocked(Duration),
    /// `HEAD` is not a branch: what it is.
    Broken(String),
}

/// A file an action method wrote (`None` — removed it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub path: String,
    pub bytes: Option<Vec<u8>>,
}

impl Written {
    /// What a file of the working tree has now, for a method that cannot know what it wrote (a command of the
    /// registry that writes the settings itself): the file a moment after, the nearest there is.
    pub fn now(root: &Path, path: &str) -> Result<Self, ApiError> {
        match fs::read(root.join(path)) {
            Ok(bytes) => Ok(Self {
                path: path.to_owned(),
                bytes: Some(bytes),
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self {
                path: path.to_owned(),
                bytes: None,
            }),
            Err(error) => Err(errors::cannot_write(&root.join(path), &error)),
        }
    }
}

/// Which files `changes.commit` takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The folder `plugins/<id>/`.
    Plugin(String),
    /// These files, relative to the directory of the settings.
    Paths(Vec<String>),
}

impl Scope {
    fn holds(&self, path: &str) -> bool {
        match self {
            Self::Plugin(id) => rules::plugin_of(path) == Some(id.as_str()),
            Self::Paths(paths) => paths.iter().any(|own| own == path),
        }
    }
}

/// What an operation committed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The commit of the change; `None` when the change changed no byte.
    pub commit: Option<String>,
    /// The commit the change is made on, after the edits found: a mark to roll back everything after.
    pub before: String,
    /// The first line of the message of the change.
    pub subject: String,
    pub paths: Vec<String>,
    /// The commit of the edits found before it, and their paths.
    pub found: Option<String>,
    pub found_paths: Vec<String>,
    /// Files of the scope of `changes.commit` a person saved in WebCyclone since the last commit: in the found
    /// commit, not in the agent's.
    pub saved_by_person: Vec<String>,
    /// Left out of the found commit: too big, or in a folder that is a repository of its own.
    pub left_out: Vec<String>,
    /// For a rollback: the changes it rolled back, the latest first.
    pub rolled_back: Vec<String>,
}

/// What a rollback takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The newest change of an agent that is in effect.
    Last,
    /// A change by its id or a prefix of at least 7 characters.
    Change(String),
    /// Every change agents made after this commit and that is in effect, the latest first: the configuration as it
    /// was then, with the edits found since. A rollback an agent made after it whose changes are after it too
    /// cancels them and is left alone.
    Since(String),
    /// These changes, the latest first: what the person rolled back a moment ago, made again ("Redo").
    Changes(Vec<String>),
}

/// A change in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub time: SystemTime,
    pub subject: String,
    /// `None`: a commit WebCyclone did not make.
    pub marks: Option<Marks>,
    pub paths: Vec<String>,
    /// The rollback in effect that undoes it.
    pub rolled_back_by: Option<String>,
}

impl Change {
    fn kind(&self) -> Option<Kind> {
        self.marks.as_ref().map(|marks| marks.kind)
    }

    /// A change an agent made: by a method, by `changes.commit`, or a rollback.
    fn is_by_an_agent(&self) -> bool {
        self.marks.as_ref().is_some_and(|marks| {
            matches!(marks.kind, Kind::Agent | Kind::Rollback) && marks.by.is_agent()
        })
    }

    fn rolls_back(&self) -> &[String] {
        match &self.marks {
            Some(marks) if marks.kind == Kind::Rollback => &marks.rolls_back,
            _ => &[],
        }
    }
}

/// A top-level file a rollback wrote whole, and its bytes before (`None`: there was none).
type Replaced = (String, Option<Vec<u8>>);

/// Where the `git` of the repository comes from.
enum Source {
    /// Found once by the caller: the tests.
    Given(Git),
    /// Looked for at the first operation, and again after a failure or when `git.path` changes.
    Search { path_variable: Option<OsString> },
}

/// The repository of the configuration.
pub struct Repository {
    source: Source,
    /// The `git` found and the value of `git.path` it was found with.
    found: Mutex<Option<(Option<String>, Git)>>,
    /// The value of `git.path` the repository goes by: read at the first operation and again when the person saved
    /// `settings.toml` in WebCyclone — never because the file changed otherwise, so that no change an agent makes
    /// decides which program its rollback, or the Undo of the person, runs (review A of stage 5, findings 2 and 3,
    /// docs/decisions/0102). `None` until read.
    git_path: Mutex<Option<Option<String>>>,
    /// The person saved `settings.toml` since `git_path` was read.
    git_path_saved: std::sync::atomic::AtomicBool,
    /// The settings only a person changes (`Changes::close_settings`): a commit or a rollback of an agent that would
    /// change one in `settings.toml` is refused (docs/decisions/0102).
    closed_settings: Mutex<BTreeSet<String>>,
    layout: Layout,
    limits: Limits,
    /// One operation at a time in this process, besides the queue.
    queue: Mutex<()>,
    /// The files a person saved in the editor of WebCyclone since the last operation, as the editor named them.
    saved: Arc<Mutex<BTreeSet<PathBuf>>>,
    /// The real path of the working tree, for the paths the editor names.
    real_work_tree: OnceLock<PathBuf>,
    /// For the tests: runs right before a rollback writes the files.
    #[cfg(test)]
    before_writing: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// For the tests: how many commits `git log` gave so far.
    #[cfg(test)]
    commits_read: std::sync::atomic::AtomicUsize,
}

/// The turn of an operation: the queue of the process and the lock between processes.
struct Turn<'a> {
    _queue: MutexGuard<'a, ()>,
    _lock: File,
    git: Git,
}

impl Repository {
    /// With the `git` given.
    pub fn new(git: Git, layout: Layout) -> Self {
        Self::with_limits(git, layout, Limits::default())
    }

    pub fn with_limits(git: Git, layout: Layout, limits: Limits) -> Self {
        Self::make(Source::Given(git), layout, limits)
    }

    /// Looks for `git` when an operation needs it ([`Git::find`] with `git.path` of the settings and `PATH`).
    pub fn searching(layout: Layout, path_variable: Option<OsString>) -> Self {
        Self::make(Source::Search { path_variable }, layout, Limits::default())
    }

    fn make(source: Source, layout: Layout, limits: Limits) -> Self {
        Self {
            source,
            found: Mutex::new(None),
            git_path: Mutex::new(None),
            git_path_saved: std::sync::atomic::AtomicBool::new(false),
            closed_settings: Mutex::default(),
            layout,
            limits,
            queue: Mutex::new(()),
            saved: Arc::default(),
            real_work_tree: OnceLock::new(),
            #[cfg(test)]
            before_writing: Mutex::new(None),
            #[cfg(test)]
            commits_read: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// For the tests: how many commits the history gave so far.
    #[cfg(test)]
    pub fn commits_read(&self) -> usize {
        self.commits_read.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A seam for the tests: `hook` runs after a rollback is computed and before it writes the files.
    #[cfg(test)]
    pub fn before_writing(&self, hook: impl Fn() + Send + Sync + 'static) {
        *lock(&self.before_writing) = Some(Box::new(hook));
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// WebCyclone wrote this file, or the files of this folder, for a person — the editor saved it, the window
    /// Plugins froze a plugin, the window Settings changed a setting: if it is configuration, it is theirs until the
    /// next operation commits it as found, also when it is in the scope of `changes.commit`. This process knows at
    /// once; the others when the save is written into the directory of git under the lock of the repository, with the
    /// fingerprint of its bytes ([`crate::saves`], review A of stage 5): reads the file and may wait for an operation
    /// of another process — not on the thread that draws; [`Changes::saved_by_person`](crate::Changes) waits for
    /// nothing.
    pub fn saved_by_person(&self, path: &Path) {
        self.saved_in_memory(path);
        self.note_save(path);
    }

    /// The save, for this process only: at once. A save of `settings.toml` by the person may name another `git`
    /// (`git.path`): the next operation reads it.
    pub(crate) fn saved_in_memory(&self, path: &Path) {
        lock(&self.saved).insert(path.to_path_buf());
        let named = path.file_name().is_some_and(|name| name == "settings.toml");
        if named
            && path.parent().is_some_and(|parent| {
                parent == self.layout.work_tree || parent == self.real_work_tree()
            })
        {
            self.git_path_saved
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// The save, for the other processes: written into the directory of git under the lock of the repository. Nothing
    /// when there is no repository yet (the first commit holds what is there) or the path is not configuration.
    pub(crate) fn note_save(&self, path: &Path) {
        let Some(relative) = relative_to(path, self.real_work_tree(), &self.layout.work_tree)
        else {
            return;
        };
        let is_folder = is_plugin_folder(&relative)
            || relative
                .strip_prefix("plugins/")
                .is_some_and(|rest| rest.contains('/'));
        if !(rules::is_configuration(&relative) || is_folder) || !self.layout.git_dir.is_dir() {
            return;
        }
        let Ok(_lock) = lock_between_processes(&self.layout.git_dir.join(LOCK), saves::WAIT) else {
            return;
        };
        let _ = saves::note(&self.layout.git_dir, &self.layout.work_tree, &relative);
    }

    /// The keys of the settings only a person changes, as the caller knows them now: `changes.commit` and a rollback
    /// of an agent that would change one in `settings.toml` are refused (`control.person-only`, docs/decisions/0102).
    pub fn close_settings(&self, keys: BTreeSet<String>) {
        *lock(&self.closed_settings) = keys;
    }

    /// Refused when `after` — the text `settings.toml` would have — gives a setting only a person changes another value
    /// than `before`, the one of `HEAD`.
    fn keeps_closed_settings(
        &self,
        before: Option<&[u8]>,
        after: Option<&[u8]>,
    ) -> Result<(), ApiError> {
        let closed = lock(&self.closed_settings).clone();
        let table = |bytes: Option<&[u8]>| -> toml::Table {
            bytes
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .and_then(|text| text.parse().ok())
                .unwrap_or_default()
        };
        let (before, after) = (table(before), table(after));
        let value = |table: &toml::Table, key: &str| -> Option<toml::Value> {
            let mut parts = key.split('.');
            let first = table.get(parts.next()?)?;
            parts
                .try_fold(first, |value, part| value.get(part))
                .cloned()
        };
        match closed.iter().find(|key| value(&before, key) != value(&after, key)) {
            None => Ok(()),
            Some(key) => Err(ErrorCode::ControlPersonOnly.error(
                format!("setting {key} in settings.toml"),
                format!("the change gives {key} another value, and only a person changes it"),
                "a change of settings.toml that leaves the settings only a person changes as they are",
                format!("put {key} back as it was in settings.toml, then commit; ask the person to change it"),
            )),
        }
    }

    /// Where the editor tells about its saves.
    pub fn person_saves(&self) -> Arc<Mutex<BTreeSet<PathBuf>>> {
        self.saved.clone()
    }

    /// What the directory of git is, from its files: no process.
    pub fn state(&self) -> State {
        let dir = &self.layout.git_dir;
        if !dir.exists() {
            return State::Missing;
        }
        if self.layout.is_inside() && !dir.join(MARK).is_file() {
            return State::Foreign;
        }
        for (name, what) in [
            ("MERGE_HEAD", "a merge"),
            ("CHERRY_PICK_HEAD", "a cherry-pick"),
            ("REVERT_HEAD", "a revert"),
            ("rebase-merge", "a rebase"),
            ("rebase-apply", "a rebase"),
            ("sequencer", "a sequence of picks"),
            ("BISECT_LOG", "a bisect"),
        ] {
            if dir.join(name).exists() {
                return State::InTheMiddle(what);
            }
        }
        if let Ok(metadata) = fs::metadata(dir.join("index.lock")) {
            let age = metadata
                .modified()
                .ok()
                .and_then(|time| time.elapsed().ok())
                .unwrap_or_default();
            return State::IndexLocked(age);
        }
        match fs::read_to_string(dir.join("HEAD")) {
            Ok(head) if head.starts_with("ref: refs/heads/") => State::Ready,
            Ok(head) => State::Broken(format!(
                "HEAD is not a branch: {}",
                message::one_line(&head, 60)
            )),
            // Being made: the mark is there, `git init` not yet (or it was cut); `init` makes it again.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if dir.join(MARK).is_file() {
                    State::Missing
                } else {
                    State::Broken("there is no HEAD".to_owned())
                }
            }
            Err(error) => State::Broken(format!("HEAD cannot be read: {error}")),
        }
    }

    /// Makes the repository if there is none, with what is in the directory as the first commit.
    pub fn ensure(&self) -> Result<(), ApiError> {
        let _turn = self.turn()?;
        Ok(())
    }

    /// Commits the edits found on the disk, if any, also the own edits of agents an operation leaves (for the tests:
    /// no operation of the product does it).
    pub fn record_found(&self) -> Result<Applied, ApiError> {
        let turn = self.turn()?;
        let pending = self.pending(&turn.git)?;
        self.take_saved();
        let (found, found_paths, left_out) = self.commit_found(&turn.git, &pending, &|_| true)?;
        Ok(Applied {
            found,
            found_paths,
            left_out,
            ..Applied::default()
        })
    }

    /// A change of an action method: the edits found are committed first, then `write` writes the files and
    /// says what it wrote, and exactly that is the commit of the agent. `declared` are the paths the method may
    /// write — files, or the folder of a plugin (`plugins/<id>`): one that leads out of the directory through a
    /// symbolic link is refused before anything is written, and a file written outside of them is not committed.
    pub fn change<F>(
        &self,
        by: &Actor,
        method: &str,
        subject: &str,
        declared: &[String],
        write: F,
    ) -> Result<Applied, ApiError>
    where
        F: FnOnce(&Path) -> Result<Vec<Written>, ApiError>,
    {
        let turn = self.turn()?;
        let declared: Vec<String> = declared
            .iter()
            .map(|path| path.trim_end_matches('/').to_owned())
            .collect();
        for path in &declared {
            self.check_inside(path)?;
        }
        let pending = self.pending(&turn.git)?;
        let saved = self.take_saved();
        // The agent's own edits of the plugins it made stay its own, uncommitted: not found (review B, A2).
        let own = self.agents_own(&turn.git, &pending, &saved)?;
        let (found, found_paths, left_out) =
            self.commit_found(&turn.git, &pending, &|path| !own.holds(path))?;
        let before = self.head()?;
        let written = write(&self.layout.work_tree)?;
        for file in &written {
            if !rules::is_configuration(&file.path) {
                return Err(errors::not_configuration(&file.path));
            }
            let is_declared = declared.iter().any(|own| {
                file.path == *own
                    || file
                        .path
                        .strip_prefix(own.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            });
            if !is_declared {
                return Err(errors::not_declared(&file.path, &declared));
            }
            if let Some(bytes) = &file.bytes
                && bytes.len() as u64 > self.limits.file
            {
                return Err(errors::too_big(
                    &file.path,
                    bytes.len() as u64,
                    self.limits.file,
                ));
            }
        }
        let commit = self.commit_written(&turn.git, by, method, subject, &written)?;
        Ok(Applied {
            commit,
            before,
            subject: message::subject(subject),
            paths: written.into_iter().map(|file| file.path).collect(),
            found,
            found_paths,
            left_out,
            ..Applied::default()
        })
    }

    /// `changes.commit`: the files the agent edited itself, in `scope`. What else changed is committed before it
    /// as found, and so is a file of the scope that a person saved in WebCyclone since the last commit.
    pub fn commit_agent(
        &self,
        by: &Actor,
        subject: &str,
        text: &str,
        scope: &Scope,
    ) -> Result<Applied, ApiError> {
        let turn = self.turn()?;
        match scope {
            Scope::Plugin(id) => {
                let folder = format!("{}/{id}", rules::PLUGINS);
                if !is_plugin_folder(&folder) {
                    return Err(errors::not_configuration(&folder));
                }
                self.check_inside(&folder)?;
            }
            Scope::Paths(paths) => {
                for path in paths {
                    self.check_inside(path)?;
                }
            }
        }
        let pending = self.pending(&turn.git)?;
        let saved = self.take_saved();
        // A save names a file, or a folder WebCyclone wrote for the person (`frozen/` of a freeze).
        let is_saved = |path: &str| is_saved(&saved, path);
        let agents = |path: &str| scope.holds(path) && !is_saved(path);
        // Own edits of the agents in other plugins they made stay theirs, uncommitted: not found (review B, A2).
        let others = self.agents_own(&turn.git, &pending, &saved)?;
        // Before anything is committed: the scope must be one the repository can hold.
        for path in pending.iter().filter(|path| agents(path)) {
            if path.ends_with('/') {
                return Err(errors::nested(path));
            }
            let size = fs::symlink_metadata(self.layout.work_tree.join(path))
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            if size > self.limits.file {
                return Err(errors::too_big(path, size, self.limits.file));
            }
        }
        let persons: Vec<String> = pending
            .iter()
            .filter(|path| scope.holds(path) && is_saved(path))
            .cloned()
            .collect();
        let (found, found_paths, left_out) = self.commit_found(&turn.git, &pending, &|path| {
            !agents(path) && !others.holds(path)
        })?;
        let own: Vec<String> = pending.into_iter().filter(|path| agents(path)).collect();
        if own.is_empty() {
            if let Scope::Plugin(id) = scope
                && found_paths.is_empty()
                && !self.layout.work_tree.join(rules::PLUGINS).join(id).is_dir()
            {
                return Err(ErrorCode::PluginNotFound.error(
                    format!("plugin {}", message::one_line(id, 80)),
                    "there is no folder of a global plugin with this id",
                    "the id of a global plugin, the name of its folder in plugins/",
                    "changes.commit takes the folder of a global plugin; a plugin of a project is in the \
                     repository of the project",
                ));
            }
            let mut error = ErrorCode::ChangesNothing.error(
                scope_place(scope),
                "no file of the scope changed since the last commit",
                "edits of the agent in the scope",
                "edit the files first; changes.commit takes the files of one plugin or the paths named",
            );
            if !found_paths.is_empty() {
                error.message.push_str(&format!(
                    "; committed as found edits, not of the agent: {}",
                    message::one_line(&found_paths.join(", "), 400)
                ));
            }
            return Err(error);
        }
        if own.iter().any(|path| path == "settings.toml") {
            let committed = self.blob(&turn.git, "HEAD", "settings.toml")?;
            let file = fs::read(self.layout.work_tree.join("settings.toml")).ok();
            self.keeps_closed_settings(committed.as_deref(), file.as_deref())?;
        }
        let before = self.head()?;
        self.add(&turn.git, &own)?;
        let marks = Marks {
            kind: Kind::Agent,
            by: by.clone(),
            method: Some("changes.commit".into()),
            rolls_back: Vec::new(),
        };
        let commit = self.commit_index(&turn.git, &message::compose(subject, text, &marks))?;
        // The files differ from `HEAD` and their bytes do not: a mode, or a file removed and made again.
        if commit.is_none() {
            return Err(ErrorCode::ChangesNothing.error(
                scope_place(scope),
                "the files of the scope have the bytes of the last commit",
                "edits of the agent in the scope",
                "edit the files first",
            ));
        }
        Ok(Applied {
            commit,
            before,
            subject: message::subject(subject),
            paths: own,
            found,
            found_paths,
            saved_by_person: persons,
            left_out,
            ..Applied::default()
        })
    }

    /// Rolls back changes of agents by one reverse commit. Who may roll back what: an agent — changes of agents and
    /// rollbacks made by agents (a redo); a person — changes of agents and every rollback. Edits found, the first
    /// commit and commits WebCyclone did not make are never rolled back here.
    pub fn rollback(&self, by: &Actor, target: &Target) -> Result<Applied, ApiError> {
        let turn = self.turn()?;
        let git = &turn.git;
        let pending = self.pending(git)?;
        let saved = self.take_saved();
        let own = self.agents_own(git, &pending, &saved)?;
        let (found, found_paths, left_out) =
            self.commit_found(git, &pending, &|path| !own.holds(path))?;
        let (mut targets, history) = self.targets(git, by, target)?;
        // The agent's own edits of a plugin it made are its newest change of that plugin: a rollback of a change of the
        // plugin takes them along, committed as the agent's first; the others stay as they are (review B of stage 5,
        // A2, docs/decisions/0104).
        let touched: BTreeSet<&str> = targets
            .iter()
            .flat_map(|change| {
                change
                    .paths
                    .iter()
                    .filter_map(|path| rules::plugin_of(path))
            })
            .collect();
        let mut along = own;
        along.0.retain(|id, _| touched.contains(id.as_str()));
        for edits in self.commit_agents_own(git, along)?.into_iter().rev() {
            targets.insert(0, edits);
        }
        let head = self.head()?;
        if targets.is_empty() {
            return Err(errors::nothing_to_roll_back(
                "no change of an agent is in effect after that commit",
            ));
        }
        let mut ours = head.clone();
        let mut tree = String::new();
        let mut paths = BTreeSet::new();
        for (number, change) in targets.iter().enumerate() {
            let parent = format!("{}^", change.id);
            let merged = git.run(
                &self.layout,
                Run::read([
                    "merge-tree",
                    "--write-tree",
                    "-z",
                    "--name-only",
                    "--no-messages",
                    &format!("--merge-base={}", change.id),
                    &ours,
                    &parent,
                ]),
            )?;
            let fields: Vec<&[u8]> = merged.stdout.split(|byte| *byte == 0).collect();
            tree = String::from_utf8_lossy(fields.first().copied().unwrap_or_default())
                .trim()
                .to_owned();
            match merged.code {
                Some(0) => {}
                Some(1) => {
                    let conflicted: Vec<String> = fields[1..]
                        .iter()
                        .filter(|field| !field.is_empty())
                        .map(|field| String::from_utf8_lossy(field).into_owned())
                        .collect();
                    return Err(conflict(change, &conflicted, &history));
                }
                _ => {
                    return Err(errors::git_failed(
                        &format!("change {}", short(&change.id)),
                        &format!("git merge-tree: {}", merged.error_text()),
                        "see the words of git; nothing was changed",
                    ));
                }
            }
            paths.extend(change.paths.iter().cloned());
            // The next one is computed against this one: a commit nothing refers to (git 2.41 merges commits).
            if number + 1 < targets.len() {
                let step = git.ok(
                    &self.layout,
                    Run::write([
                        "commit-tree",
                        "--no-gpg-sign",
                        &tree,
                        "-p",
                        &ours,
                        "-m",
                        "webcyclone: a step",
                    ]),
                )?;
                ours = step.text().trim().to_owned();
            }
        }
        let marks = Marks {
            kind: Kind::Rollback,
            by: by.clone(),
            method: Some("changes.rollback".into()),
            rolls_back: targets.iter().map(|change| change.id.clone()).collect(),
        };
        let (subject, text) = match targets.as_slice() {
            [one] => (
                format!("Roll back: {}", one.subject),
                format!("Rolls back {} of {}.", short(&one.id), describe(one)),
            ),
            many => (
                format!("Roll back {} changes", many.len()),
                many.iter()
                    .map(|change| {
                        format!("Rolls back {} of {}.", short(&change.id), describe(change))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
        };
        let shown = message::subject(&subject);
        let message = message::compose(&subject, &text, &marks);
        let made = git.ok(
            &self.layout,
            Run::write([
                "commit-tree",
                "--no-gpg-sign",
                &tree,
                "-p",
                &head,
                "-F",
                "-",
            ])
            .input(message),
        )?;
        let rollback = made.text().trim().to_owned();
        // An agent does not give back, by a rollback, a value of a setting only a person changes.
        if by.is_agent() {
            let now = self.blob(git, &head, "settings.toml")?;
            let after = self.blob(git, &rollback, "settings.toml")?;
            self.keeps_closed_settings(now.as_deref(), after.as_deref())?;
        }
        #[cfg(test)]
        if let Some(hook) = &*lock(&self.before_writing) {
            hook();
        }
        // The settings and the keymap first, whole, by a rename: git writes a file by removing it and making it
        // anew, and the stores that read them would see no file or an empty one for a moment (item 10 of the fixes of
        // review A, docs/decisions/0102). With the index at the new text git leaves them as they are.
        let replaced = self.replace_whole(git, &head, &rollback)?;
        // The files: from the tree of HEAD to the tree of the rollback; a file that is not as the index says (a
        // write after the found commit) stops it before anything is written.
        let updated = git.run(
            &self.layout,
            Run::write(["read-tree", "-m", "-u", &head, &rollback]),
        )?;
        if updated.code != Some(0) {
            self.put_back(git, replaced);
            return Err(errors::changed_meanwhile(&updated.error_text()));
        }
        git.ok(
            &self.layout,
            Run::write([
                "update-ref",
                "-m",
                "webcyclone: rollback",
                "HEAD",
                &rollback,
                &head,
            ]),
        )?;
        Ok(Applied {
            commit: Some(rollback),
            before: head,
            subject: shown,
            paths: paths.into_iter().collect(),
            found,
            found_paths,
            left_out,
            rolled_back: targets.into_iter().map(|change| change.id).collect(),
            ..Applied::default()
        })
    }

    /// Writes the top-level files of the configuration that a rollback from `head` to `rollback` changes and keeps,
    /// each whole by a rename, and gives the index their new text. Returns what they were, for [`Self::put_back`]. A
    /// file that is not what `head` has is a write after the found commit: nothing is written.
    fn replace_whole(
        &self,
        git: &Git,
        head: &str,
        rollback: &str,
    ) -> Result<Vec<Replaced>, ApiError> {
        let mut changed = vec![
            "diff-tree",
            "--name-only",
            "-r",
            "--no-renames",
            head,
            rollback,
            "--",
        ];
        changed.extend(rules::FILES);
        let changed = git.ok(&self.layout, Run::read(changed))?.text();
        let mut replaced = Vec::new();
        for name in changed.lines().filter(|name| rules::FILES.contains(name)) {
            let Some(after) = self.blob(git, rollback, name)? else {
                // Removed: a reader sees the file or none, as with a rename.
                continue;
            };
            let before = self.blob(git, head, name)?;
            let file = self.layout.work_tree.join(name);
            if fs::read(&file).ok() != before {
                self.put_back(git, replaced);
                return Err(errors::changed_meanwhile(&format!(
                    "{name} is not as the last commit has it"
                )));
            }
            let partial = self
                .layout
                .work_tree
                .join(format!(".{name}.webcyclone-{}.tmp", std::process::id()));
            let written = webcyclone_core::write_whole(&file, &partial, &after)
                .map_err(|error| errors::cannot_write(&file, &error));
            if let Err(error) = written {
                self.put_back(git, replaced);
                return Err(error);
            }
            replaced.push((name.to_owned(), before));
            git.ok(
                &self.layout,
                Run::write(["update-index", "--add", "--", name]),
            )?;
        }
        Ok(replaced)
    }

    /// The bytes of `name` in `commit`; `None` when it has no such file.
    fn blob(&self, git: &Git, commit: &str, name: &str) -> Result<Option<Vec<u8>>, ApiError> {
        let found = git.run(
            &self.layout,
            Run::read(["cat-file", "blob", &format!("{commit}:{name}")]),
        )?;
        Ok((found.code == Some(0)).then_some(found.stdout))
    }

    /// The files [`Self::replace_whole`] wrote, back as they were, whole, with the index: the rollback is not made.
    fn put_back(&self, git: &Git, replaced: Vec<Replaced>) {
        for (name, before) in replaced {
            let file = self.layout.work_tree.join(&name);
            match before {
                Some(bytes) => {
                    let partial = self
                        .layout
                        .work_tree
                        .join(format!(".{name}.webcyclone-{}.tmp", std::process::id()));
                    let _ = webcyclone_core::write_whole(&file, &partial, &bytes);
                    let _ = git.ok(
                        &self.layout,
                        Run::write(["update-index", "--add", "--", &name]),
                    );
                }
                None => {
                    let _ = fs::remove_file(&file);
                    let _ = git.ok(
                        &self.layout,
                        Run::write(["update-index", "--remove", "--", &name]),
                    );
                }
            }
        }
    }

    /// The latest `limit` changes, the latest first. A rollback is newer than what it rolls back: the latest
    /// commits say all about themselves, nothing older is read.
    pub fn changes(&self, limit: usize) -> Result<Vec<Change>, ApiError> {
        match self.state() {
            State::Missing => return Ok(Vec::new()),
            State::Broken(why) => return Err(errors::broken(&self.layout, &why)),
            State::Foreign => return Err(errors::foreign(&self.layout.git_dir)),
            // A list reads also while somebody else's operation is not finished.
            State::Ready | State::InTheMiddle(_) | State::IndexLocked(_) => {}
        }
        let git = self.git()?;
        let mut changes = self.log(&git, &[format!("-n{limit}"), "HEAD".to_owned()])?;
        mark_rolled_back(&mut changes);
        Ok(changes)
    }

    // ---- the steps ----

    /// The `git` to run: the one given, or the one found with the `git.path` the repository goes by ([`Self::git_path`]).
    fn git(&self) -> Result<Git, ApiError> {
        let path_variable = match &self.source {
            Source::Given(git) => return Ok(git.clone()),
            Source::Search { path_variable } => path_variable,
        };
        let setting = {
            let mut accepted = lock(&self.git_path);
            let saved = self
                .git_path_saved
                .swap(false, std::sync::atomic::Ordering::SeqCst);
            if accepted.is_none() || saved {
                *accepted = Some(git_path_setting(&self.layout.work_tree));
            }
            accepted.clone().flatten()
        };
        let mut found = lock(&self.found);
        if let Some((with, git)) = &*found
            && *with == setting
        {
            return Ok(git.clone());
        }
        let git = Git::find(setting.as_deref(), path_variable.as_deref())?;
        *found = Some((setting, git.clone()));
        Ok(git)
    }

    fn turn(&self) -> Result<Turn<'_>, ApiError> {
        let queue = lock(&self.queue);
        let git = self.git()?;
        self.check_state()?;
        if !self.layout.git_dir.exists() {
            fs::create_dir_all(&self.layout.git_dir)
                .map_err(|error| errors::cannot_write(&self.layout.git_dir, &error))?;
            // Before anything else: another process that looks now sees a repository of WebCyclone being made.
            write_mark(&self.layout.git_dir)?;
        }
        let lock = lock_between_processes(&self.layout.git_dir.join(LOCK), self.limits.wait)?;
        let turn = Turn {
            _queue: queue,
            _lock: lock,
            git,
        };
        // Another process may have made it, or changed it, while this one waited.
        self.check_state()?;
        if !self.layout.git_dir.join("HEAD").exists() {
            self.init(&turn.git)?;
        }
        Ok(turn)
    }

    fn check_state(&self) -> Result<(), ApiError> {
        match self.state() {
            State::Missing | State::Ready => Ok(()),
            State::Foreign => Err(errors::foreign(&self.layout.git_dir)),
            State::InTheMiddle(what) => Err(errors::in_the_middle(&self.layout, what)),
            State::IndexLocked(age) => Err(errors::index_locked(&self.layout, age)),
            State::Broken(why) => Err(errors::broken(&self.layout, &why)),
        }
    }

    fn init(&self, git: &Git) -> Result<(), ApiError> {
        // No template: no sample hooks, no `info/exclude` of the system, nothing of `GIT_TEMPLATE_DIR`.
        let templates = self.layout.git_dir.join("webcyclone-no-templates");
        fs::create_dir_all(&templates).map_err(|error| errors::cannot_write(&templates, &error))?;
        let mut template = OsString::from("--template=");
        template.push(&templates);
        git.ok(
            &self.layout,
            Run::write([
                "init".into(),
                "-q".into(),
                "--initial-branch=main".into(),
                template,
            ]),
        )?;
        let _ = fs::remove_dir(&templates);
        let info = self.layout.git_dir.join("info");
        fs::create_dir_all(&info).map_err(|error| errors::cannot_write(&info, &error))?;
        fs::write(info.join("exclude"), rules::EXCLUDE)
            .map_err(|error| errors::cannot_write(&info, &error))?;
        write_mark(&self.layout.git_dir)?;
        let pending = self.pending(git)?;
        let (paths, _) = self.committable(&pending, &|_| true);
        if !paths.is_empty() {
            self.add(git, &paths)?;
        }
        let marks = Marks {
            kind: Kind::Initial,
            by: Actor::WebCyclone,
            method: None,
            rolls_back: Vec::new(),
        };
        let message = message::compose("The configuration as it was", "", &marks);
        git.ok(
            &self.layout,
            Run::write([
                "commit",
                "-q",
                "--no-verify",
                "--no-gpg-sign",
                "--allow-empty",
                "-F",
                "-",
            ])
            .input(message),
        )?;
        Ok(())
    }

    /// The working tree without symbolic links, found once.
    fn real_work_tree(&self) -> &Path {
        self.real_work_tree.get_or_init(|| {
            fs::canonicalize(&self.layout.work_tree)
                .unwrap_or_else(|_| self.layout.work_tree.clone())
        })
    }

    /// The files of the configuration a person saved since the last operation, relative to the working tree; the
    /// list is empty after it.
    fn take_saved(&self) -> BTreeSet<String> {
        let saved = std::mem::take(&mut *lock(&self.saved));
        let root = self.real_work_tree();
        let mut taken: BTreeSet<String> = saved
            .into_iter()
            .filter_map(|path| relative_to(&path, root, &self.layout.work_tree))
            .filter(|path| rules::is_configuration(path))
            .collect();
        // The saves of every process, with the bytes they saved (the caller holds the lock of the repository).
        taken.extend(saves::take(&self.layout.git_dir, &self.layout.work_tree));
        taken
    }

    /// The paths of configuration that differ from `HEAD`: changed, new, removed; also the ones a `.gitignore`
    /// hides. A path that ends with `/` is a folder git does not enter: a repository of its own.
    fn pending(&self, git: &Git) -> Result<Vec<String>, ApiError> {
        let output = git.run(
            &self.layout,
            Run::read([
                "status",
                "--porcelain=v2",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
                "--no-renames",
                "--",
                "settings.toml",
                "keymap.toml",
                "plugins",
            ]),
        )?;
        if output.code != Some(0) {
            return Err(errors::broken(
                &self.layout,
                &message::one_line(&output.error_text(), 300),
            ));
        }
        let mut paths = BTreeSet::new();
        for record in output.stdout.split(|byte| *byte == 0) {
            let record = String::from_utf8_lossy(record);
            let path = match record.split_at_checked(2) {
                Some(("1 ", rest)) => rest.splitn(8, ' ').nth(7),
                Some(("u ", rest)) => rest.splitn(10, ' ').nth(9),
                Some(("? ", rest)) | Some(("! ", rest)) => Some(rest),
                _ => None,
            };
            let Some(path) = path else { continue };
            if path.ends_with('/') {
                // A folder git did not enter: a repository of its own, or ignored by a `.gitignore` as a whole.
                self.expand(path, &mut paths);
            } else if rules::is_configuration(path) {
                paths.insert(path.to_owned());
            }
        }
        Ok(paths.into_iter().collect())
    }

    /// The files of configuration in a folder `git status` named without entering it; a folder with `.git` in
    /// it is a repository of its own and stays one entry that ends with `/`.
    fn expand(&self, folder: &str, into: &mut BTreeSet<String>) {
        if rules::plugin_of(folder).is_none() {
            return;
        }
        let directory = self.layout.work_tree.join(folder);
        if directory.join(".git").exists() {
            into.insert(folder.to_owned());
            return;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_directory {
                let below = format!("{folder}{name}/");
                // Hidden folders and packages are not configuration: not entered.
                if rules::is_configuration(&format!("{below}x")) {
                    self.expand(&below, into);
                }
            } else {
                let path = format!("{folder}{name}");
                if rules::is_configuration(&path) {
                    into.insert(path);
                }
            }
        }
    }

    /// What of `pending` may go into a commit for `wanted`, and what is left out.
    fn committable(
        &self,
        pending: &[String],
        wanted: &dyn Fn(&str) -> bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut paths = Vec::new();
        let mut left_out = Vec::new();
        for path in pending.iter().filter(|path| wanted(path)) {
            if path.ends_with('/') {
                left_out.push(path.clone());
                continue;
            }
            let size = fs::symlink_metadata(self.layout.work_tree.join(path))
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            if size > self.limits.file {
                left_out.push(path.clone());
                continue;
            }
            paths.push(path.clone());
        }
        (paths, left_out)
    }

    /// Which pending paths are the own edits of an agent that it has not committed yet (review B of stage 5, finding
    /// A2, docs/decisions/0104): in the folder of a global plugin that an agent made, or that an agent changed last,
    /// and not a file the person saved in WebCyclone since the last operation. They are not found edits: an operation
    /// leaves them as they are, `changes.commit` takes them, a rollback commits them as the agent's first.
    fn agents_own(
        &self,
        git: &Git,
        pending: &[String],
        saved: &BTreeSet<String>,
    ) -> Result<AgentsOwn, ApiError> {
        let mut by_plugin: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for path in pending {
            if path.ends_with('/') || is_saved(saved, path) {
                continue;
            }
            let Some(id) = rules::plugin_of(path) else {
                continue;
            };
            if is_plugin_folder(&format!("{}/{id}", rules::PLUGINS))
                && path.len() > rules::PLUGINS.len() + id.len() + 2
            {
                by_plugin
                    .entry(id.to_owned())
                    .or_default()
                    .push(path.clone());
            }
        }
        let mut own = AgentsOwn::default();
        for (id, paths) in by_plugin {
            if let Some(agent) = self.agent_of_plugin(git, &id)? {
                own.0.insert(id, (agent, paths));
            }
        }
        Ok(own)
    }

    /// The agent whose plugin `id` is: the one who changed its folder last, or else the one who made its folder; `None`
    /// when a person or WebCyclone did — a plugin the person changed last is theirs.
    fn agent_of_plugin(&self, git: &Git, id: &str) -> Result<Option<Actor>, ApiError> {
        let folder = format!("{}/{id}", rules::PLUGINS);
        let head = || "HEAD".to_owned();
        let last = self.log_of(
            git,
            &["-n1".to_owned(), head()],
            std::slice::from_ref(&folder),
        )?;
        let by_an_agent = |change: Change| {
            change
                .is_by_an_agent()
                .then(|| change.marks.map(|marks| marks.by))
                .flatten()
        };
        let Some(last) = last.into_iter().next() else {
            return Ok(None);
        };
        if let Some(agent) = by_an_agent(last) {
            return Ok(Some(agent));
        }
        let made = self.log_of(
            git,
            &["-n1".to_owned(), "--diff-filter=A".to_owned(), head()],
            &[format!("{folder}/plugin.toml")],
        )?;
        Ok(made.into_iter().next().and_then(by_an_agent))
    }

    /// Commits the own edits of agents, the ones of each plugin as a change of its agent: a rollback finds them on the
    /// disk, and they are the agent's newest change of that plugin. The changes made, the latest first.
    fn commit_agents_own(&self, git: &Git, own: AgentsOwn) -> Result<Vec<Change>, ApiError> {
        let mut made = Vec::new();
        for (id, (agent, paths)) in own.0 {
            let (paths, _) = self.committable(&paths, &|_| true);
            if paths.is_empty() {
                continue;
            }
            self.add(git, &paths)?;
            let marks = Marks {
                kind: Kind::Agent,
                by: agent,
                method: Some("changes.commit".to_owned()),
                rolls_back: Vec::new(),
            };
            let subject = format!("Edits of plugin {id}, committed before a rollback");
            if let Some(commit) = self.commit_index(git, &message::compose(&subject, "", &marks))? {
                made.extend(self.log(git, &["-n1".to_owned(), commit])?);
            }
        }
        made.reverse();
        Ok(made)
    }

    fn commit_found(
        &self,
        git: &Git,
        pending: &[String],
        wanted: &dyn Fn(&str) -> bool,
    ) -> Result<Found, ApiError> {
        let (paths, left_out) = self.committable(pending, wanted);
        if paths.is_empty() {
            return Ok((None, Vec::new(), left_out));
        }
        self.add(git, &paths)?;
        let marks = Marks {
            kind: Kind::Found,
            by: Actor::WebCyclone,
            method: None,
            rolls_back: Vec::new(),
        };
        let subject = format!("Edits found: {}", summary(&paths));
        let commit = self.commit_index(git, &message::compose(&subject, "", &marks))?;
        Ok((commit, paths, left_out))
    }

    /// Stages the paths as they are on the disk, removed ones too, ignored by a `.gitignore` or not.
    fn add(&self, git: &Git, paths: &[String]) -> Result<(), ApiError> {
        let mut list = Vec::new();
        for path in paths {
            list.extend_from_slice(path.as_bytes());
            list.push(0);
        }
        git.ok(
            &self.layout,
            Run::write([
                "add",
                "-A",
                "-f",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ])
            .input(list),
        )?;
        Ok(())
    }

    /// Commits the index; `None` when it is the tree of `HEAD`.
    fn commit_index(&self, git: &Git, message: &str) -> Result<Option<String>, ApiError> {
        let output = git.run(
            &self.layout,
            Run::write(["commit", "-q", "--no-verify", "--no-gpg-sign", "-F", "-"])
                .input(message.to_owned()),
        )?;
        match output.code {
            Some(0) => Ok(Some(self.head()?)),
            // Nothing to commit: `git` says so on its standard output.
            Some(1)
                if output.text().contains("nothing") || output.text().contains("no changes") =>
            {
                Ok(None)
            }
            code => Err(errors::git_failed(
                "git commit",
                &format!(
                    "git ended with {code:?}: {} {}",
                    output.text().trim(),
                    output.error_text()
                ),
                "see the words of git; the files are as they were",
            )),
        }
    }

    /// The commit of an action method: exactly the bytes it wrote.
    fn commit_written(
        &self,
        git: &Git,
        by: &Actor,
        method: &str,
        subject: &str,
        written: &[Written],
    ) -> Result<Option<String>, ApiError> {
        let copies = self.layout.git_dir.join(BLOBS);
        fs::create_dir_all(&copies).map_err(|error| errors::cannot_write(&copies, &error))?;
        let mut names = String::new();
        for (number, file) in written.iter().enumerate() {
            if let Some(bytes) = &file.bytes {
                let copy = copies.join(number.to_string());
                fs::write(&copy, bytes).map_err(|error| errors::cannot_write(&copy, &error))?;
                names.push_str(&copy.to_string_lossy());
                names.push('\n');
            }
        }
        let mut ids = Vec::new();
        if !names.is_empty() {
            let hashed = git.ok(
                &self.layout,
                Run::write(["hash-object", "-w", "--no-filters", "--stdin-paths"]).input(names),
            )?;
            ids = hashed.text().lines().map(str::to_owned).collect();
        }
        let _ = fs::remove_dir_all(&copies);
        let mut info = Vec::new();
        let mut ids = ids.into_iter();
        for file in written {
            let (mode, id) = match &file.bytes {
                Some(_) => ("100644", ids.next().unwrap_or_default()),
                None => ("0", "0".repeat(40)),
            };
            info.extend_from_slice(format!("{mode} {id}\t{}", file.path).as_bytes());
            info.push(0);
        }
        git.ok(
            &self.layout,
            Run::write(["update-index", "-z", "--index-info"]).input(info),
        )?;
        let marks = Marks {
            kind: Kind::Agent,
            by: by.clone(),
            method: Some(method.to_owned()),
            rolls_back: Vec::new(),
        };
        self.commit_index(git, &message::compose(subject, "", &marks))
    }

    /// The full id of `HEAD`, read from the files: no process.
    pub fn head(&self) -> Result<String, ApiError> {
        let dir = &self.layout.git_dir;
        let head = fs::read_to_string(dir.join("HEAD"))
            .map_err(|error| errors::broken(&self.layout, &error.to_string()))?;
        let Some(name) = head.trim().strip_prefix("ref: ") else {
            return Ok(head.trim().to_owned());
        };
        if let Ok(id) = fs::read_to_string(dir.join(name)) {
            return Ok(id.trim().to_owned());
        }
        let packed = fs::read_to_string(dir.join("packed-refs")).unwrap_or_default();
        packed
            .lines()
            .filter_map(|line| line.split_once(' '))
            .find(|(_, reference)| *reference == name)
            .map(|(id, _)| id.to_owned())
            .ok_or_else(|| errors::broken(&self.layout, &format!("{name} is missing")))
    }

    /// The commits `git log` gives for these words, the latest first, with their paths; `rolled_back_by` is not
    /// known yet.
    fn log(&self, git: &Git, range: &[String]) -> Result<Vec<Change>, ApiError> {
        self.log_of(git, range, &[])
    }

    /// The same for the commits that change `paths`.
    fn log_of(
        &self,
        git: &Git,
        range: &[String],
        paths: &[String],
    ) -> Result<Vec<Change>, ApiError> {
        let mut arguments = vec![
            "log".to_owned(),
            "-z".into(),
            "--no-renames".into(),
            "--name-only".into(),
            "--format=%x1e%H%x1f%at%x1f%B%x1f".into(),
        ];
        arguments.extend(range.iter().cloned());
        arguments.push("--".into());
        arguments.extend(paths.iter().cloned());
        let output = git.ok(&self.layout, Run::read(arguments))?;
        let changes = parse_log(&output);
        #[cfg(test)]
        self.commits_read
            .fetch_add(changes.len(), std::sync::atomic::Ordering::Relaxed);
        Ok(changes)
    }

    /// The full id of a change named by an agent or a person: at least 7 characters of hexadecimal digits.
    fn resolve(&self, git: &Git, id: &str) -> Result<String, ApiError> {
        let id = id.trim();
        if id.len() < 7 || id.len() > 64 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(errors::unknown_change(id, "no change has this id"));
        }
        let output = git.run(
            &self.layout,
            Run::read([
                "rev-parse",
                "--verify",
                &format!("{}^{{commit}}", id.to_lowercase()),
            ]),
        )?;
        match output.code {
            Some(0) => Ok(output.text().trim().to_owned()),
            _ if output.error_text().contains("ambiguous") => Err(errors::unknown_change(
                id,
                "more than one change begins with this id",
            )),
            _ => Err(errors::unknown_change(id, "no change has this id")),
        }
    }

    /// The commits from the oldest of `ids` to `HEAD`, the latest first, with what rolled each back; an id that is
    /// not among them is not a change of this history.
    fn history_from(&self, git: &Git, ids: &[String]) -> Result<Vec<Change>, ApiError> {
        let mut range = vec!["HEAD".to_owned(), "--not".to_owned()];
        // The parents of each: the history is one line, so this is each of them and everything after it.
        range.extend(ids.iter().map(|id| format!("{id}^@")));
        let mut history = self.log(git, &range)?;
        mark_rolled_back(&mut history);
        for id in ids {
            if !history.iter().any(|change| change.id == *id) {
                return Err(errors::unknown_change(
                    id,
                    "the change is not in the history of the configuration",
                ));
            }
        }
        Ok(history)
    }

    /// The changes a rollback takes, the latest first, and the history it read.
    fn targets(
        &self,
        git: &Git,
        by: &Actor,
        target: &Target,
    ) -> Result<(Vec<Change>, Vec<Change>), ApiError> {
        let may = |change: &Change| -> bool {
            match &change.marks {
                Some(Marks {
                    kind: Kind::Agent, ..
                }) => true,
                Some(Marks {
                    kind: Kind::Rollback,
                    by: rolled_by,
                    ..
                }) => !by.is_agent() || rolled_by.is_agent(),
                _ => false,
            }
        };
        let is_agents_in_effect =
            |change: &Change| change.kind() == Some(Kind::Agent) && change.rolled_back_by.is_none();
        match target {
            Target::Last => {
                let mut read = 0;
                loop {
                    let mut history =
                        self.log(git, &[format!("-n{}", read + PAGE), "HEAD".to_owned()])?;
                    mark_rolled_back(&mut history);
                    if let Some(change) = history.iter().find(|change| is_agents_in_effect(change))
                    {
                        return Ok((vec![change.clone()], history));
                    }
                    if history.len() < read + PAGE {
                        return Err(errors::nothing_to_roll_back(
                            "no change of an agent is in effect",
                        ));
                    }
                    read += PAGE;
                }
            }
            Target::Change(id) => {
                let id = self.resolve(git, id)?;
                let history = self.history_from(git, std::slice::from_ref(&id))?;
                let change = history
                    .iter()
                    .find(|change| change.id == id)
                    .cloned()
                    .unwrap_or_else(|| unreachable!("history_from checked it"));
                if !may(&change) {
                    return Err(not_rollable(&change, by));
                }
                if let Some(rollback) = &change.rolled_back_by {
                    return Err(errors::already_rolled_back(&change.id, rollback));
                }
                Ok((vec![change], history))
            }
            Target::Changes(ids) => {
                let ids = ids
                    .iter()
                    .map(|id| self.resolve(git, id))
                    .collect::<Result<Vec<_>, _>>()?;
                let history = self.history_from(git, &ids)?;
                let mut targets = Vec::new();
                for change in history.iter().filter(|change| ids.contains(&change.id)) {
                    if !may(change) {
                        return Err(not_rollable(change, by));
                    }
                    if let Some(rollback) = &change.rolled_back_by {
                        return Err(errors::already_rolled_back(&change.id, rollback));
                    }
                    targets.push(change.clone());
                }
                Ok((targets, history))
            }
            Target::Since(mark) => {
                let mark = self.resolve(git, mark)?;
                let history = self.history_from(git, std::slice::from_ref(&mark))?;
                let after: Vec<&Change> = history
                    .iter()
                    .take_while(|change| change.id != mark)
                    .collect();
                let is_after = |id: &String| after.iter().any(|change| change.id == *id);
                let mut chosen: BTreeSet<String> = BTreeSet::new();
                for change in &after {
                    if !change.is_by_an_agent() || change.rolled_back_by.is_some() {
                        continue;
                    }
                    let rolls_back = change.rolls_back();
                    // A rollback of changes made after the mark: they cancel each other.
                    if !rolls_back.is_empty() && rolls_back.iter().all(is_after) {
                        continue;
                    }
                    chosen.insert(change.id.clone());
                    // Its changes after the mark come back with it, and are rolled back after it.
                    chosen.extend(rolls_back.iter().filter(|id| is_after(id)).cloned());
                }
                let targets: Vec<Change> = after
                    .iter()
                    .filter(|change| chosen.contains(&change.id))
                    .map(|change| (*change).clone())
                    .collect();
                if let Some(change) = targets.iter().find(|change| !may(change)) {
                    return Err(not_rollable(change, by));
                }
                Ok((targets, history))
            }
        }
    }

    /// The name of a file or a folder of the configuration that `path` writes another way: absolute in the working
    /// tree, with `.` or empty names between its `/`. Never one with `..`. Reads the disk only for the real path of the
    /// working tree.
    fn name_of(&self, path: &str) -> Option<String> {
        let given = Path::new(path);
        let relative = match given.is_absolute() {
            true => {
                let real = self.real_work_tree();
                given
                    .strip_prefix(&self.layout.work_tree)
                    .or_else(|_| given.strip_prefix(real))
                    .ok()?
                    .to_owned()
            }
            false => given.to_owned(),
        };
        let mut names = Vec::new();
        for part in relative.components() {
            match part {
                Component::Normal(name) => names.push(name.to_str()?),
                Component::CurDir => {}
                _ => return None,
            }
        }
        let name = names.join("/");
        let named = rules::is_configuration(&name) || is_plugin_folder(&name);
        (named && name != path).then_some(name)
    }

    /// A path the method declares: it must not lead out of the directory through a symbolic link.
    fn check_inside(&self, path: &str) -> Result<(), ApiError> {
        let relative = Path::new(path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
            || !(rules::is_configuration(path) || is_plugin_folder(path))
        {
            return Err(match self.name_of(path) {
                Some(name) => errors::not_configuration_but(path, &name),
                None => errors::not_configuration(path),
            });
        }
        let root = fs::canonicalize(&self.layout.work_tree)
            .unwrap_or_else(|_| self.layout.work_tree.clone());
        let mut current = self.layout.work_tree.clone();
        for part in relative.components() {
            current.push(part);
            if let Ok(metadata) = fs::symlink_metadata(&current)
                && metadata.file_type().is_symlink()
            {
                let real = fs::canonicalize(&current).unwrap_or_else(|_| current.clone());
                if !real.starts_with(&root) {
                    return Err(errors::outside(path, &real));
                }
            }
        }
        Ok(())
    }
}

/// Writes a file whole, as the core writes the settings: a temporary file beside it, then a rename.
pub fn write_file(root: &Path, path: &str, bytes: &[u8]) -> Result<Written, ApiError> {
    let target = root.join(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| errors::cannot_write(parent, &error))?;
    }
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temporary = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&temporary, bytes).map_err(|error| errors::cannot_write(&temporary, &error))?;
    fs::rename(&temporary, &target).map_err(|error| errors::cannot_write(&target, &error))?;
    Ok(Written {
        path: path.to_owned(),
        bytes: Some(bytes.to_vec()),
    })
}

/// Removes a file.
pub fn remove_file(root: &Path, path: &str) -> Result<Written, ApiError> {
    let target = root.join(path);
    match fs::remove_file(&target) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(errors::cannot_write(&target, &error)),
    }
    Ok(Written {
        path: path.to_owned(),
        bytes: None,
    })
}

/// The commits of `git log -z --name-only --format=%x1e%H%x1f%at%x1f%B%x1f`.
fn parse_log(output: &Output) -> Vec<Change> {
    let mut changes = Vec::new();
    for record in output.stdout.split(|byte| *byte == 0x1e).skip(1) {
        let mut fields = record.splitn(4, |byte| *byte == 0x1f);
        let id = String::from_utf8_lossy(fields.next().unwrap_or_default()).into_owned();
        let time: u64 = String::from_utf8_lossy(fields.next().unwrap_or_default())
            .parse()
            .unwrap_or(0);
        let body = String::from_utf8_lossy(fields.next().unwrap_or_default()).into_owned();
        let names = fields.next().unwrap_or_default();
        let paths = names
            .split(|byte| *byte == 0)
            .map(|name| String::from_utf8_lossy(name).trim_matches('\n').to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        changes.push(Change {
            id,
            time: SystemTime::UNIX_EPOCH + Duration::from_secs(time),
            subject: body.lines().next().unwrap_or_default().to_owned(),
            marks: message::parse(&body),
            paths,
            rolled_back_by: None,
        });
    }
    changes
}

/// Which changes a rollback in effect undoes: the history is the latest first, and a rollback is newer than what
/// it rolls back, so its own state is known first.
fn mark_rolled_back(history: &mut [Change]) {
    let mut in_effect_rollbacks: BTreeMap<String, String> = BTreeMap::new();
    let mut rolled: BTreeSet<String> = BTreeSet::new();
    for change in history.iter_mut() {
        if let Some(by) = in_effect_rollbacks.get(&change.id) {
            change.rolled_back_by = Some(by.clone());
            rolled.insert(change.id.clone());
        }
        if let Some(Marks {
            kind: Kind::Rollback,
            rolls_back,
            ..
        }) = &change.marks
            && !rolled.contains(&change.id)
        {
            for target in rolls_back {
                in_effect_rollbacks.insert(target.clone(), change.id.clone());
            }
        }
    }
}

/// `git.path` of the settings of the user, if it is set to a text.
fn git_path_setting(work_tree: &Path) -> Option<String> {
    let file = File::open(work_tree.join("settings.toml")).ok()?;
    let mut text = String::new();
    file.take(SETTINGS_LIMIT).read_to_string(&mut text).ok()?;
    let table: toml::Table = text.parse().ok()?;
    let value = table.get("git")?.get("path")?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// A path the editor named, relative to the working tree with `/` between its parts; `None` outside of it.
fn relative_to(path: &Path, real_root: &Path, root: &Path) -> Option<String> {
    let real = fs::canonicalize(path).ok().or_else(|| {
        let parent = fs::canonicalize(path.parent()?).ok()?;
        Some(parent.join(path.file_name()?))
    });
    let relative = real
        .as_deref()
        .and_then(|real| real.strip_prefix(real_root).ok())
        .or_else(|| path.strip_prefix(root).ok())?;
    let parts: Option<Vec<&str>> = relative
        .components()
        .map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    Some(parts?.join("/"))
}

fn conflict(change: &Change, conflicted: &[String], history: &[Change]) -> ApiError {
    let later: Vec<&Change> = history
        .iter()
        .take_while(|other| other.id != change.id)
        .filter(|other| other.paths.iter().any(|path| conflicted.contains(path)))
        .collect();
    let named = |changes: &[&Change]| {
        let named: Vec<String> = changes
            .iter()
            .map(|other| format!("{} ({})", short(&other.id), describe(other)))
            .collect();
        message::one_line(&named.join(", "), 400)
    };
    // What an agent can do about each: the later changes of agents it rolls back first; edits found are not an
    // agent's to roll back (review B of stage 5, A2).
    let (of_agents, others): (Vec<&Change>, Vec<&Change>) = later
        .iter()
        .partition(|other| other.kind() == Some(Kind::Agent) && other.rolled_back_by.is_none());
    let fix = match (of_agents.is_empty(), others.is_empty()) {
        (_, false) => format!(
            "{} {} not a change of an agent: the person's edits, or another program's, which no rollback takes \
             along. Ask the person, or write the lines back yourself and commit them with changes.commit; nothing was \
             changed",
            named(&others),
            if others.len() == 1 { "is" } else { "are" }
        ),
        (false, true) => format!(
            "roll back the later changes of agents with it: changes.rollback with `since` set to the change before \
             {} in changes.list takes {} and this one together; nothing was changed",
            short(&change.id),
            named(&of_agents)
        ),
        (true, true) => {
            "write the lines back yourself and commit them with changes.commit, or ask the person; nothing was \
             changed"
                .to_owned()
        }
    };
    ErrorCode::ChangesRollbackConflict.error(
        format!(
            "change {}: {}",
            short(&change.id),
            message::one_line(&conflicted.join(", "), 300)
        ),
        format!(
            "lines this change made were changed later, by {}; a rollback would take those edits along",
            if later.is_empty() {
                "edits found".to_owned()
            } else {
                named(&later)
            }
        ),
        "the lines as the change left them",
        fix,
    )
}

/// The own edits of agents not committed yet, by plugin: its agent and the paths ([`Repository::agents_own`]).
#[derive(Default)]
struct AgentsOwn(BTreeMap<String, (Actor, Vec<String>)>);

impl AgentsOwn {
    fn holds(&self, path: &str) -> bool {
        let of_plugin = rules::plugin_of(path).and_then(|id| self.0.get(id));
        of_plugin.is_some_and(|(_, paths)| paths.iter().any(|own| own == path))
    }
}

/// Whether the person saved `path`, or the folder it is in, in WebCyclone (`frozen/` of a freeze is a folder).
fn is_saved(saved: &BTreeSet<String>, path: &str) -> bool {
    saved.iter().any(|own| {
        path == own
            || path
                .strip_prefix(own.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

fn is_plugin_folder(path: &str) -> bool {
    rules::is_configuration(&format!("{path}/x")) && path.matches('/').count() == 1
}

fn write_mark(git_dir: &Path) -> Result<(), ApiError> {
    fs::write(
        git_dir.join(MARK),
        "This repository is kept by WebCyclone: every change of an agent to the settings, the key bindings and the \
         plugins is a commit here. Do not rewrite its history.\n",
    )
    .map_err(|error| errors::cannot_write(git_dir, &error))
}

fn lock_between_processes(path: &Path, wait: Duration) -> Result<File, ApiError> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|error| errors::cannot_write(path, &error))?;
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < wait => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(50));
            }
            Err(_) => return Err(errors::busy(path, wait)),
        }
    }
}

/// What a change is, in a few words: `agent claude-code settings.set`.
pub fn describe(change: &Change) -> String {
    match &change.marks {
        Some(marks) => match (&marks.kind, &marks.method) {
            (Kind::Found, _) => "edits found".to_owned(),
            (Kind::Initial, _) => "the first commit".to_owned(),
            (_, Some(method)) => format!("{} {method}", marks.by),
            (_, None) => marks.by.to_string(),
        },
        None => "a commit made with git by hand".to_owned(),
    }
}

fn summary(paths: &[String]) -> String {
    let mut groups: Vec<String> = Vec::new();
    for path in paths {
        let group = match rules::plugin_of(path) {
            Some(id) => format!("plugin {id}"),
            None => path.clone(),
        };
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    let shown: Vec<String> = groups.iter().take(4).cloned().collect();
    let more = groups.len().saturating_sub(4);
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

fn scope_place(scope: &Scope) -> String {
    match scope {
        Scope::Plugin(id) => format!("plugin {}", message::one_line(id, 80)),
        Scope::Paths(paths) => message::one_line(&paths.join(", "), 200),
    }
}

fn not_rollable(change: &Change, by: &Actor) -> ApiError {
    let what = describe(change);
    ErrorCode::ChangesNotRollable.error(
        format!("change {}", short(&change.id)),
        format!("{what} cannot be rolled back by {by}"),
        "a change of an agent, or a rollback an agent made",
        "a person changes the files; changes.list says what each change is",
    )
}

/// A lock whose holder panicked is still the lock: what it guards is whole between the steps.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
