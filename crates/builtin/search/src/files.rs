//! The list of the files of the project (NAV-6, NAV-7). A background task builds it when the plugin is
//! registered, one directory at a time through `project.read-directory`, and keeps it up to date with the
//! events of the project. What happened is written down by the handler of the event at once; the disk is
//! read by the task (AR-4: an event has 50 ms).
//!
//! While the list is built, a search looks at what is there and waits for more ([`Files::snapshot`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    future::{Future, poll_fn},
    sync::{Arc, Mutex},
};

use webcyclone_plugin_api::{
    Host,
    errors::ApiError,
    project::{ChangeKind, EntryKind, FileChange},
    status_bar::ProgressReport,
    texts::{Label, Message},
    values::Value,
};

use crate::{
    EXCLUDED, ignored,
    rules::{Chain, EXCLUDE, GIT, GITIGNORE, Rules},
    tasks::{InOrder, Signal, lock},
};

/// Directories that are read at the same time: a slow one does not hold the others back.
const READING_AT_ONCE: usize = 8;

/// While the list is built for the first time, the files found are shown to the searches whenever the walk
/// waits for the disk, and in parts of at most this many: each part wakes the searches that wait.
const PART: usize = 1000;

pub(crate) struct Files {
    state: Mutex<State>,
    /// Notified when files are added and when the list is complete.
    signal: Signal,
}

/// What a search looks at.
pub(crate) struct Snapshot {
    /// Every file of the project that is not left out, in no particular order.
    pub(crate) list: Arc<Vec<Arc<str>>>,
    /// Grows when files leave the list or it is made anew: what a search saw by index is not where it was.
    /// Otherwise the list only grows at its end.
    pub(crate) epoch: u64,
    /// Whether the whole project has been looked at.
    pub(crate) complete: bool,
    /// For [`Files::changed`].
    pub(crate) generation: u64,
}

struct State {
    list: Arc<Vec<Arc<str>>>,
    epoch: u64,
    /// The first walk has ended.
    complete: bool,
    /// The directories that were read and are not left out, the root is the empty path.
    directories: BTreeMap<Box<str>, Directory>,
    /// The rules of `.git/info/exclude`.
    exclude: Option<Arc<Rules>>,
    pending: Pending,
    /// The task works or is started.
    working: bool,
    /// The names that were ignored when the files were read; `None` before that.
    ignored: Option<Vec<String>>,
}

#[derive(Debug, Default)]
struct Directory {
    /// Of its `.gitignore`.
    rules: Option<Arc<Rules>>,
    /// The paths of the files right in it.
    files: BTreeSet<Arc<str>>,
}

/// What the events asked for and the task has not done yet.
#[derive(Debug, Default)]
struct Pending {
    everything: bool,
    removed: BTreeSet<String>,
    /// Directories to read again with everything in them.
    subtrees: BTreeSet<String>,
    /// Directories to read again, without what is in their subdirectories.
    listings: BTreeSet<String>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        !self.everything
            && self.removed.is_empty()
            && self.subtrees.is_empty()
            && self.listings.is_empty()
    }
}

/// The directories of the project as they are known, with [`Snapshot::complete`] and the generation of the moment.
pub(crate) struct Directories {
    pub(crate) paths: Vec<Box<str>>,
    pub(crate) complete: bool,
    pub(crate) generation: u64,
}

/// A directory that was read.
struct Listed {
    path: String,
    directory: Directory,
    /// The rules for what is in it.
    chain: Arc<Chain>,
    subdirectories: Vec<String>,
    /// Of the root.
    exclude: Option<Arc<Rules>>,
}

impl Files {
    /// The first walk is to be done: the task starts when the plugin is registered (`at-start`).
    pub(crate) fn new() -> Self {
        let state = State {
            list: Arc::default(),
            epoch: 0,
            complete: false,
            directories: BTreeMap::new(),
            exclude: None,
            pending: Pending {
                everything: true,
                ..Pending::default()
            },
            working: true,
            ignored: None,
        };
        Self {
            state: Mutex::new(state),
            signal: Signal::default(),
        }
    }

    /// A list that nobody reads before [`Self::wake`]: the one of the libraries ([`crate::libraries`]).
    pub(crate) fn asleep() -> Self {
        let files = Self::new();
        lock(&files.state).working = false;
        files
    }

    /// Somebody needs the list. `true` when its task has to be started: it was never read, or is out of date.
    pub(crate) fn wake(&self) -> bool {
        let mut state = lock(&self.state);
        state.pending.everything && start_working(&mut state)
    }

