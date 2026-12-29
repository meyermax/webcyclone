//! What the host knows about each plugin it found (PL-18, PL-19, PL-20): data for the window Plugins (step 11 of
//! stage 4) and for the API of control (stage 5).

use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use webcyclone_core::{
    GrantPlace, Permission,
    api::{errors::ApiError, manifest::Permissions, plugins::PortState},
};

use super::Asking;
use crate::lock;

/// Where a plugin was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    /// `<configuration directory>/plugins/<id>/`: every project of the user.
    Global,
    /// `<project>/.webcyclone/plugins/<id>/`: this project, while it is trusted.
    Project,
}

/// Where a plugin is in its life.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginState {
    /// Its folder is there; its manifest is being read.
    Found,
    /// It asks for permissions and a person has never answered for it (PL-15): not registered, no code runs.
    WaitsForPermissions,
    /// In the registry of the project: its contributions are seen, none of its code has run (PL-3).
    Registered,
    /// Its code is loaded and answers.
    Running,
    /// It cannot be registered or its code cannot be loaded; the error says why and where. A plugin that was
    /// registered stays so: its commands end with this error until its files change.
    Failed(ApiError),
    /// A person turned it off (PL-18, docs/decisions/0081): its manifest is read for the window Plugins, nothing of
    /// it is registered or run, also after a restart, until they turn it on.
    Disabled,
    /// `--safe-mode`: no third-party plugin is looked at or run (PL-19).
    SafeMode,
    /// A plugin of a project that is not trusted (PL-20, SEC-2): nothing of it is read or run until it is.
    UntrustedProject,
}

/// What a plugin says of itself for the question about its permissions: the table `permissions` of its texts in English,
/// a line for a kind of them. They are its words: whoever shows them says so.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Says(BTreeMap<String, String>);

impl Says {
    pub(crate) fn of(texts: &toml::Table) -> Self {
        let lines = texts.get("permissions").and_then(toml::Value::as_table);
        let lines = lines.into_iter().flatten();
        let lines =
            lines.filter_map(|(kind, line)| Some((kind.clone(), line.as_str()?.to_owned())));
        Self(lines.collect())
    }

    /// Why it asks for this.
    pub fn about(&self, permission: &Permission) -> Option<&str> {
        let kind = match permission {
            Permission::ReadFiles(_) => "files-read",
            Permission::WriteFiles(_) => "files-write",
            Permission::Network(_) => "network",
            Permission::Process(_) => "processes",
            Permission::ReadClipboard => "clipboard-read",
            Permission::WriteClipboard => "clipboard-write",
            Permission::Secrets => "secrets",
            Permission::Command(_) => "commands",
        };
        self.0.get(kind).map(String::as_str)
    }
}

/// A plugin as the host sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginStatus {
    /// The name of its folder, which is its id.
    pub id: String,
    pub origin: Origin,
    pub folder: PathBuf,
    pub state: PluginState,
    /// Its version, once its manifest is read.
    pub version: Option<String>,
    /// What is wrong while it works on: a new version that does not convert or load while the old one answers,
    /// handlers its contributions need that its code does not have (`plugin.missing-handler`).
    pub problems: Vec<ApiError>,
    /// Its folder has `frozen/frozen.toml` (PL-21, docs/decisions/0079): it is registered and runs from its
    /// snapshot, edits of its sources do not reach it.
    pub frozen: bool,
    /// Frozen, and the sources of its folder are not the snapshot: its `plugin.toml`, texts or modules were edited
    /// since it was frozen (the fingerprints differ).
    pub draft_differs: bool,
    /// What it may do beyond its contributions, as the decision to load it said (PL-14).
    pub granted: Option<Permissions>,
    /// Its name from its texts in English, once its manifest is read: the question to a person says it.
    pub name: Option<String>,
    /// Who made it, as its manifest says: its words, which nobody checked.
    pub author: Option<String>,
    /// What its manifest asks for, once it is read (PL-14).
    pub requested: Option<Permissions>,
    /// What it says about that.
    pub says: Says,
    /// The programs that come with it — the ones its language servers run from its folder — with their arguments:
    /// the question says that they are its own code, not a program of the system (docs/decisions/0084).
    pub programs: Vec<(String, Vec<String>)>,
    /// Where the answers of a person for it are kept, once its manifest is read.
    pub place: Option<GrantPlace>,
    /// The content of its folder as it was read last, which an answer of a person is for (docs/decisions/0214).
    pub code: Option<String>,
    /// What a person is asked about it now (PL-15): the window shows a notification with a button.
    pub asking: Option<Asking>,
    pub account: Account,
    /// The name of the recording of its calls being made in the project (AG-9, docs/decisions/0095).
    pub recording: Option<String>,
    /// What became of its version in Rust (stage 6): see [`super::port`] for where each case comes from.
    pub port: PortState,
}

