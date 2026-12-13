//! Several projects in one process (UI-8, docs/decisions/0038). Each one is an [`Application`]: all of its
//! parts in a window of its own. The process keeps the set and finds a project by its window; the projects
//! share the files of the user, the list of trusted projects and the directory of downloads, nothing else.
//!
//! What the steps after this one call: [`open_project`] opens another project, or answers with the one that
//! has the directory open already; [`close_project`] closes one, the others stay; [`projects`] and
//! [`project_of`] find them, [`active_project`] is the one in front. Quitting asks about the documents of
//! every project in one question. When the last project closes, the window without a project takes its
//! place ([`open_without_project`](crate::open_without_project)): the application stays (UI-8,
//! docs/decisions/0040).
//!
//! The projects of the last run that wait for the user to look at them (REL-3, docs/decisions/0041) are
//! projects of the set too: they have a window, a place in the order, a title, and the commands work with
//! them ([`project_windows`]); only their parts are not put together yet ([`build`]).

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Global, Result, Task, Window, WindowId, WindowOptions,
    component::WindowExt as _,
};
use rust_i18n::t;
use webcyclone_core::{
    DataStores, Paths, ProjectPaths, Runtime, TrustedProjects, api::errors::ApiError,
};
use webcyclone_editor::{Leaving, Quit, ask_before_leaving};
use webcyclone_plugin_host::{
    Settings,
    lifecycle::{Answers, ProcessPlugins, ProcessSettings},
    recording::{Ended, Writing},
};
use webcyclone_ui::{GpuiRuntime, alive::Alive, commands, double_tap};

use crate::{
    application::{Application, PluginStartup, Startup, open_now},
    downloads, menu, open, plugin, recent,
    runtime::ProjectRuntime,
    session::{self, WindowPlace},
    switcher, tabs, welcome,
};

/// How a project that the user opens later is started: [`Startup::new`] in the product.
pub(crate) type Opening = Rc<dyn Fn(PathBuf) -> Startup>;

/// What the projects of the process share.
#[derive(Clone)]
pub(crate) struct Process {
    /// What quitting does once the documents let it (`start`).
    pub quit: Rc<dyn Fn(&App)>,
    /// The downloads that run, for every project.
    pub downloads: downloads::Running,
    /// Held while the list of trusted projects is written.
    pub trusted_projects: Arc<Mutex<()>>,
    /// The list of trusted projects and the answers about the permissions of plugins, one of each for the process:
    /// read when it starts, then changed by what the person answers in its windows (docs/decisions/0108).
    pub trusted: TrustedProjects,
    pub answers: Answers,
    /// How the projects opened by a command, from Recent Projects and by the system start.
    pub opening: Opening,
    /// The files of the user: the window without a project and the list of recent projects.
    pub user: Option<Paths>,
    /// The host of the third-party plugins, one for the process: made by the first project (docs/decisions/0076).
    pub plugins: Rc<RefCell<Option<ProcessPlugins>>>,
    /// The data of the plugins (PL-13): one global store of a plugin for every project of the process.
    pub data: DataStores,
    /// What the application does that a person waits for, of every project and of the process (UI-10): the indicator
    /// of each window shows its project's and the process's.
    pub operations: webcyclone_core::Operations,
    /// The turns of the starts of language servers, one at a time in the process and for the projects on the screen
    /// (docs/decisions/0119).
    pub turns: webcyclone_core::Turns,
    /// The toolchain of Rust that ports of plugins are built with, one for the process (docs/decisions/0127): what the
    /// person allowed is read when the process starts; it downloads with the fetcher of the first project.
    pub rust_toolchain: webcyclone_core::rust_toolchain::RustToolchain,
    pub rust_fetch: Arc<crate::rust_compiler::LateFetch>,
}

/// The open projects, in the order they were opened.
struct Projects {
    process: Process,
    open: Vec<Open>,
    /// The application quits: the last project that closes leaves no window without a project.
    quitting: bool,
}

impl Global for Projects {}

struct Open {
    window: AnyWindowHandle,
    /// `None` while the window waits for the user to look at it (REL-3, `session`).
    built: Option<Built>,
    /// The root without symbolic links, once it is known.
    real_root: Option<PathBuf>,
    /// The device and the file of the root, once they are known (`Directory`).
    identity: Option<(u64, u64)>,
}

struct Built {
    app: Application,
    runtime: ProjectRuntime,
}

impl Open {
    fn app(&self) -> Option<&Application> {
        self.built.as_ref().map(|built| &built.app)
    }

    /// The root as the project was opened with, else the real one.
    fn root(&self) -> PathBuf {
        let given = self.app().map(|app| app.paths.root().to_owned());
        given.or_else(|| self.real_root.clone()).unwrap_or_default()
    }
}

/// The window of an open project, also of one that waits for the user to look at it (REL-3).
pub struct ProjectWindow {
    pub window: AnyWindowHandle,
    /// The real root once it is known, else the root as given.
    pub root: PathBuf,
    /// `None` while the project waits: it is put together when its window is first active, or when
    /// [`build`] asks for it.
    pub application: Option<Application>,
}

