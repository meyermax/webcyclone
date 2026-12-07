//! The watcher of the folder of the global plugins, one for the process (PL-20, PL-21, docs/decisions/0076).
//!
//! The folder is outside of every project, so the watcher of a project does not see it. The system tells a
//! thread of its own about a path; this writes the path down, and a thread of the host takes what was written
//! after a pause ([`PAUSE`]), so that the files an editor writes for one save are one change. A file whose
//! content and mode are what they were is not a change (`core::Seen`, docs/decisions/0066): a program of data
//! protection writes its extended attribute on the files the host reads, and telling about it would reload the
//! plugin, which reads the files again — a loop. Each project is told which plugins changed, by their ids.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    thread,
    time::Duration,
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
    pub(crate) fn start(folder: PathBuf, with_system: bool) -> Self {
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
            .spawn(move || run(weak, signals, with_system));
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
        let by_agent = webcyclone_core::is_for_agent()
            || self
                .agents_writing
                .load(std::sync::atomic::Ordering::SeqCst)
                > 0;
        let mut pending = lock(&self.pending);
        pending.paths.insert(path);
        pending.by_agent |= by_agent;
        drop(pending);
        // Full when a signal is there already.
        let _ = self.signal.try_send(());
    }

    fn lose(&self) {
        lock(&self.pending).lost = true;
        let _ = self.signal.try_send(());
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

/// The thread of the watcher: starts the watching, then takes what was written down after each pause.
fn run(shared: Weak<Shared>, signals: async_channel::Receiver<()>, with_system: bool) {
    let real = {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let _ = fs::create_dir_all(&shared.folder);
        *lock(&shared.known) = list(&shared.folder).into_iter().collect();
        let real = fs::canonicalize(&shared.folder).unwrap_or_else(|_| shared.folder.clone());
        if with_system {
            watch(&shared, &real);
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
