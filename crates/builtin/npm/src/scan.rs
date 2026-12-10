//! The packages of the project: every `package.json` of the root and the directories below it, the ones of
//! workspaces too, and the lock files that name the package manager (RUN-2).
//!
//! A background task finds them through the services of the core, one directory at a time, when the plugin
//! is registered; the events of the project keep them up to date without polling. The handler of an event
//! only writes down what happened (it has 50 ms); the task reads the disk (AR-4). The window, the search and
//! the commands look at a snapshot and never wait for the disk; the window waits for the first walk at most
//! [`FIRST_WALK_WAIT`] and shows "Loading…" meanwhile.
//!
//! Limits (docs/decisions/0060): [`MAX_DEPTH`] directories below the root, [`MAX_PACKAGES`] packages,
//! [`MAX_DIRECTORIES`] directories read in a walk; `node_modules`, `.git`, symbolic links and what a
//! `.gitignore` leaves out are not entered.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex},
};

use webcyclone_plugin_api::{
    Host,
    errors::ApiError,
    project::{ChangeKind, EntryKind, FileChange},
    status_bar::ProgressReport,
    texts::{Label, Message},
};

use crate::{
    ignore::{Chain, Rules, is_never_entered},
    manager::Manager,
    package::{PACKAGE_JSON, Package, directory_of},
    tasks::{First, Signal, first, lock},
};

/// How deep below the root a `package.json` is looked for: `a/b/c/d/e/f/g/h/package.json` is found.
pub const MAX_DEPTH: usize = 8;
/// How many packages the window lists. The ones nearer the root come first.
pub const MAX_PACKAGES: usize = 5000;
/// How many directories a walk reads before it stops: a project that is not one of JavaScript may be big.
pub const MAX_DIRECTORIES: usize = 50_000;
/// How long the first answer of the window and of the search waits for the first walk, in milliseconds.
pub const FIRST_WALK_WAIT: u32 = 3000;

const GITIGNORE: &str = ".gitignore";

/// The packages by the path of their `package.json`, and the managers of the directories with lock files.
pub type Packages = BTreeMap<String, Arc<Package>>;
pub type Locks = BTreeMap<String, BTreeSet<Manager>>;

/// What the window, the search and the commands look at.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub packages: Arc<Packages>,
    pub locks: Arc<Locks>,
    /// The name of the directory of the project, for a package at the root without a name.
    pub root_name: String,
    /// The first walk has ended.
    pub complete: bool,
    /// A limit left packages out.
    pub truncated: bool,
}

pub struct Scan {
    state: Mutex<State>,
    /// Notified when a round of the task has ended.
    signal: Signal,
}

#[derive(Default)]
struct State {
    snapshot: Snapshot,
    /// The rules of the `.gitignore` files that were read, by their directory.
    rules: BTreeMap<String, Arc<Rules>>,
    pending: Pending,
    /// The task works or is started.
    working: bool,
}

/// What the events asked for and the task has not done yet.
#[derive(Debug, Default)]
struct Pending {
    everything: bool,
    removed: BTreeSet<String>,
    /// Directories to read with everything in them; a path that is a file is left alone.
    directories: BTreeSet<String>,
    /// Directories whose lock files changed.
    listings: BTreeSet<String>,
    /// `package.json` files to read again.
    files: BTreeSet<String>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        !self.everything
            && self.removed.is_empty()
            && self.directories.is_empty()
            && self.listings.is_empty()
            && self.files.is_empty()
    }
}