    /// What is in the directories may be another now: the next one who needs the list has it read again.
    pub(crate) fn outdate(&self) {
        lock(&self.state).pending.everything = true;
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let state = lock(&self.state);
        Snapshot {
            list: state.list.clone(),
            epoch: state.epoch,
            complete: state.complete,
            // Under the lock of the list: a change after this is not missed.
            generation: self.signal.generation(),
        }
    }

    /// The directories that were read, the root is the empty path.
    pub(crate) fn directories(&self) -> Directories {
        let state = lock(&self.state);
        Directories {
            paths: state.directories.keys().cloned().collect(),
            complete: state.complete,
            generation: self.signal.generation(),
        }
    }

    /// Whether the list has a directory, once it is known.
    pub(crate) async fn has_directory(&self, path: &str) -> bool {
        loop {
            let (has, complete, generation) = {
                let state = lock(&self.state);
                let has = state.directories.contains_key(path);
                (has, state.complete, self.signal.generation())
            };
            if has || complete {
                return has;
            }
            self.changed(generation).await;
        }
    }

    /// Completes when something changed after the snapshot with this generation.
    pub(crate) async fn changed(&self, generation: u64) {
        self.signal.changed(generation).await;
    }

    /// Writes down changes on the disk. `true` when the task has to be started.
    pub(crate) fn record(&self, changes: Vec<FileChange>) -> bool {
        let mut state = lock(&self.state);
        for FileChange { path, kind } in changes {
            let directory = parent(&path).to_owned();
            if name(&path) == GITIGNORE {
                state.pending.subtrees.insert(directory.clone());
            }
            match kind {
                ChangeKind::Created => {
                    state.pending.listings.insert(directory);
                }
                ChangeKind::Deleted => {
                    state.pending.removed.insert(path);
                }
                ChangeKind::Changed => {}
            }
        }
        start_working(&mut state)
    }

    /// Whether the files were read, or are read now, with these names ignored. Before the first reading there is nothing to
    /// read again.
    pub(crate) fn were_read_with(&self, ignored: &[String]) -> bool {
        let state = lock(&self.state);
        state
            .ignored
            .as_deref()
            .is_none_or(|known| known == ignored)
    }

    /// Writes down that files and directories have to be read again; none means all of them.
    pub(crate) fn record_rescan(&self, paths: Vec<String>) -> bool {
        let mut state = lock(&self.state);
        match paths.is_empty() {
            true => state.pending.everything = true,
            false => state.pending.subtrees.extend(paths),
        }
        start_working(&mut state)
    }

    /// Does what was written down, until nothing is left. The task of the plugin.
    pub(crate) async fn work(&self, host: &Host) -> Result<(), ApiError> {
        let ended = self.work_rounds(host).await;
        if ended.is_err() {
            let mut state = lock(&self.state);
            state.working = false;
            if !state.complete {
                // Without the root nothing more is to be found: the searches end with what they have.
                state.complete = true;
                drop(state);
                self.signal.notify();
            }
        }
        ended
    }

    async fn work_rounds(&self, host: &Host) -> Result<(), ApiError> {
        loop {
            let pending = {
                let mut state = lock(&self.state);
                if state.pending.is_empty() {
                    // Under the same lock as the look at what is pending: an event that comes after this
                    // starts the task again.
                    state.working = false;
                    return Ok(());
                }
                std::mem::take(&mut state.pending)
            };
            let ignored = ignored(host);
            let excluded = match host.settings.get(EXCLUDED.into()) {
                Ok(Value::Texts(lines)) => lines,
                _ => Vec::new(),
            };
            // A line of the person may bring back what is ignored: it comes later.
            let lines: Vec<String> = ignored.iter().cloned().chain(excluded).collect();
            let excluded = Rules::excluded(&lines);
            lock(&self.state).ignored = Some(ignored);
            let walker = Walker {
                host,
                leaves_out: true,
                excluded,
            };
            if pending.everything {
                // Covers the rest of what was asked.
                self.walk_everything(&walker).await?;
                continue;
            }
            self.remove(&pending.removed);
            let subtrees = outermost(&pending.subtrees);
            for path in &subtrees {
                self.read_subtree(&walker, path).await?;
            }
            let covered = |path: &String| subtrees.iter().any(|top| is_inside(path, top));
            for path in pending.listings.iter().filter(|path| !covered(path)) {
                self.read_listing(&walker, path).await?;
            }
        }
    }

