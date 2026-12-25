//! The data of the plugins (PL-13, `storage`, docs/decisions/0073): values by keys that a plugin keeps between
//! the runs of the application, one store of a plugin everywhere and one in each project.
//!
//! - On the disk: `<data>/plugin-data/<plugin>/global.toml` and
//!   `<data>/plugin-data/<plugin>/projects/<16 hex digits of the SHA-256 of the real root>.toml`, the root
//!   written inside for people. Not in the folder of the plugin (a copy of it carries no data), not in the
//!   project (it is not committed).
//! - The disk is read and written by tasks of the runtime of the process ([`DataStores`]), never in the thread
//!   that calls (AR-4); the writes of one store go one after another. A store is read once, when the plugin
//!   gets its services ([`StorageService::of`]): at its registration. `get` and `keys` answer from memory, and before the reading is over they say so
//!   (`storage.not-read`); `flush` waits for it. `set` changes memory at once, also before the reading, and
//!   wins over what the disk had.
//! - Writes are put together: the first change after a write asks for one [`WRITE_DELAY`] later, the changes
//!   meanwhile go with it (a write costs 8–19 ms of `fsync`, report of the probe "surface"). `flush`, the
//!   removal of the plugin and the quit of the application write at once.
//! - A write locks the file `<store>.lock`, reads what another process wrote, puts the changes of this one
//!   over it and writes the file whole ([`write_whole`](crate::write_whole)): a crash leaves the old file or
//!   the new one, two processes lose neither's keys.
//! - The global store of a plugin is one for the process: the projects of a window each share it
//!   ([`DataStores`] belongs to the process).

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use sha2::{Digest as _, Sha256};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        storage::{Storage, Store as Which},
    },
    error::ErrorCode,
    lock,
    project_paths::ProjectPaths,
    runtime::Runtime,
    writes::{self, Failure, Kind, Patience, Place},
};

/// The longest key, in bytes.
pub const KEY_LIMIT: usize = 256;
/// The largest value, in bytes.
pub const VALUE_LIMIT: usize = 1024 * 1024;
/// The largest store: its keys and values, in bytes.
pub const STORE_LIMIT: usize = 8 * 1024 * 1024;
/// How long after a change the store is written, with the changes that came meanwhile.
pub const WRITE_DELAY: Duration = Duration::from_millis(500);

const HEADER: &str =
    "# The data of a plugin of WebCyclone (PL-13): its keys and values. Written by WebCyclone.\n";
const VALUES: &str = "values";
const PROJECT: &str = "project";

/// Where the data of the plugins of projects is: `<data>/plugin-data/of-projects/<project>/<plugin>/`.
const OF_PROJECTS: &str = "of-projects";