impl Scan {
    /// The first walk is to be done: the task starts when the plugin is registered (`at-start`).
    pub fn new() -> Self {
        let state = State {
            pending: Pending {
                everything: true,
                ..Pending::default()
            },
            working: true,
            ..State::default()
        };
        Self {
            state: Mutex::new(state),
            signal: Signal::default(),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        lock(&self.state).snapshot.clone()
    }

    /// The snapshot after the first walk, or the one there is after [`FIRST_WALK_WAIT`].
    pub async fn walked(&self, host: &Host) -> Snapshot {
        loop {
            let generation = self.signal.generation();
            let snapshot = self.snapshot();
            if snapshot.complete {
                return snapshot;
            }
            let changed = self.signal.changed(generation);
            if let First::Right(()) = first(changed, host.background.sleep(FIRST_WALK_WAIT)).await {
                return self.snapshot();
            }
        }
    }

    /// Writes down changes on the disk. `true` when the task has to be started.
    pub fn record(&self, changes: Vec<FileChange>) -> bool {
        let mut state = lock(&self.state);
        for FileChange { path, kind } in changes {
            // What a package manager writes into `node_modules` is not looked at: thousands of events.
            if path.split('/').any(is_never_entered) {
                continue;
            }
            let (directory, name) = path.rsplit_once('/').unwrap_or(("", &path));
            let pending = &mut state.pending;
            match (name, kind) {
                (GITIGNORE, _) => pending.everything = true,
                (PACKAGE_JSON, ChangeKind::Deleted) => {
                    pending.removed.insert(path.clone());
                }
                (PACKAGE_JSON, _) => {
                    pending.files.insert(path.clone());
                }
                (name, _) if Manager::of_lock(name).is_some() => {
                    pending.listings.insert(directory.to_owned());
                }
                // It may be a directory, with packages in it.
                (_, ChangeKind::Created) => {
                    pending.directories.insert(path.clone());
                }
                (_, ChangeKind::Deleted) => {
                    pending.removed.insert(path.clone());
                }
                (_, ChangeKind::Changed) => {}
            }
        }
        start_working(&mut state)
    }

    /// Writes down that files and directories have to be read again; none means all of them.
    pub fn record_rescan(&self, paths: Vec<String>) -> bool {
        let mut state = lock(&self.state);
        if paths.is_empty() {
            state.pending.everything = true;
        }
        for path in paths {
            match path.rsplit('/').next() == Some(PACKAGE_JSON) {
                true => state.pending.files.insert(path),
                false => state.pending.directories.insert(path),
            };
        }
        start_working(&mut state)
    }

    /// Everything again: the command Reload Scripts.
    pub fn record_everything(&self) -> bool {
        let mut state = lock(&self.state);
        state.pending.everything = true;
        start_working(&mut state)
    }

    /// Does what was written down until nothing is left; `changed` is told after each round. The task of the
    /// plugin.
    pub async fn work(&self, host: &Host, changed: impl Fn()) -> Result<(), ApiError> {
        let ended = self.rounds(host, &changed).await;
        if ended.is_err() {
            let mut state = lock(&self.state);
            state.working = false;
            // Without the root nothing is to be found: the window says that the project has no packages.
            state.snapshot.complete = true;
            drop(state);
            self.signal.notify();
            changed();
        }
        ended
    }

    async fn rounds(&self, host: &Host, changed: &impl Fn()) -> Result<(), ApiError> {
        loop {
            let pending = {
                let mut state = lock(&self.state);
                if state.pending.is_empty() {
                    // Under the same lock as the look at what is pending: an event after this starts the task.
                    state.working = false;
                    return Ok(());
                }
                std::mem::take(&mut state.pending)
            };
            match pending.everything {
                true => self.everything(host).await?,
                false => self.part(host, pending).await,
            }
            self.signal.notify();
            changed();
        }
    }

    async fn everything(&self, host: &Host) -> Result<(), ApiError> {
        let root = host.project.root().await;
        let root_name = root.rsplit(['/', '\\']).find(|name| !name.is_empty());
        let root_name = root_name.unwrap_or(&root).to_owned();
        let walked = walk(host, "", Chain::default(), MAX_PACKAGES).await?;
        let mut state = lock(&self.state);
        state.rules = walked.rules;
        state.snapshot = Snapshot {
            packages: Arc::new(walked.packages),
            locks: Arc::new(walked.locks),
            root_name,
            complete: true,
            truncated: walked.truncated,
        };
        Ok(())
    }

    /// The changes of a part of the project.
    async fn part(&self, host: &Host, pending: Pending) {
        let Pending {
            removed,
            directories,
            listings,
            files,
            ..
        } = pending;
        for path in &removed {
            let mut state = lock(&self.state);
            let snapshot = &mut state.snapshot;
            Arc::make_mut(&mut snapshot.packages)
                .retain(|package, _| !is_at_or_below(package, path));
            Arc::make_mut(&mut snapshot.locks)
                .retain(|directory, _| !is_at_or_below(directory, path));
            state
                .rules
                .retain(|directory, _| !is_at_or_below(directory, path));
        }
        for directory in &listings {
            let locks = match host.project.read_directory(directory.clone()).await {
                Ok(entries) => entries
                    .iter()
                    .filter(|entry| entry.kind == EntryKind::File)
                    .filter_map(|entry| Manager::of_lock(&entry.name))
                    .collect(),
                Err(_) => BTreeSet::new(),
            };
            let mut state = lock(&self.state);
            let all = Arc::make_mut(&mut state.snapshot.locks);
            match locks.is_empty() {
                true => all.remove(directory),
                false => all.insert(directory.clone(), locks),
            };
        }
        for directory in &directories {
            let Some(chain) = self.chain_into(directory) else {
                continue; // left out, or too deep
            };
            let room = {
                let state = lock(&self.state);
                let packages = &state.snapshot.packages;
                let below = packages
                    .keys()
                    .filter(|package| is_at_or_below(package, directory));
                MAX_PACKAGES.saturating_sub(packages.len() - below.count())
            };
            let Ok(walked) = walk(host, directory, chain, room).await else {
                continue; // a file, or gone meanwhile
            };
            let mut state = lock(&self.state);
            state.rules.retain(|at, _| !is_at_or_below(at, directory));
            state.rules.extend(walked.rules);
            let snapshot = &mut state.snapshot;
            let packages = Arc::make_mut(&mut snapshot.packages);
            packages.retain(|package, _| !is_at_or_below(package, directory));
            packages.extend(walked.packages);
            let locks = Arc::make_mut(&mut snapshot.locks);
            locks.retain(|at, _| !is_at_or_below(at, directory));
            locks.extend(walked.locks);
            snapshot.truncated |= walked.truncated;
        }
        for path in files {
            if self.chain_into(directory_of(&path)).is_none() {
                continue;
            }
            let package = match host.documents.read(path.clone()).await {
                Ok(text) => Package::read(&text),
                // Gone meanwhile: its event of deletion comes too.
                Err(error) => Package::unreadable(&error.message),
            };
            let mut state = lock(&self.state);
            let snapshot = &mut state.snapshot;
            let is_new = !snapshot.packages.contains_key(&path);
            if is_new && snapshot.packages.len() >= MAX_PACKAGES {
                snapshot.truncated = true;
                continue;
            }
            Arc::make_mut(&mut snapshot.packages).insert(path, Arc::new(package));
        }
    }

    /// The rules that hold inside a directory, if the walk enters it: neither it nor a directory above it is
    /// left out, and it is not too deep.
    fn chain_into(&self, directory: &str) -> Option<Chain> {
        if depth_of(directory) > MAX_DEPTH {
            return None;
        }
        let state = lock(&self.state);
        let mut chain = Chain::default();
        let mut path = String::new();
        let names = directory.split('/').filter(|name| !name.is_empty());
        for name in std::iter::once("").chain(names) {
            if !name.is_empty() {
                let next = join(&path, name);
                if is_never_entered(name) || chain.ignores(&next) {
                    return None;
                }
                path = next;
            }
            if let Some(rules) = state.rules.get(&path) {
                chain = chain.with(&path, rules.clone());
            }
        }
        Some(chain)
    }
}

/// `true` when the task has to be started: there is something to do and it does not work.
fn start_working(state: &mut State) -> bool {
    if state.working || state.pending.is_empty() {
        return false;
    }
    state.working = true;
    true
}

/// What a walk found.
#[derive(Default)]
struct Walked {
    packages: Packages,
    locks: Locks,
    rules: BTreeMap<String, Arc<Rules>>,
    truncated: bool,
}

/// Finds the packages in a directory and below it, the nearer ones first, at most `room` of them. The error
/// is the one of the directory itself.
/// How many directories a walk reads between two reports of its progress (UI-10).
const REPORT_EVERY: usize = 50;

/// A walk of the whole project is an operation of the task, with how many directories it read: the core shows it once
/// it is long (UI-10). The total is not known before the end.
async fn walk(host: &Host, from: &str, chain: Chain, room: usize) -> Result<Walked, ApiError> {
    let is_whole = from.is_empty();
    let report = |read: usize| {
        let folders = Message::new("progress.folders").with("count", read.to_string());
        let _ = host.status_bar.progress(Some(ProgressReport {
            title: Some(Label::Message(Message::new("progress.scan"))),
            detail: (read > 0).then_some(Label::Message(folders)),
            fraction: None,
            stoppable: false,
        }));
    };
    if is_whole {
        report(0);
    }
    let walked = walk_from(host, from, chain, room, |read| {
        if is_whole && read % REPORT_EVERY == 0 {
            report(read);
        }
    })
    .await;
    if is_whole {
        let _ = host.status_bar.progress(None);
    }
    walked
}

async fn walk_from(
    host: &Host,
    from: &str,
    chain: Chain,
    room: usize,
    read_one: impl Fn(usize),
) -> Result<Walked, ApiError> {
    let mut walked = Walked::default();
    let mut queue = VecDeque::from([(from.to_owned(), chain)]);
    let mut read = 0;
    while let Some((directory, mut chain)) = queue.pop_front() {
        if read == MAX_DIRECTORIES {
            walked.truncated = true;
            break;
        }
        let entries = match host.project.read_directory(directory.clone()).await {
            Ok(entries) => entries,
            Err(error) if directory == from => return Err(error),
            Err(_) => continue, // gone meanwhile
        };
        read += 1;
        read_one(read);
        let is_file = |name: &str| {
            let mut entries = entries.iter();
            entries.any(|entry| entry.name == name && entry.kind == EntryKind::File)
        };
        if is_file(GITIGNORE)
            && let Ok(text) = host.documents.read(join(&directory, GITIGNORE)).await
        {
            let rules = Rules::parse(&text);
            if !rules.is_empty() {
                let rules = Arc::new(rules);
                walked.rules.insert(directory.clone(), rules.clone());
                chain = chain.with(&directory, rules);
            }
        }
        let depth = depth_of(&directory);
        let mut below = Vec::new();
        for entry in &entries {
            match entry.kind {
                EntryKind::File => {
                    if let Some(manager) = Manager::of_lock(&entry.name) {
                        walked
                            .locks
                            .entry(directory.clone())
                            .or_default()
                            .insert(manager);
                    }
                }
                EntryKind::Directory
                    if !entry.symbolic_link
                        && depth < MAX_DEPTH
                        && !is_never_entered(&entry.name) =>
                {
                    let path = join(&directory, &entry.name);
                    if !chain.ignores(&path) {
                        below.push(path);
                    }
                }
                EntryKind::Directory | EntryKind::Other => {}
            }
        }
        if is_file(PACKAGE_JSON) {
            match walked.packages.len() < room {
                true => {
                    let path = join(&directory, PACKAGE_JSON);
                    let package = match host.documents.read(path.clone()).await {
                        Ok(text) => Package::read(&text),
                        Err(error) => Package::unreadable(&error.message),
                    };
                    walked.packages.insert(path, Arc::new(package));
                }
                false => walked.truncated = true,
            }
        }
        below.sort();
        queue.extend(below.into_iter().map(|path| (path, chain.clone())));
    }
    Ok(walked)
}

pub fn join(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        directory => format!("{directory}/{name}"),
    }
}

/// How many directories below the root: the root is 0.
fn depth_of(directory: &str) -> usize {
    match directory {
        "" => 0,
        directory => directory.split('/').count(),
    }
}

/// Whether `path` is `at` or inside it.
fn is_at_or_below(path: &str, at: &str) -> bool {
    at.is_empty()
        || path == at
        || path
            .strip_prefix(at)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run2_paths_below_a_directory() {
        assert!(is_at_or_below("packages/a/package.json", "packages"));
        assert!(is_at_or_below("packages", "packages"));
        assert!(!is_at_or_below("packages-old/package.json", "packages"));
        assert!(is_at_or_below("anything", ""));
        assert_eq!(depth_of(""), 0);
        assert_eq!(depth_of("a/b"), 2);
        assert_eq!(join("", "a"), "a");
        assert_eq!(join("a", "b"), "a/b");
    }
}