    /// Reads everything in the directories that `tops` finds, also what the rules of the project leave out, until
    /// nobody asks for more. The task of a list that was [`Self::asleep`].
    pub(crate) async fn work_on<T: Future<Output = Vec<String>>>(
        &self,
        host: &Host,
        tops: impl Fn() -> T,
    ) {
        let walker = Walker {
            host,
            leaves_out: false,
            excluded: None,
        };
        loop {
            {
                let mut state = lock(&self.state);
                if !std::mem::take(&mut state.pending.everything) {
                    state.working = false;
                    return;
                }
            }
            let tops = tops().await;
            // A directory that cannot be read is left out: most packages have none of their own.
            if lock(&self.state).complete {
                let mut found = Collected::default();
                for top in &tops {
                    let _ = walker.walk(top, Arc::default(), &mut found).await;
                }
                self.replace(found);
            } else {
                let mut shown = Shown {
                    files: self,
                    found: Vec::new(),
                    count: 0,
                };
                for top in &tops {
                    let _ = walker.walk(top, Arc::default(), &mut shown).await;
                }
                shown.publish();
                lock(&self.state).complete = true;
            }
            self.signal.notify();
        }
    }

    /// The first walk shows the files as it finds them; another one replaces the list when it is done.
    async fn walk_everything(&self, walker: &Walker<'_>) -> Result<(), ApiError> {
        // A walk of the whole project is an operation of the task while it goes on; the core shows it once it is long
        // (UI-10). How many files there are is known only at the end.
        let listing = Message::new("progress.listing");
        let _ = walker.host.status_bar.progress(Some(ProgressReport {
            title: Some(Label::Message(listing)),
            detail: None,
            fraction: None,
            stoppable: false,
        }));
        let walked = self.walk_all(walker).await;
        let _ = walker.host.status_bar.progress(None);
        walked
    }

    async fn walk_all(&self, walker: &Walker<'_>) -> Result<(), ApiError> {
        let is_first = !lock(&self.state).complete;
        if is_first {
            let mut shown = Shown {
                files: self,
                found: Vec::new(),
                count: 0,
            };
            walker.walk("", Arc::default(), &mut shown).await?;
            shown.publish();
            lock(&self.state).complete = true;
            self.signal.notify();
            return Ok(());
        }
        let mut found = Collected::default();
        walker.walk("", Arc::default(), &mut found).await?;
        self.replace(found);
        self.signal.notify();
        Ok(())
    }

    /// What another walk of everything found takes the place of what is there.
    fn replace(&self, found: Collected) {
        let mut state = lock(&self.state);
        let mut list = Vec::new();
        let mut directories = BTreeMap::new();
        for listed in found.0 {
            list.extend(listed.directory.files.iter().cloned());
            if listed.exclude.is_some() {
                state.exclude = listed.exclude;
            }
            directories.insert(listed.path.into_boxed_str(), listed.directory);
        }
        state.list = Arc::new(list);
        state.directories = directories;
        state.epoch += 1;
    }

    /// Takes deleted files and directories out of the list.
    fn remove(&self, removed: &BTreeSet<String>) {
        if removed.is_empty() {
            return;
        }
        let mut state = lock(&self.state);
        let mut gone = HashSet::new();
        for path in removed {
            take_subtree(&mut state, path, &mut gone);
            let directory = state.directories.get_mut(parent(path));
            if let Some(file) = directory.and_then(|directory| directory.files.take(path.as_str()))
            {
                gone.insert(file);
            }
        }
        drop_files(&mut state, &gone);
        drop(state);
        self.signal.notify();
    }

    /// Reads a directory again with everything in it: its `.gitignore` changed or too much happened in it.
    async fn read_subtree(&self, walker: &Walker<'_>, path: &str) -> Result<(), ApiError> {
        if path.is_empty() {
            return self.walk_everything(walker).await;
        }
        let chain = {
            let state = lock(&self.state);
            if !state.directories.contains_key(parent(path)) {
                return Ok(()); // it is in a directory that is left out or gone
            }
            match state.directories.contains_key(path) {
                true => Some(chain_above(&state, path)),
                false => None,
            }
        };
        let Some(chain) = chain else {
            // A file, or a directory that is new: what is next to it tells.
            return self.read_listing(walker, parent(path)).await;
        };
        let mut found = Collected::default();
        // An error of the top directory: it is gone or cannot be read, so nothing of it is in the list.
        let _ = walker.walk(path, chain, &mut found).await;
        let found = found.0;
        let mut state = lock(&self.state);
        let mut gone = HashSet::new();
        take_subtree(&mut state, path, &mut gone);
        let mut added = Vec::new();
        for listed in &found {
            for file in &listed.directory.files {
                if !gone.remove(file) {
                    added.push(file.clone());
                }
            }
        }
        drop_files(&mut state, &gone);
        Arc::make_mut(&mut state.list).extend(added);
        for listed in found {
            state
                .directories
                .insert(listed.path.into(), listed.directory);
        }
        drop(state);
        self.signal.notify();
        Ok(())
    }

