//! The third-party plugins of one project (PL-3, PL-19, PL-20, SEC-2): found in the folder of the global plugins
//! and, while the project is trusted, in its own; registered as `TrustLevel::ThirdParty`; registered again when
//! their manifests change, removed when their folders are; their code loaded when something needs it.
//!
//! Every change goes through one task of the project, in order ([`Job`]): the disk is read there, never on the
//! thread that asks (AR-4), and two changes of one plugin never race.
//!
//! A frozen plugin (PL-21, docs/decisions/0079) is registered with the manifest of its snapshot and runs from it;
//! the decision to load it gets that manifest, so what it asks for is what it asked for when it was frozen. A
//! snapshot that does not match its fingerprint is not registered at all.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use webcyclone_core::{
    Calls, ErrorCode, GrantPlace, Paths, Permission, ProjectTrust, Registry, Runtime, TrustLevel,
    WatchedChanges,
    api::{
        self as api, Plugin,
        errors::{ApiError, SourcePlace},
        listeners::DocumentListener,
        manifest::{Contribution, Manifest, Permissions},
        plugins::PortState,
        text::Position,
    },
};

use super::{
    Decision, Gate, LoadDecision, Origin, PluginState, PluginStatus, ProcessPlugins, RecordingEnds,
    Says, Statuses,
    activation::{self, LanguageWatch},
    content::Content,
    found,
    frozen::{self, FROZEN, FROZEN_TOML, Material},
    global::{Changed, changed_since, folders},
    in_thread,
    lazy::{Context, Lazy, Source},
};
use crate::{
    LogLine, lock,
    manifest::{self, MANIFEST, ReadManifest},
    permissions::ProjectFiles,
    recording::{self, Ended, Header, Kept, RecordingEnd, Where, replay},
};

/// Where the folder of a plugin is, by its id.
pub type FolderOf = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What a project gives its plugins.
pub struct ProjectParts {
    /// The calls of the plugins of the project, with its registry: the plugins are registered there, and a plugin that
    /// did not get the events that came while it was loaded is told that they are lost (docs/decisions/0090).
    pub calls: Calls,
    /// The services the plugins get; each plugin gets them from `Registry::host_of`, and its calls are checked
    /// against what a person allowed it (docs/decisions/0078).
    pub services: api::Host,
    /// Its tasks: closing the project ends them.
    pub runtime: Arc<dyn Runtime>,
    /// The root as the project was opened.
    pub root: PathBuf,
    pub trust: ProjectTrust,
    /// What the watcher of the project sees from now on: the plugins of the project and `project-file`.
    pub changes: Option<WatchedChanges>,
    /// Whether a plugin may be loaded and with what: what a person answered ([`super::Answers`] of the process).
    pub decision: Arc<dyn LoadDecision>,
    /// Shows errors to the user: in the window, with the name of the plugin and the place.
    pub tell: Arc<dyn Fn(Vec<ApiError>) + Send + Sync>,
    /// Takes back errors of a plugin `tell` showed that are not true any more: a later version of the plugin loaded
    /// without them, its files were fixed (review B of stage 5, finding B3, docs/decisions/0104).
    pub withdraw: Arc<dyn Fn(Vec<ApiError>) + Send + Sync>,
}

/// The third-party plugins of a project. A clone is the same.
#[derive(Clone)]
pub struct ProjectPlugins(Arc<Project>);

/// The plugins of a project without keeping them: for whoever the plugins hold through their services, such as the
/// service of the window Plugins (docs/decisions/0081), which would else keep the project alive.
#[derive(Clone)]
pub struct WeakProjectPlugins(Weak<Project>);

impl WeakProjectPlugins {
    /// The plugins, while the project has them.
    pub fn upgrade(&self) -> Option<ProjectPlugins> {
        self.0.upgrade().map(ProjectPlugins)
    }
}

pub(super) struct Project {
    pub(super) process: ProcessPlugins,
    registry: Registry,
    pub(super) root: PathBuf,
    /// The real path of the root, found by the task of the project: where the answers for its plugins are kept.
    real_root: OnceLock<PathBuf>,
    trust: ProjectTrust,
    decision: Arc<dyn LoadDecision>,
    context: Arc<Context>,
    members: Mutex<BTreeMap<(String, Origin), Member>>,
    /// The folders of the plugins that are on their way into the registry: who hears of one there asks for its folder at once,
    /// such as the client of its language server (PL-11), and it is no member yet.
    coming: Mutex<BTreeMap<String, PathBuf>>,
    /// The fingerprint of the files of the grammars of each registered plugin: a plugin whose grammar changed is
    /// registered again, so its documents take the new one (docs/decisions/0080).
    grammars: Mutex<BTreeMap<(String, Origin), Vec<u8>>>,
    languages: Arc<LanguageWatch>,
    jobs: async_channel::Sender<Job>,
    closed: AtomicBool,
    /// The job that runs is what a person asked (Reload): an error of a plugin is told again even when it is the
    /// one told before (review B, finding 6).
    asked: AtomicBool,
    /// The error told about each plugin, with the content of the files its manifest is read from then: the same
    /// error of the same files is not told again (review B, finding 6).
    told: Mutex<BTreeMap<(String, Origin), (ApiError, u64)>>,
    /// How many times the folder of a plugin was read: for the tests of the watchers.
    looks: AtomicU64,
    /// Before the folders of the plugins were read the first time.
    since: SystemTime,
}

/// A plugin found in a folder.
struct Member {
    /// While it is in the registry.
    lazy: Option<Arc<Lazy>>,
}

/// What the task of the project does, in order.
enum Job {
    /// Look at the folder of the plugins of this origin.
    Scan(Origin),
    /// Look at the folder of one plugin.
    Refresh(String, Origin),
    Trusted(bool),
    /// The first frame: what `activation` and the open documents say wakes plugins.
    FirstFrame,
    /// Paths of the project that changed, relative to its root.
    Files(Vec<String>),
    /// The system watches the project from now, and tells nothing of what was before.
    Watched,
    /// `--safe-mode`: the plugins are listed, the user is told.
    SafeMode,
    /// A person answered about permissions: every plugin is decided again.
    Answers,
    /// What a person does to one plugin from the window Plugins, in its turn among the changes.
    Act(Box<dyn FnOnce(&Project) + Send>),
    /// A job a method of an agent caused: what it makes run is the agent's (docs/decisions/0102).
    ForAgent(Box<Job>),
}

impl Job {
    /// The job, kept as the agent's when a method of an agent asks for it now.
    fn now(self) -> Self {
        match webcyclone_core::is_for_agent() {
            true => Self::ForAgent(Box::new(self)),
            false => self,
        }
    }
}

impl ProjectPlugins {
    /// Starts looking for the plugins of the project in the background.
    pub fn start(process: &ProcessPlugins, parts: ProjectParts) -> Self {
        let ProjectParts {
            calls,
            services,
            runtime,
            root,
            trust,
            changes,
            decision,
            tell,
            withdraw,
        } = parts;
        let registry = calls.registry().clone();
        let limits = process.host().limits();
        // No plugin reaches the data and the settings of WebCyclone: the folder of the global plugins is in the
        // directory of the settings (docs/decisions/0078, 0084).
        let settings = process
            .global()
            .map(|global| global.parent().unwrap_or(global).to_owned());
        let protected = process.data().cloned().into_iter().chain(settings);
        let files = ProjectFiles::new(&root, protected).ok();
        let context = Arc::new(Context {
            host: process.host().clone(),
            drafts: process.0.drafts.clone(),
            bytecode: process.bytecode().clone(),
            registry: registry.clone(),
            calls,
            services,
            runtime: runtime.clone(),
            statuses: Statuses::new(withdraw),
            gate: Gate::new(),
            tell,
            event_wait: limits.event * 4 / 5,
            files: files.map(Arc::new),
            recording_ends: Arc::new(RecordingEnds::default()),
            loading_delay: Mutex::default(),
            code_level: Arc::new(AtomicU64::new(crate::code_time::NO_LEVEL)),
            process: process.clone(),
            fall_backs: Arc::default(),
        });
        let (jobs, received) = async_channel::unbounded();
        let since = SystemTime::now();
        let project = Arc::new_cyclic(|weak: &Weak<Project>| {
            let opened = weak.clone();
            let languages = LanguageWatch::new(
                registry.clone(),
                Arc::new(move |language: Option<&str>| {
                    if let Some(project) = opened.upgrade() {
                        project.document_opened(language);
                    }
                }),
            );
            Project {
                process: process.clone(),
                registry,
                root,
                real_root: OnceLock::new(),
                trust: trust.clone(),
                decision: decision.clone(),
                context: context.clone(),
                members: Mutex::default(),
                coming: Mutex::default(),
                grammars: Mutex::default(),
                languages: Arc::new(languages),
                jobs: jobs.clone(),
                closed: AtomicBool::new(false),
                asked: AtomicBool::new(false),
                told: Mutex::default(),
                looks: AtomicU64::new(0),
                since,
            }
        });

        runtime.spawn(Box::pin(work(Arc::downgrade(&project), received)));
        if process.is_safe_mode() {
            let _ = jobs.try_send(Job::SafeMode);
            return Self(project);
        }
        // Before the folder is read: what comes meanwhile is told (webcyclone-6rp).
        let global = process.watcher().map(|folder| folder.subscribe());
        let _ = jobs.try_send(Job::Scan(Origin::Global));
        let _ = jobs.try_send(Job::Scan(Origin::Project));
        // An answer of a person, also given in another project of the process (PL-15).
        if let Some(answers) = decision.subscribe() {
            let to_answers = jobs.clone();
            runtime.spawn(Box::pin(async move {
                while answers.recv().await.is_ok() {
                    if to_answers.try_send(Job::Answers).is_err() {
                        return;
                    }
                }
            }));
        }
        // A person turned a plugin off or on, also in another project of the process (docs/decisions/0081).
        let switched = process.answers().subscribe_switched();
        let to_switched = jobs.clone();
        runtime.spawn(Box::pin(async move {
            while switched.recv().await.is_ok() {
                if to_switched.try_send(Job::Answers).is_err() {
                    return;
                }
            }
        }));
        // The plugins of the project come and go with the trust (SEC-2), also given later.
        let mut trusted = trust.subscribe();
        let to_trust = jobs.clone();
        runtime.spawn(Box::pin(async move {
            while trusted.next().await.is_some() {
                if to_trust.try_send(Job::Trusted(trust.is_trusted())).is_err() {
                    return;
                }
            }
        }));
        if let Some(changes) = global {
            let to_global = jobs.clone();
            runtime.spawn(Box::pin(async move {
                while let Ok(Changed {
                    ids,
                    everything,
                    by_agent,
                }) = changes.recv().await
                {
                    // Files a method of an agent wrote: what loads again is the agent's (docs/decisions/0102).
                    let job = |job: Job| match by_agent {
                        true => Job::ForAgent(Box::new(job)),
                        false => job,
                    };
                    let mut sent = match everything {
                        true => to_global.try_send(job(Job::Scan(Origin::Global))),
                        false => Ok(()),
                    };
                    for id in ids {
                        sent = sent.and(to_global.try_send(job(Job::Refresh(id, Origin::Global))));
                    }
                    if sent.is_err() {
                        return;
                    }
                }
            }));
        }
        if let Some(mut changes) = changes {
            let to_files = jobs.clone();
            runtime.spawn(Box::pin(async move {
                while let Some(changed) = changes.next().await {
                    // Watched since before the first reading, it told of everything.
                    let is_late = changed.begins.is_some_and(|begins| begins >= since);
                    if is_late && to_files.try_send(Job::Watched).is_err() {
                        return;
                    }
                    let mut paths: Vec<String> =
                        changed.files.iter().map(|file| file.path.clone()).collect();
                    paths.extend(changed.rescan.iter().cloned());
                    if changed.everything {
                        paths.push(String::new());
                    }
                    if paths.is_empty() {
                        continue;
                    }
                    if to_files.try_send(Job::Files(paths)).is_err() {
                        return;
                    }
                }
            }));
        }
        let gate = context.gate.clone();
        runtime.spawn(Box::pin(async move {
            gate.wait().await;
            let _ = jobs.try_send(Job::FirstFrame);
        }));
        Self(project)
    }

