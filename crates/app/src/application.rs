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
    Calls, CoreServices, Curl, ErrorCode, Fetch, KeymapStore, LocalProject, NetworkDownloads,
    Paths, ProjectPaths, ProjectTrust, ProjectWatcher, Registry, Runtime, SettingsFiles,
    SettingsSeverity, SettingsStore, SystemProcesses, TrustLevel, TrustedProjects, WATCH_INTERVAL,
    api::{Host, downloads::Downloads, errors::ApiError},
    current_platform,
    documents::DocumentService,
};
use webcyclone_editor::EditorTabs;
use webcyclone_ui::{
    GpuiRuntime, MainWindow, MainWindowServices, Messages, SearchServices,
    commands::{self, CommandRunner},
    double_tap, follow_theme_in,
    icons::UiAssets,
    main_window_in,
    navigation::{self, NavigationParts},
    open_main_window_with,
    settings_window::{self, OpenFile, SettingsWindowServices},
};

use crate::{
    benchmark::{Measurement, Scenario, benchmark},
    builtin::register_builtin_plugins,
    downloads::OneAtATime,
    plugin,
    projects::{self, WindowFor},
    runtime::ProjectRuntime,
    session::{self, Restored},
    startup_report::{Milestone, report_startup},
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
    /// How the service `downloads` gets files: `curl` of the system, something else in tests.
    pub fetch: Arc<dyn Fetch>,
    /// Whether the system tells the application about the changes of the files of the project. Without
    /// it only [`ProjectWatcher::saw`] does: for tests on the executor of GPUI, whose order of tasks a
    /// thread of the system would break.
    pub watch_the_disk: bool,
    /// Opens a file of the user, such as the keymap file, for editing.
    pub open_file: OpenFile,
    /// Whether the user named the directory, for [`launch`]: it opens whatever the last run left open,
    /// and in front. Without a name the projects of the last run are opened, and the directory only when
    /// none is (REL-3, docs/decisions/0041).
    pub named: bool,
    /// How [`launch`] starts another project of the same user, one that the last run left open (REL-3).
    pub another: fn(&Startup, PathBuf) -> Startup,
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
            watch_the_disk: true,
            named: true,
            another: Self::of_the_same_user,
        }
    }

    /// Another project with the files of the user, the plugins and the watch of the disk of this one;
    /// downloads and files of the user are opened as [`Startup::new`] does it for that directory (SEC-2).
    pub fn of_the_same_user(&self, project: PathBuf) -> Self {
        Self {
            paths: self.paths.clone(),
            register_plugins: self.register_plugins,
            watch_the_disk: self.watch_the_disk,
            another: self.another,
            ..Self::new(project)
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
    /// The service `documents` (PL-7).
    pub documents: DocumentService,
    /// The service `downloads`: into the directory of the user, one download of a file at a time in the
    /// process.
    pub downloads: Arc<dyn Downloads>,
    /// The one watcher of the directory of the project (ED-5, PL-6).
    pub watcher: ProjectWatcher,
    /// The names of the files of the project, its root among them.
    pub paths: Arc<ProjectPaths>,
    /// What the user is told in the window when something does not work as configured.
    pub messages: Messages,
    /// Closed when the files of the user are read for the first time, also if there was something wrong
    /// with them. Nothing is sent.
    pub configuration_read: Receiver<()>,
    /// Whether there is a project to show, once that is known. Sent one time.
    pub project_checked: Receiver<Result<(), ApiError>>,
}

/// What the application says on its standard output.
#[derive(Default)]
pub struct Reports {
    /// How far the startup is.
    pub startup: bool,
    /// Measures it and says what it found; says how far the startup is too.
    pub benchmark: Option<Scenario>,
}

/// Runs the application until it quits.
pub fn run(startup: Startup, reports: Reports) {
    gpui_application().run(move |cx| launch(startup, reports, App::quit, cx));
}

/// GPUI as the product runs it.
pub fn gpui_application() -> gpui_kit::Application {
    application()
        // Our icons, the ones of Lucide we use, and the ones of gpui-kit (UI-5).
        .with_assets(UiAssets)
        // The rule "closing the last window quits" lives in `projects::start_process`, the same on every
        // platform.
        .with_quit_mode(QuitMode::Explicit)
}

/// What [`run`] does when GPUI has started: opens what the last run left open and the named directory
/// (REL-3, `Startup::named`), reports what was asked about the project in front and keeps nothing. Ends the
/// process when the application cannot start. The disk is read in the background: the projects open a
/// moment later (AR-4).
///
/// `quit`: see [`start`].
pub fn launch(startup: Startup, reports: Reports, quit: impl Fn(&App) + 'static, cx: &mut App) {
    projects::start_process(Rc::new(quit), cx);
    // A run that measures itself does not depend on the one before it.
    let restoring = session::restore(startup, reports.benchmark.is_none(), cx);
    cx.spawn(async move |cx| {
        let opened = match restoring.await {
            Restored::Opened(opened) => *opened,
            // Nothing of the last run is open and no directory was named: the current directory, as
            // before (step 2 of stage 2a puts the window without a project here).
            Restored::Nothing(startup) => {
                let opening = cx.update(|cx| projects::open_project(startup, cx));
                opening.await.map(|opened| opened.application().clone())
            }
        };
        cx.update(|cx| {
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
            cx.activate(true);
        });
    })
    .detach();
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
    projects::start_process(Rc::new(quit), cx);
    let title = t!("application.name");
    let options = projects::window_options(&title, cx);
    open_now(startup, WindowFor::New(Box::new(options)), cx)
}

/// Puts one project together and opens its window, or shows it in the window where it waited (REL-3); the
/// process is started. The project is one of the set of the process from now on.
pub(crate) fn open_now(startup: Startup, window: WindowFor, cx: &mut App) -> Result<Application> {
    let Startup {
        project,
        paths,
        register_plugins,
        fetch,
        watch_the_disk,
        open_file,
        ..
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
    let services = CoreServices::new(&calls, &runtime, project.paths().clone());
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

    // Programs, downloads and the trust of the project (step 6 of stage 2, docs/decisions/0025).
    let paths_of_project = project.paths().clone();
    let processes = SystemProcesses::new(
        registry.clone(),
        paths_of_project.clone(),
        trust.clone(),
        &*runtime,
    );
    let downloads = paths.as_ref().map(Paths::downloads);
    let downloads: Arc<dyn Downloads> = Arc::new(OneAtATime {
        downloads: NetworkDownloads::new(registry.clone(), downloads, fetch),
        running: process.downloads.clone(),
    });
    let trust_of_project = Trust {
        trust: trust.clone(),
        paths: paths_of_project,
        trusted: TrustedProjects::new(paths.as_ref().map(Paths::trusted_projects)),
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
    // NAV-3, NAV-5: Find Usages and Problems of the editor (docs/decisions/0033).
    let diagnostics = services.diagnostics.clone();
    webcyclone_editor::connect_language(
        &mut editor,
        diagnostics,
        tool_windows.clone(),
        runtime.clone(),
    );
    let documents = editor.documents.clone();
    // Recent Files, Back and Forward, File Structure and the window Structure (docs/decisions/0032).
    let parts = NavigationParts {
        calls: calls.clone(),
        commands: Arc::new(runner.clone()),
        tool_windows: tool_windows.clone(),
    };
    let (navigation, navigation_requests, structure) = navigation::plugin(parts, cx);
    let (app, quit_requests) = plugin::plugin();
    for plugin in [ui, editor.plugin, app] {
        problems.extend(registry.register(plugin, TrustLevel::BuiltIn).err());
    }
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
    };
    // Search Everywhere and Find in Files ask the sources and show the texts (docs/decisions/0028).
    let search = SearchServices {
        search: services.search.clone(),
        documents: host.documents.clone(),
    };
    problems.extend(register_plugins(&registry, &host));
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

    let window_services = MainWindowServices {
        registry: registry.clone(),
        calls,
        tool_windows: tool_window_requests,
        runner: runner.clone(),
        keymap: keymap.clone(),
        main_thread,
        messages: message_requests,
        status_items: services.status_items.clone(),
        notifications: services.notifications.clone(),
    };
    let opened = match window {
        WindowFor::New(options) => {
            open_main_window_with(root.clone(), window_services, *options, cx)
        }
        WindowFor::Waiting(window) => {
            main_window_in(window, root.clone(), window_services, cx).map(|view| (window, view))
        }
    };
    let (window, main_window) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            theme.stop(cx);
            project_runtime.close();
            return Err(error.context(t!("application.no_window").into_owned()));
        }
    };
    let here = window.window_id();
    theme.in_window(here, cx);
    main_window.update(cx, |main_window, _| main_window.connect_search(search));
    // The keys, the commands, the settings window and the trust of this window are the ones of this project.
    commands::connect_window(here, runner.clone(), keymap.clone(), cx);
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
        documents,
        downloads,
        watcher,
        paths: project_paths,
        messages,
        configuration_read,
        project_checked,
    };
    // The watcher has no other owner, and nothing here should depend on who else has one.
    projects::add(app.clone(), project_runtime, cx);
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
    let (code, message) = match error.kind() {
        io::ErrorKind::NotFound => (
            ErrorCode::ProjectNotFound,
            "there is no such directory".to_owned(),
        ),
        io::ErrorKind::NotADirectory => (
            ErrorCode::ProjectNotADirectory,
            "it is not a directory".to_owned(),
        ),
        io::ErrorKind::PermissionDenied => (
            ErrorCode::ProjectAccessDenied,
            format!("the system does not let the application read it: {error}"),
        ),
        _ => (
            ErrorCode::ProjectUnreadable,
            format!("the system cannot read it: {error}"),
        ),
    };
    code.error(
        format!("project {}", root.display()),
        message,
        "a directory that can be read",
        "start the application with the path of a directory that you may read",
    )
}
