//! The service `plugins` of the contract (PL-18, PL-19, docs/decisions/0081): what the window Plugins shows and
//! does, made by the application over the host of plugins — the core does not know the host (AR-1), the built-in
//! plugin `plugins` knows only the contract (AR-3). A third-party plugin never reaches it: the rule of every
//! function is `BuiltInOnly` (`core::PERMISSION_RULES`), checked where the call enters the host.
//!
//! - The built-in plugins of the build are in the registry; the parts of the core (`ui`, `editor`, `navigation`,
//!   `app`) and the plugin of the host that hears the languages of documents are not plugins for a person and are
//!   left out. A client of a language server that a plugin describes names that plugin as its owner.
//! - The third-party plugins are the statuses of the host ([`ProjectPlugins::statuses`]), with the words of the
//!   question of permissions for what they ask (`permissions::lines`).
//! - [`changed`](Plugins::changed) follows the statuses of the host, the registry and the ends of calls.
//! - Show Plugin Folder asks the main thread to show the folder in the file manager of the system
//!   (`App::reveal_path`): nothing is run.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use gpui_kit::App;
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Permission, Registry, Runtime, TrustLevel,
    api::{
        BoxFuture,
        errors::ApiError,
        plugins::{
            ConsoleEntry, ConsoleLevel, PermissionLine, PluginAccount, PluginOrigin, PluginState,
            PluginSummary, Plugins, PortState,
        },
        processes::ProcessCommand,
    },
};
use webcyclone_plugin_host::{
    Level as LogLevel,
    lifecycle::{
        Origin, PluginState as HostState, PluginStatus, ProjectPlugins, WeakProjectPlugins,
    },
};

pub(crate) use crate::language_servers::Owners;

/// Shows a folder in the file manager of the system; the tests see what would be shown.
pub type RevealFolder = Arc<dyn Fn(&Path) + Send + Sync>;

/// The parts of the core and of the host that are registered as plugins but are not plugins for a person.
const NOT_PLUGINS: [&str; 5] = [
    "ui",
    "editor",
    "navigation",
    "app",
    webcyclone_plugin_host::lifecycle::ACTIVATION_PLUGIN,
];

/// The language of the names: the first release is in English.
const LOCALE: &str = "en";

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The service of a project. A clone is the same.
#[derive(Clone)]
pub(crate) struct PluginsService(Arc<Inner>);

struct Inner {
    registry: Registry,
    runtime: Arc<dyn Runtime>,
    /// The third-party plugins of the project: they start after the host of the project is made. Weakly: they hold
    /// this service through the host of their services.
    third_party: OnceLock<WeakProjectPlugins>,
    owners: Owners,
    mark: Mutex<Mark>,
    reveal: async_channel::Sender<PathBuf>,
    /// Hears of the folders a freeze or an unfreeze wrote for the person: the repository of the configuration takes
    /// them as the person's (docs/decisions/0094).
    saves: OnceLock<webcyclone_editor::SavedFile>,
    /// The folders of the sessions of agents of the project (AG-18, docs/decisions/0112).
    agents: crate::agent_session::AgentSessions,
}

#[derive(Default)]
struct Mark {
    value: u64,
    waiting: Vec<async_channel::Sender<()>>,
}

impl PluginsService {
    /// Who hears of the snapshots a person's freeze and unfreeze wrote.
    pub(crate) fn tell_saves(&self, saves: webcyclone_editor::SavedFile) {
        let _ = self.0.saves.set(saves);
    }

    /// The service of a project with this registry; the folders it shows go to `reveal`, the sessions of agents are
    /// made by `agents`.
    pub(crate) fn new(
        registry: &Registry,
        runtime: Arc<dyn Runtime>,
        owners: Owners,
        reveal: async_channel::Sender<PathBuf>,
        agents: crate::agent_session::AgentSessions,
    ) -> Self {
        let service = Self(Arc::new(Inner {
            registry: registry.clone(),
            runtime: runtime.clone(),
            third_party: OnceLock::new(),
            owners,
            mark: Mutex::new(Mark {
                value: 1,
                waiting: Vec::new(),
            }),
            reveal,
            saves: OnceLock::new(),
            agents,
        }));
        // A plugin comes or goes; a call ends, and so an account changes.
        let mut changes = registry.subscribe();
        let weak = Arc::downgrade(&service.0);
        runtime.spawn(Box::pin(async move {
            while changes.next().await.is_some() {
                let Some(inner) = weak.upgrade() else { return };
                inner.bump();
            }
        }));
        let calls = registry.calls_ended();
        let weak = Arc::downgrade(&service.0);
        runtime.spawn(Box::pin(async move {
            while calls.recv().await.is_ok() {
                let Some(inner) = weak.upgrade() else { return };
                inner.bump();
            }
        }));
        service
    }

