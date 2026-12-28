//! One project put together without GPUI (docs/decisions/0155): the core, the registry with the plugin `ui` and the
//! built-in plugins, the services of the host, the settings and the keymap of the person. The order and the parts are
//! the ones of `open_now` in `crates/app/src/application.rs` of `main`; what was a window of GPUI there is a channel
//! here, which the window of Rune takes on the main thread when it polls ([`Requests`]).
//!
//! Not here yet (the stations of stage R and the next stage): the third-party plugins and their host, the control API,
//! the question of permissions.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use async_channel::Receiver;
use rust_i18n::t;
use webcyclone_core::{
    Calls, ClipboardRequests, CoreServices, Curl, DataStores, ErrorCode, Fetch, KeymapStore,
    LeavingMarks, LocalProject, NetworkDownloads, NoCaller, Operations, OwnServices, Paths,
    PickRequests, ProjectPaths, ProjectTrust, ProjectWatcher, Registry, Runtime, SecretService,
    SettingsFiles, SettingsSeverity, SettingsStore, StorageService, SystemProcesses, SystemService,
    TerminalService, TrustLevel, Trusted, TrustedProjects, UserPath, VcsWatcher, WATCH_INTERVAL,
    WatchingVcs,
    api::{
        BoxFuture, Host,
        errors::ApiError,
        plugins::{ConsoleEntry, PluginSummary, Plugins},
        processes::ProcessCommand,
        terminals::Terminals,
    },
    current_platform,
    documents::{DocumentService, DocumentStore},
    local_history::LocalHistory,
};
use webcyclone_view_api::{MainThreadRequests, NativeViews, main_thread_commands};

use crate::{
    agent_questions::Questions,
    commands::CommandRunner,
    editor::{self, language::windows},
    messages::{MessageRequests, Messages, messages},
    navigation,
    program::{Joined, Parts, Program},
    projects::trust::follow_the_list,
    runtime::{ProjectRuntime, ThreadPool},
    settings_window::OpenFile,
    shell::signals::{self, Signal, Signals},
    tool_windows::{TabsOfTree, ToolWindowRequests, tool_windows},
};

/// Registers plugins that are not a part of the core; returns the errors of the ones that could not be registered.
pub type RegisterPlugins = fn(&Registry, &Host) -> Vec<ApiError>;

/// Registers the built-in plugins that draw views of their own; returns their views and the errors.
pub type RegisterPluginsWithViews = fn(&Registry, &Host) -> (Vec<NativeViews>, Vec<ApiError>);

/// What a project is opened with: the product gives [`Startup::new`], the tests their own plugins, files of the person
/// and fetcher.
#[derive(Clone)]
pub struct Startup {
    /// The directory of the project; a relative one is relative to the current directory.
    pub project: PathBuf,
    /// Where the files of the person are. Without them the application works with default values.
    pub paths: Result<Paths, ApiError>,
    pub register_plugins: RegisterPlugins,
    pub register_plugins_with_views: RegisterPluginsWithViews,
    /// How the service `downloads` gets files: `curl` of the system, something else in tests.
    pub fetch: Arc<dyn Fetch>,
    /// Whether the system tells the core about the changes of the files of the project.
    pub watch_the_disk: bool,
    /// Where the plugins keep their secrets (PL-14): the keychain of the system, a store in memory in the tests.
    pub secrets: SecretService,
    /// Where the programs of plugins are looked for; `None`: the shell of the person, read once a process.
    pub user_path: Option<UserPath>,
    /// The runtime of the tasks of the core; `None`: the pool of the process ([`ThreadPool::shared`]).
    pub runtime: Option<Arc<dyn Runtime>>,
    /// How the editor shows a file in the file manager (`editor.reveal-file`); `None`: the one of the system. The tests
    /// open none.
    pub reveal: Option<editor::files::Reveal>,
    /// How a file opens in the application the system has for it: the files of the person, Open in External Editor. The
    /// tests start none.
    pub open_file: OpenFile,
    /// How the system shows that long work ended. The tests show nothing.
    pub signal: Signal,
    /// How a link that a plugin gives opens in the browser; `None`: with the program of the system. The tests open none.
    pub system: Option<SystemService>,
    /// What the projects of one process have together (`crate::projects`); `None`: this project has its own.
    pub shared: Option<Shared>,
}

/// What a process has one of for all its projects: two of them would write the same files over each other.
#[derive(Clone)]
pub struct Shared {
    /// What the plugins keep (PL-13).
    data: DataStores,
    trusting: Trusting,
}