    /// See [`WeakProjectPlugins`].
    pub fn downgrade(&self) -> WeakProjectPlugins {
        WeakProjectPlugins(Arc::downgrade(&self.0))
    }

    /// For tests: each version of a plugin of the project is made `delay` later, after the first frame — a loading
    /// that takes that long (a cold engine in a debug build under load), on the clock of the runtime of the project.
    pub fn delay_loading(&self, delay: Option<Duration>) {
        *lock(&self.0.context.loading_delay) = delay;
    }

    /// For tests: how many times the events that the busy instance of the plugin did not start in time were told
    /// again (docs/decisions/0109).
    pub fn told_again(&self, id: &str) -> u64 {
        let (at_end, idle) = self.told_again_when(id);
        at_end + idle
    }

    /// For tests: the same, when a call of the instance ended, and when it had no call left.
    pub fn told_again_when(&self, id: &str) -> (u64, u64) {
        [Origin::Global, Origin::Project]
            .into_iter()
            .filter_map(|origin| self.0.lazy(id, origin))
            .map(|lazy| lazy.told_again())
            .fold((0, 0), |(at_end, idle), (more, more_idle)| {
                (at_end + more, idle + more_idle)
            })
    }

    /// For tests: how many times the folder of a plugin was read since the project started.
    pub fn looks_at_folders(&self) -> u64 {
        self.0.looks.load(Ordering::SeqCst)
    }

    /// The window of the project has drawn its first frame: from now on code of its plugins may run (PL-3).
    pub fn first_frame(&self) {
        if self.0.context.gate.open() {
            // The plugins that waited for the window are not said to wait any more.
            self.0.context.statuses.touch();
        }
    }

    /// From now on the ones who hear of the statuses ([`Self::subscribe`]) hear too when the busiest window of the code
    /// of a plugin ([`super::Account::busiest_code_time`]) reaches `level`; `None`: they do not. The service `plugins`
    /// of the application puts the threshold of a suggested port here (AG-17, docs/decisions/0128): a plugin that
    /// passes it in a call that has not ended, such as a background task, is marked at once.
    pub fn tell_when_code_reaches(&self, level: Option<Duration>) {
        let nanoseconds = level.map_or(crate::code_time::NO_LEVEL, |level| {
            u64::try_from(level.as_nanos()).unwrap_or(crate::code_time::NO_LEVEL)
        });
        self.0
            .context
            .code_level
            .store(nanoseconds, Ordering::SeqCst);
    }

    /// The level [`Self::tell_when_code_reaches`] was given last.
    pub fn code_level(&self) -> Option<Duration> {
        let nanoseconds = self.0.context.code_level.load(Ordering::SeqCst);
        (nanoseconds != crate::code_time::NO_LEVEL).then(|| Duration::from_nanos(nanoseconds))
    }

    /// Whether code of its plugins may run: the window of the project drew its first frame (PL-3). Until then a
    /// registered plugin waits for the window (`waits-for-window` of the service `plugins`, docs/decisions/0104).
    pub fn gate_is_open(&self) -> bool {
        self.0.context.gate.is_open()
    }

    /// Every plugin found, with what it costs (PL-18): data for the window Plugins.
    pub fn statuses(&self) -> Vec<PluginStatus> {
        let mut statuses = self.0.context.statuses.all();
        let members = lock(&self.0.members);
        for status in &mut statuses {
            let lazy = members
                .get(&(status.id.clone(), status.origin))
                .and_then(|member| member.lazy.as_ref());
            let Some(lazy) = lazy else {
                continue;
            };
            let account = &mut status.account;
            if let Some(stats) = self.0.registry.stats(&status.id) {
                account.calls = stats.calls;
                account.errors = stats.errors;
                account.time = stats.total_time;
                account.worst_time = stats.worst_time;
                account.last_error = stats.last_error;
            }
            account.reloads = lazy.reloads();
            account.memory_bytes = lazy.running().map(|running| running.memory_bytes());
            account.code_time = lazy.code_time();
            account.busiest_code_time = lazy.busiest_code_time();
        }
        statuses
    }

    /// What the person was told about the plugins of the project — the errors of their versions and files, what
    /// their contributions miss —, the latest first, each with whether it was taken back since (docs/decisions/0107).
    pub fn told(&self) -> Vec<super::Told> {
        self.0.context.statuses.told_history()
    }

    /// The last `count` lines that the instance of a registered plugin wrote with `console`, the oldest first;
    /// none while its code is not loaded (PL-18). `None` for a plugin that is not registered in the project.
    pub fn console(&self, id: &str, count: usize) -> Option<Vec<LogLine>> {
        let (_, lazy) = self.0.registered(id)?;
        let mut lines = lazy
            .running()
            .map(|running| running.log())
            .unwrap_or_default();
        lines.drain(..lines.len().saturating_sub(count));
        Some(lines)
    }

    /// For tests: the code that answers for a registered plugin now, if it is loaded — whether it is a module in Rust
    /// (the record of the gate, docs/decisions/0131).
    #[doc(hidden)]
    pub fn running(&self, id: &str) -> Option<crate::RunningPlugin> {
        let (_, lazy) = self.0.registered(id)?;
        lazy.running()
    }