    /// The third-party plugins of the project, once the host has them.
    pub(crate) fn connect(&self, plugins: &ProjectPlugins) {
        if self.0.third_party.set(plugins.downgrade()).is_err() {
            return;
        }
        let statuses = plugins.subscribe();
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(Box::pin(async move {
            while statuses.recv().await.is_ok() {
                let Some(inner) = weak.upgrade() else { return };
                inner.bump();
            }
        }));
        self.0.bump();
    }
}

/// Shows on the main thread the folders that the service is asked to show: with the file manager of the system,
/// or with `seam` in the tests.
pub(crate) fn serve_reveal(
    requests: async_channel::Receiver<PathBuf>,
    seam: Option<RevealFolder>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        while let Ok(folder) = requests.recv().await {
            match &seam {
                Some(seam) => seam(&folder),
                None => cx.update(|cx| cx.reveal_path(&folder)),
            }
        }
    })
    .detach();
}

impl Inner {
    fn bump(&self) {
        let mut mark = lock(&self.mark);
        mark.value += 1;
        for waiting in std::mem::take(&mut mark.waiting) {
            let _ = waiting.try_send(());
        }
    }

    /// The third-party plugins, while the project has them.
    fn plugins(&self) -> Option<ProjectPlugins> {
        self.third_party.get()?.upgrade()
    }

    fn third_party(&self) -> Vec<PluginStatus> {
        self.plugins()
            .map(|plugins| plugins.statuses())
            .unwrap_or_default()
    }

    fn built_in(&self) -> Vec<PluginSummary> {
        let owners = lock(&self.owners).clone();
        let plugins = self.registry.plugins().into_iter();
        let built_in = plugins.filter(|info| {
            info.trust == TrustLevel::BuiltIn && !NOT_PLUGINS.contains(&info.id.as_str())
        });
        built_in
            .map(|info| {
                let id = info.id.as_str();
                let stats = self.registry.stats(id).unwrap_or_default();
                PluginSummary {
                    id: id.to_owned(),
                    name: self
                        .registry
                        .plugin_name(id, LOCALE)
                        .unwrap_or_else(|| id.to_owned()),
                    version: Some(info.version.to_string()),
                    origin: PluginOrigin::BuiltIn,
                    state: PluginState::Running,
                    frozen: false,
                    draft_differs: false,
                    folder: None,
                    owner: owners.get(id).cloned(),
                    problems: Vec::new(),
                    permissions: Vec::new(),
                    asking: false,
                    recording: None,
                    // A part of the application: no version in Rust, no time of its own code apart from the
                    // application's.
                    port: PortState::None,
                    account: PluginAccount {
                        calls: stats.calls,
                        errors: stats.errors,
                        total_microseconds: microseconds(stats.total_time),
                        worst_microseconds: microseconds(stats.worst_time),
                        memory_bytes: None,
                        reloads: 0,
                        last_error: stats.last_error,
                        code_microseconds: None,
                    },
                }
            })
            .collect()
    }

    /// A third-party plugin of the project: the global one when both have the id (PL-20).
    fn status(&self, id: &str) -> Option<PluginStatus> {
        let mut statuses: Vec<_> = self
            .third_party()
            .into_iter()
            .filter(|status| status.id == id)
            .collect();
        statuses.sort_by_key(|status| status.origin);
        statuses.into_iter().next()
    }

