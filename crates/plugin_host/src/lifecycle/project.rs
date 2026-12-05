//! The third-party plugins of one project (PL-3, PL-19, PL-20, SEC-2): found in the folder of the global plugins
//! and, while the project is trusted, in its own; registered as `TrustLevel::ThirdParty`; registered again when
//! their manifests change, removed when their folders are; their code loaded when something needs it.
//!
//! Every change goes through one task of the project, in order ([`Job`]): the disk is read there, never on the
//! thread that asks (AR-4), and two changes of one plugin never race.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

use webcyclone_core::{
    ErrorCode, Paths, ProjectTrust, Registry, Runtime, TrustLevel, WatchedChanges,
    api::{
        self as api, Plugin,
        errors::{ApiError, SourcePlace},
        listeners::DocumentListener,
        manifest::{Contribution, Permissions},
        text::Position,
    },
};

use super::{
    Decision, Gate, LoadDecision, Origin, PluginState, PluginStatus, ProcessPlugins, Statuses,
    activation::{self, LanguageWatch},
    found,
    global::{Changed, folders},
    lazy::{Context, Lazy},
};
use crate::{
    lock,
    manifest::{self, MANIFEST, ReadManifest},
};

/// Where the folder of a plugin is, by its id.
pub type FolderOf = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What a project gives its plugins.
pub struct ProjectParts {
    pub registry: Registry,
    /// The services the plugins get; step 5 puts the check of permissions in front of them.
    pub services: api::Host,
    /// Its tasks: closing the project ends them.
    pub runtime: Arc<dyn Runtime>,
    /// The root as the project was opened.
    pub root: PathBuf,
    pub trust: ProjectTrust,
    /// What the watcher of the project sees from now on: the plugins of the project and `project-file`.
    pub changes: Option<WatchedChanges>,
    /// Whether a plugin may be loaded (step 5).
    pub decision: Arc<dyn LoadDecision>,
    /// Shows errors to the user: in the window, with the name of the plugin and the place.
    pub tell: Arc<dyn Fn(Vec<ApiError>) + Send + Sync>,
}

/// The third-party plugins of a project. A clone is the same.
#[derive(Clone)]
pub struct ProjectPlugins(Arc<Project>);

struct Project {
    process: ProcessPlugins,
    registry: Registry,
    root: PathBuf,
    trust: ProjectTrust,
    decision: Arc<dyn LoadDecision>,
    context: Arc<Context>,
    members: Mutex<BTreeMap<(String, Origin), Member>>,
    /// The fingerprint of the files of the grammars of each registered plugin: a plugin whose grammar changed is
    /// registered again, so its documents take the new one (docs/decisions/0080).
    grammars: Mutex<BTreeMap<(String, Origin), Vec<u8>>>,
    languages: Arc<LanguageWatch>,
    jobs: async_channel::Sender<Job>,
    closed: AtomicBool,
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
    /// `--safe-mode`: the plugins are listed, the user is told.
    SafeMode,
}

