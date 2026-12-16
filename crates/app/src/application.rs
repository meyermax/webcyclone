//! Application startup and shutdown. The order of the startup and what owns what:
//! `docs/decisions/0013`.

use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use async_channel::Receiver;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, QuitMode, Result, application};
use rust_i18n::t;
use webcyclone_core::{
    Calls, CoreServices, Curl, ErrorCode, Fetch, KeymapStore, LeavingMarks, LocalProject,
    NetworkDownloads, NoCaller, OwnServices, Paths, ProjectPaths, ProjectTrust, ProjectWatcher,
    Registry, Runtime, SecretService, SettingsFiles, SettingsSeverity, SettingsStore,
    StorageService, SystemProcesses, SystemService, TerminalService, TrustLevel, VcsWatcher,
    WATCH_INTERVAL, WatchingVcs,
    api::{Host, downloads::Downloads, errors::ApiError, terminals::Terminals},
    current_platform,
    documents::DocumentService,
};
use webcyclone_editor::EditorTabs;
use webcyclone_plugin_host::{
    Limits as PluginLimits,
    lifecycle::{LoadDecision, ProjectParts, ProjectPlugins},
};
use webcyclone_ui::{
    GpuiRuntime, MainWindow, MainWindowServices, Messages, SearchServices,
    commands::{self, CommandRunner},
    double_tap, follow_theme_in,
    icons::UiAssets,
    main_window_in,
    navigation::{self, NavigationParts},
    open_main_window,
    settings_window::{self, OpenFile, SettingsWindowServices},
};

use crate::{
    benchmark::{Measurement, Scenario, benchmark},
    builtin::{RegisteredViews, register_builtin_plugins, register_builtin_views},
    control,
    downloads::OneAtATime,
    open, plugin,
    projects::{self, WindowFor},
    runtime::ProjectRuntime,
    session::{self, Named, Restored},
    startup_report::{Milestone, report_startup},
    switcher,
    trust::Trust,
};

/// What the application is started with.
pub struct Startup {
    /// The directory of the project; a relative one is relative to the current directory.
    pub project: PathBuf,
    /// Where the files of the user are. Without them the application works with default values.
    pub paths: Result<Paths, ApiError>,
    /// Registers the plugins that are not a part of the core; returns the errors of the ones that could
    /// not be registered.
    pub register_plugins: fn(&Registry, &Host) -> Vec<ApiError>,
    /// Registers the built-in plugins that draw views of their own and returns the views for the window of
    /// the project (docs/decisions/0052).
    pub register_plugins_with_views: fn(&Registry, &Host) -> RegisteredViews,
    /// How the service `downloads` gets files: `curl` of the system, something else in tests.
    pub fetch: Arc<dyn Fetch>,
    /// Whether the system tells the application about the changes of the files of the project. Without
    /// it only [`ProjectWatcher::saw`] does: for tests on the executor of GPUI, whose order of tasks a
    /// thread of the system would break.
    pub watch_the_disk: bool,
    /// Opens a file of the user, such as the keymap file, for editing.
    pub open_file: OpenFile,
    /// Where the plugins keep their secrets (PL-14): the keychain of the system, a store in memory in the
    /// tests. A build for the tests never reaches the keychain of the user (docs/decisions/0073).
    pub secrets: SecretService,
    /// How the third-party plugins start (docs/decisions/0076).
    pub plugins: PluginStartup,
}

/// How the third-party plugins of the process start (docs/decisions/0076); the first project of the process
/// decides for all.
#[derive(Clone, Default)]
pub struct PluginStartup {
    /// `--safe-mode` (PL-19): no third-party plugin is looked for or run.
    pub safe_mode: bool,
    /// Whether a plugin may be loaded, and with what it was granted; `None`: what a person answers in the window,
    /// kept in the data directory (docs/decisions/0078). Tests whose subject is not the permissions give what is
    /// asked.
    pub decision: Option<Arc<dyn LoadDecision>>,
    /// Where wasmtime keeps the engine and the converter it compiled; `None`: in the data of the user
    /// (`Paths::plugin_cache`).
    pub cache: Option<PathBuf>,
    /// The limits of the code of the plugins.
    pub limits: PluginLimits,
    /// Shows the folder of a plugin instead of the file manager of the system: the tests see what Show Plugin
    /// Folder would show (docs/decisions/0081).
    pub reveal: Option<crate::plugins_service::RevealFolder>,
    /// Where the programs of third-party plugins are looked for and the `PATH` they get; `None`: the shell of the
    /// user, read once a process (docs/decisions/0090). Tests give a shell with a home of their own.
    pub user_path: Option<webcyclone_core::UserPath>,
    /// What the folder of a session of an agent runs (AG-18, docs/decisions/0112): this binary and its configuration
    /// directory, unless a test gives others.
    pub agent: crate::agent_session::AgentStartup,
}