    /// Loads the plugin again (docs/decisions/0081): its folder is read, and its code, when it was woken, is made
    /// anew in a new instance from its files or its snapshot, also when they did not change and when they failed.
    /// One that is not registered gets its folder read again, as when it changed. The future ends when the new
    /// version of a woken plugin is made, or its files failed, and its status says so (item 8 of the fixes of review
    /// A, docs/decisions/0102); at once for one that sleeps.
    pub fn reload(&self, id: &str) -> impl Future<Output = Result<(), ApiError>> + Send + 'static {
        let (made, version) = async_channel::bounded(1);
        let acted = self.act(id, move |project, id| {
            let (origin, state) = project.known(id)?;
            if let PluginState::SafeMode | PluginState::UntrustedProject | PluginState::Disabled =
                state
            {
                return Err(refused_in(id, &state));
            }
            // The version goes first: the step that the look at the folder starts makes a new one, and none
            // started before compares the files with the version that went (review B, finding 7).
            if let Some(lazy) = project.lazy(id, origin) {
                lazy.restart_answering(Some(made));
            }
            project.refresh(id, origin);
            Ok(())
        });
        held(async move {
            acted.await?;
            // Closed at once when no step was started: the plugin sleeps.
            let _ = version.recv().await;
            Ok(())
        })
    }

    /// Reads the folder of the plugin again: it was installed or removed just now.
    pub fn look_again(&self, id: &str) {
        for origin in [Origin::Global, Origin::Project] {
            let job = Job::Refresh(id.to_owned(), origin);
            let _ = self.0.jobs.try_send(job.now());
        }
    }

    /// Turns the plugin off (`false`) or on (`true`) where it is from: a global plugin in every project of the
    /// process, a plugin of the project in this one; remembered with the answers of a person
    /// (`Answers::set_enabled`, docs/decisions/0081). A plugin that is turned off goes from the registry and none
    /// of its code runs.
    pub fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + 'static {
        held(self.act(id, move |project, id| {
            let (origin, state) = project.known(id)?;
            if state == PluginState::SafeMode {
                return Err(refused_in(id, &state));
            }
            let place = project.place(origin);
            let written = project.process.answers().set_enabled(id, &place, enabled);
            project.refresh(id, origin);
            written
        }))
    }

    /// `act` in the task of the project, in its turn among the changes of its plugins.
    fn act(
        &self,
        id: &str,
        act: impl FnOnce(&Project, &str) -> Result<(), ApiError> + Send + 'static,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + 'static {
        let (sender, receiver) = async_channel::bounded(1);
        let named = id.to_owned();
        let id = id.to_owned();
        let sent = self.0.jobs.try_send(
            Job::Act(Box::new(move |project| {
                let _ = sender.try_send(act(project, &id));
            }))
            .now(),
        );
        async move {
            match sent {
                Ok(()) => receiver
                    .recv()
                    .await
                    .unwrap_or_else(|_| Err(closed_error(&named))),
                Err(_) => Err(closed_error(&named)),
            }
        }
    }

    /// A signal whenever a status changes.
    pub fn subscribe(&self) -> async_channel::Receiver<()> {
        self.0.context.statuses.subscribe()
    }

    /// The grammars of the languages of plugins, those of the process (docs/decisions/0080).
    pub fn grammars(&self) -> &crate::grammar::GrammarHost {
        self.0.process.grammars()
    }

    /// Where the folder of a plugin in the registry of this project is, for the files its contributions name in
    /// it: the program of a language server of the place `plugin`, the grammar of a language (PL-11,
    /// docs/decisions/0077, 0080). `None` for a plugin that is not registered, such as a built-in one. The
    /// function holds the project weakly: once it is closed, it knows no folder.
    pub fn folders(&self) -> FolderOf {
        let project = Arc::downgrade(&self.0);
        Arc::new(move |id| project.upgrade()?.registered_folder(id))
    }

    /// The folder that the programs of a plugin's language servers (place `plugin`) run from: the one of a draft.
    /// A frozen plugin runs none — its snapshot does not have them, and a program that is not in the snapshot is
    /// not what was frozen (PL-21, docs/decisions/0084).
    ///
    /// Asked for before the right to run the program is looked up: when the folder has other code than a person allowed that
    /// for, the right is gone by then, and the folder is looked at (docs/decisions/0214). Reads the disk: not on the thread
    /// that draws.
    pub fn program_folders(&self) -> FolderOf {
        let project = Arc::downgrade(&self.0);
        Arc::new(move |id| {
            let project = project.upgrade()?;
            let folder = project.registered_folder(id)?;
            if folder.file_name().is_some_and(|name| name == FROZEN) {
                return None;
            }
            let of_a_member = [Origin::Global, Origin::Project]
                .into_iter()
                .find_map(|origin| Some((origin, project.lazy(id, origin)?)));
            // One on its way into the registry was read just now.
            if let Some((origin, lazy)) = of_a_member
                && !project.is_what_was_allowed(id, &folder, &lazy)
            {
                let _ = project
                    .jobs
                    .try_send(Job::Refresh(id.to_owned(), origin).now());
            }
            Some(folder)
        })
    }

    /// The project is closed: its plugins go from its registry, their instances with the last of their calls.
    pub fn close(&self) {
        self.0.close();
    }

    /// Ends every recording of the plugins of the project now and keeps it: the application quits
    /// (docs/decisions/0101). Each is written on a thread of its own, into a file that is whole or not there; the
    /// answer is what [`recording::Writing::wait`] waits for.
    pub fn end_recordings(&self, why: Ended) -> recording::Writing {
        let lazies: Vec<Arc<Lazy>> = {
            let members = lock(&self.0.members);
            members
                .values()
                .filter_map(|member| member.lazy.clone())
                .collect()
        };
        let ends = lazies
            .into_iter()
            .filter_map(|lazy| lazy.end_recording(why))
            .collect();
        recording::Writing::new(ends)
    }

    /// Freezes the plugin (PL-21): its draft as its folder has it now, loaded without an error, becomes the
    /// snapshot in `frozen/` that it runs from; its bytecode goes into the cache. A draft with an error is not
    /// frozen: the answer is the error with its place. Runs in a task of the project, which ends its work also
    /// when the one who waits goes away: then an error is told.
    pub fn freeze(&self, id: &str) -> impl Future<Output = Result<(), ApiError>> + Send + 'static {
        held(self.0.in_task(id, |project, id, asker| async move {
            project.freeze(&id, &asker).await
        }))
    }

    /// Begins the port of the frozen plugin `id` to Rust (AG-12, docs/decisions/0130): `rust/src/lib.rs` with the
    /// start unless it is there, `rust/TASK.md` with what `task` makes of what the port starts from; then the folder is
    /// read again, and the port of the plugin is `project`. A draft: `plugin.not-frozen`; a plugin that is not
    /// registered or failed: why, as for a freeze. Runs in a task of the project; reads and writes the disk on a
    /// thread of its own.
    pub fn begin_port(
        &self,
        id: &str,
        task: impl FnOnce(&crate::port::Facts) -> String + Send + 'static,
    ) -> impl Future<Output = Result<crate::port::Begun, ApiError>> + Send + 'static {
        held(self.0.in_task(id, move |project, id, _| async move {
            project.begin_port(&id, task).await
        }))
    }

    /// Starts recording the calls of a third-party plugin of the project (AG-9, docs/decisions/0095): the plugin is
    /// loaded again, and the recording starts with its new instance. `name`: of the file, checked as one
    /// ([`recording::check_name`]); without it, one made of the time. A recording of that name that is there,
    /// another recording of the plugin that runs, a plugin that is not registered: an error that says so. The
    /// answer is the name of the recording.
    pub fn start_recording(
        &self,
        id: &str,
        name: Option<String>,
    ) -> impl Future<Output = Result<String, ApiError>> + Send + 'static {
        held(self.0.in_task(id, move |project, id, _| async move {
            project.start_recording(&id, name).await
        }))
    }

    /// Stops recording the plugin and keeps the recording in `recordings/` of its folder, written on a thread of
    /// its own (AR-4). A plugin that is not recorded: `recording.not-on`.
    pub fn stop_recording(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Kept, ApiError>> + Send + 'static {
        held(self.0.in_task(id, |project, id, _| async move {
            project.stop_recording(&id).await
        }))
    }

    /// The recording of the plugin being made in the project, and how far.
    pub fn recording_now(&self, id: &str) -> Option<recording::RecordingNow> {
        [Origin::Global, Origin::Project]
            .into_iter()
            .filter_map(|origin| self.0.lazy(id, origin))
            .find_map(|lazy| lazy.recording_now())
    }

    /// Replays the recordings of the plugin — every one of its folder, or the ones `names` names — against its code
    /// as its folder has it now, each `repeat` times (one for a test; more look for what does not repeat), and says
    /// what differs (AG-11, docs/decisions/0098). Nothing is written and the plugin that runs is not touched: the
    /// replay runs on a host of its own and on threads of its own; `bounds` say when it stops. A recording that cannot
    /// be replayed — damaged, of another version, too large, a link — is refused before anything runs.
    pub fn test(
        &self,
        id: &str,
        names: Option<Vec<String>>,
        bounds: replay::Bounds,
        repeat: u32,
    ) -> impl Future<Output = Result<super::Tested, ApiError>> + Send + 'static {
        let (sender, receiver) = async_channel::bounded(1);
        let (project, id) = (self.0.clone(), id.to_owned());
        let named = id.clone();
        let spawned = std::thread::Builder::new()
            .name("plugin tests".into())
            .spawn(move || {
                let tested =
                    futures_lite::future::block_on(project.test(id, names, bounds, repeat));
                let _ = sender.send_blocking(tested);
            });
        held(async move {
            if spawned.is_err() {
                return Err(refused(&named, "no thread could be made for its tests"));
            }
            let answer = receiver.recv().await;
            answer.unwrap_or_else(|_| Err(closed_error(&named)))
        })
    }

    /// The gate of the port of the frozen global plugin `id` (AG-14, docs/decisions/0131): every recording of its folder
    /// replayed against its frozen TypeScript first — one it does not pass is of other code, and nothing is checked
    /// against it (`not_of_the_snapshot`) —, then against `module` — a version in Rust built from its `rust/src/` — on a
    /// host and threads of their own, as [`Self::test`] replays them; and the handlers its contributions need that no
    /// recording calls. Nothing is written, the plugin that runs is not touched. `recording.none` without recordings,
    /// `plugin.not-frozen` for a draft.
    pub fn test_module(
        &self,
        id: &str,
        module: crate::Module,
        bounds: replay::Bounds,
    ) -> impl Future<Output = Result<super::replays::ModuleTested, ApiError>> + Send + 'static {
        let (sender, receiver) = async_channel::bounded(1);
        let (project, id) = (self.0.clone(), id.to_owned());
        let named = id.clone();
        let spawned = std::thread::Builder::new()
            .name("plugin tests".into())
            .spawn(move || {
                let tested =
                    futures_lite::future::block_on(project.test_module(id, module, bounds));
                let _ = sender.send_blocking(tested);
            });
        held(async move {
            if spawned.is_err() {
                return Err(refused(&named, "no thread could be made for its tests"));
            }
            let answer = receiver.recv().await;
            answer.unwrap_or_else(|_| Err(closed_error(&named)))
        })
    }

    /// The handlers the contributions of the frozen global plugin `id` need that none of its recordings calls: the rule
    /// of the gate (docs/decisions/0131). `needs_recordings`: a plugin without recordings is `recording.none`, and a
    /// recording that does not read is refused as `plugins.test` refuses it; else every handler without recordings.
    /// Reads the disk on a thread of its own.
    pub fn uncovered(
        &self,
        id: &str,
        needs_recordings: bool,
    ) -> impl Future<Output = Result<Vec<String>, ApiError>> + Send + 'static {
        held(self.0.clone().uncovered(id.to_owned(), needs_recordings))
    }

    /// The fingerprint of the snapshot of the frozen plugin `id` (PL-21): what the record of its gate names. Reads the
    /// disk.
    pub fn snapshot_fingerprint(&self, id: &str) -> Result<String, ApiError> {
        let status = self
            .statuses()
            .into_iter()
            .find(|status| status.id == id && status.origin == Origin::Global)
            .ok_or_else(|| refused(id, "there is no global plugin with this id"))?;
        Ok(frozen::read(&status.folder, id)?.fingerprint)
    }

    /// What the gate checked when it turned the version in Rust of the plugin on, by the record of this computer.
    pub fn checked(&self, id: &str) -> Option<super::port::Checked> {
        let data = self.0.process.data()?;
        super::port::Checked::read(data, id)
    }

    /// The ends of the recordings of the plugins of the project from now on, each with why and where it is kept —
    /// also the ones that end on their own: the code changed, the recording is full (docs/decisions/0095).
    pub fn recording_ends(&self) -> async_channel::Receiver<RecordingEnd> {
        self.0.context.recording_ends.subscribe()
    }

    /// The fall-backs of the versions in Rust of the plugins of the project from now on, each once, after its memory is
    /// written (AG-16, docs/decisions/0133).
    pub fn fall_backs(&self) -> async_channel::Receiver<super::FellBackOf> {
        self.0.context.fall_backs.subscribe()
    }

    /// Unfreezes the plugin (PL-21): `frozen/` goes, and the plugin runs from its sources again, with the edits
    /// made while it was frozen; their error is its error, the frozen version is gone. Its bytecode leaves the
    /// cache.
    pub fn unfreeze(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + 'static {
        held(self.0.in_task(
            id,
            |project, id, _| async move { project.unfreeze(&id).await },
        ))
    }
}

