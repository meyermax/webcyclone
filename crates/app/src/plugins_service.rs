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
//! - [`changed`](Plugins::changed) follows the statuses of the host, the registry, the ends of calls and the setting
//!   of the threshold of a suggested port.
//! - A third-party plugin without a port whose code was busy is `suggested` for a port to Rust (AG-17,
//!   docs/decisions/0128): the busiest ten seconds of its own code (`Account::busiest_code_time` of the host) reached
//!   the threshold of the setting [`PORT_THRESHOLD`]. The rule is here, where the setting is: the window Plugins and
//!   `plugins.list` read what it made.
//! - Show Plugin Folder shows the folder in the file manager of the system: Finder is asked to select it, nothing of
//!   the plugin is run.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Duration,
};

use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Permission, Registry, Runtime, SettingsStore, TrustLevel,
    api::{
        BoxFuture,
        errors::ApiError,
        plugins::{
            ConsoleEntry, ConsoleLevel, PermissionLine, PluginAccount, PluginOrigin, PluginState,
            PluginSummary, Plugins, PortState,
        },
        processes::ProcessCommand,
        settings::Settings as _,
        values::Value,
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

/// The setting of the threshold of a suggested port (AG-17, docs/decisions/0128): milliseconds of the busiest ten
/// seconds of the own code of a plugin; 0 or less, no plugin is suggested. The built-in plugin `plugins` contributes it
/// with this key and [`PORT_THRESHOLD_DEFAULT`] (a test); without that plugin in the build the default counts.
pub(crate) const PORT_THRESHOLD: &str = "plugins.port-threshold";
pub(crate) const PORT_THRESHOLD_DEFAULT: i64 = 500;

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
    saves: OnceLock<crate::agent_changes::SavedFile>,
    /// The folders of the sessions of agents of the project (AG-18, docs/decisions/0112).
    agents: crate::agent_session::AgentSessions,
    /// What the setting [`PORT_THRESHOLD`] says now; `None`: no plugin is suggested.
    threshold: Mutex<Option<Duration>>,
}

#[derive(Default)]
struct Mark {
    value: u64,
    waiting: Vec<async_channel::Sender<()>>,
}

impl PluginsService {
    /// Who hears of the snapshots a person's freeze and unfreeze wrote.
    pub(crate) fn tell_saves(&self, saves: crate::agent_changes::SavedFile) {
        let _ = self.0.saves.set(saves);
    }

