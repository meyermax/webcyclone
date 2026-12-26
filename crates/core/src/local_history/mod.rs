//! The local history of a project (U18, UI-159, docs/decisions/0193): what every file was before each of its changes on the
//! disk, whoever made them — the editor, an agent, a program in the terminal —, without git. So a file that a change
//! spoiled, or that was deleted, comes back.
//!
//! The first time a project is open its files are read once ([`Store::know`]); later the watcher of the project tells
//! what changed, and what changed while nobody looked is found when the project opens again. Everything is kept out of
//! the project, for the person only ([`store`]); what git ignores and what usually holds secrets is not kept
//! ([`rules`]).
//!
//! All of it reads and writes the disk: not for the thread that draws (AR-4).

pub mod rules;
pub mod store;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures_lite::future;
use sha2::{Digest as _, Sha256};

use crate::{
    documents::disk::is_temporary,
    lock,
    paths::Paths,
    project_paths::ProjectPaths,
    runtime::Runtime,
    watcher::{ProjectChanges, WatchedChanges},
};
use rules::{GITIGNORE, Rules};
use store::{Change, Known, Limits, Moment, NoStore, Record, Store, TextId, Was, What};

/// Among the data of the program.
const DIRECTORY: &str = "local-history";
/// A bigger file is there without its text.
pub const BIGGEST_FILE: u64 = 1 << 20;
/// So many files are looked at before other tasks get the thread.
const AT_ONCE: usize = 100;
/// The histories of projects that nobody opened for so many days go.
const FORGOTTEN_AFTER: u32 = 30;

/// What the person wants of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub is_on: bool,
    /// So many last days with changes are kept.
    pub days: u32,
    pub megabytes: u32,
    /// Masks of files that are not kept, as the lines of a `.gitignore`.
    pub without: Vec<String>,
}

impl Wanted {
    fn limits(&self) -> Limits {
        Limits {
            days: self.days.max(1),
            bytes: u64::from(self.megabytes.max(1)) << 20,
        }
    }
}

/// How the history is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    /// The person turned it off, or there is no place for it.
    Off,
    /// The files are looked at for the first time in this run.
    Looks,
    Ready,
    /// Another process has the project open and writes its history.
    Elsewhere,
    /// The disk refused the last write or the opening, and why.
    Failed(String),
}

/// A clone is the same history.
#[derive(Clone)]
pub struct LocalHistory(Arc<Shared>);

struct Shared {
    paths: Arc<ProjectPaths>,
    /// `None`: there is no place for the files of the person.
    user: Option<Paths>,
    kept: Mutex<Kept>,
    /// Told after every change of it, on a thread of the core.
    news: Box<dyn Fn() + Send + Sync>,
}

struct Kept {
    /// With the rules of what it leaves out.
    store: Option<(Store, Rules)>,
    condition: Condition,
    wanted: Wanted,
    /// The rules that the files were looked at with, when there are other ones now.
    old_rules: Option<Rules>,
}

impl Kept {
    fn store(&self) -> Option<&Store> {
        self.store.as_ref().map(|(store, _)| store)
    }

    /// The first of several new ones counts: nobody looked at the files with the others.
    fn has_new_rules(&mut self, old: Rules) {
        self.old_rules.get_or_insert(old);
    }
}

/// A place of a file in time: what it was after a record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The path it had then.
    pub path: String,
    pub was: Was,
    /// What made it so; `None`: it was so when the history began.
    pub record: Option<Record>,
}

pub fn now() -> Moment {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as Moment)
}

/// The directory of the history of a project: by its real path, with its name for whoever looks there.
fn directory_of(paths: &Paths, root: &Path) -> PathBuf {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let name = name.replace(|it: char| !it.is_alphanumeric() && it != '-', "_");
    let id: [u8; 32] = Sha256::digest(root.as_os_str().as_encoded_bytes()).into();
    let id: String = id[..8].iter().map(|byte| format!("{byte:02x}")).collect();
    paths
        .data_dir()
        .join(DIRECTORY)
        .join(format!("{name}-{id}"))
}

impl LocalHistory {
    pub fn new(
        user: Option<&Paths>,
        paths: Arc<ProjectPaths>,
        wanted: Wanted,
        news: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let kept = Kept {
            store: None,
            condition: Condition::Off,
            wanted,
            old_rules: None,
        };
        Self(Arc::new(Shared {
            user: user.cloned(),
            paths,
            kept: Mutex::new(kept),
            news: Box::new(news),
        }))
    }