/// A future of the host that a handler of the core may wait for — a command of the window Plugins that freezes or
/// reloads a third-party plugin waits for its first frame, its loading, its compiled code (docs/decisions/0109): the
/// limit of that call does not count while it waits, as for a handler that waits for its own code (docs/decisions/
/// 0104); what it waits for has limits of its own, and the core keeps its net. Outside a call of the core, nothing.
fn held<T>(
    future: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = T> + Send + 'static {
    let waiting = webcyclone_core::handler_clock().map(|clock| clock.waits());
    async move {
        let _waiting = waiting;
        future.await
    }
}

/// Whether the one who asked for work of a task of the project waits for its answer still.
pub(super) struct Asker(Box<dyn Fn() -> bool + Send + Sync>);

impl Asker {
    /// Nobody waits for the answer any more: the caller was ended — by the net of the core under a command of the
    /// window Plugins, by the limit of a method of an agent — and was told so. What the work would change after that
    /// is not done: the person or the agent never hears of it (docs/decisions/0109).
    pub(super) fn is_gone(&self) -> bool {
        (self.0)()
    }
}

/// Why a plugin does not run in this state, and what to do about it: each state where its code does not run says who
/// acts and how (AG-6, review B of stage 5). The words are for a person and for an agent alike: what only a person
/// may do says so.
pub(super) fn waits_for(state: &PluginState) -> (String, &'static str) {
    match state {
        PluginState::WaitsForPermissions => (
            "it waits for a person to answer the question about its permissions".to_owned(),
            "answer the question about its permissions in WebCyclone (the window Plugins): only a person can",
        ),
        PluginState::Failed(error) => (
            format!("{} ({})", error.message, error.code),
            "fix the error in the files of the plugin and save them: it is loaded again",
        ),
        PluginState::Disabled => (
            "it is turned off".to_owned(),
            "turn it on in the window Plugins: only a person can",
        ),
        PluginState::SafeMode => (
            "the application runs in safe mode".to_owned(),
            "start WebCyclone without --safe-mode: only a person can",
        ),
        PluginState::UntrustedProject => (
            "the project is not trusted".to_owned(),
            "trust the project: only a person can",
        ),
        PluginState::Found | PluginState::Registered | PluginState::Running => {
            ("it is being read".to_owned(), "try again in a moment")
        }
    }
}

/// What may not be done to the plugin in this state, why, and what to do.
fn refused_in(id: &str, state: &PluginState) -> ApiError {
    let (why, fix) = waits_for(state);
    ErrorCode::PluginNotNow.error(
        format!("plugin {id}"),
        format!("the plugin cannot be changed now: {why}"),
        "a plugin that the application looks at",
        fix,
    )
}

/// What may not be done to the plugin now for a reason that is not its state.
fn refused(id: &str, why: &str) -> ApiError {
    ErrorCode::PluginNotNow.error(
        format!("plugin {id}"),
        format!("the plugin cannot be changed now: {why}"),
        "a plugin that the application looks at",
        "try again in a moment",
    )
}

/// The project is closed while a freeze waits.
fn closed_error(id: &str) -> ApiError {
    ApiError::new(
        "call.cancelled",
        format!("plugin {id}"),
        "the project is closed",
        "an open project",
        "open the project and try again",
    )
}

impl Project {
    /// `work` in a task of the project: it goes on when the one who waits goes away, and then its error is told.
    pub(super) fn in_task<F, Fut, T>(
        self: &Arc<Self>,
        id: &str,
        work: F,
    ) -> impl Future<Output = Result<T, ApiError>> + Send + 'static + use<F, Fut, T>
    where
        F: FnOnce(Arc<Project>, String, Asker) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, ApiError>> + Send + 'static,
        T: Send + 'static,
    {
        let (sender, receiver) = async_channel::bounded(1);
        let (project, id) = (self.clone(), id.to_owned());
        let tell = self.context.tell.clone();
        let named = id.clone();
        // Work a method of an agent asked for is the agent's on the task too (docs/decisions/0102).
        let for_agent = webcyclone_core::is_for_agent();
        let watching = sender.clone();
        let asker = Asker(Box::new(move || watching.is_closed()));
        let task = async move {
            let result = work(project, id, asker).await;
            // Work that stopped because nobody waits for it any more says nothing: its caller was told why already.
            match sender.send(result).await {
                Err(async_channel::SendError(Err(error)))
                    if error.code != ErrorCode::CallCancelled.as_str() =>
                {
                    tell(vec![error]);
                }
                _ => {}
            }
        };
        match for_agent {
            true => self
                .context
                .runtime
                .spawn(Box::pin(webcyclone_core::ForAgent::new(task))),
            false => self.context.runtime.spawn(Box::pin(task)),
        }
        async move {
            let answer = receiver.recv().await;
            answer.unwrap_or_else(|_| Err(closed_error(&named)))
        }
    }

    /// The plugin of this id in the registry: the global one wins (PL-20).
    fn registered(&self, id: &str) -> Option<(Origin, Arc<Lazy>)> {
        [Origin::Global, Origin::Project]
            .into_iter()
            .find_map(|origin| Some((origin, self.lazy(id, origin)?)))
    }

    /// What `ProjectPlugins::statuses` has without the account.
    pub(super) fn statuses(&self) -> Vec<PluginStatus> {
        self.context.statuses.all()
    }

    /// Where the plugin of this id is from and where it is in its life: the global one wins (PL-20).
    fn known(&self, id: &str) -> Result<(Origin, PluginState), ApiError> {
        let mut statuses: Vec<PluginStatus> = self
            .statuses()
            .into_iter()
            .filter(|status| status.id == id)
            .collect();
        statuses.sort_by_key(|status| status.origin);
        let status = statuses
            .into_iter()
            .next()
            .ok_or_else(|| Self::not_found(id, "is found"))?;
        Ok((status.origin, status.state))
    }

    fn not_found(id: &str, why: &str) -> ApiError {
        ErrorCode::PluginNotFound.error(
            format!("plugin {id}"),
            format!("no third-party plugin `{id}` {why} in this project"),
            "the id of a plugin of the window Plugins",
            "check the id: it is the name of the folder of the plugin",
        )
    }

    /// See [`ProjectPlugins::start_recording`].
    pub(super) async fn start_recording(
        self: Arc<Self>,
        id: &str,
        name: Option<String>,
    ) -> Result<String, ApiError> {
        if let Some(name) = &name {
            recording::check_name(name)?;
        }
        let name = name.unwrap_or_else(|| recording::name_of_time(SystemTime::now()));
        let Some((origin, lazy)) = self.registered(id) else {
            let (_, state) = self.known(id)?;
            return Err(refused_in(id, &state));
        };
        let folder = lazy.folder();
        let data = self.process.data().cloned();
        let looked = {
            let (folder, name, data) = (folder.clone(), name.clone(), data.clone());
            in_thread("plugin recording", move || {
                (
                    recording::key(data.as_deref()),
                    recording::exists(&folder, &name),
                )
            })
        };
        let (key, taken) = looked.await.ok_or_else(|| {
            refused(
                id,
                "no thread could be made to read the folder of the plugin",
            )
        })?;
        if taken {
            return Err(ErrorCode::RecordingExists.error(
                format!("plugin {id}, recording {name}"),
                format!("the plugin has a recording `{name}` already: it is not written over"),
                "a name no recording of the plugin has",
                "give the recording another name, or remove the file of the one that is there",
            ));
        }
        let granted = self
            .statuses()
            .into_iter()
            .find(|status| status.id == id && status.origin == origin)
            .and_then(|status| status.granted)
            .unwrap_or_default();
        let granted = Permission::all(&granted)
            .iter()
            .map(ToString::to_string)
            .collect();
        let project = self
            .root
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let header = Header {
            plugin: id.to_owned(),
            version: lazy.read().manifest.version,
            name,
            project,
            granted,
        };
        // A file is outside of the project by its real path, as the checks of the files of the plugins found it: a
        // link in the project that leads out of it too (AG-10, docs/decisions/0101).
        let in_project = self.context.files.clone().map(|files| {
            Arc::new(move |path: &str| files.known_in_project(path)) as crate::recording::InProject
        });
        let at = Where {
            project: self.root.clone(),
            plugin_folder: folder,
            data,
            in_project,
        };
        lazy.start_recording(header, &at, key)
    }

    /// See [`ProjectPlugins::stop_recording`].
    pub(super) async fn stop_recording(self: Arc<Self>, id: &str) -> Result<Kept, ApiError> {
        let not_on = || {
            ErrorCode::RecordingNotOn.error(
                format!("plugin {id}"),
                "the plugin is not being recorded in this project",
                "a plugin whose recording was started",
                "start a recording first",
            )
        };
        let lazies = [Origin::Global, Origin::Project]
            .into_iter()
            .filter_map(|origin| self.lazy(id, origin));
        let recorded = lazies
            .into_iter()
            .find(|lazy| lazy.recording_name().is_some());
        let Some(lazy) = recorded else {
            self.known(id)?;
            return Err(not_on());
        };
        let kept = lazy.end_recording(Ended::Stopped).ok_or_else(not_on)?;
        kept.recv().await.unwrap_or_else(|_| {
            Err(ErrorCode::RecordingUnwritable.error(
                format!("plugin {id}"),
                "the recording was not written: its thread ended",
                "a recording written to the folder of the plugin",
                "record again",
            ))
        })
    }