    /// The service of a project with this registry and the settings of the project; the folders it shows go to
    /// `reveal`, the sessions of agents are made by `agents`.
    pub(crate) fn new(
        registry: &Registry,
        settings: &SettingsStore,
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
            threshold: Mutex::new(threshold_of(
                settings.get(PORT_THRESHOLD.to_owned()).ok().as_ref(),
            )),
        }));
        // The threshold: the plugin `plugins` contributes the setting after this is made, the files of the settings are
        // read later, and the person or an agent changes it while the plugins run.
        let mut changes = settings.subscribe();
        let weak = Arc::downgrade(&service.0);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                if change.key != PORT_THRESHOLD {
                    continue;
                }
                let Some(inner) = weak.upgrade() else { return };
                inner.set_threshold(threshold_of(change.value.as_ref()));
            }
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

    /// A third-party plugin as [`Plugins::all`] gives it: the answers of the actions of the control API say the same.
    pub(crate) fn summary(&self, status: PluginStatus) -> PluginSummary {
        summary(status, self.0.window_drawn(), self.0.threshold())
    }

    /// The third-party plugins of the project, once the host has them.
    pub(crate) fn connect(&self, plugins: &ProjectPlugins) {
        if self.0.third_party.set(plugins.downgrade()).is_err() {
            return;
        }
        // Under the lock of the threshold, which a change of the setting takes too: the host never keeps an old one.
        plugins.tell_when_code_reaches(*lock(&self.0.threshold));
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

/// Shows the folders that the service is asked to show: with the file manager of the system, or with `seam` in the
/// tests. Off the main thread: the system is asked by a process of its own.
pub(crate) fn serve_reveal(
    requests: async_channel::Receiver<PathBuf>,
    seam: Option<RevealFolder>,
    project: PathBuf,
    program: &crate::program::Program,
) {
    program.spawn(async move {
        while let Ok(folder) = requests.recv().await {
            match &seam {
                Some(seam) => seam(&folder),
                // Nobody waits for the folder: a system without a file manager shows none.
                None => {
                    let _ = webcyclone_core::reveal_with_the_system(&folder, Some(&project));
                }
            }
        }
    });
}

/// The threshold a value of [`PORT_THRESHOLD`] says; the default without one.
fn threshold_of(value: Option<&Value>) -> Option<Duration> {
    let milliseconds = match value {
        Some(Value::Integer(milliseconds)) => *milliseconds,
        _ => PORT_THRESHOLD_DEFAULT,
    };
    u64::try_from(milliseconds)
        .ok()
        .filter(|milliseconds| *milliseconds > 0)
        .map(Duration::from_millis)
}

/// What the service says of the port of a third-party plugin: the host's, or `suggested` for one without a port that
/// may run its code — registered, frozen or one a person can freeze — whose busiest ten seconds of its own code reached
/// the threshold (AG-17, docs/decisions/0128). Not one that failed, is turned off or is not read: a port would not make
/// it work.
fn port_of(status: &PluginStatus, threshold: Option<Duration>) -> PortState {
    let runs = matches!(status.state, HostState::Registered | HostState::Running);
    let busy = threshold.is_some_and(|threshold| status.account.busiest_code_time >= threshold);
    match (&status.port, runs && busy) {
        (PortState::None, true) => PortState::Suggested,
        (port, _) => port.clone(),
    }
}

impl Inner {
    /// Whether the window of the project drew its first frame (PL-3).
    fn window_drawn(&self) -> bool {
        self.plugins().is_none_or(|plugins| plugins.gate_is_open())
    }

    /// The threshold of a suggested port now.
    fn threshold(&self) -> Option<Duration> {
        *lock(&self.threshold)
    }

    /// The setting changed: the plugins are marked anew, and the host tells when one reaches the new threshold — the
    /// host of the project once it is connected, which is told then.
    fn set_threshold(&self, threshold: Option<Duration>) {
        let mut current = lock(&self.threshold);
        if *current == threshold {
            return;
        }
        *current = threshold;
        if let Some(plugins) = self.plugins() {
            plugins.tell_when_code_reaches(threshold);
        }
        drop(current);
        self.bump();
    }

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
                    author: None,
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
                        busiest_code_microseconds: None,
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
/// (PL-3); until then a registered plugin waits for it (docs/decisions/0104). `threshold`: of a suggested port.
fn summary(status: PluginStatus, window_drawn: bool, threshold: Option<Duration>) -> PluginSummary {
    let port = port_of(&status, threshold);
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
        // What its code had before it changed waits for the answer too (docs/decisions/0214).
        .map(|asking| asking.new.union(&asking.before).cloned().collect())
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
        // The window Plugins fills it with what the manifest says (S7, E3).
        author: None,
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
        port,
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
            // The measure of the threshold of a suggested port (docs/decisions/0128, 0129).
            busiest_code_microseconds: Some(microseconds(account.busiest_code_time)),
        },
    }
}