/// Where [`open_now`] puts the project.
pub(crate) enum WindowFor {
    /// A new window, where the window of the project was when it was closed, if that is known. `remember`:
    /// the user opened it, so it is the first of the recent projects (not a project the start opened again).
    New {
        place: Option<WindowPlace>,
        remember: bool,
    },
    /// The window where the project waited (REL-3): it is not opened just now.
    Waiting(AnyWindowHandle),
}

/// The third-party plugins of the process: made by the first project that opens, with its settings, the files of
/// the user and whether the system tells about the changes of the disk (docs/decisions/0076).
/// The toolchain of Rust of the process; the first project gives it the fetcher it downloads with
/// (docs/decisions/0127).
pub(crate) fn rust_toolchain(
    fetch: &Arc<dyn webcyclone_core::Fetch>,
    cx: &App,
) -> webcyclone_core::rust_toolchain::RustToolchain {
    let process = process(cx);
    process.rust_fetch.set(fetch.clone());
    process.rust_toolchain
}

pub(crate) fn plugins(
    startup: &PluginStartup,
    paths: Option<&Paths>,
    watch_the_disk: bool,
    cx: &App,
) -> ProcessPlugins {
    let Process {
        plugins: slot,
        answers,
        operations,
        ..
    } = process(cx);
    let mut slot = slot.borrow_mut();
    let data = paths.map(|paths| paths.data_dir().to_owned());
    // The answers the process read when it started, when they are of the same files.
    let of_the_files = data
        .as_ref()
        .map(|data| data.join(webcyclone_core::GRANTS_FILE));
    let answers = (answers.file() == of_the_files.as_deref()).then_some(answers);
    let made = slot.get_or_insert_with(|| {
        let settings = ProcessSettings {
            global: paths.map(Paths::plugins),
            cache: startup
                .cache
                .clone()
                .or_else(|| paths.map(Paths::plugin_cache)),
            safe_mode: startup.safe_mode,
            watch_the_disk,
            host: Settings {
                limits: startup.limits,
                ..Settings::default()
            },
            // What a person answered about the permissions of the plugins, and what no plugin reaches.
            data,
        };
        let made = match answers {
            Some(answers) => ProcessPlugins::with_answers(settings, answers),
            None => ProcessPlugins::new(settings),
        };
        // The making of the engine is an operation of the process (UI-10).
        made.host().set_operations(operations);
        made
    });
    made.clone()
}

/// The list of trusted projects of the process, when it is the one of `paths`.
pub(crate) fn trusted_projects(paths: Option<&Paths>, cx: &App) -> TrustedProjects {
    let trusted = process(cx).trusted;
    let file = paths.map(Paths::trusted_projects);
    match trusted.file() == file.as_deref() {
        true => trusted,
        false => TrustedProjects::new(file),
    }
}