    /// The plugin a person acts on: a third-party one of the project.
    /// The snapshot of a plugin a person froze or unfroze is theirs, also if the freeze failed half way.
    fn wrote_frozen(&self, id: &str) {
        if let (Some(saves), Some(status)) = (self.saves.get(), self.status(id)) {
            saves(
                &status
                    .folder
                    .join(webcyclone_plugin_host::lifecycle::frozen::FROZEN),
            );
        }
    }

    fn acting_on(&self, id: &str) -> Result<ProjectPlugins, ApiError> {
        let is_built_in = self
            .registry
            .plugin(id)
            .is_some_and(|info| info.trust == TrustLevel::BuiltIn);
        if is_built_in {
            return Err(ErrorCode::PluginBuiltIn.error(
                t!("plugins.place", plugin = id),
                t!("plugins.built_in", plugin = id),
                t!("plugins.built_in_expected"),
                t!("plugins.built_in_fix"),
            ));
        }
        self.plugins().ok_or_else(|| not_found(id))
    }
}

fn not_found(id: &str) -> ApiError {
    ErrorCode::PluginNotFound.error(
        t!("plugins.place", plugin = id),
        t!("plugins.unknown", plugin = id),
        t!("plugins.unknown_expected"),
        t!("plugins.unknown_fix"),
    )
}