impl Plugins for PluginsService {
    /// On the main thread too (AR-4): the statuses of the host with their accounts and the threshold are in memory.
    fn all(&self) -> Result<Vec<PluginSummary>, ApiError> {
        let mut built_in = self.0.built_in();
        built_in.sort_by(|a, b| a.id.cmp(&b.id));
        let (drawn, threshold) = (self.0.window_drawn(), self.0.threshold());
        let third_party = self.0.third_party().into_iter();
        let mut third_party: Vec<_> = third_party
            .map(|status| summary(status, drawn, threshold))
            .collect();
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use webcyclone_core::api::errors::ApiError;
    use webcyclone_plugin_host::lifecycle::Account;

    use super::*;

    fn status(state: HostState, port: PortState, busiest: u64) -> PluginStatus {
        PluginStatus {
            id: "acme.busy".into(),
            origin: Origin::Global,
            folder: PathBuf::from("/plugins/acme.busy"),
            state,
            version: Some("1.0.0".into()),
            problems: Vec::new(),
            frozen: false,
            draft_differs: false,
            granted: None,
            name: None,
            requested: None,
            says: Default::default(),
            programs: Vec::new(),
            place: None,
            code: None,
            asking: None,
            account: Account {
                busiest_code_time: Duration::from_millis(busiest),
                code_time: Duration::from_millis(busiest * 10),
                ..Account::default()
            },
            recording: None,
            port,
        }
    }

    const HALF: Option<Duration> = Some(Duration::from_millis(500));

    /// AG-17 (docs/decisions/0128): a plugin without a port that may run its code is suggested from the threshold up,
    /// not below it; the time of all its calls together is not what counts.
    #[test]
    fn ag17_a_plugin_is_suggested_from_the_threshold_up() {
        let port = |state, busiest| port_of(&status(state, PortState::None, busiest), HALF);
        assert_eq!(port(HostState::Running, 499), PortState::None);
        assert_eq!(port(HostState::Running, 500), PortState::Suggested);
        assert_eq!(
            port(HostState::Registered, 5_000),
            PortState::Suggested,
            "asleep since"
        );
        assert_eq!(
            port_of(&status(HostState::Running, PortState::None, 499), None),
            PortState::None
        );
        assert_eq!(
            port_of(&status(HostState::Running, PortState::None, 60_000), None),
            PortState::None,
            "no threshold: none is suggested"
        );
    }

    /// AG-17: a port begun, running, out of date or fallen back has its own state; a plugin that does not run its code
    /// — failed, turned off, not read — is not suggested: a port would not make it work.
    #[test]
    fn ag17_a_plugin_with_a_port_or_without_its_code_is_not_suggested() {
        let error = ApiError::new(
            "plugin.trap",
            "plugin acme.busy",
            "a trap",
            "a call",
            "port it again",
        );
        for port in [
            PortState::Project,
            PortState::Active,
            PortState::Stale(error.clone()),
            PortState::FellBack(error.clone()),
        ] {
            let status = status(HostState::Running, port.clone(), 60_000);
            assert_eq!(port_of(&status, HALF), port);
        }
        for state in [
            HostState::Found,
            HostState::WaitsForPermissions,
            HostState::Failed(error),
            HostState::Disabled,
            HostState::SafeMode,
            HostState::UntrustedProject,
        ] {
            let status = status(state.clone(), PortState::None, 60_000);
            assert_eq!(port_of(&status, HALF), PortState::None, "{state:?}");
        }
    }

    /// AG-17: the value of the setting is milliseconds; 0 or less suggests none; without the setting — a build without
    /// the plugin `plugins` — the default counts.
    #[test]
    fn ag17_the_threshold_is_the_setting_in_milliseconds() {
        assert_eq!(
            threshold_of(Some(&Value::Integer(250))),
            Some(Duration::from_millis(250))
        );
        assert_eq!(threshold_of(Some(&Value::Integer(0))), None);
        assert_eq!(threshold_of(Some(&Value::Integer(-1))), None);
        assert_eq!(threshold_of(None), Some(Duration::from_millis(500)));
    }

    /// The service of a project without plugins and without the window: no end of a call raises its mark.
    struct Quiet {
        _dir: tempfile::TempDir,
        settings: SettingsStore,
        service: PluginsService,
        plugins: ProjectPlugins,
        _process: webcyclone_plugin_host::lifecycle::ProcessPlugins,
    }

    fn quiet() -> Quiet {
        use webcyclone_core::{
            SettingsFiles,
            testing::{TestHost, ThreadRuntime, plugin, setting},
        };
        use webcyclone_plugin_host::lifecycle::{
            GrantAsked, ProcessPlugins, ProcessSettings, ProjectParts,
        };
        let dir = tempfile::tempdir().unwrap();
        let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
        let test = TestHost::at(dir.path(), runtime.clone());
        // The setting as the plugin `plugins` contributes it, without its window.
        let contributions = vec![setting(PORT_THRESHOLD, PORT_THRESHOLD_DEFAULT).into()];
        test.registry
            .register(plugin("plugins", contributions), TrustLevel::BuiltIn)
            .unwrap();
        let files = SettingsFiles {
            user: Some(dir.path().join("settings.toml")),
            project: None,
        };
        let settings = SettingsStore::new(test.calls.clone(), runtime.clone(), files);
        let (reveal, _) = async_channel::unbounded();
        let agents = crate::agent_session::AgentSessions {
            startup: crate::agent_session::AgentStartup::default(),
            data_dir: None,
            project: dir.path().to_owned(),
            safe_mode: false,
        };
        let service = PluginsService::new(
            &test.registry,
            &settings,
            runtime.clone(),
            Owners::default(),
            reveal,
            agents,
        );
        let process = ProcessPlugins::new(ProcessSettings {
            global: None,
            cache: None,
            safe_mode: false,
            watch_the_disk: false,
            host: webcyclone_plugin_host::Settings::default(),
            data: None,
        });
        let plugins = ProjectPlugins::start(
            &process,
            ProjectParts {
                calls: test.calls.clone(),
                services: test.host(),
                runtime,
                root: dir.path().to_owned(),
                trust: test.trust.clone(),
                changes: None,
                decision: Arc::new(GrantAsked),
                tell: Arc::new(|_| {}),
                withdraw: Arc::new(|_| {}),
            },
        );
        Quiet {
            _dir: dir,
            settings,
            service,
            plugins,
            _process: process,
        }
    }

    /// The mark of the service once nothing has changed for a while.
    fn settled(service: &PluginsService) -> u64 {
        let mut mark = webcyclone_core::testing::wait(service.changed(0)).unwrap();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let next = futures_lite::future::block_on(futures_lite::future::poll_once(
                service.changed(mark),
            ));
            match next {
                Some(Ok(next)) => mark = next,
                _ => return mark,
            }
        }
    }