    /// See [`ProjectPlugins::freeze`]. Nothing is written once nobody waits for the answer.
    pub(super) async fn freeze(self: Arc<Self>, id: &str, asker: &Asker) -> Result<(), ApiError> {
        let Some((origin, lazy)) = self.registered(id) else {
            let known = self.statuses().into_iter().find(|status| status.id == id);
            return Err(match known {
                Some(status) => {
                    let (why, fix) = waits_for(&status.state);
                    ErrorCode::PluginFreezeFailed.error(
                        format!("plugin {id}"),
                        format!("the plugin is not registered: {why}"),
                        "a plugin that is registered and runs from its sources",
                        format!("{fix}, then freeze it"),
                    )
                }
                None => Self::not_found(id, "is found"),
            });
        };
        if lazy.is_frozen() {
            return Err(ErrorCode::PluginAlreadyFrozen.error(
                format!("plugin {id}"),
                "the plugin is frozen already: it runs from its snapshot",
                "a plugin that runs from its sources",
                "unfreeze it to run its sources, then freeze it again",
            ));
        }
        let folder = lazy.folder();
        let registered = lazy.read();
        // The draft that loads, as its folder has it now; its error is the answer (AG-6).
        let draft = match registered.manifest.implementation {
            Some(_) => Some(lazy.fresh_draft().await?),
            None => None,
        };
        let draft = draft.as_ref().and_then(|version| version.draft.as_ref());
        let (reading, name) = (folder.clone(), id.to_owned());
        let read = in_thread("plugin files", move || {
            let (read, files) = manifest::read_with_files(&reading, &name, "")?;
            let grammars = frozen::grammar_files_to_freeze(&reading, &name, &read.manifest)?;
            Ok((read, files, grammars))
        });
        let (read, manifest_files, grammars) =
            read.await.unwrap_or_else(|| Err(closed_error(id)))?;
        if read.manifest != registered.manifest {
            return Err(ErrorCode::PluginFreezeFailed.error(
                format!("plugin {id}, {MANIFEST}"),
                "plugin.toml changed while the plugin was being frozen",
                "the manifest the plugin is registered with",
                "freeze the plugin again",
            ));
        }
        let material = Material {
            read,
            manifest_files,
            grammars,
            modules: draft.map(|draft| draft.sources.clone()).unwrap_or_default(),
            order: draft.map(|draft| draft.order.clone()).unwrap_or_default(),
            main: draft.map(|draft| draft.main.clone()),
        };
        let fingerprint = material.fingerprint();
        // What it may do goes with the code that is frozen, when that is the code a person answered about.
        let (contents, reading, name) = (self.process.clone(), folder.clone(), id.to_owned());
        let programs = programs_of(&material.read.manifest);
        let drafted = in_thread("plugin files", move || {
            contents.contents().of(&reading, &name, &programs).ok()
        });
        let drafted = drafted.await.flatten();
        let drafted = drafted.filter(|content| content.has(material.texts()));
        // The bytecode is made before anything is written: what does not compile is not frozen.
        if let Some(draft) = draft
            && let Some((files, main, links)) = frozen::snapshot_code(&draft.code)
        {
            let of_project = origin == Origin::Project;
            let services = self
                .registry
                .host_of_placed(&self.context.services, id, of_project);
            let host = &self.context.host;
            let bytecode = host.compile(id, services, files, &main, links).await?;
            let (cache, name, key) = (
                self.context.bytecode.clone(),
                id.to_owned(),
                fingerprint.clone(),
            );
            in_thread("plugin bytecode", move || {
                cache.write(&name, &key, &bytecode)
            })
            .await;
        }
        if asker.is_gone() {
            return Err(ErrorCode::CallCancelled.error(
                format!("plugin {id}"),
                "the plugin was not frozen: nobody waits for the freeze any more, and its caller was told why",
                "a caller that waits for the freeze",
                "freeze the plugin again",
            ));
        }
        let seam = self.process.freeze_seam();
        let (writing, name) = (folder.clone(), id.to_owned());
        let (answers, place, frozen) = (
            self.process.answers().clone(),
            self.place(origin),
            fingerprint.clone(),
        );
        let written = in_thread("plugin files", move || {
            if let Some(drafted) = drafted {
                // An answer that is not written holds in this run.
                let _ = answers.is_the_same_code(&name, &place, &drafted.fingerprint, &frozen);
            }
            frozen::write(&writing, &name, &material, seam.as_ref())
        });
        written.await.unwrap_or_else(|| Err(closed_error(id)))?;
        // The watcher sees it too; this does not wait for it.
        let _ = self
            .jobs
            .try_send(Job::Refresh(id.to_owned(), origin).now());
        Ok(())
    }

    /// See [`ProjectPlugins::begin_port`].
    pub(super) async fn begin_port(
        self: Arc<Self>,
        id: &str,
        task: impl FnOnce(&crate::port::Facts) -> String + Send + 'static,
    ) -> Result<crate::port::Begun, ApiError> {
        let status = self.statuses().into_iter().find(|status| status.id == id);
        let registered = self.registered(id);
        let (origin, lazy) = match (registered, status) {
            (Some((_, _)), Some(status)) if matches!(status.state, PluginState::Failed(_)) => {
                return Err(refused_in(id, &status.state));
            }
            (Some(registered), _) => registered,
            (None, Some(status)) => return Err(refused_in(id, &status.state)),
            (None, None) => return Err(Self::not_found(id, "is found")),
        };
        let (folder, name) = (lazy.folder(), id.to_owned());
        let begun = in_thread("plugin files", move || {
            // The folder, not the registered version: a freeze just before is on the disk before its plugin is read
            // again.
            if !folder.join(FROZEN).join(FROZEN_TOML).is_file() {
                return Err(ErrorCode::PluginNotFrozen.error(
                    format!("plugin {name}"),
                    "the plugin is not frozen: a port is made from its snapshot",
                    "a plugin with frozen/frozen.toml",
                    "freeze the plugin first, then port it",
                ));
            }
            let snapshot = frozen::read(&folder, &name)?;
            let facts = crate::port::facts(&folder, &name, &snapshot);
            let text = task(&facts);
            let written =
                crate::port::write(&folder, &name, crate::port::start_of(&snapshot), text)?;
            Ok(crate::port::Begun {
                task: folder.join(crate::port::TASK),
                facts,
                written,
            })
        });
        let begun = begun.await.unwrap_or_else(|| Err(closed_error(id)))?;
        // The watcher sees it too; this does not wait for it.
        let _ = self
            .jobs
            .try_send(Job::Refresh(id.to_owned(), origin).now());
        Ok(begun)
    }

    /// See [`ProjectPlugins::unfreeze`].
    pub(super) async fn unfreeze(self: Arc<Self>, id: &str) -> Result<(), ApiError> {
        let frozen = [Origin::Global, Origin::Project]
            .into_iter()
            .find_map(|origin| {
                let folder = self.folder(origin)?.join(id);
                let trusted = origin == Origin::Global || self.trust.is_trusted();
                let frozen = trusted && folder.join(FROZEN).join(FROZEN_TOML).is_file();
                frozen.then_some((origin, folder))
            });
        let Some((origin, folder)) = frozen else {
            let known = self.statuses().into_iter().any(|status| status.id == id);
            return Err(match known {
                true => ErrorCode::PluginNotFrozen.error(
                    format!("plugin {id}"),
                    "the plugin is not frozen: it runs from its sources",
                    "a plugin with frozen/frozen.toml",
                    "freeze the plugin first",
                ),
                false => Self::not_found(id, "is found"),
            });
        };
        let (cache, name) = (self.context.bytecode.clone(), id.to_owned());
        let removed = in_thread("plugin files", move || {
            frozen::remove(&folder, &name)?;
            cache.forget(&name);
            Ok(())
        });
        removed.await.unwrap_or_else(|| Err(closed_error(id)))?;
        let _ = self
            .jobs
            .try_send(Job::Refresh(id.to_owned(), origin).now());
        Ok(())
    }
}

/// The task of the project.
async fn work(project: Weak<Project>, jobs: async_channel::Receiver<Job>) {
    while let Ok(job) = jobs.recv().await {
        let Some(project) = project.upgrade() else {
            return;
        };
        if project.closed.load(Ordering::SeqCst) {
            return;
        }
        project.run(job);
    }
}

impl Project {
    fn folder(&self, origin: Origin) -> Option<PathBuf> {
        match origin {
            Origin::Global => self.process.global().cloned(),
            Origin::Project => Some(Paths::project_plugins(&self.root)),
        }
    }

    fn run(&self, job: Job) {
        if let Job::ForAgent(job) = job {
            return webcyclone_core::for_agent(|| self.run(*job));
        }
        self.asked
            .store(matches!(job, Job::Act(_)), Ordering::SeqCst);
        match job {
            Job::Scan(origin) => self.scan(origin),
            Job::Refresh(id, origin) => self.refresh(&id, origin),
            Job::Trusted(true) => self.scan(Origin::Project),
            Job::Trusted(false) => self.untrusted(),
            // Nothing is made for plugins that sleep: the engine and the converter come with the first one that
            // is woken (review B, finding 4).
            Job::FirstFrame => self.wake_what_activation_says(None),
            Job::Files(paths) => self.files_changed(paths),
            Job::Watched => self.catch_up(),
            Job::SafeMode => self.safe_mode(),
            Job::Answers => self.decide_again(),
            Job::Act(act) => act(self),
            Job::ForAgent(_) => {}
        }
    }

    /// Every plugin with a manifest is decided again: what it may do holds from its next call on.
    fn decide_again(&self) {
        let known: Vec<(String, Origin)> = lock(&self.members).keys().cloned().collect();
        for (id, origin) in known {
            self.refresh(&id, origin);
        }
    }