/// What the process has once, whatever number of projects it opens: gpui-kit, the bindings of the
/// components, the recognizer of double taps, quitting, the commands of the process, the list of recent
/// projects. The first `start` calls it; `opening` and `user` are for the projects the user opens later and
/// for the window without a project.
pub(crate) fn start_process(
    quit: Rc<dyn Fn(&App)>,
    opening: Opening,
    user: Option<Paths>,
    cx: &mut App,
) {
    if cx.has_global::<Projects>() {
        return;
    }
    gpui_kit::init(cx);
    webcyclone_ui::init(cx);
    cx.set_app_identity(webcyclone_core::APP_ID, &t!("application.name"));
    // Before the first window: the recognizer and the look at the actions are plugins of every root that is
    // made after them.
    double_tap::install(cx);
    commands::install(cx);
    // The writes the system refused are tried again on the clock of the process (docs/decisions/0114).
    webcyclone_core::writes::begin(Arc::new(GpuiRuntime::new(cx.background_executor().clone())));
    recent::start(user.as_ref(), cx);
    let data = data_of_plugins(user.as_ref(), cx);
    // The process believes the list of trusted projects and the answers about permissions as they are when it starts;
    // a line another program writes later takes no effect in it (docs/decisions/0108). Off the main thread (AR-4).
    let trusted = TrustedProjects::new(user.as_ref().map(Paths::trusted_projects));
    let answers = Answers::new(
        user.as_ref()
            .map(|user| user.data_dir().join(webcyclone_core::GRANTS_FILE)),
    );
    let tell = tell_in_front(cx);
    answers.tell_unwritten(move |error| tell(error));
    // The operations of every window (UI-10): the writes the system refused and that wait are the process's.
    let runtime: Arc<dyn Runtime> = Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
    let operations = webcyclone_core::Operations::new(runtime.clone());
    webcyclone_core::show_waiting_writes(&operations, &runtime);
    // The builds of ports may run (tests start the application again in one process), and the toolchain they need is
    // installed once the person allows it (docs/decisions/0127).
    webcyclone_core::rust_build::begin();
    let rust_fetch = Arc::new(crate::rust_compiler::LateFetch::default());
    let rust_toolchain = webcyclone_core::rust_toolchain::RustToolchain::new(
        user.as_ref().map(Paths::data_dir),
        rust_fetch.clone(),
        Some(operations.clone()),
        runtime.clone(),
    );
    let (reading, read, allowed) = (trusted.clone(), answers.clone(), rust_toolchain.clone());
    cx.background_spawn(async move {
        reading.read_now();
        read.read_now();
        allowed.read_now();
    })
    .detach();
    cx.set_global(Projects {
        process: Process {
            quit,
            downloads: downloads::Running::default(),
            trusted_projects: Arc::default(),
            trusted,
            answers,
            opening,
            user,
            plugins: Rc::default(),
            data,
            operations: operations.clone(),
            turns: webcyclone_core::Turns::new(runtime.clone()),
            rust_toolchain,
            rust_fetch,
        },
        open: Vec::new(),
        quitting: false,
    });
    add_commands(cx);
    menu::install(cx);
    cx.on_window_closed(|cx, window| {
        // A window of a project that closed some other way: the project goes with it.
        teardown(window, cx);
        menu::refresh_later(cx);
        // macOS keeps an application without windows, with its menu and its icon in the Dock, which brings
        // a window back (`reopen`); elsewhere the application is its windows.
        if cx.windows().is_empty() && !cx.platform_info().is_mac() {
            let quit = process(cx).quit;
            quit(cx);
        }
    })
    .detach();
    // `SIGTERM` quits as the system does (docs/decisions/0101).
    crate::terminate::quit_when_asked(cx);
    // The programs of every project end with the application, and nobody is there to tell what the watches
    // of the files see.
    cx.on_app_quit(|cx| {
        cx.global_mut::<Projects>().quitting = true;
        // What waits for its next try is tried once more now, and the writes from now on once: quitting waits for no
        // pause (docs/decisions/0114).
        webcyclone_core::writes::finish();
        // A build of a port and the download of its toolchain end now, nobody waits for them (docs/decisions/0127).
        webcyclone_core::rust_build::quit();
        process(cx).rust_toolchain.quit();
        // The data of the user first, its writes started now: what the plugins set is on the disk before the
        // process ends (PL-13), and no wait for a program comes before it (review B, finding 1).
        let data = process(cx).data.write_all();
        // The next run opens what is open now (REL-3); the file is written in the background.
        let remembered = session::quitting(cx);
        let open = projects_in_open_order(cx);
        let ending: Vec<_> = open.iter().map(|app| app.processes.quit()).collect();
        for app in &open {
            app.settings.stop_watching();
            app.keymap.stop_watching();
        }
        // The recordings of plugins that run end and are kept (AG-9, docs/decisions/0101): each is written whole on
        // a thread of its own, and quitting waits for them here — the futures below get 200 ms of GPUI, a recording
        // of 4 MiB may need more —, at most as long as for the work that changes the files.
        let writing = open.iter().fold(Writing::default(), |writing, app| {
            writing.and(app.plugins.end_recordings(Ended::Closed))
        });
        if !writing.is_empty() {
            let _ = writing.wait(std::time::Instant::now() + crate::finishing::LIMIT);
        }
        async move {
            data.await;
            if let Some(written) = remembered {
                let _ = written.recv().await;
            }
            for ended in ending {
                ended.await;
            }
        }
    })
    .detach();
}

/// The stores of the data of the plugins of the process (PL-13): the disk is read and written by tasks of the
/// executor of the process, which outlives every project. A write that fails while nobody waits for it is told
/// in the project in front.
fn data_of_plugins(user: Option<&Paths>, cx: &mut App) -> DataStores {
    let tell = tell_in_front(cx);
    let runtime: Arc<dyn Runtime> = Arc::new(GpuiRuntime::new(cx.background_executor().clone()));
    DataStores::new(user.map(Paths::plugin_data), tell, runtime)
}

/// Tells an error that comes from the background when nobody waits for it — a write whose tries ended
/// (docs/decisions/0114), a store of a plugin that is not written —: in the project in front, else in the window
/// without a project.
fn tell_in_front(cx: &mut App) -> Arc<dyn Fn(ApiError) + Send + Sync> {
    let (told, telling) = async_channel::unbounded::<ApiError>();
    cx.spawn(async move |cx| {
        while let Ok(error) = telling.recv().await {
            cx.update(|cx| match active_project(cx) {
                Some(app) => app.messages.command_failed(error),
                None => session::tell_later(vec![error], cx),
            });
        }
    })
    .detach();
    Arc::new(move |error| {
        let _ = told.try_send(error);
    })
}