impl Startup {
    /// With the files of the user who runs the application and with the plugins of this build.
    pub fn new(project: PathBuf) -> Self {
        Self {
            // The programs of the project never download nor open files (SEC-2).
            fetch: Arc::new(Curl::new(Some(project.clone()))),
            // The editor opens only the files of the project so far (docs/decisions/0026).
            open_file: open_file_with_the_system(project.clone()),
            project,
            paths: Paths::of_user(),
            register_plugins: register_builtin_plugins,
            register_plugins_with_views: register_builtin_views,
            watch_the_disk: true,
            plugins: PluginStartup::default(),
            secrets: SecretService::of_the_system(),
        }
    }

    /// A project of another directory with the same files of the user, plugins, network and system: how a
    /// process started by [`start`] in the tests and the examples opens more projects. The product starts
    /// each one with [`Startup::new`], whose network and system never run a program of that project.
    pub fn like(&self, project: PathBuf) -> Self {
        Self {
            project,
            paths: self.paths.clone(),
            register_plugins: self.register_plugins,
            register_plugins_with_views: self.register_plugins_with_views,
            fetch: self.fetch.clone(),
            watch_the_disk: self.watch_the_disk,
            open_file: self.open_file.clone(),
            plugins: self.plugins.clone(),
            secrets: self.secrets.clone(),
        }
    }
}

/// Opens a file of the user with the application the system has for it, on a thread that may wait. Not
/// `App::open_with_system`: GPUI runs `open` by its name there, and the system looks for it in the `PATH`
/// of the application, also in its relative and empty directories, which may be the project (SEC-2, step
/// 13 of stage 2). The program is the one of the system (`find_system_program`). On Windows GPUI asks
/// the shell, which runs no program by name.
fn open_file_with_the_system(project: PathBuf) -> OpenFile {
    Rc::new(move |path, _, cx| {
        if cfg!(windows) {
            return cx.open_with_system(path);
        }
        let (path, project) = (path.to_owned(), project.clone());
        cx.background_spawn(async move {
            // As GPUI does: what the system says goes nowhere, the user sees that nothing opened.
            let _ = webcyclone_core::open_with_the_system(&path, Some(&project));
        })
        .detach();
    })
}

/// One project in its window: handles of its parts (UI-8). Everything a project works with is its own: the
/// registry with the plugins of the core and the built-in ones, the services, the watcher of the disk, the
/// trust, the documents, the programs, the window and its tabs. A process has a set of them
/// ([`projects`](crate::projects)), each found by its window; they share only the files of the user and the
/// directory of downloads (docs/decisions/0038).
///
/// The process keeps the parts for as long as the project is open, so dropping this changes nothing; [`run`]
/// drops it at once. A part that has to live while the project does must not be owned only by a value that
/// [`start`] returns: the tests of `crates/app/tests/lsp/launched.rs` drop it as [`run`] does
/// (docs/decisions/0024, "Кто что держит").
#[derive(Clone)]
pub struct Application {
    pub window: AnyWindowHandle,
    pub main_window: Entity<MainWindow>,
    pub tabs: Entity<EditorTabs>,
    pub registry: Registry,
    pub settings: SettingsStore,
    pub keymap: KeymapStore,
    pub runner: CommandRunner,
    pub services: CoreServices,
    pub trust: ProjectTrust,
    /// The programs that plugins run; ended when the project is closed and when the application quits.
    pub processes: SystemProcesses,
    /// The service `terminals` of the plugins: a program in a tab of the terminal (the measures of stage 3).
    pub terminals: Arc<dyn Terminals>,
    /// The service `documents` (PL-7).
    pub documents: DocumentService,
    /// The service `downloads`: into the directory of the user, one download of a file at a time in the
    /// process.
    pub downloads: Arc<dyn Downloads>,
    /// The one watcher of the directory of the project (ED-5, PL-6).
    pub watcher: ProjectWatcher,
    /// The names of the files of the project, its root among them.
    pub paths: Arc<ProjectPaths>,
    /// Closed when the files of the user are read for the first time, also if there was something wrong
    /// with them. Nothing is sent.
    pub configuration_read: Receiver<()>,
    /// Whether there is a project to show, once that is known. Sent one time.
    pub project_checked: Receiver<Result<(), ApiError>>,
    /// What the user is told in the window of the project.
    pub messages: Messages,
    /// The third-party plugins of the project and their statuses (docs/decisions/0076).
    pub plugins: ProjectPlugins,
    /// The service `plugins` of the project: what its window Plugins shows, and what the control API reads
    /// (docs/decisions/0081, 0096).
    pub(crate) plugins_service: crate::plugins_service::PluginsService,
    /// The services that act for one plugin (docs/decisions/0073): the registry gives them to the plugins and
    /// keeps them weakly, the project holds them.
    pub own: Arc<OwnServices>,
    /// The toolchain of Rust of the process, which the builds of ports need (docs/decisions/0127).
    pub rust_toolchain: webcyclone_core::rust_toolchain::RustToolchain,
}

/// What the application says on its standard output.
#[derive(Default)]
pub struct Reports {
    /// How far the startup is.
    pub startup: bool,
    /// Measures it and says what it found; says how far the startup is too.
    pub benchmark: Option<Scenario>,
}