/// What a plugin costs (PL-18). The calls are counted by the core (`Registry::stats`), the rest by the host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    /// The calls of its handlers that ended.
    pub calls: u64,
    /// Of them, the ones that ended with an error, a panic or a timeout.
    pub errors: u64,
    /// The time of its calls together.
    pub time: Duration,
    /// Of its longest call.
    pub worst_time: Duration,
    pub last_error: Option<ApiError>,
    /// The memory of its instance, in bytes; `None` while its code is not loaded.
    pub memory_bytes: Option<usize>,
    /// How many times a new version of its code replaced the one that answered.
    pub reloads: u64,
    /// The time its instances ran, every version of its code together: its code, the conversion of the values at the
    /// border, the services that answer at once — not the waits for a service nor for the instance (AG-17,
    /// docs/decisions/0124, decision 6).
    pub code_time: Duration,
    /// The most of [`Self::code_time`] within one [`CODE_WINDOW`](super::CODE_WINDOW) since it was registered in the
    /// project: what the threshold of a suggested port is compared with (AG-17, docs/decisions/0128). It only grows.
    pub busiest_code_time: Duration,
}

/// How many of the errors told about the plugins of a project the history keeps, the oldest go first.
pub const TOLD_HISTORY: usize = 100;

/// An error the person was told about a plugin (`Context::tell_about`): what the control API reads of what WebCyclone
/// showed about the plugin (docs/decisions/0107).
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub id: String,
    pub origin: Origin,
    pub error: ApiError,
    pub at: SystemTime,
    /// Taken back since: a later version loaded without it, its files were fixed, the plugin is gone.
    pub taken_back: bool,
}

/// The statuses of the plugins of a project and the ones who want to know when they change.
#[derive(Clone, Default)]
pub(crate) struct Statuses(Arc<Mutex<StatusesState>>);

/// Takes back what the person was told about a plugin (review B of stage 5, finding B3, docs/decisions/0104).
pub(crate) type Withdraw = Arc<dyn Fn(Vec<ApiError>) + Send + Sync>;

#[derive(Default)]
struct StatusesState {
    by_plugin: BTreeMap<(String, Origin), PluginStatus>,
    subscribers: Vec<async_channel::Sender<()>>,
    /// The errors the person was told about each plugin that are still true: its problems, or why it failed.
    told: BTreeMap<(String, Origin), Vec<ApiError>>,
    /// Every error told, the latest last, at most [`TOLD_HISTORY`].
    history: VecDeque<Told>,
    withdraw: Option<Withdraw>,
}

impl Statuses {
    /// What the person was told about a plugin is taken back by `withdraw` when it is not true any more.
    pub(crate) fn new(withdraw: Withdraw) -> Self {
        Self(Arc::new(Mutex::new(StatusesState {
            withdraw: Some(withdraw),
            ..StatusesState::default()
        })))
    }

