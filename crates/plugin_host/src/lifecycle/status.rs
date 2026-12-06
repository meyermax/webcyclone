//! What the host knows about each plugin it found (PL-18, PL-19, PL-20): data for the window Plugins (step 11 of
//! stage 4) and for the API of control (stage 5).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use webcyclone_core::{
    GrantPlace,
    api::{errors::ApiError, manifest::Permissions},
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
    /// What its manifest asks for, once it is read (PL-14).
    pub requested: Option<Permissions>,
    /// The programs that come with it — the ones its language servers run from its folder — with their arguments:
    /// the question says that they are its own code, not a program of the system (docs/decisions/0084).
    pub programs: Vec<(String, Vec<String>)>,
    /// Where the answers of a person for it are kept, once its manifest is read.
    pub place: Option<GrantPlace>,
    /// What a person is asked about it now (PL-15): the window shows a notification with a button.
    pub asking: Option<Asking>,
    pub account: Account,
    /// The name of the recording of its calls being made in the project (AG-9, docs/decisions/0095).
    pub recording: Option<String>,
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
}

/// The statuses of the plugins of a project and the ones who want to know when they change.
#[derive(Clone, Default)]
pub(crate) struct Statuses(Arc<Mutex<StatusesState>>);

#[derive(Default)]
struct StatusesState {
    by_plugin: BTreeMap<(String, Origin), PluginStatus>,
    subscribers: Vec<async_channel::Sender<()>>,
}

impl Statuses {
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
    }

    pub(crate) fn remove(&self, id: &str, origin: Origin) {
        let mut state = lock(&self.0);
        if state.by_plugin.remove(&(id.to_owned(), origin)).is_some() {
            state.notify();
        }
    }

    /// A signal at each change from now on; a signal stands for any number of changes.
    pub(crate) fn subscribe(&self) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        lock(&self.0).subscribers.push(sender);
        receiver
    }
}

impl StatusesState {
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