    /// Follows the changes of the project until it is gone. The first look begins after `pause`, when the project has
    /// done what the person waits for.
    pub fn follow(&self, changes: WatchedChanges, runtime: &Arc<dyn Runtime>, pause: Duration) {
        let pause = runtime.timer(pause);
        let shared = Arc::downgrade(&self.0);
        runtime.spawn(Box::pin(async move {
            pause.await;
            follow(shared, changes).await;
        }));
    }

    pub fn condition(&self) -> Condition {
        lock(&self.0.kept).condition.clone()
    }

    /// What the person wants now. Turned off, it writes nothing more; what is there stays until [`LocalHistory::clear`].
    pub async fn want(&self, wanted: Wanted) {
        let looks = {
            let mut kept = lock(&self.0.kept);
            if kept.wanted == wanted {
                return;
            }
            let before = std::mem::replace(&mut kept.wanted, wanted.clone());
            let has_new_rules = before.without != wanted.without;
            if has_new_rules && let Some((_, rules)) = &mut kept.store {
                let new = Rules::new(&self.0.root(), &wanted.without);
                let old = std::mem::replace(rules, new);
                kept.has_new_rules(old);
            }
            has_new_rules || before.is_on != wanted.is_on
        };
        if looks {
            look_everywhere(&self.0).await;
        }
        self.0.shorten();
        (self.0.news)();
    }

    /// Looks at every file now, whatever was heard of them.
    pub async fn look(&self) {
        look_everywhere(&self.0).await;
    }

    /// The oldest first.
    pub fn records(&self) -> Vec<Record> {
        let kept = lock(&self.0.kept);
        let store = kept.store();
        store.map_or_else(Vec::new, |store| store.records().to_vec())
    }

    pub fn text(&self, id: TextId) -> io::Result<Vec<u8>> {
        let mut kept = lock(&self.0.kept);
        let store = kept.store.as_mut();
        store.ok_or(io::ErrorKind::NotFound)?.0.text(id)
    }

    /// What a file was, the last state first; a file that got another name is followed.
    pub fn states(&self, path: &str) -> Vec<State> {
        let kept = lock(&self.0.kept);
        kept.store()
            .map_or_else(Vec::new, |store| states(store, path))
    }

    /// Every file at the path or below it before the record with this number, with what it was; the ones that came later
    /// are absent.
    pub fn before(&self, number: u64, path: &str) -> Vec<(String, Was)> {
        let changes = self.changes(path, |record| record.number >= number);
        let files = changes.into_iter();
        files.map(|change| (change.path, change.before)).collect()
    }

    /// The same after the record.
    pub fn after(&self, number: u64, path: &str) -> Vec<(String, Was)> {
        let changes = self.changes(path, |record| record.number > number);
        let files = changes.into_iter();
        files.map(|change| (change.path, change.before)).collect()
    }

    /// What all the records after this one did together, by path: a file that is what it was is not told.
    pub fn since(&self, number: u64) -> Vec<Change> {
        self.changes("", |record| record.number > number)
    }

    fn changes(&self, path: &str, is_later: impl Fn(&Record) -> bool) -> Vec<Change> {
        let kept = lock(&self.0.kept);
        let mut files = BTreeMap::new();
        let records = kept.store().map_or(&[][..], |store| store.records());
        for record in records.iter().filter(|record| is_later(record)) {
            let What::Files { changes, .. } = &record.what else {
                continue;
            };
            for change in changes.iter().filter(|change| is_in(&change.path, path)) {
                // The first one after the moment says what it was at it.
                let of = files.entry(change.path.clone());
                of.or_insert((change.before, change.after)).1 = change.after;
            }
        }
        let changed = files.into_iter().filter(|(_, (then, now))| then != now);
        let changed = changed.map(|(path, (before, after))| Change {
            path,
            before,
            after,
        });
        changed.collect()
    }

    /// The person sent a message to an agent; `words`: how it begins.
    pub fn turn(&self, words: &str) {
        let what = What::Turn(words.to_owned());
        self.0.write(|store, _| store.add(now(), what));
        (self.0.news)();
    }

