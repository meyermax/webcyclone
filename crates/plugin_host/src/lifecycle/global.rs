//! The watcher of the folder of the global plugins, one for the process (PL-20, PL-21, docs/decisions/0076).
//!
//! The folder is outside of every project, so the watcher of a project does not see it. The system tells a
//! thread of its own about a path; this writes the path down, and a thread of the host takes what was written
//! after a pause ([`PAUSE`]), so that the files an editor writes for one save are one change. A file whose
//! content and mode are what they were is not a change (`core::Seen`, docs/decisions/0066): a program of data
//! protection writes its extended attribute on the files the host reads, and telling about it would reload the
//! plugin, which reads the files again — a loop. Each project is told which plugins changed, by their ids.
//!
//! The system tells nothing of what happened before it watches, and a project reads the folder at once, without waiting
//! for that. So when the watching begins, what changed since the watcher was asked for is told as a change
//! ([`changed_since`]).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, SystemTime},
};

use webcyclone_core::Seen;

use crate::lock;

/// How long the watcher waits for more after the first change.
pub const PAUSE: Duration = Duration::from_millis(50);

/// The ids of the plugins whose folders changed; all of them when the system lost events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    pub ids: BTreeSet<String>,
    pub everything: bool,
    /// A method of an agent wrote them, or ran while they changed: what loads again is the agent's
    /// (docs/decisions/0102).
    pub by_agent: bool,
}

pub(crate) struct GlobalFolder {
    shared: Arc<Shared>,
}

struct Shared {
    folder: PathBuf,
    pending: Mutex<Pending>,
    signal: async_channel::Sender<()>,
    subscribers: Mutex<Vec<async_channel::Sender<Changed>>>,
    seen: Mutex<Seen>,
    /// The folders of plugins the watcher knows: an event about the folder itself tells only the ones that came
    /// or went (review B, finding 6).
    known: Mutex<BTreeSet<String>>,
    /// The watcher of the system while it watches.
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// How many operations of agents that write the folder run now ([`GlobalFolder::agent_writes`]).
    agents_writing: std::sync::atomic::AtomicUsize,
}

#[derive(Default)]
struct Pending {
    paths: BTreeSet<PathBuf>,
    lost: bool,
    /// Something of it was seen while a method of an agent ran or wrote the folder.
    by_agent: bool,
}

/// While it is held, what changes in the folder of the global plugins is the work of an agent — the system may tell
/// of a file the operation wrote before the operation says so itself (docs/decisions/0102).
pub struct AgentWrites(Weak<Shared>);