    /// Reads one directory again: something was created in it. A new subdirectory is read with everything
    /// in it, what is not there any more leaves the list.
    async fn read_listing(&self, walker: &Walker<'_>, path: &str) -> Result<(), ApiError> {
        let chain = {
            let state = lock(&self.state);
            if !state.directories.contains_key(path) {
                return Ok(()); // left out, gone, or new and read with its parent
            }
            chain_above(&state, path)
        };
        let Ok(listed) = walker.list(path.to_owned(), chain).await else {
            let removed = BTreeSet::from([path.to_owned()]);
            self.remove(&removed);
            return Ok(());
        };
        let (new_directories, gone) = {
            let mut state = lock(&self.state);
            let state = &mut *state;
            let mut gone = HashSet::new();
            // Subdirectories that are not there any more.
            let known: Vec<Box<str>> = children(&state.directories, path).collect();
            for child in known {
                if !listed.subdirectories.iter().any(|now| **now == *child) {
                    take_subtree(state, &child, &mut gone);
                }
            }
            let new_directories: Vec<String> = listed
                .subdirectories
                .iter()
                .filter(|child| !state.directories.contains_key(child.as_str()))
                .cloned()
                .collect();
            let directory = state.directories.entry(path.into()).or_default();
            let before = std::mem::replace(&mut directory.files, listed.directory.files);
            directory.rules = listed.directory.rules;
            let mut added = Vec::new();
            for file in &directory.files {
                if !before.contains(file) {
                    added.push(file.clone());
                }
            }
            gone.extend(
                before
                    .into_iter()
                    .filter(|file| !directory.files.contains(file)),
            );
            drop_files(state, &gone);
            Arc::make_mut(&mut state.list).extend(added);
            (new_directories, gone)
        };
        drop(gone);
        self.signal.notify();
        for child in new_directories {
            let mut found = Collected::default();
            let _ = walker.walk(&child, listed.chain.clone(), &mut found).await;
            let mut state = lock(&self.state);
            for listed in found.0 {
                let list = Arc::make_mut(&mut state.list);
                list.extend(listed.directory.files.iter().cloned());
                state
                    .directories
                    .insert(listed.path.into(), listed.directory);
            }
            drop(state);
            self.signal.notify();
        }
        Ok(())
    }
}

/// Where a walk puts the directories it has read.
trait Found: Send {
    fn listed(&mut self, listed: Listed);

    /// The walk waits for the disk.
    fn waiting(&mut self) {}
}

/// All of them, for the end of the walk.
#[derive(Default)]
struct Collected(Vec<Listed>);

impl Found for Collected {
    fn listed(&mut self, listed: Listed) {
        self.0.push(listed);
    }
}

/// Shown to the searches whenever the walk waits, and every [`PART`] files.
struct Shown<'a> {
    files: &'a Files,
    found: Vec<Listed>,
    count: usize,
}

impl Shown<'_> {
    fn publish(&mut self) {
        if self.found.is_empty() {
            return;
        }
        let mut state = lock(&self.files.state);
        let state = &mut *state;
        let list = Arc::make_mut(&mut state.list);
        for listed in self.found.drain(..) {
            list.extend(listed.directory.files.iter().cloned());
            if listed.exclude.is_some() {
                state.exclude = listed.exclude;
            }
            state
                .directories
                .insert(listed.path.into(), listed.directory);
        }
        self.count = 0;
        self.files.signal.notify();
    }
}

impl Found for Shown<'_> {
    fn listed(&mut self, listed: Listed) {
        self.count += listed.directory.files.len();
        self.found.push(listed);
        if self.count >= PART {
            self.publish();
        }
    }

    fn waiting(&mut self) {
        self.publish();
    }
}