impl Shared {
    /// `trusted`: the list of the process, when it has one already; `tell`: an error of a store that nobody waits for.
    pub fn new(
        paths: Option<&Paths>,
        trusted: Option<TrustedProjects>,
        tell: Arc<dyn Fn(ApiError) + Send + Sync>,
        runtime: Arc<dyn Runtime>,
    ) -> Self {
        Self {
            data: DataStores::new(paths.map(Paths::plugin_data), tell, runtime),
            trusting: Trusting {
                trusted: trusted
                    .unwrap_or_else(|| TrustedProjects::new(paths.map(Paths::trusted_projects))),
                writing: Arc::default(),
            },
        }
    }
}

/// The list of the trusted projects of the person, one file for the process (SEC-2).
#[derive(Clone)]
pub struct Trusting {
    trusted: TrustedProjects,
    /// Held while a write of the list begins: the file is read, a root is added and it is written whole, so two projects
    /// trusted at the same time would lose one of them.
    writing: Arc<Mutex<()>>,
}

impl Trusting {
    /// From now on this is trusted, also in the next runs. Reads the disk: not on the thread that draws.
    pub(crate) fn trust(
        &self,
        what: Trusted,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        let writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        // The writes of the file come in this order; the end may come later.
        let written = self.trusted.trust(what);
        drop(writing);
        written
    }

    /// From now on this trusts nothing, as [`Self::trust`].
    pub(crate) fn forget(
        &self,
        what: Trusted,
    ) -> impl Future<Output = Result<(), ApiError>> + Send + use<> {
        let writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let written = self.trusted.forget(what);
        drop(writing);
        written
    }

    pub(crate) fn trusted(&self) -> &TrustedProjects {
        &self.trusted
    }
}

impl Startup {
    /// With the files of the person who runs the application and with no plugins but the ones of the core:
    /// `webcyclone-app` gives its built-in plugins.
    pub fn new(project: PathBuf) -> Self {
        Self {
            // The programs of the project never download nor open files (SEC-2).
            fetch: Arc::new(Curl::new(Some(project.clone()))),
            project,
            paths: Paths::of_user(),
            register_plugins: |_, _| Vec::new(),
            register_plugins_with_views: |_, _| (Vec::new(), Vec::new()),
            watch_the_disk: true,
            secrets: SecretService::of_the_system(),
            user_path: None,
            runtime: None,
            reveal: None,
            open_file: Arc::new(|file, project| {
                // What the system says goes nowhere: the person sees that nothing opened.
                let _ = webcyclone_core::open_with_the_system(file, project);
            }),
            signal: signals::of_the_system(),
            system: None,
            shared: None,
        }
    }
}