    /// The last message of the person to an agent.
    pub fn last_turn(&self) -> Option<Record> {
        let kept = lock(&self.0.kept);
        let mut records = kept.store()?.records().iter().rev();
        records
            .find(|record| matches!(record.what, What::Turn(_)))
            .cloned()
    }

    /// Gives this moment a name.
    pub fn label(&self, name: &str) {
        let what = What::Label(name.to_owned());
        self.0.write(|store, _| store.add(now(), what));
        (self.0.news)();
    }

    /// Everything goes from the disk; what the files are now is looked at again.
    pub async fn clear(&self) {
        self.0.write(|store, _| store.clear());
        look_everywhere(&self.0).await;
        (self.0.news)();
    }
}

/// Whether a file is a directory `of` or in it; everything is in the root.
pub fn is_in(path: &str, of: &str) -> bool {
    let rest = path.strip_prefix(of);
    of.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn states(store: &Store, path: &str) -> Vec<State> {
    let mut states = Vec::new();
    let mut path = path.to_owned();
    // What it was before the last record that was looked at.
    let mut before = None;
    for record in store.records().iter().rev() {
        let What::Files { changes, .. } = &record.what else {
            continue;
        };
        let Some(change) = changes.iter().find(|change| change.path == path) else {
            continue;
        };
        states.push(State {
            path: path.clone(),
            was: change.after,
            record: Some(record.clone()),
        });
        let from = renamed_from(changes, change);
        before = Some(from.map_or(change.before, |from| from.before));
        if let Some(from) = from {
            path.clone_from(&from.path);
        }
    }
    let first = before.or_else(|| store.known().get(&path).map(|known| known.was));
    states.extend(first.filter(|was| *was != Was::Absent).map(|was| State {
        path,
        was,
        record: None,
    }));
    states
}

/// The file that a new one was: one with the same text went at the same time.
pub fn renamed_from<'a>(changes: &'a [Change], change: &Change) -> Option<&'a Change> {
    if change.before != Was::Absent || change.after.text().is_none() {
        return None;
    }
    let mut gone = changes.iter();
    gone.find(|other| other.after == Was::Absent && other.before == change.after)
}

impl Shared {
    fn root(&self) -> PathBuf {
        self.paths
            .real_root()
            .unwrap_or(self.paths.root())
            .to_owned()
    }

    /// Writes into the store, if there is one, and keeps whether the disk took it.
    fn write<T>(&self, write: impl FnOnce(&mut Store, &mut Rules) -> io::Result<T>) -> Option<T> {
        let mut kept = lock(&self.kept);
        let (store, rules) = kept.store.as_mut()?;
        let written = write(store, rules);
        match written {
            Ok(done) => {
                if matches!(kept.condition, Condition::Failed(_)) {
                    kept.condition = Condition::Ready;
                }
                Some(done)
            }
            Err(error) => {
                kept.condition = Condition::Failed(error.to_string());
                None
            }
        }
    }

    /// Takes away what the limits do not allow.
    fn shorten(&self) {
        let limits = lock(&self.kept).wanted.limits();
        self.write(|store, _| match store.is_too_much(limits) {
            true => store.shorten(limits),
            false => Ok(()),
        });
    }

    /// Opens the store or closes it, as the person wants. Whether it is there.
    fn is_open(&self) -> bool {
        let mut kept = lock(&self.kept);
        if !kept.wanted.is_on {
            kept.store = None;
            kept.condition = Condition::Off;
            return false;
        }
        if kept.store.is_some() {
            return true;
        }
        let Some(user) = &self.user else {
            return false;
        };
        self.paths.find_real_root();
        let root = self.root();
        store::sweep(&user.data_dir().join(DIRECTORY), FORGOTTEN_AFTER);
        kept.condition = match Store::open(&directory_of(user, &root)) {
            Ok(store) => {
                let mut rules = Rules::new(&root, &kept.wanted.without);
                // Nobody knows with which rules the last run looked: what they leave out now is forgotten.
                let old = rules.read_again();
                kept.store = Some((store, rules));
                kept.old_rules = Some(old);
                Condition::Looks
            }
            Err(NoStore::Taken) => Condition::Elsewhere,
            Err(NoStore::Failed(error)) => Condition::Failed(error.to_string()),
        };
        kept.store.is_some()
    }
}