impl Drop for AgentWrites {
    fn drop(&mut self) {
        if let Some(shared) = self.0.upgrade() {
            shared
                .agents_writing
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

impl GlobalFolder {
    /// Watches `folder` with the system when `with_system`; else only [`GlobalFolder::saw`] tells it something,
    /// for tests on the executor of GPUI. The folder is made if it is not there, on the thread of the watcher.
    ///
    /// What changes in the folder from now on is told to whoever subscribes, also before the system watches: a project
    /// subscribes first and reads the folder after that.
    pub(crate) fn start(folder: PathBuf, with_system: bool) -> Self {
        Self::start_after(folder, with_system, || {})
    }

    /// The same; `meanwhile` runs after the watcher was asked for and before the system watches: for the tests.
    fn start_after(
        folder: PathBuf,
        with_system: bool,
        meanwhile: impl FnOnce() + Send + 'static,
    ) -> Self {
        let asked = SystemTime::now();
        let (signal, signals) = async_channel::bounded(1);
        let shared = Arc::new(Shared {
            folder,
            pending: Mutex::default(),
            signal,
            subscribers: Mutex::default(),
            seen: Mutex::default(),
            known: Mutex::default(),
            watcher: Mutex::default(),
            agents_writing: std::sync::atomic::AtomicUsize::new(0),
        });
        let weak = Arc::downgrade(&shared);
        let _ = thread::Builder::new()
            .name("plugin folders".into())
            .spawn(move || {
                meanwhile();
                run(weak, signals, with_system.then_some(asked));
            });
        Self { shared }
    }

    /// The changes from now on.
    pub(crate) fn subscribe(&self) -> async_channel::Receiver<Changed> {
        let (sender, receiver) = async_channel::unbounded();
        let mut subscribers = lock(&self.shared.subscribers);
        subscribers.retain(|subscriber| !subscriber.is_closed());
        subscribers.push(sender);
        receiver
    }

    /// As if the system said that something happened at `path`.
    pub(crate) fn saw(&self, path: &Path) {
        self.shared.saw(path.to_owned());
    }

    /// An operation of an agent that may write the folder begins: until the guard drops, what changes there is its
    /// work, also when the system tells first.
    pub(crate) fn agent_writes(&self) -> AgentWrites {
        self.shared
            .agents_writing
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        AgentWrites(Arc::downgrade(&self.shared))
    }
}

impl Drop for GlobalFolder {
    fn drop(&mut self) {
        // The thread ends: nobody watches.
        self.shared.signal.close();
        lock(&self.shared.watcher).take();
    }
}

impl Shared {
    fn saw(&self, path: PathBuf) {
        self.write_down(|pending| {
            pending.paths.insert(path);
        });
    }

    fn lose(&self) {
        self.write_down(|pending| pending.lost = true);
    }

    fn write_down(&self, what: impl FnOnce(&mut Pending)) {
        let by_agent = webcyclone_core::is_for_agent()
            || self
                .agents_writing
                .load(std::sync::atomic::Ordering::SeqCst)
                > 0;
        let mut pending = lock(&self.pending);
        what(&mut pending);
        pending.by_agent |= by_agent;
        drop(pending);
        // Full when a signal is there already.
        let _ = self.signal.try_send(());
    }

    /// The system watches from now: what changed since `asked` is written down as if it had told.
    fn catch_up(&self, asked: SystemTime) {
        let missed = changed_since(&self.folder, asked);
        if missed.everything {
            self.lose();
        }
        for id in missed.ids {
            self.saw(self.folder.join(id));
        }
    }

    /// The ids of the plugins with a change somebody reads, by the paths written down. The system names the
    /// real paths, so the folder is compared by its real path too.
    fn look(&self, pending: Pending, real: &Path) -> Changed {
        let mut ids = BTreeSet::new();
        let mut seen = lock(&self.seen);
        for path in pending.paths {
            let relative = path
                .strip_prefix(real)
                .or_else(|_| path.strip_prefix(&self.folder));
            let Ok(relative) = relative else {
                continue;
            };
            let Some(id) = relative.components().next() else {
                // The folder itself: the folders that came or went. An extended attribute that a program of data
                // protection writes on it changes nothing, and nothing is read again (docs/decisions/0066).
                let now: BTreeSet<String> = list(&self.folder).into_iter().collect();
                let mut known = lock(&self.known);
                ids.extend(now.symmetric_difference(&known).cloned());
                *known = now;
                continue;
            };
            let id = id.as_os_str().to_string_lossy().into_owned();
            // The recordings of a plugin are not its code: writing one reads and loads nothing again
            // (docs/decisions/0095).
            let inside = relative.components().skip(1).collect::<PathBuf>();
            if crate::recording::is_recording_path(&inside) {
                continue;
            }
            if seen.is_news(&path, fs::symlink_metadata(&path).ok().as_ref()) {
                ids.insert(id);
            }
        }
        Changed {
            ids,
            everything: pending.lost,
            by_agent: pending.by_agent,
        }
    }

    fn tell(&self, changed: Changed) {
        if changed == Changed::default() {
            return;
        }
        let mut subscribers = lock(&self.subscribers);
        subscribers.retain(|subscriber| subscriber.try_send(changed.clone()).is_ok());
    }
}

/// The names of the folders in `folder`, without the hidden ones.
pub(crate) fn list(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    ids.sort();
    ids
}

/// What changed in a folder of plugins since `since`: everything when a plugin came or went, else the plugins with
/// something written, made or removed inside.
///
/// Seen by the times of the writing: a folder has the time when a name in it came or went. The time of the change of
/// an attribute says nothing here — a program of data protection writes its attribute on the files the host reads
/// (docs/decisions/0066), and every start would read every plugin twice.
pub(crate) fn changed_since(folder: &Path, since: SystemTime) -> Changed {
    let is_new = |metadata: fs::Metadata| metadata.modified().is_ok_and(|at| at >= since);
    // A folder that is not there may have been there.
    if fs::metadata(folder).map_or(true, is_new) {
        return Changed {
            everything: true,
            ..Changed::default()
        };
    }
    let has_changed = |plugin: &Path| {
        let mut waiting = vec![plugin.to_owned()];
        while let Some(path) = waiting.pop() {
            let inside = path.strip_prefix(plugin).unwrap_or(&path);
            if crate::recording::is_recording_path(inside) {
                continue;
            }
            // Gone since its folder was listed.
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                return true;
            };
            if metadata.is_dir() {
                let entries = fs::read_dir(&path).into_iter().flatten().flatten();
                waiting.extend(entries.map(|entry| entry.path()));
            }
            if is_new(metadata) {
                return true;
            }
        }
        false
    };
    let changed = folders(folder)
        .into_iter()
        .filter(|(_, plugin)| has_changed(plugin));
    Changed {
        ids: changed.map(|(id, _)| id).collect(),
        ..Changed::default()
    }
}

/// The thread of the watcher: starts the watching, then takes what was written down after each pause. `asked`: when the
/// watcher was asked for; `None` without the system.
fn run(shared: Weak<Shared>, signals: async_channel::Receiver<()>, asked: Option<SystemTime>) {
    let real = {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let _ = fs::create_dir_all(&shared.folder);
        let real = fs::canonicalize(&shared.folder).unwrap_or_else(|_| shared.folder.clone());
        if asked.is_some() {
            watch(&shared, &real);
        }
        // Listed when the system watches: a plugin that comes after this is told by its own path.
        *lock(&shared.known) = list(&shared.folder).into_iter().collect();
        if let Some(asked) = asked {
            shared.catch_up(asked);
        }
        real
    };
    while signals.recv_blocking().is_ok() {
        thread::sleep(PAUSE);
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let pending = std::mem::take(&mut *lock(&shared.pending));
        let changed = shared.look(pending, &real);
        shared.tell(changed);
    }
}

fn watch(shared: &Arc<Shared>, real: &Path) {
    use notify::Watcher as _;

    let weak = Arc::downgrade(shared);
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Some(shared) = weak.upgrade() else {
            return;
        };
        match event {
            Ok(event) if event.need_rescan() => shared.lose(),
            Ok(event) if matches!(event.kind, notify::EventKind::Access(_)) => {}
            Ok(event) => {
                for path in event.paths {
                    shared.saw(path);
                }
            }
            Err(_) => shared.lose(),
        }
    });
    // Without the system the plugins are found when a project opens; a change needs the project opened again.
    let Ok(mut watcher) = watcher else {
        return;
    };
    if watcher
        .watch(real, notify::RecursiveMode::Recursive)
        .is_ok()
    {
        *lock(&shared.watcher) = Some(watcher);
    }
}

