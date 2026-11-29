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

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

use gpui_kit::{
    App, AppContext as _, Global, Result, Task, TitlebarOptions, Window, WindowId, WindowOptions,
};
use rust_i18n::t;
use webcyclone_core::{Paths, ProjectPaths};
use webcyclone_editor::{Leaving, Quit, ask_before_leaving};
use webcyclone_ui::{alive::Alive, commands, double_tap};

use crate::{
    application::{Application, Startup, open_now},
    downloads, menu, open, plugin, recent, recent_palette,
    runtime::ProjectRuntime,
    tabs, welcome,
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
    /// How the projects opened by a command, from Recent Projects and by the system start.
    pub opening: Opening,
    /// The files of the user: the window without a project and the list of recent projects.
    pub user: Option<Paths>,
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
    app: Application,
    runtime: ProjectRuntime,
    /// The root without symbolic links, once it is known.
    real_root: Option<PathBuf>,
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
    recent::start(user.as_ref(), cx);
    cx.set_global(Projects {
        process: Process {
            quit,
            downloads: downloads::Running::default(),
            trusted_projects: Arc::default(),
            opening,
            user,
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
    // The programs of every project end with the application, and nobody is there to tell what the watches
    // of the files see.
    cx.on_app_quit(|cx| {
        cx.global_mut::<Projects>().quitting = true;
        let open = projects(cx);
        let ending: Vec<_> = open.iter().map(|app| app.processes.quit()).collect();
        for app in &open {
            app.settings.stop_watching();
            app.keymap.stop_watching();
        }
        async move {
            for ended in ending {
                ended.await;
            }
        }
    })
    .detach();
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
        (plugin::RECENT_PROJECTS, recent_palette::open),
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
    let front = active_project(cx).map(|app| app.window);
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
    match active_project(cx) {
        Some(app) => tabs::activate(&app, cx),
        None => {
            welcome::open_without_project(cx);
        }
    }
}

/// Brings the project `by` places after the one of the window to the front, in the order of the tabs.
fn go(window: &mut Window, by: isize, cx: &mut App) {
    let here = window.window_handle().window_id();
    let group = window.tabbed_windows();
    let group = group.map(|tabs| tabs.into_iter().map(|tab| tab.id).collect());
    if let Some(next) = tabs::step(here, group, by, cx) {
        tabs::activate(&next, cx);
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
/// tell the namesakes apart, the list of recent projects has it first.
pub(crate) fn add(app: Application, runtime: ProjectRuntime, cx: &mut App) {
    let root = app.paths.root().to_owned();
    let open = Open {
        app,
        runtime,
        real_root: None,
    };
    let window = open.app.window;
    cx.global_mut::<Projects>().open.push(open);
    tabs::join_front_group(window, cx);
    tabs::retitle(cx);
    welcome::close(cx);
    // The keys of the project are the ones of GPUI and of the menu from now on, not after its first key.
    commands::bind_keys_of(window.window_id(), cx);
    menu::refresh_later(cx);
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
        let real = cx
            .background_spawn(async move {
                for paths in &known {
                    paths.find_real_root();
                }
                real_path(&wanted)
            })
            .await;
        cx.update(|cx| {
            if let Some(app) = with_root(&real, cx) {
                return Ok(Opened::AlreadyOpen(app));
            }
            let app = open_now(startup, cx)?;
            let here = app.window.window_id();
            let open = cx.global_mut::<Projects>().open.iter_mut();
            if let Some(open) = open.rev().find(|open| open.app.window.window_id() == here) {
                open.real_root = Some(real);
            }
            Ok(Opened::New(app))
        })
    })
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
    let mut options = webcyclone_ui::main_window_options(cx);
    options.titlebar = Some(TitlebarOptions {
        title: Some(title.to_owned().into()),
        ..Default::default()
    });
    options.tabbing_identifier = Some(tabs::PROJECTS.to_owned());
    options
}

/// The open project whose root is this directory.
fn with_root(real: &Path, cx: &App) -> Option<Application> {
    let open = cx.global::<Projects>().open.iter();
    let mut found = open.filter(|open| {
        let paths = &open.app.paths;
        let roots = [
            open.real_root.as_deref(),
            paths.real_root(),
            Some(paths.root()),
        ];
        roots.into_iter().flatten().any(|root| root == real)
    });
    found.next().map(|open| open.app.clone())
}

/// The open projects in the order of the tabs of the system where the windows are tabs of one window, else in
/// the order they were opened (UI-8).
pub fn projects(cx: &mut App) -> Vec<Application> {
    tabs::ordered(None, cx)
}

/// The open projects, in the order they were opened.
pub(crate) fn projects_in_open_order(cx: &App) -> Vec<Application> {
    let Some(projects) = cx.try_global::<Projects>() else {
        return Vec::new();
    };
    projects.open.iter().map(|open| open.app.clone()).collect()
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

/// The project of a window, if it is the window of a project.
pub fn project_of(window: WindowId, cx: &App) -> Option<Application> {
    let projects = cx.try_global::<Projects>()?;
    let mut open = projects.open.iter();
    let found = open.find(|open| open.app.window.window_id() == window);
    found.map(|open| open.app.clone())
}

/// The project that was opened last, if any: for the tests and the examples, which have one. The product
/// finds a project by its window ([`project_of`]).
pub fn running(cx: &App) -> Option<Application> {
    let projects = cx.try_global::<Projects>()?;
    projects.open.last().map(|open| open.app.clone())
}

/// Closes the project of the window: asks about its documents that are not saved, as quitting does, and
/// when they let it, ends what is the project's — its programs, the watcher, the watches of the files, the
/// tasks — and closes its window. The other projects stay. The last window closed quits, as before.
pub fn close_project(window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let Some(app) = project_of(here, cx) else {
        return;
    };
    // Not in the middle of what the window and the system do: the window is removed.
    let close: Quit = Rc::new(move |cx: &mut App| {
        cx.spawn(async move |cx| cx.update(|cx| teardown(here, cx)))
            .detach();
    });
    ask_before_leaving(&[app.tabs], Leaving::CloseProject, close, window, cx);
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
    let quit = process(cx).quit;
    let tabs: Vec<_> = projects_in_open_order(cx)
        .into_iter()
        .map(|app| app.tabs)
        .collect();
    let quit: Quit = Rc::new(move |cx: &mut App| {
        cx.global_mut::<Projects>().quitting = true;
        quit(cx);
    });
    // Without the documents there is nothing to save.
    if tabs.is_empty() {
        return quit(cx);
    }
    ask_before_leaving(&tabs, Leaving::Quit, quit, window, cx);
}

/// Ends what is the project's and forgets it; nothing when it is not open. The last one leaves the window
/// without a project, opened before its own goes: the process is never without a window.
fn teardown(window: WindowId, cx: &mut App) {
    let projects = cx.global::<Projects>();
    let Some(index) = projects
        .open
        .iter()
        .position(|open| open.app.window.window_id() == window)
    else {
        return;
    };
    if projects.open.len() == 1 && !projects.quitting {
        welcome::open_without_project(cx);
    }
    let Open { app, runtime, .. } = cx.global_mut::<Projects>().open.remove(index);
    // The programs end on threads of their own; no new one starts.
    cx.background_spawn(app.processes.quit()).detach();
    app.settings.stop_watching();
    app.keymap.stop_watching();
    // What the window and GPUI keep for it goes with it: its commands, keys, palettes, tasks.
    let _ = app.window.update(cx, |_, window, _| window.remove_window());
    // The plugins hold the services of the host, and those hold the registry: it is freed without them.
    for plugin in app.registry.plugins().into_iter().rev() {
        let _ = app.registry.unregister(plugin.id.as_str());
    }
    // The tasks that wait for something of the project end, the ones that hold what they wait for too.
    runtime.close();
    tabs::retitle(cx);
}