/// Runs the application until it quits: with the project of the directory, or without a project (UI-8).
/// What the system sends meanwhile — `open -a`, a directory dropped on the icon in the Dock — opens too.
/// `safe_mode`: without third-party plugins (PL-19).
pub fn run(project: Option<PathBuf>, reports: Reports, safe_mode: bool) {
    // The socket of the control API adds connections to the 256 files an application from Finder may open.
    crate::control::raise_descriptor_limit();
    let application = gpui_application();
    // The system tells the application on its own thread of events: the directories wait for GPUI here.
    let (sent, from_the_system) = async_channel::unbounded::<Vec<String>>();
    application.on_open_urls(move |urls| {
        let _ = sent.try_send(urls);
    });
    // A click on the icon in the Dock while no window is shown.
    application.on_reopen(crate::reopen);
    application.run(move |cx| {
        // The directories that started the application come before it finishes launching.
        let at_start = std::iter::from_fn(|| from_the_system.try_recv().ok());
        let at_start: Vec<String> = at_start.flatten().collect();
        let paths = Paths::of_user();
        // The repository of the configuration (docs/decisions/0094): one that is there is opened for the person; the
        // server of the control API makes it when it starts, unless `--safe-mode`.
        if let Ok(paths) = &paths {
            crate::agent_changes::start(paths, false, cx);
        }
        // What an older build kept with the settings moves to the directory of the data before anything reads
        // it there (docs/decisions/0073): on a thread that may wait for the disk, before the first window.
        let moving_paths = paths.clone();
        let moving = cx.background_spawn(async move {
            moving_paths
                .map(|paths| paths.move_old_data())
                .unwrap_or_default()
        });
        // The control API, at the same time (docs/decisions/0093): a failure is told with what else the start says.
        let control = paths.as_ref().ok().map(|paths| {
            let settings = Some(paths.settings());
            let mut startup =
                control::ControlStartup::new(paths.data_dir().to_owned(), settings, safe_mode);
            startup.configuration = Some(paths.clone());
            control::start(startup, cx)
        });
        cx.spawn(async move |cx| {
            let not_moved = moving.await;
            if let Some(control) = control {
                control.await;
            }
            cx.update(|cx| {
                session::tell_later(not_moved, cx);
                let launching = Launching {
                    project,
                    from_the_system: at_start,
                    opening: Rc::new(move |project| {
                        let mut startup = Startup::new(project);
                        startup.plugins.safe_mode = safe_mode;
                        startup
                    }),
                    paths,
                };
                launch_any(launching, reports, App::quit, cx);
            });
            while let Ok(urls) = from_the_system.recv().await {
                cx.update(|cx| crate::open_from_system(urls, cx));
            }
        })
        .detach();
    });
}

/// What the application starts with (UI-8).
pub struct Launching {
    /// The directory of the command line.
    pub project: Option<PathBuf>,
    /// What the system sent before the application finished launching: URLs of files.
    pub from_the_system: Vec<String>,
    /// How a project starts: [`Startup::new`] in the product.
    pub opening: Rc<dyn Fn(PathBuf) -> Startup>,
    /// The files of the user.
    pub paths: Result<Paths, ApiError>,
}

/// What [`run`] does when GPUI has started (UI-8, REL-3): the projects of the last run in their order, and in
/// front of them the directories that were named — the one of the command line and the ones the system sent;
/// when nothing opens, the window without a project. The disk is read in the background (AR-4), so the
/// windows open a moment later. Ends the process when the project in front cannot start, as [`launch`]
/// does.
pub fn launch_any(
    launching: Launching,
    reports: Reports,
    quit: impl Fn(&App) + 'static,
    cx: &mut App,
) {
    let Launching {
        project,
        from_the_system,
        opening,
        paths,
    } = launching;
    projects::start_process(Rc::new(quit), opening, paths.ok(), cx);
    // The menu runs the commands of the process also when no window is there.
    crate::welcome::prepare(cx);
    let mut named = Named {
        command_line: project,
        ..Named::default()
    };
    for url in from_the_system {
        match open::file_path(&url) {
            Some(path) => named.from_the_system.push(path),
            None => named.refused.push(open::not_a_file_url(&url)),
        }
    }
    // A run that measures itself does not depend on the one before it.
    let restoring = session::restore(named, reports.benchmark.is_none(), cx);
    cx.spawn(async move |cx| {
        let restored = restoring.await;
        let waits = matches!(restored, Restored::Waits);
        cx.update(|cx| {
            match restored {
                Restored::Opened(opened) => {
                    let app = opened.unwrap_or_else(|error| {
                        let reason = t!("application.start_failed", reason = format!("{error:#}"));
                        eprintln!("{}", t!("cli.error", reason = reason));
                        std::process::exit(1);
                    });
                    match reports.benchmark {
                        Some(scenario) => {
                            benchmark(&app, scenario, Milestone::print, Measurement::print, cx);
                        }
                        None if reports.startup => report_startup(&app, Milestone::print, cx),
                        None => {}
                    }
                }
                // Nothing of the last run and no directory: the window without a project.
                Restored::Nothing => {
                    crate::open_without_project(cx);
                }
                // The projects of the last run wait: none could be looked at in time (AR-4).
                Restored::Waits => {}
            }
            // Without a project put together the projects of the start wait: what is to be said is said in the
            // first one that is put together, not in a window without a project that would go at once
            // (docs/decisions/0044).
            if !waits {
                session::tell_untold(cx);
            }
            cx.activate(true);
        });
    })
    .detach();
}