async fn follow(shared: Weak<Shared>, mut changes: WatchedChanges) {
    match shared.upgrade() {
        Some(shared) => look_everywhere(&shared).await,
        None => return,
    }
    // The project keeps its watcher, so this ends with it.
    while let Some(changes) = changes.next().await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        heard(&shared, &changes).await;
    }
}

async fn heard(shared: &Arc<Shared>, changes: &ProjectChanges) {
    if !shared.is_open() {
        return;
    }
    let files = changes.files.iter();
    let of_rules = |path: &str| path == GITIGNORE || path.ends_with(&format!("/{GITIGNORE}"));
    if files.clone().any(|file| of_rules(&file.path)) {
        let mut kept = lock(&shared.kept);
        let old = kept.store.as_mut().map(|(_, rules)| rules.read_again());
        if let Some(old) = old {
            kept.has_new_rules(old);
        }
    }
    let has_new_rules = lock(&shared.kept).old_rules.is_some();
    if changes.everything || changes.begins.is_some() || has_new_rules {
        return look_everywhere(shared).await;
    }
    let paths = files.map(|file| file.path.clone());
    look(shared, paths.chain(changes.rescan.iter().cloned()), false).await;
}

/// Looks at every file of the project. What changed since the last look is a record; the first look only reads.
async fn look_everywhere(shared: &Arc<Shared>) {
    if !shared.is_open() {
        return (shared.news)();
    }
    let is_first = lock(&shared.kept).condition == Condition::Looks;
    look(shared, [String::new()], is_first).await;
    shared.shorten();
    let mut kept = lock(&shared.kept);
    if kept.condition == Condition::Looks {
        kept.condition = Condition::Ready;
    }
    drop(kept);
    (shared.news)();
}

/// Looks at these files and directories of the project, whatever is there now.
async fn look(shared: &Arc<Shared>, paths: impl IntoIterator<Item = String>, while_closed: bool) {
    let (is_empty, old_rules) = {
        let mut kept = lock(&shared.kept);
        let is_empty = kept.store().is_none_or(|it| it.known().is_empty());
        (is_empty, kept.old_rules.take())
    };
    if old_rules.is_some() {
        shared.write(|store, rules| {
            let known: Vec<String> = store.known().keys().cloned().collect();
            let out: BTreeSet<String> = known
                .into_iter()
                .filter(|path| rules.leave_out(path, false))
                .collect();
            if out.is_empty() {
                return Ok(());
            }
            store.forget(|path| out.contains(path));
            // Its text goes from the disk now, not when there is no more room.
            store.shorten(Limits {
                days: u32::MAX,
                bytes: u64::MAX,
            })
        });
    }
    let mut looking = Looking {
        root: shared.root(),
        changes: Vec::new(),
        adopts: is_empty,
        old_rules,
        half: lock(&shared.kept).wanted.limits().bytes / 2,
    };
    let mut wanted: Vec<String> = paths.into_iter().collect();
    // What is in a directory of the list is looked at with it.
    wanted.sort_unstable();
    wanted.dedup();
    let mut next = wanted.into_iter();
    let mut directories: Vec<String> = Vec::new();
    loop {
        let went_on = shared.write(|store, rules| {
            for _ in 0..AT_ONCE {
                if let Some(directory) = directories.pop() {
                    looking.directory(store, rules, &directory, &mut directories)?;
                } else if let Some(path) = next.next() {
                    if path.is_empty() || !rules.leave_out(&path, looking.root.join(&path).is_dir())
                    {
                        looking.at(store, &path, &mut directories)?;
                    }
                } else {
                    return Ok(false);
                }
            }
            Ok(true)
        });
        if went_on != Some(true) {
            break;
        }
        future::yield_now().await;
    }
    let changes = looking.changes;
    if changes.is_empty() {
        return;
    }
    shared.write(|store, _| {
        store.add(
            now(),
            What::Files {
                changes,
                while_closed,
            },
        )
    });
    shared.shorten();
    (shared.news)();
}

/// A look at the files of a project.
struct Looking {
    root: PathBuf,
    changes: Vec<Change>,
    /// The history begins: the files were there before it, so they are not new.
    adopts: bool,
    /// Nor is a file new that these rules left out.
    old_rules: Option<Rules>,
    /// The texts of the files as they are now take half of the room at most: the rest is for what they were.
    half: u64,
}