    /// The person was told these errors about the plugin: when a change of its status leaves them out of its
    /// problems and its state — a later version of it loaded, its files were fixed — they are taken back.
    pub(crate) fn told(&self, id: &str, origin: Origin, errors: &[ApiError]) {
        let mut state = lock(&self.0);
        let told = state.told.entry((id.to_owned(), origin)).or_default();
        let mut new = Vec::new();
        for error in errors {
            if !told.contains(error) {
                told.push(error.clone());
                new.push(error.clone());
            }
        }
        for error in new {
            if state.history.len() == TOLD_HISTORY {
                state.history.pop_front();
            }
            state.history.push_back(Told {
                id: id.to_owned(),
                origin,
                error,
                at: SystemTime::now(),
                taken_back: false,
            });
        }
    }

    /// What the person was told about the plugins, the latest first.
    pub(crate) fn told_history(&self) -> Vec<Told> {
        lock(&self.0).history.iter().rev().cloned().collect()
    }

    pub(crate) fn all(&self) -> Vec<PluginStatus> {
        lock(&self.0).by_plugin.values().cloned().collect()
    }

    /// Changes the status of a plugin, made with `found` if there is none yet.
    pub(crate) fn change(
        &self,
        id: &str,
        origin: Origin,
        found: impl FnOnce() -> PluginStatus,
        change: impl FnOnce(&mut PluginStatus),
    ) {
        let mut state = lock(&self.0);
        let status = state
            .by_plugin
            .entry((id.to_owned(), origin))
            .or_insert_with(found);
        let before = status.clone();
        change(status);
        if *status != before {
            state.notify();
        }
        let key = (id.to_owned(), origin);
        let gone = state.not_true(&key);
        state.taken_back(&key, &gone);
        state.take_back(gone);
    }

    pub(crate) fn remove(&self, id: &str, origin: Origin) {
        let mut state = lock(&self.0);
        let key = (id.to_owned(), origin);
        if state.by_plugin.remove(&key).is_some() {
            state.notify();
        }
        let gone = state.told.remove(&key).unwrap_or_default();
        state.taken_back(&key, &gone);
        state.take_back(gone);
    }

    /// The ones who want to know hear of a change that is not in a status: the gate of the first frame opened, and
    /// what the statuses show of the plugins that wait for it changed (docs/decisions/0104).
    pub(crate) fn touch(&self) {
        lock(&self.0).notify();
    }

    /// A signal at each change from now on; a signal stands for any number of changes.
    pub(crate) fn subscribe(&self) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        lock(&self.0).subscribers.push(sender);
        receiver
    }
}

impl StatusesState {
    /// The errors told about the plugin that its status does not have any more; they are forgotten.
    fn not_true(&mut self, key: &(String, Origin)) -> Vec<ApiError> {
        let Some(status) = self.by_plugin.get(key) else {
            return Vec::new();
        };
        let failed = match &status.state {
            PluginState::Failed(error) => Some(error),
            _ => None,
        };
        let Some(told) = self.told.get_mut(key) else {
            return Vec::new();
        };
        let (still, gone): (Vec<ApiError>, Vec<ApiError>) = std::mem::take(told)
            .into_iter()
            .partition(|error| status.problems.contains(error) || failed == Some(error));
        *told = still;
        gone
    }

    /// Marks in the history what is taken back of the plugin.
    fn taken_back(&mut self, key: &(String, Origin), gone: &[ApiError]) {
        let of_it = self
            .history
            .iter_mut()
            .filter(|told| told.id == key.0 && told.origin == key.1);
        for told in of_it.filter(|told| gone.contains(&told.error)) {
            told.taken_back = true;
        }
    }

    /// Takes back what is not true any more. The callback only sends a message: it never reaches the statuses.
    fn take_back(&self, gone: Vec<ApiError>) {
        if let (false, Some(withdraw)) = (gone.is_empty(), &self.withdraw) {
            withdraw(gone);
        }
    }

    fn notify(&mut self) {
        self.subscribers.retain(|subscriber| {
            // Full: a signal waits already.
            !matches!(
                subscriber.try_send(()),
                Err(async_channel::TrySendError::Closed(_))
            )
        });
    }
}