impl ProjectPlugins {
    /// Starts looking for the plugins of the project in the background.
    pub fn start(process: &ProcessPlugins, parts: ProjectParts) -> Self {
        let ProjectParts {
            registry,
            services,
            runtime,
            root,
            trust,
            changes,
            decision,
            tell,
        } = parts;
        let limits = process.host().limits();
        let context = Arc::new(Context {
            host: process.host().clone(),
            drafts: process.0.drafts.clone(),
            registry: registry.clone(),
            services,
            runtime: runtime.clone(),
            statuses: Statuses::default(),
            gate: Gate::new(),
            tell,
            event_wait: limits.event * 4 / 5,
        });
        let (jobs, received) = async_channel::unbounded();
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
                trust: trust.clone(),
                decision,
                context: context.clone(),
                members: Mutex::default(),
                grammars: Mutex::default(),
                languages: Arc::new(languages),
                jobs: jobs.clone(),
                closed: AtomicBool::new(false),
            }
        });

        runtime.spawn(Box::pin(work(Arc::downgrade(&project), received)));
        if process.is_safe_mode() {
            let _ = jobs.try_send(Job::SafeMode);
            return Self(project);
        }
        let _ = jobs.try_send(Job::Scan(Origin::Global));
        let _ = jobs.try_send(Job::Scan(Origin::Project));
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
        if let Some(changes) = process.watcher().map(|folder| folder.subscribe()) {
            let to_global = jobs.clone();
            runtime.spawn(Box::pin(async move {
                while let Ok(Changed { ids, everything }) = changes.recv().await {
                    let mut sent = match everything {
                        true => to_global.try_send(Job::Scan(Origin::Global)),
                        false => Ok(()),
                    };
                    for id in ids {
                        sent = sent.and(to_global.try_send(Job::Refresh(id, Origin::Global)));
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
                    let mut paths: Vec<String> =
                        changed.files.iter().map(|file| file.path.clone()).collect();
                    paths.extend(changed.rescan.iter().cloned());
                    if changed.everything {
                        paths.push(String::new());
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

    /// The window of the project has drawn its first frame: from now on code of its plugins may run (PL-3).
    pub fn first_frame(&self) {
        self.0.context.gate.open();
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
                account.last_error = stats.last_error;
            }
            account.reloads = lazy.reloads();
            if let Some(running) = lazy.running() {
                account.memory_bytes = running.memory_bytes();
                account.log = running.log();
            }
        }
        statuses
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
        Arc::new(move |id| project.upgrade()?.folder_of(id))
    }

    /// The project is closed: its plugins go from its registry, their instances with the last of their calls.
    pub fn close(&self) {
        self.0.close();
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
        match job {
            Job::Scan(origin) => self.scan(origin),
            Job::Refresh(id, origin) => self.refresh(&id, origin),
            Job::Trusted(true) => self.scan(Origin::Project),
            Job::Trusted(false) => self.untrusted(),
            Job::FirstFrame => {
                self.prepare();
                self.wake_what_activation_says(None);
            }
            Job::Files(paths) => self.files_changed(paths),
            Job::SafeMode => self.safe_mode(),
        }
    }

    /// The engine and the converter are made in the background when the project has a plugin with code.
    fn prepare(&self) {
        let has_code = lock(&self.members).values().any(|member| {
            let lazy = member.lazy.as_ref();
            lazy.is_some_and(|lazy| lazy.read().manifest.implementation.is_some())
        });
        if has_code {
            let process = self.process.clone();
            self.context.runtime.spawn(Box::pin(async move {
                // A plugin that is woken says what went wrong.
                let _ = process.prepare().await;
            }));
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
        if origin == Origin::Project && !self.trust.is_trusted() {
            self.unregister(id, origin);
            self.set(id, origin, &folder, |status| {
                status.state = PluginState::UntrustedProject;
                status.problems.clear();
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
        let frozen = folder.join("frozen").join("frozen.toml").is_file();
        let read = manifest::read_folder(&folder, id).and_then(|read| {
            if read.manifest.id == id {
                return Ok(read);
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
        let read = match read {
            Ok(read) => read,
            Err(error) => {
                let registered = self.lazy(id, origin).is_some();
                match registered {
                    // The manifest before it stays registered.
                    true => self.problem(id, origin, &folder, error),
                    false => self.failed(id, origin, &folder, error),
                }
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
        let granted = match self.decision.decide(&read.manifest, origin) {
            Decision::Load(granted) => granted,
            Decision::Wait => {
                self.unregister(id, origin);
                self.set(id, origin, &folder, |status| {
                    status.state = PluginState::WaitsForPermissions;
                    status.version = Some(read.manifest.version.clone());
                    status.problems.clear();
                    status.frozen = frozen;
                });
                lock(&self.members).insert((id.to_owned(), origin), Member { lazy: None });
                return;
            }
        };
        match self.lazy(id, origin) {
            None => self.register(id, origin, folder, read, granted, frozen),
            Some(lazy) => self.update(id, origin, &folder, &lazy, read, granted, frozen),
        }
        if origin == Origin::Global {
            self.refresh_duplicate(id);
        }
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
    fn folder_of(&self, id: &str) -> Option<PathBuf> {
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
        status.next().map(|status| status.folder)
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
        granted: Permissions,
        frozen: bool,
    ) {
        let lazy = Lazy::new(
            id,
            origin,
            folder.clone(),
            read.clone(),
            frozen,
            self.context.clone(),
        );
        let plugin = Plugin {
            manifest: read.manifest.clone(),
            handlers: lazy.handlers(),
        };
        if let Err(error) = self.registry.register(plugin, TrustLevel::ThirdParty) {
            lazy.close();
            self.failed(id, origin, &folder, read.locate(error));
            return;
        }
        let grammars = crate::grammar::fingerprint(&folder, &read.manifest);
        lock(&self.grammars).insert((id.to_owned(), origin), grammars);
        let version = read.manifest.version.clone();
        self.set(id, origin, &folder, |status| {
            status.state = PluginState::Registered;
            status.version = Some(version);
            status.problems.clear();
            status.frozen = frozen;
            status.granted = Some(granted);
        });
        lock(&self.members).insert(
            (id.to_owned(), origin),
            Member {
                lazy: Some(lazy.clone()),
            },
        );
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
        granted: Permissions,
        frozen: bool,
    ) {
        lazy.set_frozen(frozen);
        let before = lazy.read();
        let grammars = crate::grammar::fingerprint(folder, &read.manifest);
        let known = (id.to_owned(), origin);
        let other_grammar = lock(&self.grammars).insert(known, grammars.clone()) != Some(grammars);
        if before.manifest != read.manifest || other_grammar {
            let _ = self.registry.unregister(id);
            lazy.set_read(read.clone());
            let plugin = Plugin {
                manifest: read.manifest.clone(),
                handlers: lazy.handlers(),
            };
            if let Err(error) = self.registry.register(plugin, TrustLevel::ThirdParty) {
                // The manifest before it works on.
                lazy.set_read(before.clone());
                let again = Plugin {
                    manifest: before.manifest,
                    handlers: lazy.handlers(),
                };
                let _ = self.registry.register(again, TrustLevel::ThirdParty);
                self.problem(id, origin, folder, read.locate(error));
                return;
            }
            self.listen_to_languages();
        }
        let version = read.manifest.version.clone();
        self.set(id, origin, folder, |status| {
            status.version = Some(version);
            status.frozen = frozen;
            status.granted = Some(granted);
            // What the code says of itself comes back from its worker when it is awake.
            status.problems.clear();
        });
        lazy.reload();
    }

    /// What is wrong with a plugin that is not registered.
    fn failed(&self, id: &str, origin: Origin, folder: &Path, error: ApiError) {
        let known = (id.to_owned(), origin);
        lock(&self.members).insert(known, Member { lazy: None });
        let state = PluginState::Failed(error.clone());
        let told = error.clone();
        self.set(id, origin, folder, |status| {
            status.state = state;
            status.problems = vec![error];
        });
        (self.context.tell)(vec![told]);
    }

    /// What is wrong with a plugin that works on with what it had.
    fn problem(&self, id: &str, origin: Origin, folder: &Path, error: ApiError) {
        let told = error.clone();
        self.set(id, origin, folder, |status| status.problems = vec![error]);
        (self.context.tell)(vec![told]);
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

    /// The folder is gone: the plugin and its status too.
    fn forget(&self, id: &str, origin: Origin) {
        self.unregister(id, origin);
        lock(&self.members).remove(&(id.to_owned(), origin));
        self.context.statuses.remove(id, origin);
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
                    let id = rest.split('/').next().unwrap_or_default();
                    plugins.insert(id.to_owned());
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
                lazy.close();
                let _ = self.registry.unregister(&id);
            }
        }
        self.languages.close();
        self.jobs.close();
    }
}