/// The commands of the process (UI-8): they work in every window, the one without a project too, and do
/// what they do there.
fn add_commands(cx: &mut App) {
    type Command = fn(&mut Window, &mut App);
    let commands: [(&str, Command); 6] = [
        // Quitting is the process's: one question about the documents of every project.
        (plugin::QUIT, quit_all),
        (plugin::OPEN_PROJECT, |window, cx| {
            open::ask_for_directory(Some(window.window_handle()), cx);
        }),
        (plugin::RECENT_PROJECTS, switcher::open),
        (plugin::CLOSE_PROJECT, close_project),
        (plugin::NEXT_PROJECT, |window, cx| go(window, 1, cx)),
        (plugin::PREVIOUS_PROJECT, |window, cx| go(window, -1, cx)),
    ];
    for (id, command) in commands {
        let in_window = move |_, window: &mut Window, cx: &mut App| {
            command(window, cx);
            Ok(())
        };
        commands::add_main_thread_command(id, in_window, cx);
        // From the menu with no window in front: Open Project… needs none; the others go to the window of the
        // project nearest to the front, Recent Projects and Quit without a project to the window without one.
        let without_window = move |_, cx: &mut App| {
            match id {
                plugin::OPEN_PROJECT => open::ask_for_directory(None, cx),
                _ => in_the_front_window(id, command, cx),
            }
            Ok(())
        };
        commands::add_command_without_window(id, without_window, cx);
    }
}

/// Does a command of the process in the window of the project nearest to the front, which comes to the front;
/// without a project, Recent Projects in the window without a project and Quit at once.
fn in_the_front_window(id: &str, command: fn(&mut Window, &mut App), cx: &mut App) {
    // A project that waits is a project here too (docs/decisions/0044).
    let front = front_window(cx);
    let window = match (front, id) {
        (Some(window), _) => Some(window),
        (None, plugin::RECENT_PROJECTS) => welcome::open_without_project(cx),
        (None, plugin::QUIT) => {
            cx.global_mut::<Projects>().quitting = true;
            let quit = process(cx).quit;
            return quit(cx);
        }
        (None, _) => None,
    };
    if let Some(window) = window {
        let _ = window.update(cx, |_, window, cx| {
            window.activate_window();
            command(window, cx);
        });
    }
}

/// The system was asked for the application while none of its windows is shown, such as by a click on its
/// icon in the Dock: the window of the project nearest to the front comes back, else the window without a
/// project opens (UI-8, macOS).
pub fn reopen(cx: &mut App) {
    // Also of a project that waits: no window without a project beside a project (docs/decisions/0044).
    match front_window(cx) {
        Some(window) => tabs::activate_window(window, cx),
        None => {
            welcome::open_without_project(cx);
        }
    }
}

/// The window of the project nearest to the front, also of one that waits.
pub(crate) fn front_window(cx: &App) -> Option<AnyWindowHandle> {
    let front = active_project_window(cx)?;
    let projects = cx.try_global::<Projects>()?;
    let mut open = projects.open.iter();
    open.find(|open| open.window.window_id() == front)
        .map(|open| open.window)
}

/// A project that waits is not opened: it is the same directory as another open project (docs/decisions/0044).
pub(crate) fn forget(window: WindowId, cx: &mut App) {
    teardown(window, cx);
}

/// Another open project of the directory of the project of this window, by its paths or by its device and
/// file: its window, and the project unless it waits. For a project that waits and is about to be put
/// together, whose directory may have been looked at too late at the start (docs/decisions/0044).
pub(crate) fn same_directory_elsewhere(
    window: WindowId,
    cx: &App,
) -> Option<(AnyWindowHandle, Option<Application>)> {
    let projects = cx.try_global::<Projects>()?;
    let here = projects
        .open
        .iter()
        .find(|open| open.window.window_id() == window)?;
    let directory = Directory {
        real: here.real_root.clone().unwrap_or_else(|| here.root()),
        identity: here.identity,
    };
    let mut others = projects
        .open
        .iter()
        .filter(|open| open.window.window_id() != window);
    let found = others.find(|open| {
        let paths = open.app().map(|app| &app.paths);
        let roots = [
            open.real_root.as_deref(),
            paths.and_then(|paths| paths.real_root()),
            paths.map(|paths| paths.root()),
        ];
        let mut roots = roots.into_iter().flatten();
        roots.any(|root| directory.is(root, open.identity))
    });
    found.map(|open| (open.window, open.app().cloned()))
}

/// Whether it is the window of a project that waits (REL-3).
pub(crate) fn is_waiting_window(window: WindowId, cx: &App) -> bool {
    is_project_window(window, cx) && project_of(window, cx).is_none()
}

/// Brings the project `by` places after the one of the window to the front, in the order of the tabs; one
/// that waits is put together when its window is in front (REL-3).
fn go(window: &mut Window, by: isize, cx: &mut App) {
    let here = window.window_handle().window_id();
    let group = window.tabbed_windows();
    let group = group.map(|tabs| tabs.into_iter().map(|tab| tab.id).collect());
    if let Some(next) = tabs::step(here, group, by, cx) {
        tabs::activate_window(next, cx);
    }
}

pub(crate) fn process(cx: &App) -> Process {
    cx.global::<Projects>().process.clone()
}

/// Whether the process is started.
pub(crate) fn is_started(cx: &App) -> bool {
    cx.has_global::<Projects>()
}