/// GPUI as the product runs it.
pub fn gpui_application() -> gpui_kit::Application {
    // `SIGTERM` quits as the system does: the recordings of plugins are kept (docs/decisions/0101).
    crate::terminate::listen();
    application()
        // Our icons, the ones of Lucide we use, and the ones of gpui-kit (UI-5).
        .with_assets(UiAssets)
        // The rule "closing the last window quits" lives in `projects::start_process`: on Windows and Linux;
        // macOS keeps the application without windows (docs/decisions/0043).
        .with_quit_mode(QuitMode::Explicit)
}

/// Starts the application as [`run`] does, with the directory of `startup` named: the projects of the last
/// run open too (REL-3). The other projects start as `startup` does, with their own directories. For the
/// tests and the examples, which give the plugins, the network and the files of the user.
///
/// `quit`: see [`start`].
pub fn launch(startup: Startup, reports: Reports, quit: impl Fn(&App) + 'static, cx: &mut App) {
    let first = startup.like(PathBuf::new());
    let launching = Launching {
        project: Some(startup.project.clone()),
        from_the_system: Vec::new(),
        paths: startup.paths.clone(),
        opening: Rc::new(move |project| first.like(project)),
    };
    launch_any(launching, reports, quit, cx);
}

/// Starts the application in this GPUI application, if it is not started yet, and opens the project in a
/// window of its own. Does not touch the disk: the files of the user are read in the background, the window
/// does not wait for them (AR-4).
///
/// The error means that there is nothing to work with: no project or no window. Everything else is
/// shown in the window, the application works without it.
///
/// `quit` is called by the command `app.quit` and when the last window closes: [`run`] passes
/// [`App::quit`], tests observe the call, because the test platform ignores `App::quit`. The first start in
/// a process says it; another project of the process opens with [`open_project`](crate::open_project).
pub fn start(startup: Startup, quit: impl Fn(&App) + 'static, cx: &mut App) -> Result<Application> {
    let first = startup.like(PathBuf::new());
    let opening = Rc::new(move |project| first.like(project));
    projects::start_process(Rc::new(quit), opening, startup.paths.clone().ok(), cx);
    let window = WindowFor::New {
        place: None,
        remember: true,
    };
    open_now(startup, window, cx)
}

/// Starts the application in this GPUI application without a project: the window without a project opens
/// (UI-8). `opening` starts the projects the user opens then, `paths` are the files of the user. For the
/// tests, as [`start`]; the product does it in [`run`].
pub fn start_without_project(
    paths: Result<Paths, ApiError>,
    opening: impl Fn(PathBuf) -> Startup + 'static,
    quit: impl Fn(&App) + 'static,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    projects::start_process(Rc::new(quit), Rc::new(opening), paths.ok(), cx);
    crate::open_without_project(cx)
}