    /// AG-17: the host of the project gets the threshold when it is connected, and each new one; a change of the
    /// setting raises the mark of the service by itself — here no end of a call would.
    #[test]
    fn ag17_a_change_of_the_threshold_raises_the_mark_and_reaches_the_host() {
        use webcyclone_core::{
            SettingsLayer,
            testing::{eventually, wait},
        };
        let quiet = quiet();
        quiet.service.connect(&quiet.plugins);
        assert_eq!(quiet.plugins.code_level(), Some(Duration::from_millis(500)));
        let before = settled(&quiet.service);

        let set = quiet.settings.set(SettingsLayer::User, PORT_THRESHOLD, 250);
        wait(set.unwrap()).unwrap();
        let after = wait(quiet.service.changed(before)).unwrap();
        assert!(after > before);
        eventually(|| quiet.plugins.code_level() == Some(Duration::from_millis(250)));

        let set = quiet.settings.set(SettingsLayer::User, PORT_THRESHOLD, 0);
        wait(set.unwrap()).unwrap();
        eventually(|| quiet.plugins.code_level().is_none());
    }

    /// AG-17: the setting the service reads is the one the plugin `plugins` contributes, with the same default, and its
    /// window is the one of the host the description names.
    #[cfg(feature = "builtin-plugins")]
    #[test]
    fn ag17_the_setting_is_the_one_of_the_plugin_plugins() {
        assert_eq!(PORT_THRESHOLD, webcyclone_builtin_plugins::PORT_THRESHOLD);
        assert_eq!(
            PORT_THRESHOLD_DEFAULT,
            webcyclone_builtin_plugins::PORT_THRESHOLD_DEFAULT
        );
        assert_eq!(
            webcyclone_plugin_host::lifecycle::CODE_WINDOW,
            Duration::from_secs(10)
        );
        let texts = include_str!("../../builtin/plugins/locales/en.toml");
        assert!(
            texts.contains("port-threshold = \"When the window Plugins says that a port to Rust would make a plugin \
                            faster: milliseconds its own code ran within ten seconds"),
            "the description says the window of the host"
        );
    }
}