    /// Where the answers for a plugin of this origin are kept: a plugin of the project by the real root.
    fn place(&self, origin: Origin) -> GrantPlace {
        match origin {
            Origin::Global => GrantPlace::Global,
            Origin::Project => {
                let root = self.real_root.get_or_init(|| {
                    std::fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone())
                });
                GrantPlace::Project(root.clone())
            }
        }
    }

    /// `--safe-mode`: the plugins are listed, nothing of them is read; the user is told once (PL-19).
    fn safe_mode(&self) {
        for origin in [Origin::Global, Origin::Project] {
            let Some(folder) = self.folder(origin) else {
                continue;
            };
            for (id, path) in folders(&folder) {
                self.set(&id, origin, &path, |status| {
                    status.state = PluginState::SafeMode;
                });
            }
        }
        (self.context.tell)(vec![ErrorCode::PluginSafeMode.error(
            "safe mode",
            "the application runs in safe mode: third-party plugins are not looked for and do not run",
            "third-party plugins on",
            "start the application without --safe-mode",
        )]);
    }

    fn scan(&self, origin: Origin) {
        let Some(folder) = self.folder(origin) else {
            return;
        };
        let found = folders(&folder);
        let known: Vec<String> = lock(&self.members)
            .keys()
            .filter(|(_, of)| *of == origin)
            .map(|(id, _)| id.clone())
            .collect();
        let mut ids: BTreeSet<String> = found.into_keys().collect();
        // The ones whose folders are gone.
        ids.extend(known);
        for id in ids {
            self.refresh(&id, origin);
        }
    }

    /// Reads again the plugins of the project that changed since they were read and before the system watched.
    fn catch_up(&self) {
        let Some(folder) = self.folder(Origin::Project) else {
            return;
        };
        let missed = changed_since(&folder, self.since);
        if missed.everything {
            return self.scan(Origin::Project);
        }
        for id in missed.ids {
            self.refresh(&id, Origin::Project);
        }
    }

    fn untrusted(&self) {
        let project: Vec<String> = lock(&self.members)
            .keys()
            .filter(|(_, origin)| *origin == Origin::Project)
            .map(|(id, _)| id.clone())
            .collect();
        for id in project {
            self.refresh(&id, Origin::Project);
        }
    }

    fn set(&self, id: &str, origin: Origin, folder: &Path, change: impl FnOnce(&mut PluginStatus)) {
        let folder = folder.to_owned();
        self.context
            .statuses
            .change(id, origin, || found(id, origin, folder), change);
    }

    /// Looks at the folder of a plugin and brings the registry and its status in line with it.
    fn refresh(&self, id: &str, origin: Origin) {
        let Some(folder) = self.folder(origin).map(|folder| folder.join(id)) else {
            return;
        };
        if !folder.is_dir() {
            self.forget(id, origin);
            if origin == Origin::Global {
                // A plugin of the project that had the same id is free now.
                self.refresh(id, Origin::Project);
            }
            return;
        }
        self.looks.fetch_add(1, Ordering::SeqCst);
        if origin == Origin::Project && !self.trust.is_trusted() {
            self.unregister(id, origin);
            self.set(id, origin, &folder, |status| {
                status.state = PluginState::UntrustedProject;
                status.problems.clear();
                // Nothing of it is read, its version in Rust neither.
                status.port = PortState::None;
            });
            lock(&self.members).insert((id.to_owned(), origin), Member { lazy: None });
            return;
        }
        if origin == Origin::Project && self.has_global(id) {
            self.unregister(id, origin);
            let error = ErrorCode::PluginDuplicate.error(
                format!("plugin {id}"),
                "a global plugin has the same id: the global one is used",
                "an id that no other plugin has",
                "remove one of them, or change the id of the one of the project and the name of its folder",
            );
            self.failed(id, origin, &folder, error);
            return;
        }
        // A frozen plugin is what its snapshot says, or nothing (PL-21).
        let frozen = folder.join(FROZEN).join(FROZEN_TOML).is_file();
        // What became of its version in Rust, whatever its manifest says below (stage 6, docs/decisions/0125): told where
        // the look ends without the record of the gate. Not before it is judged: whoever reads the status meanwhile — the
        // answer of `plugins.port-activate` — would take a version that runs for one that is off.
        let port = super::port::of_folder(&folder);
        let found_port = port.clone();
        let read = match frozen {
            true => frozen::read(&folder, id).map(|snapshot| {
                let differs = frozen::draft_differs(&folder, id, &snapshot);
                let read = snapshot.read.clone();
                (read, Source::Frozen(Arc::new(snapshot)), differs)
            }),
            false => manifest::read_folder(&folder, id).map(|read| (read, Source::Draft, false)),
        };
        let read = read.and_then(|(read, source, differs)| {
            if read.manifest.id == id {
                return Ok((read, source, differs));
            }
            let error = ErrorCode::PluginFolderMismatch.error(
                format!("plugin {id}, {MANIFEST}"),
                format!(
                    "the folder is `{id}`, the id in {MANIFEST} is `{}`",
                    read.manifest.id
                ),
                "the name of the folder of a plugin is its id",
                "rename the folder or correct `id`",
            );
            Err(error.at(SourcePlace::new(
                MANIFEST,
                Position {
                    line: 0,
                    character: 0,
                },
            )))
        });
        let (read, source, draft_differs) = match read {
            Ok(read) => read,
            Err(error) => {
                match self.lazy(id, origin).filter(|_| !frozen) {
                    // The manifest before it stays registered, and what a person allowed only with the code they saw.
                    Some(lazy) => {
                        if !self.is_what_was_allowed(id, &folder, &lazy) {
                            lazy.permissions_changed(&[]);
                            self.set(id, origin, &folder, |status| {
                                status.granted = Some(Permissions::default());
                            });
                        }
                        self.problem(id, origin, &folder, error);
                    }
                    // A frozen plugin runs from its snapshot or not at all.
                    None => {
                        self.unregister(id, origin);
                        self.failed(id, origin, &folder, error);
                    }
                }
                self.set(id, origin, &folder, |status| {
                    status.port = found_port;
                    status.frozen = frozen;
                    status.draft_differs = false;
                });
                return;
            }
        };
        if origin == Origin::Global {
            // The global one wins (PL-20).
            let project = (id.to_owned(), Origin::Project);
            if lock(&self.members).contains_key(&project) {
                self.unregister(id, Origin::Project);
            }
        }
        let place = self.place(origin);
        // A person turned it off: its manifest is read for the window, nothing of it is registered or run, and
        // nobody is asked about its permissions (docs/decisions/0081).
        if self.process.answers().is_disabled(id, &place) {
            self.unregister(id, origin);
            let name = name_of(&read.manifest);
            self.set(id, origin, &folder, |status| {
                status.state = PluginState::Disabled;
                status.port = found_port;
                status.version = Some(read.manifest.version.clone());
                status.problems.clear();
                status.frozen = frozen;
                status.draft_differs = draft_differs;
                status.granted = None;
                status.name = name;
                status.author = read.manifest.author.clone();
                status.requested = read.manifest.permissions.clone();
                status.programs = programs_of(&read.manifest);
                status.place = Some(place);
                status.code = None;
                status.asking = None;
            });
            lock(&self.members).insert((id.to_owned(), origin), Member { lazy: None });
            return;
        }
        // What runs a frozen global plugin: its module when the record of the gate matches, else its TypeScript, the
        // state of its port saying why (docs/decisions/0131).
        let snapshot = match &source {
            Source::Frozen(snapshot) => Some(snapshot.fingerprint.clone()),
            Source::Draft => None,
        };
        let judged = match origin {
            Origin::Global => {
                let data = self.process.data().cloned();
                let judge =
                    || super::port::judge(&folder, data.as_deref(), id, snapshot.as_deref());
                super::port::unless_it_falls(|| self.process.falling(id), judge)
            }
            Origin::Project => super::port::Judged {
                state: port,
                module: None,
            },
        };
        let name = name_of(&read.manifest);
        let programs = programs_of(&read.manifest);
        let requested = read.manifest.permissions.clone().unwrap_or_default();
        let says = Says::of(&english(&read.manifest).unwrap_or_default());
        let author = read.manifest.author.clone();
        // The code an answer about its permissions is for (docs/decisions/0214).
        let module = judged.module.as_ref().map(|module| module.sha256());
        let content = match self.content_of(id, &folder, &requested, &programs, &snapshot, module) {
            Ok(content) => content,
            Err(error) => {
                self.unregister(id, origin);
                self.failed(id, origin, &folder, error);
                return;
            }
        };
        let code = content.fingerprint.clone();
        let decision = self.decision.decide(&read.manifest, &place, &code);
        if let Some(problem) = self.decision.problem() {
            (self.context.tell)(vec![problem]);
        }
        // A frozen plugin runs from what was read of its snapshot; the files of a draft are read again when it wakes.
        let bound = (snapshot.is_none() && self.decision.is_bound(id, &place)).then_some(content);
        let (granted, asking) = match decision {
            Decision::Load(granted) => (granted, None),
            Decision::Ask(mut asking) => match asking.meanwhile.clone() {
                Some(meanwhile) => (meanwhile, Some(asking)),
                // It ran asking for nothing, and its manifest asks for more now: an extension, not a first
                // install — it runs on with nothing until a person answers (PL-15).
                None if self.lazy(id, origin).is_some() => {
                    asking.meanwhile = Some(Permissions::default());
                    (Permissions::default(), Some(asking))
                }
                // A person never answered for it: nothing of it is registered or run until they do (PL-15).
                None => {
                    self.unregister(id, origin);
                    self.set(id, origin, &folder, |status| {
                        status.state = PluginState::WaitsForPermissions;
                        status.port = found_port;
                        status.version = Some(read.manifest.version.clone());
                        status.problems.clear();
                        status.frozen = frozen;
                        status.draft_differs = draft_differs;
                        status.granted = None;
                        status.name = name;
                        status.author = read.manifest.author.clone();
                        status.requested = Some(requested);
                        status.says = says;
                        status.programs = programs;
                        status.place = Some(place);
                        status.code = Some(code);
                        status.asking = Some(asking);
                    });
                    lock(&self.members).insert((id.to_owned(), origin), Member { lazy: None });
                    return;
                }
            },
        };
        let state = judged.state.clone();
        self.set(id, origin, &folder, |status| status.port = state);
        // Before it is registered: what draws its window asks for them at once.
        self.registry.set_pictures(id, read.pictures.clone());
        match self.lazy(id, origin) {
            None => {
                let allowed = (granted, bound);
                self.register(id, origin, folder, read, allowed, source);
                if let Some(lazy) = self.lazy(id, origin) {
                    lazy.set_module(judged.module);
                }
            }
            Some(lazy) => {
                // Before the new version is made: the one that answers goes first, so that nothing of the new one is
                // answered by the old (the probe of the guest, section 8).
                lazy.set_module(judged.module);
                let allowed = (granted, bound);
                self.update(id, origin, &folder, &lazy, read, allowed, source);
            }
        }
        // Once the registry has what it says: whoever sees the question sees the plugin with its new manifest.
        self.set(id, origin, &self.folder_of(id, origin), |status| {
            status.name = name;
            status.author = author;
            status.requested = Some(requested);
            status.says = says;
            status.programs = programs;
            status.place = Some(place);
            status.code = Some(code);
            status.asking = asking;
            status.frozen = frozen;
            status.draft_differs = draft_differs;
        });
        if origin == Origin::Global {
            self.refresh_duplicate(id);
        }
    }

    /// The content of the plugin that an answer about its permissions is for (docs/decisions/0214); nothing is read for
    /// one that asks for nothing.
    fn content_of(
        &self,
        id: &str,
        folder: &Path,
        requested: &Permissions,
        programs: &[(String, Vec<String>)],
        snapshot: &Option<String>,
        module: Option<&str>,
    ) -> Result<Content, ApiError> {
        if *requested == Permissions::default() {
            return Ok(Content::default());
        }
        match snapshot {
            Some(snapshot) => Ok(Content::of_frozen(snapshot, module)),
            None => self.process.contents().of(folder, id, programs),
        }
    }

    /// Whether the folder of a draft in the registry has the code that a person allowed it something for; if not, it has
    /// nothing until they are asked (docs/decisions/0214).
    fn is_what_was_allowed(&self, id: &str, folder: &Path, lazy: &Lazy) -> bool {
        let manifest = &lazy.read().manifest;
        let requested = manifest.permissions.clone().unwrap_or_default();
        let programs = programs_of(manifest);
        let now = self.content_of(id, folder, &requested, &programs, &None, None);
        lazy.is_what_was_allowed(now.ok().as_ref())
    }

    /// The plugin of the project with the id of a global one is told that it is not used.
    fn refresh_duplicate(&self, id: &str) {
        let project = (id.to_owned(), Origin::Project);
        let is_known = lock(&self.members).contains_key(&project);
        if is_known {
            self.refresh(id, Origin::Project);
        }
    }

    fn has_global(&self, id: &str) -> bool {
        self.folder(Origin::Global)
            .is_some_and(|folder| folder.join(id).is_dir())
    }

    /// The folder of the plugin of this id that is in the registry.
    fn registered_folder(&self, id: &str) -> Option<PathBuf> {
        // First: it is a member before it is no more on its way.
        if let Some(folder) = lock(&self.coming).get(id) {
            return Some(folder.clone());
        }
        let origin = {
            let members = lock(&self.members);
            let registered = |origin: &Origin| {
                let member = members.get(&(id.to_owned(), *origin));
                member.is_some_and(|member| member.lazy.is_some())
            };
            [Origin::Global, Origin::Project]
                .into_iter()
                .find(registered)?
        };
        let statuses = self.context.statuses.all().into_iter();
        let mut status = statuses.filter(|status| status.id == id && status.origin == origin);
        status
            .next()
            .map(|status| grammar_folder(&status.folder, status.frozen))
    }

    fn lazy(&self, id: &str, origin: Origin) -> Option<Arc<Lazy>> {
        let members = lock(&self.members);
        members.get(&(id.to_owned(), origin))?.lazy.clone()
    }

    fn register(
        &self,
        id: &str,
        origin: Origin,
        folder: PathBuf,
        read: ReadManifest,
        (granted, bound): (Permissions, Option<Content>),
        source: Source,
    ) {
        let frozen = source.is_frozen();
        let lazy = Lazy::new(
            id,
            origin,
            folder.clone(),
            read.clone(),
            source,
            self.context.clone(),
        );
        let plugin = Plugin {
            manifest: read.manifest.clone(),
            handlers: lazy.handlers(),
        };
        lock(&self.coming).insert(id.to_owned(), grammar_folder(&folder, frozen));
        let refused = match self
            .registry
            .register_with_problems(plugin, TrustLevel::ThirdParty)
        {
            Ok((_, refused)) => refused,
            Err(error) => {
                lock(&self.coming).remove(id);
                lazy.close();
                self.failed(id, origin, &folder, read.locate(error));
                return;
            }
        };
        // What could not be given — keys taken on this platform — is not registered; the rest is (review C, C-8).
        lazy.set_refused(
            refused
                .into_iter()
                .map(|error| read.locate(error))
                .collect(),
        );
        // What a person allowed holds from its first call (docs/decisions/0078).
        lazy.allow(granted.clone(), bound);
        // Healthy: an error of it later is news again.
        lock(&self.told).remove(&(id.to_owned(), origin));
        let grammars =
            crate::grammar::fingerprint(&grammar_folder(&folder, frozen), &read.manifest);
        lock(&self.grammars).insert((id.to_owned(), origin), grammars);
        let version = read.manifest.version.clone();
        // What would hear nothing, and what is not registered, is said once, at the line of its contribution
        // (review B, finding 11; review C, finding C-8).
        let unheard = lazy.manifest_problems();
        if !unheard.is_empty() {
            self.context.tell_about(id, origin, unheard.clone());
        }
        self.set(id, origin, &folder, |status| {
            status.state = PluginState::Registered;
            status.version = Some(version);
            status.problems = unheard;
            status.frozen = frozen;
            status.granted = Some(granted);
        });
        lock(&self.members).insert(
            (id.to_owned(), origin),
            Member {
                lazy: Some(lazy.clone()),
            },
        );
        lock(&self.coming).remove(id);
        self.listen_to_languages();
        self.wake_if_activated(&lazy, None);
    }

    /// A plugin in the registry whose folder changed: registered again when its manifest did, a new version
    /// of its code when its sources did.
    #[allow(clippy::too_many_arguments)]
    fn update(
        &self,
        id: &str,
        origin: Origin,
        folder: &Path,
        lazy: &Arc<Lazy>,
        read: ReadManifest,
        (granted, bound): (Permissions, Option<Content>),
        source: Source,
    ) {
        let frozen = source.is_frozen();
        lazy.set_source(source);
        let before = lazy.read();
        let grammars = crate::grammar::fingerprint(&grammar_folder(folder, frozen), &read.manifest);
        let known = (id.to_owned(), origin);
        let other_grammar = lock(&self.grammars).insert(known, grammars.clone()) != Some(grammars);
        let other_pictures = before.pictures != read.pictures;
        if before.manifest != read.manifest || other_grammar || other_pictures {
            let _ = self.registry.unregister(id);
            lazy.set_read(read.clone());
            let plugin = Plugin {
                manifest: read.manifest.clone(),
                handlers: lazy.handlers(),
            };
            let registered = self
                .registry
                .register_with_problems(plugin, TrustLevel::ThirdParty);
            if let Ok((_, refused)) = &registered {
                let refused = refused.iter().cloned();
                lazy.set_refused(refused.map(|error| read.locate(error)).collect());
            }
            if let Err(error) = registered {
                // The manifest before it works on.
                lazy.set_read(before.clone());
                let again = Plugin {
                    manifest: before.manifest.clone(),
                    handlers: lazy.handlers(),
                };
                let again = self
                    .registry
                    .register_with_problems(again, TrustLevel::ThirdParty);
                if let Ok((_, refused)) = again {
                    let refused = refused.into_iter();
                    lazy.set_refused(refused.map(|error| before.locate(error)).collect());
                }
                let status = self.context.statuses.all().into_iter();
                let before = status.filter(|status| status.id == id && status.origin == origin);
                let granted = match bound.is_some() {
                    // Not for other code: what the person allowed this one, if anything (docs/decisions/0214).
                    true => granted,
                    false => {
                        let granted = before.filter_map(|status| status.granted).next_back();
                        granted.unwrap_or_default()
                    }
                };
                allow(lazy, &granted, bound);
                self.set(id, origin, folder, |status| status.granted = Some(granted));
                self.problem(id, origin, folder, read.locate(error));
                return;
            }
            self.listen_to_languages();
            let unheard = lazy.manifest_problems();
            if !unheard.is_empty() {
                self.context.tell_about(id, origin, unheard);
            }
        }
        // From its next call on: more after an answer, less after one that took it back.
        allow(lazy, &granted, bound);
        lock(&self.told).remove(&(id.to_owned(), origin));
        let version = read.manifest.version.clone();
        let unheard = lazy.manifest_problems();
        self.set(id, origin, folder, |status| {
            status.version = Some(version);
            status.frozen = frozen;
            status.granted = Some(granted);
            // What the code says of itself comes back from its worker when it is awake.
            status.problems = unheard;
        });
        lazy.reload();
    }

    /// What is wrong with a plugin that is not registered. The person is told once: the same error of the
    /// same plugin, read again while its files did not change — an answer about permissions, a look at every
    /// folder — is not told again (review B, finding 6).
    fn failed(&self, id: &str, origin: Origin, folder: &Path, error: ApiError) {
        let known = (id.to_owned(), origin);
        lock(&self.members).insert(known, Member { lazy: None });
        let state = PluginState::Failed(error.clone());
        let telling = self.is_news(id, origin, folder, &error);
        self.set(id, origin, folder, |status| {
            status.state = state;
            status.problems = vec![error.clone()];
        });
        if telling {
            self.context.tell_about(id, origin, vec![error]);
        }
    }

    /// What is wrong with a plugin that works on with what it had; told once, as [`Project::failed`].
    fn problem(&self, id: &str, origin: Origin, folder: &Path, error: ApiError) {
        let telling = self.is_news(id, origin, folder, &error);
        self.set(id, origin, folder, |status| {
            status.problems = vec![error.clone()]
        });
        if telling {
            self.context.tell_about(id, origin, vec![error]);
        }
    }

    /// Whether the person is to hear this error of the plugin: another error, the same one of files that changed
    /// since, or a person asked for the plugin again. Not when the same files are read again for another
    /// reason — an answer about permissions, an event of a watcher that saw the file the first time.
    fn is_news(&self, id: &str, origin: Origin, folder: &Path, error: &ApiError) -> bool {
        let told = (error.clone(), manifest_stamp(folder));
        let before = lock(&self.told).insert((id.to_owned(), origin), told.clone());
        self.asked.load(Ordering::SeqCst) || before.as_ref() != Some(&told)
    }

    fn unregister(&self, id: &str, origin: Origin) {
        let lazy = {
            let mut members = lock(&self.members);
            let member = members.get_mut(&(id.to_owned(), origin));
            member.and_then(|member| member.lazy.take())
        };
        if let Some(lazy) = lazy {
            lazy.close();
            let _ = self.registry.unregister(id);
            lock(&self.grammars).remove(&(id.to_owned(), origin));
            self.listen_to_languages();
        }
    }

    /// The folder is gone: the plugin and its status too, and the bytecode of a frozen one.
    fn forget(&self, id: &str, origin: Origin) {
        let known = self.context.statuses.all().into_iter();
        let mut known = known.filter(|status| status.id == id && status.origin == origin);
        let known = known.next();
        let frozen = known.as_ref().is_some_and(|status| status.frozen);
        if let Some(status) = known {
            let answers = self.process.answers();
            answers.went(id, &self.place(origin), status.code);
        }
        self.unregister(id, origin);
        lock(&self.members).remove(&(id.to_owned(), origin));
        lock(&self.told).remove(&(id.to_owned(), origin));
        self.context.statuses.remove(id, origin);
        self.process.contents().forget(&self.folder_of(id, origin));
        if frozen {
            let (cache, id) = (self.context.bytecode.clone(), id.to_owned());
            let _ = std::thread::Builder::new()
                .name("plugin bytecode".into())
                .spawn(move || cache.forget(&id));
        }
    }

    /// Where the folder of the plugin is.
    fn folder_of(&self, id: &str, origin: Origin) -> PathBuf {
        self.folder(origin).unwrap_or_default().join(id)
    }

    /// The languages of `activation` of the plugins in the registry are the ones the host listens to.
    fn listen_to_languages(&self) {
        let lazies: Vec<Arc<Lazy>> = lock(&self.members)
            .values()
            .filter_map(|member| member.lazy.clone())
            .collect();
        let languages = lazies
            .iter()
            .flat_map(|lazy| activation::languages(&lazy.read().manifest))
            .collect();
        if let Err(error) = self.languages.listen(languages) {
            (self.context.tell)(vec![error]);
        }
    }

    /// A document opened, of this language; `None`: some were missed, the open ones are looked at again.
    fn document_opened(&self, language: Option<&str>) {
        let lazies: Vec<Arc<Lazy>> = lock(&self.members)
            .values()
            .filter_map(|member| member.lazy.clone())
            .collect();
        for lazy in lazies {
            match language {
                Some(language) => {
                    if activation::languages(&lazy.read().manifest).contains(language) {
                        lazy.wake_in_background();
                    }
                }
                None => self.wake_if_activated(&lazy, None),
            }
        }
    }

    /// After the first frame: a plugin whose `activation` or listener names a language of an open document, or a
    /// file the project has, is woken. `created`: only these paths of the project are looked at for files.
    fn wake_if_activated(&self, lazy: &Arc<Lazy>, created: Option<&BTreeSet<String>>) {
        if !self.context.gate.is_open() {
            return;
        }
        let manifest = lazy.read().manifest;
        let files = activation::project_files(&manifest);
        let has_file = files.iter().any(|file| match created {
            Some(created) => created.contains(file) && self.root.join(file).exists(),
            None => self.root.join(file).exists(),
        });
        if has_file {
            lazy.wake_in_background();
            return;
        }
        if created.is_some() {
            return;
        }
        let mut languages = activation::languages(&manifest);
        let mut every = false;
        for contribution in &manifest.contributions {
            if let Contribution::DocumentListener(DocumentListener { languages: own, .. }) =
                contribution
            {
                every |= own.is_empty();
                languages.extend(own.iter().cloned());
            }
        }
        if languages.is_empty() && !every {
            return;
        }
        let documents = self.context.services.documents.open_documents();
        let opened = documents
            .iter()
            .any(|document| every || languages.contains(&document.language));
        if opened {
            lazy.wake_in_background();
        }
    }

    fn wake_what_activation_says(&self, created: Option<&BTreeSet<String>>) {
        let lazies: Vec<Arc<Lazy>> = lock(&self.members)
            .values()
            .filter_map(|member| member.lazy.clone())
            .collect();
        for lazy in lazies {
            self.wake_if_activated(&lazy, created);
        }
    }

    /// Files of the project changed: its plugins, and the files that wake plugins.
    fn files_changed(&self, paths: Vec<String>) {
        let prefix = ".webcyclone/plugins";
        let mut plugins = BTreeSet::new();
        let mut everything = false;
        for path in &paths {
            let inside = path
                .strip_prefix(prefix)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'));
            match inside.map(|rest| rest.trim_start_matches('/')) {
                Some("") => everything = true,
                Some(rest) => {
                    let (id, inside) = rest.split_once('/').unwrap_or((rest, ""));
                    // The recordings of a plugin are not its code (docs/decisions/0095).
                    if !crate::recording::is_recording_path(Path::new(inside)) {
                        plugins.insert(id.to_owned());
                    }
                }
                None if path.is_empty() || prefix.starts_with(&format!("{path}/")) => {
                    everything = true
                }
                None => {}
            }
        }
        if everything {
            self.scan(Origin::Project);
        } else {
            for id in plugins {
                self.refresh(&id, Origin::Project);
            }
        }
        let created: BTreeSet<String> = paths.into_iter().collect();
        self.wake_what_activation_says(Some(&created));
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let members = std::mem::take(&mut *lock(&self.members));
        for ((id, _), member) in members {
            if let Some(lazy) = member.lazy {
                lazy.end_recording(Ended::Closed);
                lazy.close();
                let _ = self.registry.unregister(&id);
            }
        }
        self.languages.close();
        self.jobs.close();
    }
}