/// The parts of an open project that the window and the stations work with. A clone is the same project.
#[derive(Clone)]
pub struct Project {
    /// The directory of the project as it was given, absolute.
    pub root: PathBuf,
    pub registry: Registry,
    pub calls: Calls,
    pub runtime: Arc<dyn Runtime>,
    project_runtime: ProjectRuntime,
    pub settings: SettingsStore,
    pub keymap: KeymapStore,
    pub runner: CommandRunner,
    /// Diagnostics, search, the status bar, notifications, operations in the background, version control, decorations.
    pub services: CoreServices,
    pub trust: ProjectTrust,
    pub(crate) trusting: Trusting,
    pub processes: SystemProcesses,
    /// What the plugins keep (`storage`): written when they ask and when the project closes.
    data: DataStores,
    pub terminals: Arc<dyn Terminals>,
    /// The layer of documents (docs/decisions/0024); its side in the editor is the station R3's (`crate::editor`).
    pub documents: DocumentService,
    /// What the plugin `editor` and the layer of documents ask the editors of the window (`crate::editor`, R3).
    pub editor: editor::Requests,
    /// The windows Find and Problems of the plugin `editor`, with what the tools of the language work with (S1).
    pub language: editor::language::windows::LanguageWindows,
    /// What the plugin `navigation` and the window share (S1).
    pub navigation: navigation::plugin::Parts,
    /// The bookmarks: the plugin of the same name and the window share them (N39).
    pub bookmarks: editor::bookmarks::plugin::Parts,
    /// The runs of the tests: the plugin `tests` and the window share them (R13).
    pub tests: editor::test_runs::plugin::Parts,
    /// What the person runs, and what goes on: the plugin `runs` and the window share them (R1).
    pub runs: editor::runs::plugin::Parts,
    /// What the window Services shows (R20).
    pub everything: editor::services::plugin::Parts,
    /// The breakpoints and the debugged runs: the plugin `debugger` and the window share them (R7).
    pub debugger: crate::editor::debugger::plugin::Parts,
    /// The notes TODO and FIXME: the plugin `todo` and the window share them (N40).
    pub todo: editor::todo::plugin::Parts,
    /// What Docker has: the plugin `docker` and the window share it (R30).
    pub docker: editor::docker::follow::Parts,
    /// The schemas of the files of data: the plugin `data-files` and the window share them (L3).
    pub data_files: editor::data::plugin::Parts,
    /// The packages of `package.json` (R26): the window tells them the latest versions.
    pub packages: editor::packages::plugin::Packages,
    /// What the files were before every change (U18).
    pub local_history: LocalHistory,
    /// What the agents ask before they change the code or run a program (L13).
    pub agent_questions: Questions,
    /// What WebCyclone asks before a plugin gets something, comes or goes, and before a large download (PL-15).
    pub consents: crate::consents::Consents,
    pub watcher: ProjectWatcher,
    pub paths: Arc<ProjectPaths>,
    pub messages: Messages,
    /// What the plugins do that a person waits for (UI-10).
    pub operations: Operations,
    pub host: Host,
    /// Closed when the files of the person are read for the first time, also if there was something wrong with them.
    pub configuration_read: Receiver<()>,
    /// Whether there is a project to show, once that is known. Sent one time.
    pub project_checked: Receiver<Result<(), ApiError>>,
    pub own: Arc<OwnServices>,
    /// What the program keeps for the project: its third-party plugins (docs/decisions/0165). `None`: the window has no
    /// program behind it, as in the tests of the window alone.
    pub program: Option<Arc<dyn Joined>>,
    /// The files of the person, when there is a directory for them: the list of recent projects of the shell (R1,
    /// docs/decisions/0156).
    pub user: Option<Paths>,
    /// How a file opens outside the program ([`Startup::open_file`]).
    pub open_file: OpenFile,
    /// The notifications of the system, which end with the project.
    pub signals: Arc<Signals>,
}

/// What the core asks the window to do; the window takes it on the main thread when it polls. Not `Clone`: one window
/// takes the requests of its project.
pub struct Requests {
    /// What the person has to know about (R1 shows the cards).
    pub messages: MessageRequests,
    /// Show, toggle, refresh and select of the tool windows (R1 places them, R2 draws them).
    pub tool_windows: ToolWindowRequests,
    /// The commands of the plugin `ui` that the window does (R1, R2, R4 by the command).
    pub main_thread: MainThreadRequests,
    /// The lists of choices and the prompts of plugins (R4).
    pub pick_lists: PickRequests,
    /// The clipboard of the system, read and written by the main thread (R1).
    pub clipboard: ClipboardRequests,
    /// The commands of the plugin `app` that the window does (`crate::projects`).
    pub application: MainThreadRequests,
    /// The native views of the built-in plugins, by plugin (R2 hosts them, R5 draws the terminal).
    pub native_views: Vec<NativeViews>,
    /// The tabs of native views the plugins open and close (`crate::editor::views`, S2).
    pub view_tabs: editor::views::ViewRequests,
}

impl Project {
    /// The tabs in the title of a tool window with a tree, if it has some.
    pub(crate) fn tabs_of_tree(&self, window: &str) -> Option<Arc<dyn TabsOfTree>> {
        use editor::language::hierarchy;
        match window {
            editor::todo::plugin::WINDOW => Some(Arc::new(self.todo.clone())),
            hierarchy::WINDOW => Some(Arc::new(hierarchy::Tabs(self.language.shared()?))),
            windows::PROBLEMS_WINDOW => Some(editor::problems::tabs(&self.language)),
            _ => None,
        }
    }

    /// Ends the tasks of the project and its programs, and writes the data of its plugins: the window has another project
    /// or none. All of it begins at once; the future completes when it is over, for who can wait.
    pub fn close(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        if let Some(program) = &self.program {
            program.close();
        }
        // The data of the person first (PL-13): no wait for a program comes before it.
        let data = self.data.write_all();
        let programs = self.processes.quit();
        self.project_runtime.close();
        async move {
            data.await;
            programs.await;
        }
    }
}

impl Project {
    /// The window of the project closed and the program goes on (UI-8): everything of [`Self::close`], and nothing keeps
    /// the project any more: the plugins hold the services of the host, and those hold the registry.
    pub(crate) fn end(self) {
        self.settings.stop_watching();
        self.keymap.stop_watching();
        for plugin in self.registry.plugins().into_iter().rev() {
            // One that is gone already is gone.
            let _ = self.registry.unregister(plugin.id.as_str());
        }
        let closing = self.close();
        // The data and the programs end on a thread of their own.
        crate::projects::aside(move || futures_lite::future::block_on(closing));
    }
}

