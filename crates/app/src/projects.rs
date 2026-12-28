//! The open projects as the control API and the commands of the plugin `app` see them, and what the program adds to a
//! project while the window puts it together (docs/decisions/0165): the service `plugins`, the clients of the language
//! servers plugins describe, the plugin `app`, the third-party plugins with what the person hears of them. The order is
//! the one of `open_now` in `crates/app/src/application.rs` of `main`.

use std::{
    any::Any,
    ops::Deref,
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_core::{
    LocalProject, ProjectTrust, Registry, Runtime, SettingsStore,
    api::{Host, Plugin, errors::ApiError, plugins::Plugins},
    rust_toolchain::RustToolchain,
};
use webcyclone_plugin_host::lifecycle::{ProcessPlugins, ProjectParts, ProjectPlugins};
use webcyclone_ui::{
    State,
    editor::grammars::Grammars,
    program::{Joined, Joining, Open, Parts},
};

use crate::{
    agent_changes::SavedFile,
    agent_session::AgentSessions,
    grammars::PluginGrammars,
    language_servers::{LateFolders, Owners},
    permissions::PluginPermissions,
    plugins_service::PluginsService,
    program::{self, Program},
};

/// An open project: what the window has of it, and what the program adds.
#[derive(Clone)]
pub struct Application {
    pub project: webcyclone_ui::Project,
    /// The third-party plugins of the project and their statuses (docs/decisions/0076).
    pub plugins: ProjectPlugins,
    /// The service `plugins` of the project: what its window Plugins shows, and what the control API reads
    /// (docs/decisions/0081, 0096).
    pub(crate) plugins_service: PluginsService,
    /// The toolchain of Rust of the process, which the builds of ports need (docs/decisions/0127).
    pub rust_toolchain: RustToolchain,
}

impl Deref for Application {
    type Target = webcyclone_ui::Project;

    fn deref(&self) -> &Self::Target {
        &self.project
    }
}

/// The projects of the process that are open and put together, in the order they were opened.
pub fn projects_in_open_order(s: &State) -> Vec<Application> {
    let open = program::of(s).map(|program| program.open());
    open.iter().flatten().filter_map(application).collect()
}

/// The project of the window nearest to the front; while that one waits for the person to look at it, the one opened
/// last of the others.
pub fn active_project(s: &State) -> Option<Application> {
    in_front(&*program::of(s)?)
}

pub(crate) fn in_front(program: &Program) -> Option<Application> {
    let open = program.open();
    let front = open.iter().find(|open| open.is_front).and_then(application);
    front.or_else(|| open.iter().rev().find_map(application))
}

/// The open project, once it is put together.
pub(crate) fn application(open: &Open) -> Option<Application> {
    of_window(open.project.clone()?)
}

/// The project of a window with what the program keeps for it.
pub(crate) fn of_window(project: webcyclone_ui::Project) -> Option<Application> {
    let joined: Arc<dyn Any + Send + Sync> = project.program.clone()?;
    let kept = joined.downcast::<Project>().ok()?;
    Some(Application {
        project,
        plugins: kept.plugins.clone(),
        plugins_service: kept.service.clone(),
        rust_toolchain: kept.rust_toolchain.clone(),
    })
}

/// The open project with this root, as it was opened; `None`: it is closed by now.
pub(crate) fn project_of(root: &Path, s: &State) -> Option<Application> {
    projects_in_open_order(s)
        .into_iter()
        .find(|app| app.root == root)
}

/// The path without symbolic links; the path itself when it cannot be read.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// The path as it was given, from the root of the disk. Reads no disk.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Tells an error that comes from the background when nobody waits for it: in the project in front, else in the one that
/// opens next.
pub(crate) fn tell_in_front(s: &State, error: ApiError) {
    let Some(program) = program::of(s) else {
        return;
    };
    match in_front(&program) {
        Some(project) => project.messages.command_failed(error),
        None => program.tell_later(vec![error]),
    }
}

/// What the program keeps for an open project.
pub(crate) struct Project {
    plugins: ProjectPlugins,
    service: PluginsService,
    rust_toolchain: RustToolchain,
    turns: Option<webcyclone_core::ProjectTurns>,
    saves: SavedFile,
    grammars: Arc<PluginGrammars>,
}

impl Project {
    /// What the program adds to a project that is put together.
    pub(crate) fn joining(program: Arc<Program>, parts: &Parts<'_>) -> NewProject {
        let owners = Owners::default();
        let (reveal, reveal_requests) = async_channel::unbounded();
        crate::plugins_service::serve_reveal(
            reveal_requests,
            program.startup.reveal.clone(),
            parts.root.to_owned(),
            &program,
        );
        let agents = AgentSessions {
            startup: program.startup.agent.clone(),
            data_dir: program.user.as_ref().map(|user| user.data_dir().to_owned()),
            project: parts.root.to_owned(),
            safe_mode: program.startup.safe_mode,
        };
        let service = PluginsService::new(
            parts.registry,
            parts.settings,
            parts.runtime.clone(),
            owners.clone(),
            reveal,
            agents,
        );
        let saves = program.changes().saves();
        service.tell_saves(saves.clone());
        // AG-4: the settings a person changes are the person's (docs/decisions/0094).
        parts.settings.hear_user_writes(saves.clone());
        program.rust_fetch.set(parts.fetch.clone());
        // Off the screen until its window says otherwise (docs/decisions/0119).
        parts
            .services
            .background
            .connect_turns(program.turns.of_project(false));
        NewProject {
            of_process: program.plugins_for(parts.watch_the_disk),
            program,
            service,
            owners,
            saves,
            folders: LateFolders::default(),
            host: None,
            runtime: parts.runtime.clone(),
            trust: parts.trust.clone(),
            settings: parts.settings.clone(),
            messages: parts.messages.clone(),
        }
    }
}

/// A project on its way: [`Joining`].
pub(crate) struct NewProject {
    program: Arc<Program>,
    of_process: ProcessPlugins,
    service: PluginsService,
    owners: Owners,
    saves: SavedFile,
    /// The folder of a plugin is the host's, which starts last (docs/decisions/0080).
    folders: LateFolders,
    host: Option<Host>,
    runtime: Arc<dyn Runtime>,
    trust: ProjectTrust,
    settings: SettingsStore,
    messages: webcyclone_ui::messages::Messages,
}

impl Joining for NewProject {
    fn plugins(&self) -> Arc<dyn Plugins> {
        Arc::new(self.service.clone())
    }

    fn application(&self, app: Plugin) -> Plugin {
        crate::plugin::with_the_program(app)
    }

    fn host_made(&mut self, registry: &Registry, host: &Host) -> Vec<ApiError> {
        self.host = Some(host.clone());
        // PL-11: a client of the plugin `lsp` for every language server that a plugin describes (docs/decisions/0077).
        let report = self.messages.clone();
        crate::language_servers::follow(
            &crate::language_servers::Of {
                registry,
                host,
                trust: &self.trust,
                settings: &self.settings,
                runtime: &*self.runtime,
            },
            self.folders.folder_of(),
            Arc::new(move |error| report.not_used(vec![error])),
            self.owners.clone(),
        );
        Vec::new()
    }

    fn joined(self: Box<Self>, project: &webcyclone_ui::Project) -> Arc<dyn Joined> {
        let telling = project.messages.clone();
        let withdrawing = project.messages.clone();
        let decision = self.program.startup.decision.clone();
        let mut services = self.host.unwrap_or_else(|| project.host.clone());
        // Every path that a third-party plugin names is checked against what a person allowed it, so its directories may be
        // outside of the project; the ones of the built-in plugins may not (docs/decisions/0216).
        if let Ok(local) = LocalProject::new(&project.root, project.runtime.clone()) {
            let local = local.with_trust(self.trust.clone());
            services.project = Arc::new(local.with_what_is_outside());
        }
        // The third-party plugins (docs/decisions/0076): found in the background, registered as data of their
        // manifests; their code runs after the first frame, when something needs it.
        let plugins = ProjectPlugins::start(
            &self.of_process,
            ProjectParts {
                calls: project.calls.clone(),
                services,
                runtime: project.runtime.clone(),
                root: project.root.clone(),
                trust: self.trust,
                changes: Some(project.watcher.subscribe()),
                decision: decision.unwrap_or_else(|| Arc::new(self.of_process.answers().clone())),
                tell: Arc::new(move |errors| telling.not_used(errors)),
                withdraw: Arc::new(move |errors| withdrawing.withdraw(errors)),
            },
        );
        self.folders.set(plugins.program_folders());
        self.service.connect(&plugins);
        let notifications = &project.services.notifications;
        // A third-party plugin that asks for permissions: a notification (PL-15).
        PluginPermissions {
            plugins: plugins.clone(),
            answers: self.of_process.answers().clone(),
            messages: project.messages.clone(),
            runtime: project.runtime.clone(),
            notifications: notifications.clone(),
        }
        .follow();
        // Something needs the compiler of Rust that the person has not allowed (AG-13, docs/decisions/0127).
        crate::rust_compiler::RustCompiler {
            toolchain: self.program.rust_toolchain.clone(),
            messages: project.messages.clone(),
            runtime: project.runtime.clone(),
            notifications: notifications.clone(),
        }
        .follow();
        // While a plugin of the project is recorded, the person sees it (AG-9, docs/decisions/0095).
        crate::recordings::PluginRecordings {
            plugins: plugins.clone(),
            messages: project.messages.clone(),
            runtime: project.runtime.clone(),
            notifications: notifications.clone(),
            root: project.root.clone(),
        }
        .follow();
        // A version in Rust that fell back: the person hears of it once (AG-16, docs/decisions/0133).
        crate::port::follow_fall_backs(
            plugins.clone(),
            notifications.clone(),
            project.messages.clone(),
            &project.runtime,
        );
        crate::control::listen(&self.program, project);
        // The person hears once of each thing that is wrong with a grammar (PL-11, docs/decisions/0080).
        let messages = project.messages.clone();
        let grammars = PluginGrammars::new(
            &plugins,
            &project.registry,
            Arc::new(move |error| messages.not_used(vec![error])),
        );
        Arc::new(Project {
            grammars: Arc::new(grammars),
            plugins,
            service: self.service,
            rust_toolchain: self.program.rust_toolchain.clone(),
            turns: project.services.background.turns(),
            saves: self.saves,
        })
    }
}

impl Joined for Project {
    fn first_frame(&self) {
        self.plugins.first_frame();
    }

    fn on_the_screen(&self, active: bool, shown: bool) {
        if let Some(turns) = &self.turns {
            turns.set_active(active);
            turns.set_shown(active || shown);
        }
    }

    fn saved(&self, path: &Path) {
        (self.saves)(path);
    }

    fn close(&self) {
        self.plugins.close();
    }

    fn grammars(&self) -> Option<Arc<dyn Grammars>> {
        Some(self.grammars.clone())
    }
}