/// The folders of plugins in a folder of plugins, by id.
pub(crate) fn folders(folder: &Path) -> BTreeMap<String, PathBuf> {
    list(folder)
        .into_iter()
        .map(|id| {
            let path = folder.join(&id);
            (id, path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_core::testing::eventually;

    use super::*;

    /// Writes a plugin of three files.
    fn write(folder: &Path, id: &str) {
        for file in ["plugin.toml", "strings/en.toml", "src/main.ts"] {
            let file = folder.join(id).join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, id).unwrap();
        }
    }

    /// The first thing told.
    fn first(changes: &async_channel::Receiver<Changed>) -> Changed {
        eventually(|| !changes.is_empty());
        changes.try_recv().unwrap()
    }

    fn ids(changed: &Changed) -> Vec<&str> {
        assert!(!changed.everything, "{changed:?}");
        changed.ids.iter().map(String::as_str).collect()
    }

    /// PL-20 (webcyclone-6rp): a plugin comes after a project read the folder and before the system watches it. Nobody
    /// told of it before the folder changed again.
    #[test]
    fn pl20_a_plugin_that_comes_before_the_system_watches_is_told() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("plugins");
        write(&folder, "acme.old");
        let (subscribed, waits) = async_channel::bounded::<()>(1);
        let writes = folder.clone();
        let watcher = GlobalFolder::start_after(folder, true, move || {
            waits.recv_blocking().unwrap();
            write(&writes, "acme.new");
        });
        let changes = watcher.subscribe();
        subscribed.send_blocking(()).unwrap();
        // The system names the plugins, and never says this.
        assert!(first(&changes).everything);
    }

    /// PL-3: nothing changed before the system watches, nothing is read twice.
    #[test]
    fn pl3_nothing_is_told_when_the_system_begins_to_watch() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("plugins");
        write(&folder, "acme.old");
        let watcher = GlobalFolder::start(folder.clone(), true);
        let changes = watcher.subscribe();
        // The first the watcher tells of is what is written when it watches.
        eventually(|| lock(&watcher.shared.watcher).is_some());
        thread::sleep(PAUSE * 4);
        fs::write(folder.join("acme.old/src/main.ts"), "another").unwrap();
        assert_eq!(ids(&first(&changes)), ["acme.old"]);
    }

    #[test]
    fn pl20_what_changed_since_a_time_is_the_plugins_that_were_written() {
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("plugins");
        assert!(changed_since(&folder, SystemTime::now()).everything, "gone");
        write(&folder, "acme.one");
        write(&folder, "acme.two");
        let recordings = folder.join("acme.one/recordings");
        fs::create_dir(&recordings).unwrap();
        let after = |change: &dyn Fn()| {
            let since = SystemTime::now();
            change();
            changed_since(&folder, since)
        };
        assert_eq!(after(&|| {}), Changed::default());

        let written = after(&|| fs::write(folder.join("acme.two/src/main.ts"), "2").unwrap());
        assert_eq!(ids(&written), ["acme.two"]);
        let removed = after(&|| fs::remove_file(folder.join("acme.one/src/main.ts")).unwrap());
        assert_eq!(ids(&removed), ["acme.one"]);
        let recorded = after(&|| fs::write(recordings.join("a.json"), "{}").unwrap());
        assert_eq!(recorded, Changed::default(), "a recording is not the code");

        // Read, and an attribute written on it, as a program of data protection does.
        #[cfg(target_os = "macos")]
        {
            let file = folder.join("acme.one/plugin.toml");
            let mut attribute = std::process::Command::new("/usr/bin/xattr");
            attribute.args(["-w", "com.example.review", "1"]).arg(&file);
            let marked = after(&|| {
                fs::read(&file).unwrap();
            });
            assert_eq!(marked, Changed::default());
            let since = SystemTime::now();
            assert!(attribute.status().unwrap().success());
            assert_eq!(changed_since(&folder, since), Changed::default());
        }

        assert!(after(&|| write(&folder, "acme.three")).everything, "came");
        let gone = after(&|| fs::remove_dir_all(folder.join("acme.two")).unwrap());
        assert!(gone.everything, "went");
    }
}