/// The project is one of the set from now on: the window without a project goes, the titles of the windows
/// tell the namesakes apart; one the user opened (`remember`) is the first of the recent projects. A project
/// that waited in its window keeps its place among the others.
pub(crate) fn add(app: Application, runtime: ProjectRuntime, remember: bool, cx: &mut App) {
    let root = app.paths.root().to_owned();
    let here = app.window.window_id();
    let open = &mut cx.global_mut::<Projects>().open;
    let window = app.window;
    let waited = open.iter_mut().find(|open| open.window.window_id() == here);
    let is_new = waited.is_none();
    match waited {
        Some(waited) => waited.built = Some(Built { app, runtime }),
        None => open.push(Open {
            window: app.window,
            built: Some(Built { app, runtime }),
            real_root: None,
            identity: None,
        }),
    }
    // A new window is a tab of the window in front, the tab in front; one that waited is in its group.
    if is_new {
        tabs::join_front_group(window, true, cx);
    }
    tabs::retitle(cx);
    welcome::close(cx);
    crate::control::projects_changed(cx);
    // The keys of the project are the ones of GPUI and of the menu from now on, not after its first key.
    commands::bind_keys_of(here, cx);
    menu::refresh_later(cx);
    if !remember {
        return;
    }
    // By its real path, found in the background (AR-4): the list has each project once.
    let real = cx.background_spawn(async move { real_path(&root) });
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        let real = real.await;
        if alive.is_alive() {
            cx.update(|cx| recent::remember(real, cx));
        }
    })
    .detach();
}

/// The window of a project of the last run that waits for the user to look at it is one of the set from now
/// on (REL-3): the window without a project goes, the titles tell it apart from its namesakes. The list of
/// recent projects does not change: it was not opened just now.
pub(crate) fn add_waiting(window: AnyWindowHandle, directory: Directory, cx: &mut App) {
    let open = Open {
        window,
        built: None,
        real_root: Some(directory.real),
        identity: directory.identity,
    };
    cx.global_mut::<Projects>().open.push(open);
    // A tab of the window in front, not the one shown: shown, it would be put together.
    tabs::join_front_group(window, false, cx);
    tabs::retitle(cx);
    welcome::close(cx);
    crate::control::projects_changed(cx);
    menu::refresh_later(cx);
}

/// What [`open_project`] did.
pub enum Opened {
    /// The project was not open; it is now, in a window of its own.
    New(Application),
    /// A project with the same directory is open, by the real path of its root: that one, nothing is
    /// opened again (two watchers and two servers of one directory would race).
    AlreadyOpen(Application),
}

impl Opened {
    pub fn application(&self) -> &Application {
        match self {
            Self::New(app) | Self::AlreadyOpen(app) => app,
        }
    }
}

/// Opens one more project in this process, in a window of its own with all of its parts, unless its
/// directory is open already (UI-8). The real path of the directory is found in the background (AR-4); the
/// task ends when the window is open. The error is the one of [`start`](crate::start): no project or no
/// window. A process that is not started yet is started, with [`App::quit`] for quitting.
pub fn open_project(startup: Startup, cx: &mut App) -> Task<Result<Opened>> {
    let first = startup.like(PathBuf::new());
    let user = startup.paths.clone().ok();
    start_process(
        Rc::new(App::quit),
        Rc::new(move |dir| first.like(dir)),
        user,
        cx,
    );
    let known: Vec<Arc<ProjectPaths>> = projects(cx).iter().map(|app| app.paths.clone()).collect();
    let wanted = startup.project.clone();
    cx.spawn(async move |cx| {
        let (found, gone) = cx
            .background_spawn(async move {
                for paths in &known {
                    paths.find_real_root();
                }
                // The roots of open projects that are not there any more: renamed or moved meanwhile.
                let gone = known.iter().map(|paths| paths.root().to_owned());
                let gone: Vec<PathBuf> = gone.filter(|root| !root.exists()).collect();
                (directory(&wanted), gone)
            })
            .await;
        cx.update(|cx| {
            let real = found.real.clone();
            if let Some((window, app)) = with_directory(&found, cx) {
                // The same directory under the name the project was opened with, which is not there any more:
                // the project comes to the front and says so, the user closes it and opens it again
                // (docs/decisions/0044). Its documents keep what is not saved meanwhile.
                if let Some(app) = &app
                    && gone.iter().any(|root| root == app.paths.root())
                {
                    app.messages
                        .command_refused(renamed(app.paths.root(), &real));
                }
                // A project of the last run that waits is put together now (REL-3).
                let app = app.or_else(|| session::build(window, cx));
                return app.map(Opened::AlreadyOpen).ok_or_else(|| {
                    std::io::Error::other(t!("projects.waiting_not_opened").into_owned()).into()
                });
            }
            // Where it was when it was closed, and as it was (REL-3).
            let place = session::place_of(&real, cx);
            let app = open_now(
                startup,
                WindowFor::New {
                    place,
                    remember: true,
                },
                cx,
            )?;
            know(app.window.window_id(), found, cx);
            session::opened(&app, &real, cx);
            Ok(Opened::New(app))
        })
    })
}