/// Puts one project together and opens its window, or shows it in the window where it waited (REL-3); the
/// process is started. The project is one of the set of the process from now on.
pub(crate) fn open_now(startup: Startup, window: WindowFor, cx: &mut App) -> Result<Application> {
    let Startup {
        project,
        paths,
        register_plugins,
        register_plugins_with_views,
        fetch,
        watch_the_disk,
        open_file,
        plugins,
        secrets,
    } = startup;
    let process = projects::process(cx);

    let registry = Registry::new();
    let project_runtime = ProjectRuntime::new(GpuiRuntime::new(cx.background_executor().clone()));
    let runtime: Arc<dyn Runtime> = Arc::new(project_runtime.clone());
    let calls = Calls::new(registry.clone(), runtime.clone());
    let trust = ProjectTrust::new(calls.clone());
    let project = LocalProject::new(&project, runtime.clone())?.with_trust(trust.clone());
    let project = Arc::new(project);
    let root = project.resolve("")?;
    // What the plugins of the project do is an operation of this project; the windows of other projects do not show
    // it (UI-10). Before the plugins are registered.
    let operations = process.operations.of_project(&root);
    registry.set_operations(operations.clone());
    let services = CoreServices::new(&calls, &runtime, project.paths().clone());
    // Off the screen until its window says otherwise (docs/decisions/0119).
    services
        .background
        .connect_turns(process.turns.of_project(false));
    let project_paths = project.paths().clone();
    let paths_of_project = project.paths().clone();
    runtime.spawn(Box::pin(async move { paths_of_project.find_real_root() }));

    let mut problems = Vec::new();
    let paths = paths.map_err(|error| problems.push(error)).ok();
    let files = SettingsFiles {
        user: paths.as_ref().map(Paths::settings),
        project: Some(Paths::project_settings(&root)),
    };
    let settings = SettingsStore::new(calls.clone(), runtime.clone(), files);
    let (messages, message_requests) = webcyclone_ui::messages();
    let runner = CommandRunner::new(calls.clone(), runtime.clone(), messages.clone());
    let (tool_windows, tool_window_requests) = webcyclone_ui::tool_windows(registry.clone());
    let (native_views, native_view_requests) =
        webcyclone_ui::native_views::native_views(registry.clone());
    // The lists of choices and the prompts of the plugins (step 7 of stage 3, docs/decisions/0057).
    let (pick_lists, pick_requests) = webcyclone_core::pick_lists(registry.clone());

    // Programs, downloads and the trust of the project (step 6 of stage 2, docs/decisions/0025).
    let paths_of_project = project.paths().clone();
    let user_path = plugins.user_path.clone();
    let user_path = user_path.unwrap_or_else(webcyclone_core::UserPath::of_the_user);
    let processes = SystemProcesses::new(
        registry.clone(),
        paths_of_project.clone(),
        trust.clone(),
        &*runtime,
    )
    .with_user_path(user_path.clone());
    // The toolchain of Rust of the process downloads with the fetcher of its first project (docs/decisions/0127).
    let rust_toolchain = projects::rust_toolchain(&fetch, cx);
    let downloads = paths.as_ref().map(Paths::downloads);
    let downloads: Arc<dyn Downloads> = Arc::new(OneAtATime {
        downloads: NetworkDownloads::new(registry.clone(), downloads, fetch),
        running: process.downloads.clone(),
    });
    let trust_of_project = Trust {
        trust: trust.clone(),
        paths: paths_of_project,
        trusted: projects::trusted_projects(paths.as_ref(), cx),
        writing: process.trusted_projects.clone(),
        messages: messages.clone(),
        runtime: runtime.clone(),
    };
    trust_of_project.remember();

    let (ui, main_thread) = webcyclone_ui::plugin(registry.clone(), settings.clone());
    let mut editor = webcyclone_editor::plugin(
        project.clone(),
        calls.clone(),
        runtime.clone(),
        settings.clone(),
        messages.clone(),
    );
    // GIT-1, GIT-6: the marks of the changes and the annotations (docs/decisions/0054).
    webcyclone_editor::connect_vcs(&mut editor, services.vcs.clone());
    // PL-8: what plugins mark in the text (docs/decisions/0075).
    webcyclone_editor::connect_decorations(&mut editor, services.decorations.clone());
    // AG-4: a file of the configuration the editor saved, or the settings a person changed, is the person's
    // (docs/decisions/0094).
    webcyclone_editor::connect_saves(&mut editor, crate::agent_changes::saves(cx));
    settings.hear_user_writes(crate::agent_changes::saves(cx));
    // PL-11: the grammars of the languages of plugins run in the host of plugins of the process, the files are in
    // the folders of the plugins of this project, known once its plugins start below (docs/decisions/0080).
    let of_process = projects::plugins(&plugins, paths.as_ref(), watch_the_disk, cx);
    let folders = crate::language_servers::LateFolders::default();
    let telling = messages.clone();
    let grammars = crate::grammars::PluginGrammars::new(
        of_process.grammars().clone(),
        registry.clone(),
        folders.folder_of(),
        Arc::new(move |error| telling.not_used(vec![error])),
    );
    webcyclone_editor::connect_grammars(&mut editor, Arc::new(grammars));
    // NAV-3, NAV-5: Find Usages and Problems of the editor (docs/decisions/0033).
    let diagnostics = services.diagnostics.clone();
    webcyclone_editor::connect_language(
        &mut editor,
        diagnostics,
        tool_windows.clone(),
        runtime.clone(),
    );
    // Open in Find Window of Find in Files shows the lines in the window Find of the editor (UI-21).
    let find_window = webcyclone_editor::find_window_of(&editor);
    let documents = editor.documents.clone();
    // Recent Files, Back and Forward, File Structure and the window Structure (docs/decisions/0032).
    let parts = NavigationParts {
        calls: calls.clone(),
        commands: Arc::new(runner.clone()),
        tool_windows: tool_windows.clone(),
    };
    let (navigation, navigation_requests, structure) = navigation::plugin(parts, cx);
    let (app, quit_requests) = plugin::plugin(plugin::Scope::Project);
    for plugin in [ui, editor.plugin, app] {
        problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    }
    // The directories of git for the provider of version control (step 3 of stage 3, docs/decisions/0053).
    let vcs_watcher = match watch_the_disk {
        true => VcsWatcher::start(project_paths.clone(), calls.clone(), runtime.clone()),
        false => VcsWatcher::without_system(project_paths.clone(), calls.clone(), runtime.clone()),
    };
    // The terminal for other plugins: the core checks the trust and calls the provider (step 9).
    let terminals = TerminalService::new(
        calls.clone(),
        trust.clone(),
        project_paths.clone(),
        &*runtime,
    )
    .with_user_path(user_path);
    // The services that act for one plugin: each one gets them made for its id from the registry, before it
    // is created (docs/decisions/0073).
    let own = Arc::new(OwnServices {
        storage: StorageService::new(process.data.clone(), project_paths.clone()),
        secrets,
        leaving: LeavingMarks::new(registry.clone()),
        terminals: terminals.clone(),
        search: services.search.clone(),
        runtime: runtime.clone(),
    });
    registry.set_own_services(&own);
    // The clipboard of the system, read and written by the main thread (docs/decisions/0073).
    let (clipboard, clipboard_requests) = webcyclone_core::clipboard();
    webcyclone_ui::serve_clipboard(clipboard_requests, cx);
    // The plugins of the project as the window Plugins shows them, and the folders it shows (docs/decisions/0081).
    let owners = crate::language_servers::Owners::default();
    let (reveal, reveal_requests) = async_channel::unbounded();
    crate::plugins_service::serve_reveal(reveal_requests, plugins.reveal.clone(), cx);
    // Reveal in Finder of the window Project too (UI-23).
    if let Some(instead) = plugins.reveal.clone() {
        webcyclone_ui::reveal_instead(instead, cx);
    }
    let agents = crate::agent_session::AgentSessions {
        startup: plugins.agent.clone(),
        data_dir: paths.as_ref().map(|paths| paths.data_dir().to_owned()),
        project: root.clone(),
        safe_mode: plugins.safe_mode,
    };
    let plugins_service = crate::plugins_service::PluginsService::new(
        &registry,
        &settings,
        runtime.clone(),
        owners.clone(),
        reveal,
        agents,
    );
    plugins_service.tell_saves(crate::agent_changes::saves(cx));
    let host = Host {
        commands: Arc::new(runner.clone()),
        settings: Arc::new(settings.clone()),
        tool_windows,
        project,
        diagnostics: Arc::new(services.diagnostics.clone()),
        search: Arc::new(services.search.clone()),
        status_bar: Arc::new(services.status_items.clone()),
        notifications: Arc::new(services.notifications.clone()),
        background: Arc::new(services.background.clone()),
        documents: Arc::new(documents.clone()),
        processes: Arc::new(processes.clone()),
        downloads: downloads.clone(),
        system: Arc::new(SystemService::new(project_paths.clone())),
        // The core sides of these come with the steps of stage 3 that need them (docs/decisions/0051,
        // `crates/plugin_api/GUIDE.md`): each replaces one line.
        native_views,
        // The directories of git (step 3), the statuses and the bases (step 4): docs/decisions/0053, 0054.
        vcs: Arc::new(WatchingVcs {
            watcher: vcs_watcher,
            rest: Arc::new(services.vcs.clone()),
        }),
        pick_lists: Arc::new(pick_lists.clone()),
        dialogs: Arc::new(pick_lists),
        terminals: Arc::new(terminals),
        // The services of stage 4 (docs/decisions/0070, 0073, 0075). The store, the secrets and the mark belong to
        // one plugin: `registry.host_of` puts in the ones made for it, this host is of no plugin. The decorations
        // are the store of the core (step 8).
        storage: Arc::new(NoCaller),
        clipboard: Arc::new(clipboard),
        secrets: Arc::new(NoCaller),
        leaving: Arc::new(NoCaller),
        decorations: Arc::new(services.decorations.clone()),
        // The window Plugins (docs/decisions/0081): the third-party plugins come once the host of the project starts.
        plugins: Arc::new(plugins_service.clone()),
    };
    // Search Everywhere and Find in Files ask the sources and show the texts (docs/decisions/0028).
    let search = SearchServices {
        search: services.search.clone(),
        documents: host.documents.clone(),
        find_window,
    };
    // PL-11: a client of the plugin `lsp` for every language server that a plugin describes (docs/decisions/0077).
    let report = messages.clone();
    let problems_of_servers = Arc::new(move |error| report.not_used(vec![error]));
    // The folder of a plugin is the host's, which starts below (docs/decisions/0080); a frozen plugin runs no
    // program of its folder (docs/decisions/0084).
    let program_folders = crate::language_servers::LateFolders::default();
    let folder_of = program_folders.folder_of();
    crate::language_servers::follow(
        &registry,
        &host,
        folder_of,
        problems_of_servers,
        owners,
        &*runtime,
    );
    problems.extend(register_plugins(&registry, &host));
    let with_views = register_plugins_with_views(&registry, &host);
    problems.extend(with_views.errors);
    // After the built-in plugins: the first window of a side decides whether the side is open at the start,
    // and Structure is not; the project tree on the same side is.
    problems.extend(registry.register(navigation, TrustLevel::BuiltIn).err());
    problems.extend(runner.catalog().problems());

    let keymap_file = paths.as_ref().map(Paths::keymap);
    let keymap = KeymapStore::new(
        registry.clone(),
        runtime.clone(),
        current_platform(),
        keymap_file,
    );
    // Before the window: its first frame has the theme (UI-5). One theme for the application.
    let set_appearance = |appearance, cx: &App| cx.set_window_appearance(Some(appearance));
    let theme = follow_theme_in(registry.clone(), settings.clone(), set_appearance, cx);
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
    // The third-party plugins (docs/decisions/0076): found in the background, registered as data of their
    // manifests; their code runs after the first frame, when something needs it.
    let telling = messages.clone();
    let withdrawing = messages.clone();
    let third_party = ProjectPlugins::start(
        &of_process,
        ProjectParts {
            calls: calls.clone(),
            services: host.clone(),
            runtime: runtime.clone(),
            root: root.clone(),
            trust: trust.clone(),
            changes: Some(watcher.subscribe()),
            decision: plugins
                .decision
                .clone()
                .unwrap_or_else(|| Arc::new(of_process.answers().clone())),
            tell: Arc::new(move |errors| telling.not_used(errors)),
            withdraw: Arc::new(move |errors| withdrawing.withdraw(errors)),
        },
    );
    folders.set(third_party.folders());
    program_folders.set(third_party.program_folders());

    plugins_service.connect(&third_party);

    // A third-party plugin that asks for permissions: a notification, then a question of the window (PL-15).
    let plugin_permissions = crate::permissions::PluginPermissions {
        plugins: third_party.clone(),
        answers: of_process.answers().clone(),
        messages: messages.clone(),
        runtime: runtime.clone(),
        notifications: services.notifications.clone(),
    };
    plugin_permissions.follow();
    // Something needs the compiler of Rust that the person has not allowed: a notification, then the question of the
    // window (AG-13, docs/decisions/0127).
    let rust_compiler = crate::rust_compiler::RustCompiler {
        toolchain: rust_toolchain.clone(),
        messages: messages.clone(),
        runtime: runtime.clone(),
        notifications: services.notifications.clone(),
    };
    rust_compiler.follow();
    // While a plugin of the project is recorded, the person sees it (AG-9, docs/decisions/0095).
    crate::recordings::PluginRecordings {
        plugins: third_party.clone(),
        messages: messages.clone(),
        runtime: runtime.clone(),
        notifications: services.notifications.clone(),
        root: root.clone(),
    }
    .follow();
    // A version in Rust that fell back: the person hears of it once (AG-16, docs/decisions/0133).
    crate::port::follow_fall_backs(
        third_party.clone(),
        services.notifications.clone(),
        messages.clone(),
        &runtime,
    );

    let window_services = MainWindowServices {
        registry: registry.clone(),
        calls: calls.clone(),
        tool_windows: tool_window_requests,
        runner: runner.clone(),
        keymap: keymap.clone(),
        main_thread,
        messages: message_requests,
        status_items: services.status_items.clone(),
        notifications: services.notifications.clone(),
        operations,
    };
    let remember = matches!(window, WindowFor::New { remember: true, .. });
    let opened = match window {
        WindowFor::New { place, .. } => {
            // Namesakes are told apart, the projects that wait among them.
            let open_roots = projects::roots_in_open_order(cx).into_iter();
            let mut roots: Vec<PathBuf> = open_roots.map(|(_, root)| root).collect();
            roots.push(root.clone());
            let title = crate::tabs::titles(&roots).pop().unwrap_or_default();
            let options = projects::window_options(&title, cx);
            let options = session::placed(options, place.as_ref(), cx);
            open_main_window(root.clone(), window_services, options, cx)
        }
        WindowFor::Waiting(window) => {
            main_window_in(window, root.clone(), window_services, cx).map(|view| (window, view))
        }
    };
    let (window, main_window) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            theme.stop(cx);
            third_party.close();
            project_runtime.close();
            return Err(error.context(t!("application.no_window").into_owned()));
        }
    };
    let here = window.window_id();
    theme.in_window(here, cx);
    // Nothing of a third-party plugin runs on the way to the first frame (PL-3).
    let first_frame = third_party.clone();
    let _ = window.update(cx, |_, window, _| {
        window.on_next_frame(move |_, _| first_frame.first_frame());
    });
    // A window the screen does not draw gets no first frame: its plugins run a second after (docs/decisions/0104).
    crate::unseen::follow(window, &third_party, cx);
    // Its language servers start when it is on the screen, one at a time in the process (docs/decisions/0119).
    if let Some(turns) = services.background.turns() {
        crate::on_screen::follow(&main_window, window, turns, cx);
    }
    // The colors of the statuses of version control in the trees (GIT-1).
    webcyclone_ui::show_file_statuses(window, services.vcs.clone(), cx);
    // One message for the window when the system refuses the process to write (docs/decisions/0047).
    let _ = window.update(cx, |_, window, cx| {
        webcyclone_ui::follow_write_refusal(window, cx);
    });
    main_window.update(cx, |main_window, _| main_window.connect_search(search));
    // The button of the project in the title bar (UI-9).
    window.update(cx, |_, window, cx| {
        let button = switcher::button(&root, window, cx);
        main_window.update(cx, |main_window, cx| {
            main_window.set_title_content(switcher::title_content(&button), cx);
        });
    })?;
    // The keys, the commands, the settings window and the trust of this window are the ones of this project.
    commands::connect_window(here, runner.clone(), keymap.clone(), cx);
    // The views that the built-in plugins draw themselves live and go with the window (docs/decisions/0052).
    window.update(cx, |_, window, cx| {
        let (views, requests) = (with_views.views, native_view_requests);
        let messages = messages.clone();
        webcyclone_ui::native_views::connect(&main_window, views, requests, messages, window, cx);
    })?;
    window.update(cx, |_, window, cx| {
        let services = webcyclone_ui::pick_lists::PickServices {
            registry: registry.clone(),
            calls: calls.clone(),
            commands: runner.clone(),
        };
        webcyclone_ui::pick_lists::connect(&main_window, pick_requests, services, window, cx);
    })?;
    double_tap::init_in(here, settings.clone(), cx);
    navigation::follow_in(here, structure, cx);
    let settings_window = SettingsWindowServices {
        registry: registry.clone(),
        settings: settings.clone(),
        keymap: keymap.clone(),
        runner: runner.clone(),
        messages: messages.clone(),
        open_file,
    };
    settings_window::init(here, settings_window, cx);
    trust_of_project.add_command(here, cx);
    plugin_permissions.add_commands(here, cx);
    rust_compiler.add_command(here, cx);
    crate::agent_changes::add_commands(here, cx);
    crate::plugin_tests::add_commands(here, cx);
    crate::port::add_commands(here, cx);
    crate::port::add_activate_command(here, cx);
    let tabs = window.update(cx, |_, window, cx| {
        commands::serve(quit_requests, window, cx);
        commands::serve(navigation_requests, window, cx);
        EditorTabs::serve(editor.window, Some(&watcher), &main_window, window, cx)
    })?;
    window.update(cx, |_, window, cx| {
        // The close button: the window stays until the documents let it go.
        window.on_window_should_close(cx, move |window, cx| {
            projects::close_button(window, cx);
            false
        });
    })?;

    messages.not_used(problems);
    let about_watching = messages.clone();
    runtime.spawn(Box::pin(async move {
        if let Ok(Err(error)) = watching.recv().await {
            about_watching.not_used(vec![error]);
        }
    }));
    let project_checked = check_project(root, &messages, runtime.as_ref());
    let configuration_read = read_configuration(&settings, &keymap, &messages, runtime.as_ref());
    let read = &configuration_read;
    follow_files_of_user(&settings, &keymap, &messages, read, runtime.as_ref());
    settings.watch(WATCH_INTERVAL);
    keymap.watch(WATCH_INTERVAL);
    let app = Application {
        window,
        main_window,
        tabs,
        registry,
        settings,
        keymap,
        runner,
        services,
        trust,
        processes,
        terminals: host.terminals.clone(),
        documents,
        downloads,
        watcher,
        paths: project_paths,
        configuration_read,
        project_checked,
        messages,
        plugins: third_party,
        plugins_service,
        own,
        rust_toolchain,
    };
    // The watcher has no other owner, and nothing here should depend on who else has one.
    projects::add(app.clone(), project_runtime, remember, cx);
    Ok(app)
}