/// Puts a project together. Does not wait for the disk beyond reading the directory of the project: the files of the
/// person are read in the background, the window does not wait for them (AR-4). The error means there is nothing to
/// work with: no project. Everything else is said in the window. `program` adds its own: the third-party plugins.
pub fn open(
    startup: Startup,
    program: Option<Arc<dyn Program>>,
) -> Result<(Project, Requests), ApiError> {
    let Startup {
        project,
        paths,
        register_plugins,
        register_plugins_with_views,
        fetch,
        watch_the_disk,
        secrets,
        user_path,
        runtime,
        reveal,
        open_file,
        signal,
        system,
        shared,
    } = startup;
    let pool = runtime.unwrap_or_else(|| Arc::new(ThreadPool::shared()));
    let project_runtime = ProjectRuntime::new(pool.clone());
    let runtime: Arc<dyn Runtime> = Arc::new(project_runtime.clone());

    let registry = Registry::new();
    let calls = Calls::new(registry.clone(), runtime.clone());
    let trust = ProjectTrust::new(calls.clone());
    let local = LocalProject::new(&project, runtime.clone())?.with_trust(trust.clone());
    let local = Arc::new(local);
    let root = local.resolve("")?;
    let operations = match &program {
        Some(program) => program.operations(),
        None => Operations::new(pool.clone()),
    };
    let operations = operations.of_project(&root);
    registry.set_operations(operations.clone());
    let services = CoreServices::new(&calls, &runtime, local.paths().clone());
    let project_paths = local.paths().clone();

    let mut problems = Vec::new();
    let paths = paths.map_err(|error| problems.push(error)).ok();
    let files = SettingsFiles {
        user: paths.as_ref().map(Paths::settings),
        project: Some(Paths::project_settings(&root)),
    };
    let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
    let (messages, message_requests) = messages();
    let (tool_windows, tool_window_requests, presses) = tool_windows(registry.clone());
    let runner = CommandRunner::new(calls.clone(), runtime.clone(), messages.clone());
    let runner = runner.with_presses(presses);
    let (view_tabs, view_requests) = editor::views::native_views(registry.clone());
    let (pick_lists, pick_requests) = webcyclone_core::pick_lists(registry.clone());

    let user_path = user_path.unwrap_or_else(UserPath::of_the_user);
    let path_of_the_tests = user_path.clone();
    let path_of_the_runs = user_path.clone();
    let processes = SystemProcesses::new(
        registry.clone(),
        project_paths.clone(),
        trust.clone(),
        &*runtime,
    )
    .with_user_path(user_path.clone());
    let downloads = NetworkDownloads::new(
        registry.clone(),
        paths.as_ref().map(Paths::downloads),
        fetch.clone(),
    );
    let shared = shared.unwrap_or_else(|| {
        let trusted = program.as_ref().map(|program| program.trusted());
        Shared::new(paths.as_ref(), trusted, tell(&messages), pool.clone())
    });
    let Shared { data, trusting } = shared;
    remember_trust(
        &trust,
        &project_paths,
        trusting.trusted.clone(),
        &messages,
        &runtime,
    );

    // The commands of the plugins `ui` and `navigation` that the window does.
    let (window, main_thread) = main_thread_commands();
    let ui = crate::plugin::plugin(registry.clone(), settings.clone(), window.clone());
    problems.extend(registry.register(ui, TrustLevel::BuiltIn).err());
    // The plugin of the editors, with their side of the layer of documents (R3, docs/decisions/0158).
    let editor = editor::plugin(editor::plugin::Parts {
        paths: project_paths.clone(),
        calls: calls.clone(),
        runtime: runtime.clone(),
        messages: messages.clone(),
        reveal,
        settings: settings.clone(),
        search: services.search.clone(),
    });
    problems.extend(registry.register(editor.plugin, TrustLevel::BuiltIn).err());
    crate::fonts::check_values(&settings);
    editor::background::check_values(&settings);
    editor::code_view::encodings::follow(&project_paths, &settings);
    let store = DocumentStore::new();
    let documents = DocumentService::new(
        store,
        project_paths.clone(),
        calls.clone(),
        runtime.clone(),
        editor.editors,
    );
    let vcs_watcher = match watch_the_disk {
        true => VcsWatcher::start(project_paths.clone(), calls.clone(), runtime.clone()),
        false => VcsWatcher::without_system(project_paths.clone(), calls.clone(), runtime.clone()),
    };
    let terminals = TerminalService::new(
        calls.clone(),
        trust.clone(),
        project_paths.clone(),
        &*runtime,
    )
    .with_user_path(user_path);
    let programs = terminals.clone();
    let own = Arc::new(OwnServices {
        storage: StorageService::new(data.clone(), project_paths.clone()),
        secrets,
        leaving: LeavingMarks::new(registry.clone()),
        terminals: terminals.clone(),
        search: services.search.clone(),
        runtime: runtime.clone(),
    });
    registry.set_own_services(&own);
    let (clipboard, clipboard_requests) = webcyclone_core::clipboard();
    let mut joining = program.map(|program| {
        program.join(&Parts {
            root: &root,
            registry: &registry,
            settings: &settings,
            runtime: &runtime,
            trust: &trust,
            services: &services,
            operations: &operations,
            messages: &messages,
            fetch: &fetch,
            user: paths.as_ref(),
            watch_the_disk,
        })
    });
    let host = Host {
        commands: Arc::new(runner.clone()),
        settings: Arc::new(settings.clone()),
        tool_windows,
        project: local,
        diagnostics: Arc::new(services.diagnostics.clone()),
        search: Arc::new(services.search.clone()),
        status_bar: Arc::new(services.status_items.clone()),
        notifications: Arc::new(services.notifications.clone()),
        background: Arc::new(services.background.clone()),
        documents: Arc::new(documents.clone()),
        processes: Arc::new(processes.clone()),
        downloads: Arc::new(downloads),
        system: Arc::new(system.unwrap_or_else(|| SystemService::new(project_paths.clone()))),
        native_views: view_tabs,
        vcs: Arc::new(WatchingVcs {
            watcher: vcs_watcher,
            rest: Arc::new(services.vcs.clone()),
        }),
        pick_lists: Arc::new(pick_lists.clone()),
        dialogs: Arc::new(pick_lists),
        terminals: Arc::new(terminals),
        // The store, the secrets and the mark belong to one plugin: `registry.host_of` puts in the ones made for it.
        storage: Arc::new(NoCaller),
        clipboard: Arc::new(clipboard),
        secrets: Arc::new(NoCaller),
        leaving: Arc::new(NoCaller),
        decorations: Arc::new(services.decorations.clone()),
        plugins: match &joining {
            Some(joining) => joining.plugins(),
            None => Arc::new(Unavailable),
        },
    };
    editor.language.connect(
        calls.clone(),
        documents.clone(),
        services.diagnostics.clone(),
        host.tool_windows.clone(),
        runtime.clone(),
    );
    // The plugin of the program itself: the commands of the set of windows, and what the program behind them adds.
    let (mut app, application) =
        crate::projects::plugin::plugin(crate::projects::plugin::Scope::Project);
    if let Some(joining) = &joining {
        app = joining.application(app);
    }
    problems.extend(registry.register(app, TrustLevel::BuiltIn).err());
    if let Some(joining) = &mut joining {
        problems.extend(joining.host_made(&registry, &host));
    }
    // Before the plugins with language servers: it is asked first about the packages, and only it knows them.
    let (plugin, packages) = editor::packages::plugin::plugin(
        registry.host_of(&host, editor::packages::plugin::PLUGIN),
        project_paths.clone(),
        runtime.clone(),
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    packages.look_soon();
    // A name of the environment leads to its file, whatever a server knows of `process.env`.
    let (plugin, data_files) = editor::data::plugin::plugin(
        registry.host_of(&host, editor::data::plugin::PLUGIN),
        settings.clone(),
        &runtime,
        root.clone(),
        paths.as_ref().map(|paths| paths.data_dir().to_owned()),
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    problems.extend(register_plugins(&registry, &host));
    let (native_views, errors) = register_plugins_with_views(&registry, &host);
    problems.extend(errors);
    let (plugin, navigation) = navigation::plugin::plugin(&host, window.clone());
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let name = root.file_name().unwrap_or(root.as_os_str());
    let (plugin, todo) = editor::todo::plugin::plugin(
        registry.host_of(&host, editor::todo::plugin::PLUGIN),
        window.clone(),
        &runtime,
        &services,
        &name.to_string_lossy(),
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let styles = editor::styles::plugin::plugin(
        registry.host_of(&host, editor::styles::plugin::PLUGIN),
        runtime.clone(),
        &services,
    );
    problems.extend(registry.register(styles, TrustLevel::BuiltIn).err());
    let markdown = editor::markdown::provider::plugin(
        registry.host_of(&host, editor::markdown::provider::PLUGIN),
        project_paths.clone(),
        runtime.clone(),
    );
    problems.extend(registry.register(markdown, TrustLevel::BuiltIn).err());
    let shell = editor::shell::plugin::plugin(
        registry.host_of(&host, editor::shell::plugin::PLUGIN),
        runtime.clone(),
    );
    problems.extend(registry.register(shell, TrustLevel::BuiltIn).err());
    let endpoints = editor::endpoints::plugin::plugin(
        registry.host_of(&host, editor::endpoints::plugin::PLUGIN),
        registry.clone(),
        window.clone(),
        &runtime,
        &services,
    );
    problems.extend(registry.register(endpoints, TrustLevel::BuiltIn).err());
    let (plugin, docker) = editor::docker::plugin::plugin(
        registry.host_of(&host, editor::docker::plugin::PLUGIN),
        registry.clone(),
        calls.clone(),
        &runtime,
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let (plugin, bookmarks) = editor::bookmarks::plugin::plugin(
        registry.host_of(&host, editor::bookmarks::plugin::PLUGIN),
        window.clone(),
        &name.to_string_lossy(),
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let (plugin, tests) = editor::test_runs::plugin::plugin(
        registry.host_of(&host, editor::test_runs::plugin::PLUGIN),
        window.clone(),
        project_paths.clone(),
        settings.clone(),
        path_of_the_tests,
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let (plugin, runs) = editor::runs::plugin::plugin(
        registry.host_of(&host, editor::runs::plugin::PLUGIN),
        window.clone(),
        project_paths.clone(),
        settings.clone(),
        path_of_the_runs,
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let (plugin, debugger) = crate::editor::debugger::plugin::plugin(
        registry.host_of(&host, crate::editor::debugger::plugin::PLUGIN),
        window.clone(),
        project_paths.clone(),
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let (plugin, everything) = editor::services::plugin::plugin(
        editor::services::plugin::Parts {
            host: registry.host_of(&host, editor::services::plugin::PLUGIN),
            runs: runs.clone(),
            docker: docker.clone(),
            programs,
        },
        registry.clone(),
        window.clone(),
    );
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let plugin = crate::scratches::plugin(crate::scratches::Parts {
        host: registry.host_of(&host, crate::scratches::PLUGIN),
        calls: calls.clone(),
        paths: project_paths.clone(),
        store: documents.store().clone(),
        asker: editor.asker.clone(),
        user: paths.clone(),
        window,
    });
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let of_encodings =
        editor::code_view::encodings::register(&registry, &host, &project_paths, &settings);
    problems.extend(of_encodings.err());
    let plugin = crate::file_templates::plugin(crate::file_templates::Parts {
        host: registry.host_of(&host, crate::file_templates::PLUGIN),
        calls: calls.clone(),
        paths: project_paths.clone(),
        store: documents.store().clone(),
        asker: editor.asker.clone(),
        user: paths.clone(),
    });
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    let (plugin, local_history) = crate::local_history::plugin(crate::local_history::Parts {
        host: registry.host_of(&host, crate::local_history::PLUGIN),
        calls: calls.clone(),
        paths: project_paths.clone(),
        store: documents.store().clone(),
        user: paths.clone(),
    });
    problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    problems.extend(runner.catalog().problems());
    crate::external_tools::start(
        crate::external_tools::Desk {
            registry: registry.clone(),
            host: host.clone(),
            messages: messages.clone(),
            directory: paths.as_ref().map(|paths| paths.config_dir().to_owned()),
        },
        &runtime,
    );

    let keymap = KeymapStore::new(
        registry.clone(),
        runtime.clone(),
        current_platform(),
        paths.as_ref().map(Paths::keymap),
    );
    crate::own_menus::plugin::start(
        crate::own_menus::plugin::Desk {
            registry: registry.clone(),
            host: host.clone(),
            settings: settings.clone(),
            keymap: keymap.clone(),
            messages: messages.clone(),
        },
        &runtime,
    );
    let (watcher, watching) = match watch_the_disk {
        true => ProjectWatcher::start(project_paths.clone(), calls.clone(), runtime.clone()),
        false => {
            let watcher = ProjectWatcher::without_system(
                project_paths.clone(),
                calls.clone(),
                runtime.clone(),
            );
            (watcher, async_channel::bounded(1).1)
        }
    };
    messages.not_used(problems);
    let about_watching = messages.clone();
    runtime.spawn(Box::pin(async move {
        if let Ok(Err(error)) = watching.recv().await {
            about_watching.not_used(vec![error]);
        }
    }));
    let project_checked = check_project(root.clone(), &messages, runtime.as_ref());
    let configuration_read = read_configuration(&settings, &keymap, &messages, runtime.as_ref());
    follow_files_of_person(
        &settings,
        &keymap,
        &messages,
        &configuration_read,
        runtime.as_ref(),
    );
    settings.watch(WATCH_INTERVAL);
    let signals = Arc::new(Signals::follow(
        &operations,
        &root,
        &services.notifications,
        settings.clone(),
        signal,
    ));
    keymap.watch(WATCH_INTERVAL);
    crate::keymap::follow(&settings, &keymap, runtime.as_ref());
    // The window of the files without a project has an empty directory of the program (U23): nothing changes there.
    let of_the_program = paths.as_ref().map(Paths::data_dir);
    if !of_the_program.is_some_and(|directory| root.starts_with(directory)) {
        crate::local_history::start(
            &local_history,
            &watcher,
            &settings,
            &configuration_read,
            &runtime,
        );
    }
    let mut project = Project {
        root,
        registry,
        calls,
        runtime,
        project_runtime,
        settings,
        keymap,
        runner,
        services,
        trust,
        trusting,
        processes,
        data,
        terminals: host.terminals.clone(),
        documents,
        editor: editor.requests,
        language: editor.language,
        navigation,
        bookmarks,
        tests,
        runs,
        everything,
        debugger,
        todo,
        docker,
        data_files,
        packages,
        local_history,
        agent_questions: Questions::default(),
        consents: Default::default(),
        watcher,
        paths: project_paths,
        messages,
        operations,
        host,
        configuration_read,
        project_checked,
        own,
        program: None,
        user: paths,
        open_file,
        signals,
    };
    project.program = joining.map(|joining| joining.joined(&project));
    let requests = Requests {
        messages: message_requests,
        tool_windows: tool_window_requests,
        main_thread,
        pick_lists: pick_requests,
        clipboard: clipboard_requests,
        application,
        native_views,
        view_tabs: view_requests,
    };
    Ok((project, requests))
}

/// Trusts the project in the background if the person trusted it before, in `main` or here: the list of trusted
/// projects is the same file (SEC-2, docs/decisions/0108). The question is `crate::projects::trust`.
fn remember_trust(
    trust: &ProjectTrust,
    paths: &Arc<ProjectPaths>,
    trusted: TrustedProjects,
    messages: &Messages,
    runtime: &Arc<dyn Runtime>,
) {
    let (trust, paths, messages) = (trust.clone(), paths.clone(), messages.clone());
    runtime.spawn(Box::pin(async move {
        paths.find_real_root();
        let root = paths.real_root().unwrap_or(paths.root());
        let changes = trusted.subscribe();
        match trusted.contains(root) {
            Ok(true) => trust.set(true),
            Ok(false) => {}
            Err(error) => messages.not_used(vec![error]),
        }
        follow_the_list(&trust, root, &trusted, changes).await;
    }));
}

/// An error from the background that nobody waits for, such as a store of a plugin that is not written: told in the
/// window of the project.
fn tell(messages: &Messages) -> Arc<dyn Fn(ApiError) + Send + Sync> {
    let messages = messages.clone();
    Arc::new(move |error| messages.command_failed(error))
}

/// The errors of the files of settings. A key without a setting is only a note: its plugin may come back.
fn errors_of(settings: &SettingsStore) -> Vec<ApiError> {
    let diagnostics = settings.diagnostics().into_iter();
    let wrong = diagnostics.filter(|found| found.severity == SettingsSeverity::Error);
    wrong.map(|found| found.error).collect()
}

/// Says what is wrong with a file of the person whenever that changes after the first reading, which has a message of
/// its own ([`read_configuration`]). The same errors are not said twice.
fn follow_files_of_person(
    settings: &SettingsStore,
    keymap: &KeymapStore,
    messages: &Messages,
    first_read: &Receiver<()>,
    runtime: &dyn Runtime,
) {
    // Before the first reading ends, so that nothing after it is missed.
    let mut files = settings.subscribe_files();
    let (settings, about_settings, read) = (settings.clone(), messages.clone(), first_read.clone());
    runtime.spawn(Box::pin(async move {
        // Nothing is ever sent: the channel is closed.
        let _ = read.recv().await;
        let mut said = errors_of(&settings);
        while files.next().await.is_some() {
            let errors = errors_of(&settings);
            if errors != said {
                about_settings.not_used(errors.clone());
                said = errors;
            }
        }
    }));
    let mut changes = keymap.subscribe();
    let (keymap, messages, read) = (keymap.clone(), messages.clone(), first_read.clone());
    runtime.spawn(Box::pin(async move {
        let _ = read.recv().await;
        let mut said = keymap.keymap().problems().to_vec();
        while changes.next().await.is_some() {
            let problems = keymap.keymap().problems().to_vec();
            if problems != said {
                messages.not_used(problems.clone());
                said = problems;
            }
        }
    }));
}

/// Reads the files of the person for the first time and says what is wrong with them. The channel is closed when both
/// are read.
fn read_configuration(
    settings: &SettingsStore,
    keymap: &KeymapStore,
    messages: &Messages,
    runtime: &dyn Runtime,
) -> Receiver<()> {
    let (reading_settings, read) = async_channel::bounded(1);
    let reading_keymap = reading_settings.clone();

    let reading = settings.reload();
    let (settings, about_settings) = (settings.clone(), messages.clone());
    runtime.spawn(Box::pin(async move {
        let mut errors: Vec<ApiError> = reading.await.err().into_iter().collect();
        errors.extend(errors_of(&settings));
        about_settings.not_used(errors);
        drop(reading_settings);
    }));

    let reading = keymap.reload();
    let (keymap, about_keymap) = (keymap.clone(), messages.clone());
    runtime.spawn(Box::pin(async move {
        let _ = reading.await;
        about_keymap.not_used(keymap.keymap().problems().to_vec());
        drop(reading_keymap);
    }));
    read
}

/// Looks in the background whether the project can be read and says so if it cannot.
fn check_project(
    root: PathBuf,
    messages: &Messages,
    runtime: &dyn Runtime,
) -> Receiver<Result<(), ApiError>> {
    let (result, checked) = async_channel::bounded(1);
    let messages = messages.clone();
    runtime.spawn(Box::pin(async move {
        let found = fs::read_dir(&root).map_err(|error| project_error(&root, &error));
        if let Err(error) = &found {
            messages.not_used(vec![error.clone()]);
        }
        // Nobody may be waiting.
        let _ = result.try_send(found.map(drop));
    }));
    checked
}

fn project_error(root: &Path, error: &io::Error) -> ApiError {
    let reason = error.to_string();
    let (code, message) = match error.kind() {
        io::ErrorKind::NotFound => (ErrorCode::ProjectNotFound, t!("project.not_found")),
        io::ErrorKind::NotADirectory => (
            ErrorCode::ProjectNotADirectory,
            t!("project.not_a_directory"),
        ),
        io::ErrorKind::PermissionDenied => (
            ErrorCode::ProjectAccessDenied,
            t!("project.access_denied", reason = reason),
        ),
        _ => (
            ErrorCode::ProjectUnreadable,
            t!("project.unreadable", reason = reason),
        ),
    };
    code.error(
        t!("project.place", path = root.display().to_string()),
        message,
        t!("project.expected"),
        t!("project.fix"),
    )
}

/// The services of the host that the window of Rune does not have yet: the tabs of native views of the editor (R2,
/// R3) and the window Plugins (the next stage). A plugin that calls them is told so.
struct Unavailable;

impl Unavailable {
    fn error<T>(service: &str) -> Result<T, ApiError> {
        Err(ErrorCode::NativeViewsNotOpen.error(
            format!("service {service}"),
            "the window of the project does not have it yet",
            "a window that shows it",
            "use the window of the project of the release on GPUI for it",
        ))
    }
}

impl Plugins for Unavailable {
    fn all(&self) -> Result<Vec<PluginSummary>, ApiError> {
        Self::error("plugins")
    }

    fn console(&self, _plugin: String, _count: u32) -> Result<Vec<ConsoleEntry>, ApiError> {
        Self::error("plugins")
    }

    fn changed(&self, _after: u64) -> BoxFuture<'_, Result<u64, ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn reload(&self, _plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn set_enabled(&self, _plugin: String, _enabled: bool) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn freeze(&self, _plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn unfreeze(&self, _plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn show_folder(&self, _plugin: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn start_recording(&self, _plugin: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn stop_recording(&self, _plugin: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }

    fn agent_session(
        &self,
        _agent: String,
        _program: String,
        _arguments: Vec<String>,
    ) -> BoxFuture<'_, Result<ProcessCommand, ApiError>> {
        Box::pin(async { Self::error("plugins") })
    }
}