/// What tells one directory from another (UI-8, docs/decisions/0044): its real path, and the device and
/// the number of its file where the system has them. One directory may have two real paths: on macOS every
/// file of the disk of the system is under `/System/Volumes/Data` too, by a link that is not a symbolic one.
#[derive(Clone, Debug)]
pub(crate) struct Directory {
    pub real: PathBuf,
    pub identity: Option<(u64, u64)>,
}

impl Directory {
    /// Whether it is the same directory as the one with this real path and this identity.
    pub(crate) fn is(&self, real: &Path, identity: Option<(u64, u64)>) -> bool {
        self.real == real || (self.identity.is_some() && self.identity == identity)
    }
}

/// The directory of a path. Reads the disk: not for the thread that draws (AR-4).
pub(crate) fn directory(path: &Path) -> Directory {
    let real = real_path(path);
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata(&real)
            .ok()
            .map(|found| (found.dev(), found.ino()))
    };
    #[cfg(not(unix))]
    let identity = None;
    Directory { real, identity }
}

/// The project of the window is of this directory, as it was found on the disk.
pub(crate) fn know(window: WindowId, directory: Directory, cx: &mut App) {
    let open = cx.global_mut::<Projects>().open.iter_mut();
    if let Some(open) = open.rev().find(|open| open.window.window_id() == window) {
        open.real_root = Some(directory.real);
        open.identity = directory.identity;
    }
}

/// What the user is told when a directory is open as a project under the name it had before.
fn renamed(old: &Path, new: &Path) -> webcyclone_core::api::errors::ApiError {
    webcyclone_core::api::errors::ApiError {
        code: "app.project-renamed".into(),
        place: t!("project.place", path = new.display().to_string()).into_owned(),
        message: t!("projects.renamed", old = old.display().to_string()).into_owned(),
        expected: t!("projects.renamed_expected").into_owned(),
        fix: t!("projects.renamed_fix").into_owned(),
        source: None,
    }
}

/// The path without symbolic links, `.` and `..`; of a directory that is not there, the absolute one.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    match path.canonicalize() {
        Ok(real) => real,
        Err(_) => std::path::absolute(path).map_or_else(
            |_| path.to_owned(),
            |absolute| absolute.components().collect(),
        ),
    }
}

/// What the window of a project opens with (UI-8): the size and the place of a main window, the title of the
/// project, which is the title of its tab, and the group of tabs of the projects (docs/decisions/0043).
pub fn window_options(title: &str, cx: &App) -> WindowOptions {
    let options = webcyclone_ui::main_window_options(cx);
    // The title bar the window draws itself on macOS, with the button of the project (UI-9).
    let mut options = webcyclone_ui::title_bar::window_options(options, title, cx);
    options.tabbing_identifier = Some(tabs::PROJECTS.to_owned());
    options
}

/// The open project whose root is this directory, by any of its paths or by its device and file: its
/// window, and the project unless it waits. Every way of opening a project asks this first, the start too.
pub(crate) fn with_directory(
    directory: &Directory,
    cx: &App,
) -> Option<(AnyWindowHandle, Option<Application>)> {
    let open = cx.global::<Projects>().open.iter();
    let mut found = open.filter(|open| {
        let paths = open.app().map(|app| &app.paths);
        let roots = [
            open.real_root.as_deref(),
            paths.and_then(|paths| paths.real_root()),
            paths.map(|paths| paths.root()),
        ];
        let mut roots = roots.into_iter().flatten();
        roots.any(|root| directory.is(root, open.identity))
    });
    found.next().map(|open| (open.window, open.app().cloned()))
}

/// The open projects that are put together, in the order of the tabs of the system where the windows are
/// tabs of one window, else in the order they were opened (UI-8). The ones that wait for the user to look
/// at them are in [`project_windows`].
pub fn projects(cx: &mut App) -> Vec<Application> {
    let windows = project_windows(cx).into_iter();
    windows.filter_map(|shown| shown.application).collect()
}

/// The windows of every open project in the order of the tabs of the system where there are some, else in
/// the order they were opened; the projects of the last run that wait for the user to look at them too
/// (REL-3). The order of the set of the next run.
pub fn project_windows(cx: &mut App) -> Vec<ProjectWindow> {
    project_windows_seen_from(None, cx)
}

/// The same, `known`: the group of tabs of a window that cannot be asked now, the one whose update is running.
pub(crate) fn project_windows_seen_from(
    known: Option<(WindowId, Option<Vec<WindowId>>)>,
    cx: &mut App,
) -> Vec<ProjectWindow> {
    let open = project_windows_in_open_order(cx);
    let windows: Vec<WindowId> = open.iter().map(|shown| shown.window.window_id()).collect();
    let groups: Vec<_> = open
        .iter()
        .map(|shown| {
            let id = shown.window.window_id();
            match &known {
                Some((window, group)) if *window == id => (id, group.clone()),
                _ => (id, tabs::group_of(shown.window, cx)),
            }
        })
        .collect();
    let group_of = |window| {
        let found = groups.iter().find(|(id, _)| *id == window);
        found.and_then(|(_, group)| group.clone())
    };
    let ordered = tabs::in_tab_order(&windows, group_of);
    let mut open = open;
    let mut sorted = Vec::with_capacity(open.len());
    for window in ordered {
        if let Some(at) = open
            .iter()
            .position(|shown| shown.window.window_id() == window)
        {
            sorted.push(open.remove(at));
        }
    }
    sorted
}