/// Says what is wrong with a file of the user whenever that changes after the first reading, which has a
/// message of its own (`read_configuration`). The same errors are not said twice.
fn follow_files_of_user(
    settings: &SettingsStore,
    keymap: &KeymapStore,
    messages: &Messages,
    first_read: &Receiver<()>,
    runtime: &dyn Runtime,
) {
    let errors_of = |settings: &SettingsStore| -> Vec<ApiError> {
        let diagnostics = settings.diagnostics().into_iter();
        let wrong = diagnostics.filter(|found| found.severity == SettingsSeverity::Error);
        wrong.map(|found| found.error).collect()
    };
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

/// Reads the files of the user for the first time and says what is wrong with them. Each one on its
/// own: a disk that hangs with one does not hide what is wrong with the other. The channel is closed
/// when both are read.
fn read_configuration(
    settings: &SettingsStore,
    keymap: &KeymapStore,
    messages: &Messages,
    runtime: &dyn Runtime,
) -> Receiver<()> {
    // Closed when both tasks end.
    let (reading_settings, read) = async_channel::bounded(1);
    let reading_keymap = reading_settings.clone();

    let reading = settings.reload();
    let (settings, about_settings) = (settings.clone(), messages.clone());
    runtime.spawn(Box::pin(async move {
        let mut errors: Vec<ApiError> = reading.await.err().into_iter().collect();
        let diagnostics = settings.diagnostics().into_iter();
        // A key without a setting is only a note: its plugin may come back.
        let wrong = diagnostics.filter(|found| found.severity == SettingsSeverity::Error);
        errors.extend(wrong.map(|found| found.error));
        about_settings.not_used(errors);
        drop(reading_settings);
    }));

    let reading = keymap.reload();
    let (keymap, about_keymap) = (keymap.clone(), messages.clone());
    runtime.spawn(Box::pin(async move {
        // Its errors are among the problems of the keymap.
        let _ = reading.await;
        about_keymap.not_used(keymap.keymap().problems().to_vec());
        drop(reading_keymap);
    }));
    read
}

/// Looks in the background whether the project can be read and says so if it cannot. Plugins show the
/// project, but not every build has one that does, and the window of it may be hidden.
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