fn known_of(metadata: &fs::Metadata, was: Was) -> Known {
    let modified = metadata.modified().ok();
    let modified = modified.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    Known {
        was,
        length: metadata.len(),
        modified: modified.map_or(0, |since| since.as_nanos() as u64),
    }
}

impl Looking {
    fn at(
        &mut self,
        store: &mut Store,
        path: &str,
        directories: &mut Vec<String>,
    ) -> io::Result<()> {
        // What a symbolic link leads to may be out of the project.
        match self.root.join(path).symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {
                directories.push(path.to_owned());
                Ok(())
            }
            Ok(metadata) if metadata.is_file() => self.file(store, path, &metadata),
            _ => self.gone(store, path, |_| true),
        }
    }

    /// Looks at the files right in a directory; the directories in it are to be looked at next.
    fn directory(
        &mut self,
        store: &mut Store,
        rules: &mut Rules,
        directory: &str,
        directories: &mut Vec<String>,
    ) -> io::Result<()> {
        let Ok(entries) = fs::read_dir(self.root.join(directory)) else {
            // Gone meanwhile, or not to be read: the watcher tells of the first, the second says nothing of the files.
            return Ok(());
        };
        let mut there = BTreeSet::new();
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = match directory {
                "" => name.clone(),
                directory => format!("{directory}/{name}"),
            };
            if is_temporary(&name) || !(kind.is_dir() || kind.is_file()) {
                continue;
            }
            there.insert(name);
            if rules.leaves_out_itself(&path, kind.is_dir()) {
                continue;
            }
            if kind.is_dir() {
                directories.push(path);
            } else if let Ok(metadata) = entry.metadata() {
                self.file(store, &path, &metadata)?;
            }
        }
        // The entries of the directory that were known and are not there; the directory may have been a file.
        self.gone(store, directory, |inside| {
            // The path of the directory itself is empty here, and nothing has that name.
            !there.contains(inside.split('/').next().unwrap_or(inside))
        })
    }

    fn file(&mut self, store: &mut Store, path: &str, metadata: &fs::Metadata) -> io::Result<()> {
        let before = store.known().get(path).copied();
        let now = known_of(metadata, Was::NotKept);
        let is_same = |known: &Known| (known.length, known.modified) == (now.length, now.modified);
        if before.as_ref().is_some_and(is_same) {
            return Ok(());
        }
        if before.is_none() {
            // It may have been a directory.
            self.gone(store, path, |inside| !inside.is_empty())?;
        }
        let mut left_out = self.old_rules.iter_mut();
        let is_old = self.adopts || left_out.any(|rules| rules.leave_out(path, false));
        let has_room = !(is_old && store.size() > self.half);
        let was = match metadata.len() <= BIGGEST_FILE && has_room {
            true => match fs::read(self.root.join(path)) {
                Ok(text) => Was::Text(store.put(&text)?),
                // It is gone already, or nobody may read it.
                Err(_) => return Ok(()),
            },
            false => Was::NotKept,
        };
        store.know(path, Known { was, ..now })?;
        let before = before.map_or(Was::Absent, |known| known.was);
        let is_news = before != was || was == Was::NotKept;
        if is_news && !(is_old && before == Was::Absent) {
            self.changes.push(Change {
                path: path.to_owned(),
                before,
                after: was,
            });
        }
        Ok(())
    }

    /// The known files at a path or below it are not there any more: the ones that `is_gone` says, by their paths from it,
    /// which is empty for the path itself.
    fn gone(
        &mut self,
        store: &mut Store,
        path: &str,
        is_gone: impl Fn(&str) -> bool,
    ) -> io::Result<()> {
        let below = match path {
            "" => String::new(),
            path => format!("{path}/"),
        };
        let inside = store.known().range(below.clone()..);
        let inside = inside.take_while(|(known, _)| known.starts_with(&below));
        let inside = inside.filter(|(known, _)| is_gone(&known[below.len()..]));
        let itself = store.known().get_key_value(path).filter(|_| is_gone(""));
        let gone: Vec<(String, Known)> = itself
            .into_iter()
            .chain(inside)
            .map(|(path, known)| (path.clone(), *known))
            .collect();
        for (path, known) in gone {
            store.know(
                &path,
                Known {
                    was: Was::Absent,
                    ..known
                },
            )?;
            self.changes.push(Change {
                path,
                before: known.was,
                after: Was::Absent,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