/// The windows of every open project, in the order they were opened.
pub(crate) fn project_windows_in_open_order(cx: &App) -> Vec<ProjectWindow> {
    let Some(projects) = cx.try_global::<Projects>() else {
        return Vec::new();
    };
    let windows = projects.open.iter().map(|open| {
        let real = open.app().and_then(|app| app.paths.real_root());
        let real = open.real_root.as_deref().or(real).map(Path::to_owned);
        ProjectWindow {
            window: open.window,
            root: real.unwrap_or_else(|| open.root()),
            application: open.app().cloned(),
        }
    });
    windows.collect()
}

/// The roots of every open project as they were opened, the ones that wait too, in the order they were
/// opened, with their windows: for the titles of the windows.
pub(crate) fn roots_in_open_order(cx: &App) -> Vec<(AnyWindowHandle, PathBuf)> {
    let Some(projects) = cx.try_global::<Projects>() else {
        return Vec::new();
    };
    projects
        .open
        .iter()
        .map(|open| (open.window, open.root()))
        .collect()
}

/// The open projects that are put together, in the order they were opened.
pub(crate) fn projects_in_open_order(cx: &App) -> Vec<Application> {
    let Some(projects) = cx.try_global::<Projects>() else {
        return Vec::new();
    };
    projects
        .open
        .iter()
        .filter_map(Open::app)
        .cloned()
        .collect()
}

/// Puts together the project of a window that waits for the user to look at it, as its window does when it
/// is in front for the first time (REL-3); the project of a window that does not wait as it is.
pub fn build(window: WindowId, cx: &mut App) -> Option<Application> {
    if let Some(app) = project_of(window, cx) {
        return Some(app);
    }
    let projects = cx.try_global::<Projects>()?;
    let open = projects.open.iter();
    let handle = open
        .map(|open| open.window)
        .find(|handle| handle.window_id() == window)?;
    session::build(handle, cx)
}

/// The window of the project in front, also of one that waits: the active window if it is the window of a
/// project; when the application is not the active one, its window of a project nearest to the front.
pub(crate) fn active_project_window(cx: &App) -> Option<WindowId> {
    let is_project = |window: WindowId| {
        let projects = cx.try_global::<Projects>();
        projects.is_some_and(|projects| {
            projects
                .open
                .iter()
                .any(|open| open.window.window_id() == window)
        })
    };
    let active = cx.active_window().map(|window| window.window_id());
    let active = active.filter(|window| is_project(*window));
    active.or_else(|| {
        let stack = cx.window_stack()?;
        let mut stack = stack.iter().map(|window| window.window_id());
        stack.find(|window| is_project(*window))
    })
}

/// The project in front: the one of the active window; when the application is not the active one, the
/// one of its window that is the nearest to the front; else the one opened last.
pub fn active_project(cx: &App) -> Option<Application> {
    let active = cx
        .active_window()
        .and_then(|window| project_of(window.window_id(), cx));
    let front = || {
        let stack = cx.window_stack()?;
        stack
            .iter()
            .find_map(|window| project_of(window.window_id(), cx))
    };
    active.or_else(front).or_else(|| running(cx))
}

/// The project of a window, if it is the window of a project that is put together.
pub fn project_of(window: WindowId, cx: &App) -> Option<Application> {
    let projects = cx.try_global::<Projects>()?;
    let mut open = projects.open.iter();
    let found = open.find(|open| open.window.window_id() == window);
    found.and_then(Open::app).cloned()
}

/// The project that was opened last, if any: for the tests and the examples, which have one. The product
/// finds a project by its window ([`project_of`]).
pub fn running(cx: &App) -> Option<Application> {
    let projects = cx.try_global::<Projects>()?;
    projects.open.iter().rev().find_map(Open::app).cloned()
}

/// Whether it is the window of an open project, also of one that waits.
fn is_project_window(window: WindowId, cx: &App) -> bool {
    let projects = cx.try_global::<Projects>();
    projects.is_some_and(|projects| {
        projects
            .open
            .iter()
            .any(|open| open.window.window_id() == window)
    })
}

/// Closes the project of the window: asks about its documents that are not saved, as quitting does, and
/// when they let it, ends what is the project's — its programs, the watcher, the watches of the files, the
/// tasks — and closes its window. The other projects stay. The last window closed quits, as before.
pub fn close_project(window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let Some(app) = project_of(here, cx) else {
        // A project that waits has no documents to ask about (REL-3).
        if is_project_window(here, cx) {
            cx.spawn(async move |cx| cx.update(|cx| teardown(here, cx)))
                .detach();
        }
        return;
    };
    // Not in the middle of what the window and the system do: the window is removed.
    let close: Quit = Rc::new(move |cx: &mut App| {
        cx.spawn(async move |cx| cx.update(|cx| teardown(here, cx)))
            .detach();
    });
    // What changes the files ends first (review A, docs/decisions/0062).
    let close = crate::finishing::first(
        vec![app.clone()],
        Leaving::CloseProject,
        window.window_handle(),
        close,
    );
    let marks = vec![app.own.leaving.clone()];
    ask_before_leaving(&[app.tabs], marks, Leaving::CloseProject, close, window, cx);
    show_question(window, cx);
}