/// The content of the files the manifest of a plugin is read from — `plugin.toml`, its texts, the description of
/// its snapshot — as one number: an error told about them is told again when it changes.
fn manifest_stamp(folder: &Path) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut files = vec![
        folder.join(MANIFEST),
        folder.join(FROZEN).join(FROZEN_TOML),
        folder.join(FROZEN).join(MANIFEST),
    ];
    for strings in [folder.join("strings"), folder.join(FROZEN).join("strings")] {
        let entries = std::fs::read_dir(strings).into_iter().flatten().flatten();
        let mut texts: Vec<PathBuf> = entries.map(|entry| entry.path()).collect();
        texts.sort();
        files.extend(texts);
    }
    for file in files {
        file.hash(&mut hasher);
        std::fs::read(&file).ok().hash(&mut hasher);
    }
    hasher.finish()
}

/// What a registered plugin may do from its next call on; a recording of what it did with other permissions ends.
fn allow(lazy: &Lazy, granted: &Permissions, bound: Option<Content>) {
    lazy.allow(granted.clone(), bound);
    let as_said: Vec<String> = Permission::all(granted)
        .iter()
        .map(ToString::to_string)
        .collect();
    lazy.permissions_changed(&as_said);
}

/// The programs that come with a plugin: the language servers it runs from its folder, with their arguments.
fn programs_of(manifest: &Manifest) -> Vec<(String, Vec<String>)> {
    use webcyclone_core::api::language_servers::{ProgramPlace, ServerProgram};
    let servers = manifest
        .contributions
        .iter()
        .filter_map(|contribution| match contribution {
            Contribution::LanguageServer(server) => match &server.program {
                ServerProgram::Command(command) if command.place == ProgramPlace::Plugin => {
                    Some((command.program.clone(), command.arguments.clone()))
                }
                _ => None,
            },
            _ => None,
        });
    servers.collect()
}