fn microseconds(time: std::time::Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// A status of the host as the contract says it. `window_drawn`: the window of the project drew its first frame
/// (PL-3); until then a registered plugin waits for it (docs/decisions/0104).
pub(crate) fn summary(status: PluginStatus, window_drawn: bool) -> PluginSummary {
    let state = match status.state {
        HostState::Found => PluginState::Found,
        HostState::WaitsForPermissions => PluginState::WaitsForPermissions,
        HostState::Registered if !window_drawn => PluginState::WaitsForWindow,
        HostState::Registered => PluginState::Sleeping,
        HostState::Running => PluginState::Running,
        HostState::Failed(error) => PluginState::Failed(error),
        HostState::Disabled => PluginState::Disabled,
        HostState::SafeMode => PluginState::SafeMode,
        HostState::UntrustedProject => PluginState::UntrustedProject,
    };
    let requested = status.requested.clone().unwrap_or_default();
    let granted = Permission::all(&status.granted.clone().unwrap_or_default());
    let new: BTreeSet<Permission> = status
        .asking
        .as_ref()
        .map(|asking| asking.new.clone())
        .unwrap_or_default();
    // The same words as the question of the permissions (docs/decisions/0078).
    let lines = crate::permissions::lines(&requested, &new);
    let permissions = Permission::all(&requested)
        .into_iter()
        .zip(lines)
        .map(|(permission, line)| PermissionLine {
            text: line.text,
            granted: permission.is_in(&granted),
            new: line.is_new,
            dangerous: line.is_dangerous,
        })
        .collect();
    let account = &status.account;
    PluginSummary {
        name: status.name.clone().unwrap_or_else(|| status.id.clone()),
        id: status.id,
        version: status.version,
        origin: match status.origin {
            Origin::Global => PluginOrigin::Global,
            Origin::Project => PluginOrigin::Project,
        },
        state,
        frozen: status.frozen,
        draft_differs: status.draft_differs,
        folder: Some(status.folder.display().to_string()),
        owner: None,
        problems: status.problems,
        permissions,
        asking: status.asking.is_some(),
        recording: status.recording,
        // As the host has it: `suggested` comes from the account and a setting (step 8 of stage 6).
        port: status.port,
        account: PluginAccount {
            calls: account.calls,
            errors: account.errors,
            total_microseconds: microseconds(account.time),
            worst_microseconds: microseconds(account.worst_time),
            memory_bytes: account
                .memory_bytes
                .map(|bytes| u64::try_from(bytes).unwrap_or(u64::MAX)),
            reloads: account.reloads,
            last_error: account.last_error.clone(),
            code_microseconds: Some(microseconds(account.code_time)),
        },
    }
}

impl Plugins for PluginsService {
    fn all(&self) -> Result<Vec<PluginSummary>, ApiError> {
        let mut built_in = self.0.built_in();
        built_in.sort_by(|a, b| a.id.cmp(&b.id));
        let drawn = self
            .0
            .plugins()
            .is_none_or(|plugins| plugins.gate_is_open());
        let third_party = self.0.third_party().into_iter();
        let mut third_party: Vec<_> = third_party.map(|status| summary(status, drawn)).collect();
        third_party.sort_by(|a, b| (&a.id, a.origin).cmp(&(&b.id, b.origin)));
        built_in.extend(third_party);
        Ok(built_in)
    }

    fn console(&self, plugin: String, count: u32) -> Result<Vec<ConsoleEntry>, ApiError> {
        if self.0.status(&plugin).is_none() {
            return match self.0.registry.plugin(&plugin) {
                // A built-in plugin writes no console.
                Some(_) => Ok(Vec::new()),
                None => Err(not_found(&plugin)),
            };
        }
        let lines = self
            .0
            .plugins()
            .and_then(|plugins| plugins.console(&plugin, count as usize))
            .unwrap_or_default();
        Ok(lines
            .into_iter()
            .map(|line| ConsoleEntry {
                level: match line.level {
                    LogLevel::Debug => ConsoleLevel::Debug,
                    LogLevel::Info => ConsoleLevel::Info,
                    LogLevel::Warn => ConsoleLevel::Warn,
                    LogLevel::Error => ConsoleLevel::Error,
                },
                text: line.text,
            })
            .collect())
    }

    fn changed(&self, after: u64) -> BoxFuture<'_, Result<u64, ApiError>> {
        Box::pin(async move {
            loop {
                let waiting = {
                    let mut mark = lock(&self.0.mark);
                    if mark.value > after {
                        return Ok(mark.value);
                    }
                    let (sender, receiver) = async_channel::bounded(1);
                    mark.waiting.push(sender);
                    receiver
                };
                let _ = waiting.recv().await;
            }
        })
    }

    fn reload(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.0.acting_on(&plugin)?.reload(&plugin).await })
    }

    fn set_enabled(&self, plugin: String, enabled: bool) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let plugins = self.0.acting_on(&plugin)?;
            plugins.set_enabled(&plugin, enabled).await
        })
    }

    fn freeze(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let plugins = self.0.acting_on(&plugin)?;
            // Before too: the status says frozen while this waits, and an operation of the repository may come
            // between (a race of the tests under load, step 5 of stage 5).
            self.0.wrote_frozen(&plugin);
            let done = plugins.freeze(&plugin).await;
            self.0.wrote_frozen(&plugin);
            done
        })
    }

    fn unfreeze(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let plugins = self.0.acting_on(&plugin)?;
            self.0.wrote_frozen(&plugin);
            let done = plugins.unfreeze(&plugin).await;
            self.0.wrote_frozen(&plugin);
            done
        })
    }

    fn start_recording(&self, plugin: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let plugins = self.0.acting_on(&plugin)?;
            plugins.start_recording(&plugin, None).await
        })
    }

    fn stop_recording(&self, plugin: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let kept = self.0.acting_on(&plugin)?.stop_recording(&plugin).await?;
            // A recording a person stops is theirs, as a file they saved: the repository of the configuration takes
            // it apart from the changes of agents, and no rollback of an agent takes it (docs/decisions/0098).
            if let Some(saves) = self.0.saves.get() {
                saves(&kept.file);
            }
            Ok(kept.file.display().to_string())
        })
    }

    /// The command of a session of an agent (AG-18): its folder is written on the thread of the call, never the one
    /// that draws.
    fn agent_session(
        &self,
        agent: String,
        program: String,
        arguments: Vec<String>,
    ) -> BoxFuture<'_, Result<ProcessCommand, ApiError>> {
        Box::pin(async move { self.0.agents.start(&agent, program, &arguments).await })
    }

    fn show_folder(&self, plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.0.acting_on(&plugin)?;
            let status = self.0.status(&plugin).ok_or_else(|| not_found(&plugin))?;
            let id = plugin.as_str();
            self.0.reveal.send(status.folder).await.map_err(|_| {
                ErrorCode::CallCancelled.error(
                    t!("plugins.place", plugin = id),
                    t!("plugins.closed"),
                    t!("plugins.closed_expected"),
                    t!("plugins.closed_fix"),
                )
            })
        })
    }
}