/// The question about the documents is in this window: it comes to the front. With the projects as tabs of the
/// system the close button of a tab that is not shown closes its project (UI-8), and the question would be in
/// a tab nobody sees.
fn show_question(window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) && !window.is_window_active() {
        window.activate_window();
    }
}

/// The close button of the window of a project, and of its tab: closes the project with the same question as
/// the command. After the last one the window without a project stays (UI-8, plan of stage 2a, decision 10).
pub(crate) fn close_button(window: &mut Window, cx: &mut App) {
    close_project(window, cx);
}

/// Quitting by the command and by the close button of the last window: the documents of every project
/// decide whether to save first and whether to ask, in one question in this window (ED-5, decision 0031;
/// `ask_before_leaving`).
///
/// The system can end the application without asking it (the Dock, the end of a session): GPUI 0.3.14
/// on macOS does not let it refuse, so there is no question then. The documents that save themselves were
/// saved when the window lost the focus.
fn quit_all(window: &mut Window, cx: &mut App) {
    // The application quits already: a second Quit that came after the first was done, its writes too, quits
    // once (ED-5).
    if cx.global::<Projects>().quitting {
        return;
    }
    let quit = process(cx).quit;
    let tabs: Vec<_> = projects_in_open_order(cx)
        .into_iter()
        .map(|app| app.tabs)
        .collect();
    // What the plugins of every project would lose is asked about with the documents (docs/decisions/0073).
    let marks: Vec<_> = projects_in_open_order(cx)
        .into_iter()
        .map(|app| app.own.leaving.clone())
        .collect();
    let quit: Quit = Rc::new(move |cx: &mut App| {
        cx.global_mut::<Projects>().quitting = true;
        // The next run opens what is open now (REL-3); GPUI waits for the file when it quits.
        let _ = session::quitting(cx);
        quit(cx);
    });
    // What changes the files ends first (review A, docs/decisions/0062).
    let quit = crate::finishing::first(
        projects_in_open_order(cx),
        Leaving::Quit,
        window.window_handle(),
        quit,
    );
    // Without the documents there is nothing to save.
    if tabs.is_empty() {
        return quit(cx);
    }
    // Not in the window of a project that waits: putting it together replaces what the window shows, the
    // question with it. In the window of the project in front that is put together, which comes to the front
    // (docs/decisions/0044).
    let here = window.window_handle().window_id();
    if is_waiting_window(here, cx)
        && let Some(front) = active_project(cx)
    {
        let asking = front.window;
        cx.defer(move |cx| {
            let _ = asking.update(cx, |_, window, cx| {
                window.activate_window();
                ask_before_leaving(&tabs, marks, Leaving::Quit, quit, window, cx);
            });
        });
        return;
    }
    ask_before_leaving(&tabs, marks, Leaving::Quit, quit, window, cx);
    show_question(window, cx);
}

/// Ends what is the project's and forgets it; nothing when it is not open. The last one leaves the window
/// without a project, opened before its own goes: the process is never without a window.
fn teardown(window: WindowId, cx: &mut App) {
    // How it was left, for when it is opened again (REL-3).
    session::closing(window, cx);
    let projects = cx.global::<Projects>();
    let Some(index) = projects
        .open
        .iter()
        .position(|open| open.window.window_id() == window)
    else {
        return;
    };
    if projects.open.len() == 1 && !projects.quitting {
        welcome::open_without_project(cx);
    }
    let Open { built, window, .. } = cx.global_mut::<Projects>().open.remove(index);
    // The requests of the project end now, with `project.closed`.
    crate::control::projects_changed(cx);
    let Some(Built { app, runtime }) = built else {
        // A project that waits has nothing but its window.
        let _ = window.update(cx, |_, window, _| window.remove_window());
        tabs::retitle(cx);
        return;
    };
    // Its language servers wait for no turn any more, and the one that starts gives it to the next (docs/decisions/0119).
    if let Some(turns) = app.services.background.turns() {
        turns.close();
    }
    // The programs end on threads of their own; no new one starts.
    cx.background_spawn(app.processes.quit()).detach();
    app.settings.stop_watching();
    app.keymap.stop_watching();
    // What the window and GPUI keep for it goes with it: its commands, keys, palettes, tasks.
    let _ = app.window.update(cx, |_, window, _| window.remove_window());
    // The third-party plugins first: their instances go with their last calls, nothing waits for them.
    app.plugins.close();
    // The plugins hold the services of the host, and those hold the registry: it is freed without them.
    for plugin in app.registry.plugins().into_iter().rev() {
        let _ = app.registry.unregister(plugin.id.as_str());
    }
    // The tasks that wait for something of the project end, the ones that hold what they wait for too.
    runtime.close();
    tabs::retitle(cx);
}