/// What a question about a plugin says of its manifest.
pub(crate) struct Described {
    /// Its name in English.
    pub(crate) name: Option<String>,
    /// The programs that come with it, with their arguments.
    pub(crate) programs: Vec<(String, Vec<String>)>,
}

pub(crate) fn describe(manifest: &Manifest) -> Described {
    Described {
        name: name_of(manifest),
        programs: programs_of(manifest),
    }
}

/// The texts of a plugin in English.
fn english(manifest: &Manifest) -> Option<toml::Table> {
    let mut strings = manifest.strings.iter();
    let english = strings.find(|strings| strings.locale == "en")?;
    english.toml.parse().ok()
}

/// The name of a plugin from its texts in English, for the question to a person.
fn name_of(manifest: &Manifest) -> Option<String> {
    let table = english(manifest)?;
    let mut value = None;
    let mut table = Some(&table);
    for part in manifest.name_key.split('.') {
        let found = table?.get(part)?;
        value = found.as_str();
        table = found.as_table();
    }
    value.map(str::to_owned)
}

/// Where the files a manifest names are: the folder of the plugin, or its snapshot when it is frozen — a frozen
/// plugin colours with the grammar it was frozen with (docs/decisions/0079, 0080).
fn grammar_folder(folder: &Path, frozen: bool) -> PathBuf {
    match frozen {
        true => folder.join(FROZEN),
        false => folder.to_owned(),
    }
}