/// Starts the task unless it works.
fn start_working(state: &mut State) -> bool {
    !std::mem::replace(&mut state.working, true)
}

/// Takes a directory and everything below it out of the directories; their files go to `gone`.
fn take_subtree(state: &mut State, path: &str, gone: &mut HashSet<Arc<str>>) {
    let below: Vec<Box<str>> = subtree(&state.directories, path).collect();
    for directory in below {
        if let Some(directory) = state.directories.remove(&directory) {
            gone.extend(directory.files);
        }
    }
}

fn drop_files(state: &mut State, gone: &HashSet<Arc<str>>) {
    if gone.is_empty() {
        return;
    }
    Arc::make_mut(&mut state.list).retain(|file| !gone.contains(file));
    state.epoch += 1;
}

/// The directory and the ones below it.
fn subtree<'a>(
    directories: &'a BTreeMap<Box<str>, Directory>,
    path: &'a str,
) -> impl Iterator<Item = Box<str>> + 'a {
    let itself = directories.get_key_value(path).map(|(key, _)| key.clone());
    let below = match path {
        "" => directories
            .keys()
            .filter(|key| !key.is_empty())
            .cloned()
            .collect(),
        path => {
            // Between `path/` and `path0`: `0` comes right after `/`.
            let start = format!("{path}/");
            let end = format!("{path}0");
            let range = directories.range::<str, _>((
                std::ops::Bound::Included(start.as_str()),
                std::ops::Bound::Excluded(end.as_str()),
            ));
            range.map(|(key, _)| key.clone()).collect::<Vec<_>>()
        }
    };
    itself.into_iter().chain(below)
}

/// The subdirectories right in a directory.
fn children<'a>(
    directories: &'a BTreeMap<Box<str>, Directory>,
    path: &'a str,
) -> impl Iterator<Item = Box<str>> + 'a {
    subtree(directories, path).filter(move |child| **child != *path && parent(child) == path)
}

/// The rules that hold in a directory without its own ones.
fn chain_above(state: &State, path: &str) -> Arc<Chain> {
    let mut chain = Chain::default();
    if let Some(exclude) = &state.exclude {
        chain = chain.with("", exclude.clone());
    }
    let mut above = Vec::new();
    let mut directory = path;
    while !directory.is_empty() {
        directory = parent(directory);
        above.push(directory);
    }
    for directory in above.into_iter().rev() {
        let rules = state
            .directories
            .get(directory)
            .and_then(|it| it.rules.clone());
        if let Some(rules) = rules {
            chain = chain.with(directory, rules);
        }
    }
    Arc::new(chain)
}

/// Of a set of paths, the ones that are not inside of another one.
fn outermost(paths: &BTreeSet<String>) -> Vec<String> {
    let mut outermost: Vec<String> = Vec::new();
    for path in paths {
        if !outermost.iter().any(|top| is_inside(path, top)) {
            outermost.push(path.clone());
        }
    }
    outermost
}

/// Whether a path is a directory or what is inside of it.
fn is_inside(path: &str, directory: &str) -> bool {
    directory.is_empty()
        || path == directory
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(crate) fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub(crate) fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

pub(crate) fn join(directory: &str, name: &str) -> String {
    match directory {
        "" => name.to_owned(),
        directory => format!("{directory}/{name}"),
    }
}

/// Reads directories through the services of the core.
struct Walker<'a> {
    host: &'a Host,
    /// The rules of the project leave files and directories out.
    leaves_out: bool,
    /// What the person leaves out (U36).
    excluded: Option<Rules>,
}