/// 16 hex digits of the SHA-256 of the real root of a project, looked for on the disk.
fn root_name(paths: &ProjectPaths) -> String {
    paths.find_real_root();
    let root = paths.real_root().unwrap_or(paths.root());
    let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
    hash.iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Tells the user what went wrong with a write that nobody waited for.
pub type Tell = Arc<dyn Fn(ApiError) + Send + Sync>;

/// The stores of the process. A clone is the same.
#[derive(Clone)]
pub struct DataStores {
    inner: Arc<Inner>,
}

struct Inner {
    /// `<data>/plugin-data`; without it nothing is kept between the runs.
    directory: Option<PathBuf>,
    /// The stores in memory while somebody has them.
    stores: Mutex<HashMap<StoreKey, Weak<Store>>>,
    work: Arc<Work>,
}

/// A store by its plugin, the root of the project whose plugin it is (none for a global plugin) and the root of its
/// project (none for the global store).
type StoreKey = (String, Option<PathBuf>, Option<PathBuf>);

/// Where the disk is read and written, and who hears of a failure nobody waits for.
struct Work {
    runtime: Arc<dyn Runtime>,
    tell: Tell,
    delay: Duration,
}

/// One file: a store of a plugin.
struct Store {
    plugin: String,
    /// The project whose plugin it is: a plugin of a project keeps its data apart from a plugin of another
    /// project with the same id (docs/decisions/0084). `None`: a global plugin.
    owner: Option<Arc<ProjectPaths>>,
    /// `None`: the store of a project, the file is known when its real root is.
    project: Option<Arc<ProjectPaths>>,
    directory: Option<PathBuf>,
    work: Arc<Work>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    reading: Reading,
    /// The file, once the store was read.
    file: Option<PathBuf>,
    /// The real root of the project, for people reading the file.
    root: Option<String>,
    values: BTreeMap<String, String>,
    /// The bytes of the keys and the values.
    size: usize,
    /// What changed since the last write: a value, or `None` for a key that is removed.
    pending: BTreeMap<String, Option<String>>,
    /// The number of the last change, and of the last one that is on the disk.
    changes: u64,
    written: u64,
    /// A write is asked for and has not begun.
    scheduled: bool,
    /// A write runs; another one was asked for meanwhile.
    writing: bool,
    again: bool,
    /// The calls of `flush`: the change each one waits for.
    flushes: Vec<(u64, async_channel::Sender<Result<(), ApiError>>)>,
    /// What waits for the end of the reading.
    readers: Vec<async_channel::Sender<()>>,
    /// The file stopped being readable after it was read, and the person was told: not again until a write
    /// succeeds (review B, finding 2).
    told_unreadable: bool,
}

#[derive(Default)]
enum Reading {
    #[default]
    NotYet,
    Read,
    Failed(ApiError),
}

impl DataStores {
    /// The stores in `directory` (`Paths::plugin_data`); `None` keeps them in memory only. The disk is read and
    /// written by tasks of `runtime`, which lives as long as the process; `tell` hears of the writes that fail
    /// while nobody waits for them.
    pub fn new(directory: Option<PathBuf>, tell: Tell, runtime: Arc<dyn Runtime>) -> Self {
        Self::with_delay(directory, tell, runtime, WRITE_DELAY)
    }

    /// The same with another time between a change and its write: for the tests.
    pub fn with_delay(
        directory: Option<PathBuf>,
        tell: Tell,
        runtime: Arc<dyn Runtime>,
        delay: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                directory,
                stores: Mutex::default(),
                work: Arc::new(Work {
                    runtime,
                    tell,
                    delay,
                }),
            }),
        }
    }

    /// The store of `plugin`, of the project when `project` is given; read in the background the first time.
    fn store(
        &self,
        plugin: &str,
        owner: Option<&Arc<ProjectPaths>>,
        project: Option<&Arc<ProjectPaths>>,
    ) -> Arc<Store> {
        let key = (
            plugin.to_owned(),
            owner.map(|paths| paths.root().to_owned()),
            project.map(|paths| paths.root().to_owned()),
        );
        let mut stores = lock(&self.inner.stores);
        if let Some(store) = stores.get(&key).and_then(Weak::upgrade) {
            return store;
        }
        stores.retain(|_, store| store.strong_count() > 0);
        let store = Arc::new(Store {
            plugin: plugin.to_owned(),
            owner: owner.cloned(),
            project: project.cloned(),
            directory: self.inner.directory.clone(),
            work: self.inner.work.clone(),
            state: Mutex::default(),
        });
        stores.insert(key, Arc::downgrade(&store));
        drop(stores);
        let reading = store.clone();
        self.inner
            .work
            .runtime
            .spawn(Box::pin(async move { reading.read() }));
        store
    }

    fn alive(&self, plugin: Option<&str>) -> Vec<Arc<Store>> {
        let stores = lock(&self.inner.stores);
        let of_plugin = stores
            .iter()
            .filter(|((owner, _, _), _)| plugin.is_none_or(|plugin| owner == plugin));
        of_plugin.filter_map(|(_, store)| store.upgrade()).collect()
    }

    /// Writes every store with changes, starting now — before the future is polled, so that nothing the
    /// application waits for at its quit comes first (review B, finding 1) — and completes when that is done.
    pub fn write_all(&self) -> impl Future<Output = ()> + Send + use<> {
        let stores = self.alive(None);
        let mut done = Vec::with_capacity(stores.len());
        for store in stores {
            let (sender, receiver) = async_channel::bounded::<()>(1);
            self.inner.work.runtime.spawn(Box::pin(async move {
                // A store that cannot be read has nothing of its own to write.
                let _ = store.flush().await;
                drop(sender);
            }));
            done.push(receiver);
        }
        async move {
            for receiver in done {
                // Closed when its write is over.
                let _ = receiver.recv().await;
            }
        }
    }

    /// Writes the stores of `plugin` that are in memory without waiting: the plugin is removed.
    pub fn write_soon(&self, plugin: &str) {
        for store in self.alive(Some(plugin)) {
            store.ask_write(When::Now);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum When {
    Now,
    Later,
}

/// The service `storage` of one project: each plugin gets the stores of its own ([`StorageService::of`]).
#[derive(Clone)]
pub struct StorageService {
    stores: DataStores,
    project: Arc<ProjectPaths>,
}

impl StorageService {
    pub fn new(stores: DataStores, project: Arc<ProjectPaths>) -> Self {
        Self { stores, project }
    }

    /// The service as the global plugin `plugin` calls it: its stores and no other. Starts to read them.
    pub fn of(&self, plugin: &str) -> PluginStorage {
        self.of_placed(plugin, false)
    }

    /// The same for a plugin of this project when `of_project`: its "global" store is the one of the plugin of
    /// this project, apart from a plugin of another project with the same id (docs/decisions/0084).
    pub fn of_placed(&self, plugin: &str, of_project: bool) -> PluginStorage {
        let owner = of_project.then_some(&self.project);
        PluginStorage {
            global: self.stores.store(plugin, owner, None),
            project: self.stores.store(plugin, owner, Some(&self.project)),
        }
    }

    /// The project of the service.
    pub fn project(&self) -> &Arc<ProjectPaths> {
        &self.project
    }

    /// The stores of the process.
    pub fn stores(&self) -> &DataStores {
        &self.stores
    }
}

/// The stores of one plugin: what `storage` is for it.
pub struct PluginStorage {
    global: Arc<Store>,
    project: Arc<Store>,
}

impl PluginStorage {
    /// Completes when both stores are read: a host that wakes a plugin waits for this, so that its first
    /// `get` has the values (PL-3).
    pub fn read(&self) -> impl Future<Output = ()> + Send + use<> {
        let (global, project) = (self.global.clone(), self.project.clone());
        async move {
            global.wait_for_reading().await;
            project.wait_for_reading().await;
        }
    }

    fn store(&self, which: Which) -> &Arc<Store> {
        match which {
            Which::Global => &self.global,
            Which::Project => &self.project,
        }
    }
}

impl Storage for PluginStorage {
    fn get(&self, store: Which, key: String) -> Result<Option<String>, ApiError> {
        let store = self.store(store);
        let state = lock(&store.state);
        store.check_read(&state)?;
        Ok(state.values.get(&key).cloned())
    }

    fn keys(&self, store: Which, prefix: String) -> Result<Vec<String>, ApiError> {
        let store = self.store(store);
        let state = lock(&store.state);
        store.check_read(&state)?;
        let keys = state.values.range(prefix.clone()..).map(|(key, _)| key);
        Ok(keys
            .take_while(|key| key.starts_with(&prefix))
            .cloned()
            .collect())
    }

    fn set(&self, store: Which, key: String, value: Option<String>) -> Result<(), ApiError> {
        self.store(store).set(key, value)
    }

    fn flush(&self, store: Which) -> BoxFuture<'_, Result<(), ApiError>> {
        let store = self.store(store).clone();
        Box::pin(async move { store.flush().await })
    }
}

impl Store {
    fn place(&self, key: Option<&str>) -> String {
        let store = match self.project {
            Some(_) => "the store of the project",
            None => "the global store",
        };
        match key {
            Some(key) => format!("plugin {}, {store}, key {key}", self.plugin),
            None => format!("plugin {}, {store}", self.plugin),
        }
    }

    fn check_read(&self, state: &State) -> Result<(), ApiError> {
        match &state.reading {
            Reading::Read => Ok(()),
            Reading::Failed(error) => Err(error.clone()),
            Reading::NotYet => Err(ErrorCode::StorageNotRead.error(
                self.place(None),
                "the store is still being read from the disk",
                "a store that is read: the core reads it when the plugin is registered",
                "wait for `flush` of the store before the first `get` at the start of the plugin",
            )),
        }
    }

    fn set(self: &Arc<Self>, key: String, value: Option<String>) -> Result<(), ApiError> {
        if key.is_empty() || key.len() > KEY_LIMIT || key.chars().any(char::is_control) {
            return Err(ErrorCode::StorageInvalidKey.error(
                self.place(Some(&key.escape_debug().to_string())),
                format!("the key has {} bytes or a control character", key.len()),
                format!("1 to {KEY_LIMIT} bytes without control characters"),
                "use a shorter key without control characters",
            ));
        }
        let mut state = lock(&self.state);
        if let Reading::Failed(error) = &state.reading {
            return Err(error.clone());
        }
        let old = state
            .values
            .get(&key)
            .map_or(0, |old| key.len() + old.len());
        let new = value.as_ref().map_or(0, |value| key.len() + value.len());
        let size = state.size - old + new;
        let value_size = value.as_ref().map_or(0, String::len);
        if value_size > VALUE_LIMIT || size > STORE_LIMIT {
            return Err(ErrorCode::StorageTooBig.error(
                self.place(Some(&key)),
                format!("the value has {value_size} bytes, the store would have {size}"),
                format!(
                    "a value of {VALUE_LIMIT} bytes at most and {STORE_LIMIT} bytes for the store"
                ),
                "keep less: remove the keys that are not needed",
            ));
        }
        state.size = size;
        match &value {
            Some(value) => state.values.insert(key.clone(), value.clone()),
            None => state.values.remove(&key),
        };
        state.pending.insert(key, value);
        state.changes += 1;
        // Before the reading is over the write is asked for when it ends.
        let ask = !state.scheduled && matches!(state.reading, Reading::Read);
        state.scheduled |= ask;
        drop(state);
        if ask {
            self.ask_write(When::Later);
        }
        Ok(())
    }

    /// A write by a task of the runtime: now, or after the delay with what changes meanwhile.
    fn ask_write(self: &Arc<Self>, when: When) {
        let store = self.clone();
        let timer = (when == When::Later).then(|| self.work.runtime.timer(self.work.delay));
        self.work.runtime.spawn(Box::pin(async move {
            if let Some(timer) = timer {
                timer.await;
            }
            store.write_in_turn();
        }));
    }

    /// The writes of a store go one after another: one asked for while another runs is done after it.
    fn write_in_turn(self: &Arc<Self>) {
        {
            let mut state = lock(&self.state);
            if state.writing {
                state.again = true;
                return;
            }
            state.writing = true;
        }
        self.write_on();
    }

    /// Writes until nothing changed meanwhile. A write the system refused goes on when its tries end
    /// (docs/decisions/0114): until then the store writes nothing else, the changes wait in memory.
    fn write_on(self: &Arc<Self>) {
        loop {
            let waited = !lock(&self.state).flushes.is_empty();
            let Some(result) = self.write(waited) else {
                return;
            };
            self.tell_failure(waited, result);
            if !self.next_in_turn() {
                return;
            }
        }
    }

    fn tell_failure(&self, waited: bool, result: Result<(), (ApiError, Option<Failure>)>) {
        match result {
            Err((error, Some(failure))) if !waited && writes::is_news(Place::Data, failure) => {
                // Nobody waits to hear it: the user is told, once for each reason (docs/decisions/0047), unless the
                // message of the window says it for every file.
                if failure != Failure::RefusedToProcess || !writes::is_refused() {
                    (self.work.tell)(error);
                }
            }
            // A file that no longer reads is the person's to correct: told once, whoever waits.
            Err((error, None))
                if !std::mem::replace(&mut lock(&self.state).told_unreadable, true) =>
            {
                (self.work.tell)(error);
            }
            _ => {}
        }
    }

    /// Whether another write was asked for meanwhile; the turn ends when none was.
    fn next_in_turn(&self) -> bool {
        let mut state = lock(&self.state);
        if !state.again {
            state.writing = false;
            return false;
        }
        state.again = false;
        true
    }

    async fn flush(self: Arc<Self>) -> Result<(), ApiError> {
        self.wait_for_reading().await;
        let (done, answer) = async_channel::bounded(1);
        {
            let mut state = lock(&self.state);
            self.check_read(&state)?;
            if state.written >= state.changes {
                return Ok(());
            }
            let target = state.changes;
            state.flushes.push((target, done));
        }
        self.ask_write(When::Now);
        answer
            .recv()
            .await
            .unwrap_or_else(|_| Err(gone(&self.plugin)))
    }

    async fn wait_for_reading(&self) {
        let waiting = {
            let mut state = lock(&self.state);
            match state.reading {
                Reading::NotYet => {
                    let (sender, receiver) = async_channel::bounded(1);
                    state.readers.push(sender);
                    Some(receiver)
                }
                Reading::Read | Reading::Failed(_) => None,
            }
        };
        if let Some(waiting) = waiting {
            let _ = waiting.recv().await;
        }
    }

    /// The file of the store; the real root of a project is looked for on the disk.
    fn locate(&self) -> (Option<PathBuf>, Option<String>) {
        let Some(directory) = &self.directory else {
            return (None, None);
        };
        let plugin = match &self.owner {
            None => directory.join(&self.plugin),
            // Not an id of a plugin: it has no dot.
            Some(owner) => directory
                .join(OF_PROJECTS)
                .join(root_name(owner))
                .join(&self.plugin),
        };
        match &self.project {
            None => (Some(plugin.join("global.toml")), None),
            Some(paths) => {
                let name = root_name(paths);
                let root = paths.real_root().unwrap_or(paths.root());
                let file = plugin.join("projects").join(format!("{name}.toml"));
                (Some(file), Some(root.to_string_lossy().into_owned()))
            }
        }
    }

    /// By a task of the runtime.
    fn read(self: &Arc<Self>) {
        let (file, root) = self.locate();
        let read = match &file {
            Some(file) => read_values(file).map_err(|reason| self.unreadable(file, &reason)),
            None => Ok(BTreeMap::new()),
        };
        {
            let mut state = lock(&self.state);
            state.file = file;
            state.root = root;
        }
        self.read_ended(read);
    }

    fn read_ended(self: &Arc<Self>, read: Result<BTreeMap<String, String>, ApiError>) {
        let mut state = lock(&self.state);
        match read {
            Ok(mut values) => {
                // What was set meanwhile wins.
                apply(&mut values, &state.pending);
                state.size = size_of(&values);
                state.values = values;
                state.reading = Reading::Read;
            }
            Err(error) => state.reading = Reading::Failed(error),
        }
        state.readers.clear();
        let ask = !state.pending.is_empty() && matches!(state.reading, Reading::Read);
        state.scheduled |= ask;
        drop(state);
        if ask {
            self.ask_write(When::Later);
        }
    }

    /// By a task of the runtime, one at a time ([`Store::write_in_turn`]): the changes since the last write, over
    /// what the file has now. A failure says why too: the failure of the disk, or none for a file that does not
    /// read any more, which is left as it is (review B, finding 2). `None` while a write the system refused waits for
    /// its next try: its end goes on with the turn of the store in a task of the runtime.
    fn write(self: &Arc<Self>, waited: bool) -> Option<Result<(), (ApiError, Option<Failure>)>> {
        let (pending, upto, file, root) = {
            let mut state = lock(&self.state);
            state.scheduled = false;
            if !matches!(state.reading, Reading::Read) {
                return Some(Ok(()));
            }
            let pending = std::mem::take(&mut state.pending);
            (
                pending,
                state.changes,
                state.file.clone(),
                state.root.clone(),
            )
        };
        let Some(file) = file else {
            self.written(upto, Ok(()));
            return Some(Ok(()));
        };
        if pending.is_empty() {
            self.written(upto, Ok(()));
            return Some(Ok(()));
        }
        let (target, changes) = (file.clone(), pending.clone());
        let mut written = writes::write(
            &file,
            Place::Data,
            Kind::Change,
            Patience::Again,
            None,
            move || write_merged(&target, root.as_deref(), &changes),
        );
        if let Some(ended) = written.now() {
            return Some(self.write_ended(upto, &file, pending, ended));
        }
        let store = self.clone();
        written.then(move |ended| {
            let runtime = store.work.runtime.clone();
            runtime.spawn(Box::pin(async move {
                let result = store.write_ended(upto, &file, pending, ended);
                store.tell_failure(waited, result);
                if store.next_in_turn() {
                    store.write_on();
                }
            }));
        });
        None
    }

    /// What the write of the changes up to `upto` did.
    fn write_ended(
        &self,
        upto: u64,
        file: &Path,
        pending: BTreeMap<String, Option<String>>,
        ended: io::Result<Result<BTreeMap<String, String>, String>>,
    ) -> Result<(), (ApiError, Option<Failure>)> {
        let written = match ended {
            Ok(Ok(values)) => Ok(values),
            Ok(Err(reason)) => Err(Unwritten::Unreadable(reason)),
            Err(error) => Err(Unwritten::Disk(error)),
        };
        let result = match written {
            Ok(values) => {
                let mut state = lock(&self.state);
                // What another process wrote comes into memory; what changed meanwhile here stays over it.
                let mut values = values;
                let newer = state.pending.clone();
                apply(&mut values, &newer);
                state.size = size_of(&values);
                state.values = values;
                Ok(())
            }
            Err(unwritten) => {
                let mut state = lock(&self.state);
                // Written with the next write, under what changed meanwhile.
                for (key, value) in pending {
                    state.pending.entry(key).or_insert(value);
                }
                drop(state);
                match unwritten {
                    Unwritten::Disk(error) => {
                        let failure = Failure::found_in(&error).unwrap_or(Failure::Other);
                        Err((self.unwritable(&error, failure, file), Some(failure)))
                    }
                    Unwritten::Unreadable(reason) => {
                        Err((self.unreadable_now(file, &reason), None))
                    }
                }
            }
        };
        if result.is_ok() {
            lock(&self.state).told_unreadable = false;
        }
        self.written(upto, result.clone().map_err(|(error, _)| error));
        result
    }

    /// Answers the calls of `flush` that waited for the changes up to `upto`.
    fn written(&self, upto: u64, result: Result<(), ApiError>) {
        let mut state = lock(&self.state);
        if result.is_ok() {
            state.written = state.written.max(upto);
        }
        let (done, waiting): (Vec<_>, Vec<_>) = state
            .flushes
            .drain(..)
            .partition(|(target, _)| *target <= upto);
        state.flushes = waiting;
        drop(state);
        for (_, answer) in done {
            let _ = answer.try_send(result.clone());
        }
    }

    fn unreadable(&self, file: &Path, reason: &str) -> ApiError {
        ErrorCode::StorageUnreadable.error(
            format!("{}, file {}", self.place(None), file.display()),
            format!("the data of the plugin cannot be read: {reason}"),
            "the file that WebCyclone writes: `[values]` with texts",
            "correct the file, or delete it to start the data of the plugin anew; then open the project again",
        )
    }

    /// The file was read, and it does not read when the changes are to be written: it is left as it is.
    fn unreadable_now(&self, file: &Path, reason: &str) -> ApiError {
        ErrorCode::StorageUnreadable.error(
            format!("{}, file {}", self.place(None), file.display()),
            format!("the data of the plugin cannot be read any more, so it is not written over: {reason}"),
            "the file that WebCyclone writes: `[values]` with texts",
            "correct the file, or delete it to start the data of the plugin anew; the changes stay in memory and \
             are written with the next one",
        )
    }

    fn unwritable(&self, error: &io::Error, failure: Failure, file: &Path) -> ApiError {
        let fix = match failure {
            Failure::NoRoom => "make room on the disk",
            Failure::ReadOnlyDisk => {
                "the directory of the data of WebCyclone is on a disk that can only be read"
            }
            Failure::NotPermitted => "let the user write the directory of the data of WebCyclone",
            Failure::RefusedToProcess => {
                return ErrorCode::StorageUnwritable.error(
                    format!("{}, file {}", self.place(None), file.display()),
                    format!("the data of the plugin cannot be written: {error}"),
                    "a directory of the data that can be written",
                    format!(
                        "{}; the changes stay in memory and are written with the next one",
                        writes::refused_fix(
                            "the changes are written with the next one, or do again in a minute what the plugin \
                             keeps",
                            "quit WebCyclone and start it again"
                        )
                    ),
                );
            }
            Failure::Other => "check the disk",
        };
        ErrorCode::StorageUnwritable.error(
            format!("{}, file {}", self.place(None), file.display()),
            format!("the data of the plugin cannot be written: {error}"),
            "a directory of the data that can be written",
            format!("{fix}; the changes stay in memory and are written with the next one"),
        )
    }
}

fn gone(plugin: &str) -> ApiError {
    ErrorCode::StorageUnwritable.error(
        format!("plugin {plugin}, data"),
        "the application stopped the work of the data of the plugins",
        "a running application",
        "start WebCyclone again",
    )
}

fn apply(values: &mut BTreeMap<String, String>, changes: &BTreeMap<String, Option<String>>) {
    for (key, value) in changes {
        match value {
            Some(value) => values.insert(key.clone(), value.clone()),
            None => values.remove(key),
        };
    }
}

fn size_of(values: &BTreeMap<String, String>) -> usize {
    values
        .iter()
        .map(|(key, value)| key.len() + value.len())
        .sum()
}

/// The values of a file; no file is no values.
fn read_values(file: &Path) -> Result<BTreeMap<String, String>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.to_string()),
    };
    let table: toml::Table = text
        .parse()
        .map_err(|error: toml::de::Error| error.message().to_owned())?;
    let Some(values) = table.get(VALUES) else {
        return Ok(BTreeMap::new());
    };
    let values = values
        .as_table()
        .ok_or_else(|| format!("`{VALUES}` is not a table"))?;
    values
        .iter()
        .map(|(key, value)| match value {
            toml::Value::String(value) => Ok((key.clone(), value.clone())),
            _ => Err(format!("the value of `{key}` is not a text")),
        })
        .collect()
}