impl Walker<'_> {
    /// Reads a directory and everything below it that is not left out. `above` are the rules of the
    /// directories above it. An error of the top directory ends the walk; a directory below it that cannot
    /// be read is left out.
    async fn walk(
        &self,
        top: &str,
        above: Arc<Chain>,
        found: &mut dyn Found,
    ) -> Result<(), ApiError> {
        let mut waiting = VecDeque::from([(top.to_owned(), above)]);
        let mut reading = InOrder::new();
        let mut is_top = true;
        loop {
            while reading.len() < READING_AT_ONCE
                && let Some((path, chain)) = waiting.pop_front()
            {
                reading.push(Box::pin(self.list(path, chain)));
            }
            let next = poll_fn(|cx| {
                let next = reading.poll_first(cx);
                if next.is_pending() {
                    found.waiting();
                }
                next
            });
            let Some(listed) = next.await else {
                return Ok(());
            };
            let listed = match listed {
                Ok(listed) => listed,
                Err(error) if is_top => return Err(error),
                Err(_) => continue,
            };
            is_top = false;
            for child in &listed.subdirectories {
                waiting.push_back((child.clone(), listed.chain.clone()));
            }
            found.listed(listed);
        }
    }

    /// Reads one directory: its rules, its files, its subdirectories.
    async fn list(&self, path: String, above: Arc<Chain>) -> Result<Listed, ApiError> {
        let entries = self.host.project.read_directory(path.clone()).await?;
        let has = |wanted: &str, kind: EntryKind| {
            let mut entries = entries.iter();
            entries.any(|entry| entry.name == wanted && entry.kind == kind)
        };
        let mut chain = above;
        let mut exclude = None;
        if path.is_empty() && has(GIT, EntryKind::Directory) {
            exclude = self.rules(EXCLUDE.to_owned()).await;
            if let Some(rules) = &exclude {
                chain = Arc::new(chain.with("", rules.clone()));
            }
        }
        let mut rules = None;
        if self.leaves_out && has(GITIGNORE, EntryKind::File) {
            rules = self.rules(join(&path, GITIGNORE)).await;
            if let Some(rules) = &rules {
                chain = Arc::new(chain.with(&path, rules.clone()));
            }
        }
        let mut files = BTreeSet::new();
        let mut subdirectories = Vec::new();
        for entry in entries {
            if entry.name == GIT {
                continue;
            }
            let child = join(&path, &entry.name);
            let is_directory = entry.kind == EntryKind::Directory;
            let excluded = self.excluded.as_ref();
            if excluded.is_some_and(|rules| rules.leaves_out(&child, is_directory)) {
                continue;
            }
            match entry.kind {
                EntryKind::File if !chain.is_ignored(&child, false) => {
                    files.insert(Arc::from(child));
                }
                // A link to a directory may lead to one above it, and the API says nothing to tell.
                EntryKind::Directory if !entry.symbolic_link && !chain.is_ignored(&child, true) => {
                    subdirectories.push(child);
                }
                EntryKind::File | EntryKind::Directory | EntryKind::Other => {}
            }
        }
        subdirectories.sort();
        Ok(Listed {
            path,
            directory: Directory { rules, files },
            chain,
            subdirectories,
            exclude,
        })
    }

    /// The rules of a file of the project; none when it cannot be read.
    async fn rules(&self, path: String) -> Option<Arc<Rules>> {
        let text = self.host.documents.read(path).await.ok()?;
        Rules::parse(&text).map(Arc::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav6_paths_are_split_and_joined_by_slashes() {
        assert_eq!(parent("src/app/main.ts"), "src/app");
        assert_eq!(parent("main.ts"), "");
        assert_eq!(name("src/app/main.ts"), "main.ts");
        assert_eq!(name("main.ts"), "main.ts");
        assert_eq!(join("", "src"), "src");
        assert_eq!(join("src", "main.ts"), "src/main.ts");
        assert!(is_inside("src/a.ts", "src") && is_inside("src", "src"));
        assert!(is_inside("anything", ""));
        assert!(!is_inside("src-old/a.ts", "src") && !is_inside("sr", "src"));
        let paths = ["a", "a/b", "ab", "c/d", "c/d/e"].map(String::from);
        assert_eq!(
            outermost(&paths.into_iter().collect()),
            ["a", "ab", "c/d"].map(String::from)
        );
    }

    #[test]
    fn nav6_a_subtree_is_the_directory_and_what_is_below_it() {
        let directories: BTreeMap<Box<str>, Directory> = [
            "", "src", "src/a", "src/a/b", "src-old", "src0", "srcs", "z",
        ]
        .into_iter()
        .map(|path| (path.into(), Directory::default()))
        .collect();
        let below: Vec<_> = subtree(&directories, "src").collect();
        assert_eq!(below, ["src", "src/a", "src/a/b"].map(Box::from));
        let all: Vec<_> = subtree(&directories, "").collect();
        assert_eq!(all.len(), directories.len());
        let right_in: Vec<_> = children(&directories, "src").collect();
        assert_eq!(right_in, ["src/a"].map(Box::from));
        let in_root: Vec<_> = children(&directories, "").collect();
        assert_eq!(
            in_root,
            ["src", "src-old", "src0", "srcs", "z"].map(Box::from)
        );
        assert_eq!(subtree(&directories, "absent").count(), 0);
    }
}