/// Why a store was not written.
enum Unwritten {
    Disk(io::Error),
    /// The file is there and does not read: what is in it is kept, the changes wait in memory.
    Unreadable(String),
}

/// Under the lock of the file: what is on the disk now with the changes over it, written whole. A file that
/// cannot be read is not written over: its other keys would be lost (review B, finding 2).
/// One try: `Ok(Err(_))` for a file that does not read.
fn write_merged(
    file: &Path,
    root: Option<&str>,
    changes: &BTreeMap<String, Option<String>>,
) -> io::Result<Result<BTreeMap<String, String>, String>> {
    // For the eyes of the person alone: what a plugin keeps may be the output of a program (docs/decisions/0190).
    if let Some(directory) = file.parent() {
        writes::create_dir_all(directory, Some(0o700))
            .map_err(|error| writes::failed_to_write(Place::Data, directory, error))?;
    }
    let held = crate::paths::lock_for_writing(&file.with_extension("lock"))?;
    let mut values = match read_values(file) {
        Ok(values) => values,
        Err(reason) => return Ok(Err(reason)),
    };
    apply(&mut values, changes);
    let mut table = toml::Table::new();
    if let Some(root) = root {
        table.insert(PROJECT.into(), toml::Value::String(root.to_owned()));
    }
    let shown = values
        .iter()
        .map(|(key, value)| (key.clone(), toml::Value::String(value.clone())));
    table.insert(VALUES.into(), toml::Value::Table(shown.collect()));
    let text = toml::to_string(&table).map_err(io::Error::other)?;
    let partial = file.with_extension(format!("toml.{}", std::process::id()));
    let written = crate::paths::write_whole(file, &partial, format!("{HEADER}{text}").as_bytes());
    drop(held);
    written.map(|()| Ok(values))
}

#[cfg(test)]
mod tests;
