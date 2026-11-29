//! Several projects in one process (UI-8, docs/decisions/0038). Each one is an [`Application`]: all of its
//! parts in a window of its own. The process keeps the set and finds a project by its window; the projects
//! share the files of the user, the list of trusted projects and the directory of downloads, nothing else.
//!
//! What the steps after this one call: [`open_project`] opens another project, or answers with the one that
//! has the directory open already; [`close_project`] closes one, the others stay; [`projects`] and
//! [`project_of`] find them. Quitting asks about the documents of every project in one question.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Global, Result, Task, TitlebarOptions, Window,
    WindowBounds, WindowId, WindowOptions,
};
use rust_i18n::t;
use webcyclone_core::ProjectPaths;
use webcyclone_editor::{Leaving, Quit, ask_before_leaving};
use webcyclone_ui::{INITIAL_SIZE, commands, double_tap};

use crate::{
    application::{Application, Startup, open_now},
    downloads, plugin,
    runtime::ProjectRuntime,
    session,
};

/// What the projects of the process share.
#[derive(Clone)]
pub(crate) struct Process {
    /// What quitting does once the documents let it (`start`).
    pub quit: Rc<dyn Fn(&App)>,
    /// The downloads that run, for every project.
    pub downloads: downloads::Running,
    /// Held while the list of trusted projects is written.
    pub trusted_projects: Arc<Mutex<()>>,
}

/// The open projects, in the order they were opened; the ones of the last run first, in their order (REL-3).
struct Projects {
    process: Process,
    open: Vec<Open>,
}

impl Global for Projects {}

struct Open {
    window: AnyWindowHandle,
    /// `None` while the window waits for the user to look at it (REL-3, `session`).
    built: Option<Built>,
    /// The root without symbolic links, once it is known.
    real_root: Option<PathBuf>,
}

struct Built {
    app: Application,
    runtime: ProjectRuntime,
}

impl Open {
    fn app(&self) -> Option<&Application> {
        self.built.as_ref().map(|built| &built.app)
    }
}

/// The window of an open project, also of one that waits for the user to look at it (REL-3).
pub struct ProjectWindow {
    pub window: AnyWindowHandle,
    /// The root, without symbolic links once that is known.
    pub root: PathBuf,
    /// `None` while the project waits: it is put together when its window is in front for the first time,
    /// or when [`build`] asks for it.
    pub application: Option<Application>,
}

/// Where [`open_now`] puts the project.
pub(crate) enum WindowFor {
    /// A new window with these options.
    New(Box<WindowOptions>),
    /// The window where the project waited (REL-3).
    Waiting(AnyWindowHandle),
}

/// The options of the window of a project (UI-8): the title, the size of a new one, centered on the main
/// display. Who opens it adds where it was (REL-3).
pub(crate) fn window_options(title: &str, cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, INITIAL_SIZE, cx);
    WindowOptions {
        app_id: Some(webcyclone_core::APP_ID.into()),
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_owned().into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    }
}

/// What the process has once, whatever number of projects it opens: gpui-kit, the bindings of the
/// components, the recognizer of double taps, quitting. The first `start` calls it.
pub(crate) fn start_process(quit: Rc<dyn Fn(&App)>, cx: &mut App) {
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
    cx.set_global(Projects {
        process: Process {
            quit,
            downloads: downloads::Running::default(),
            trusted_projects: Arc::default(),
        },
        open: Vec::new(),
    });
    // Quitting is the process's: one question about the documents of every project.
    let command = |_, window: &mut Window, cx: &mut App| {
        quit_all(window, cx);
        Ok(())
    };
    commands::add_main_thread_command(plugin::QUIT, command, cx);
    cx.on_window_closed(|cx, window| {
        // A window of a project that closed some other way: the project goes with it.
        teardown(window, cx);
        if cx.windows().is_empty() {
            quit_process(cx);
        }
    })
    .detach();
    // The programs of every project end with the application, and nobody is there to tell what the watches
    // of the files see. The next run opens what is open now (REL-3).
    cx.on_app_quit(|cx| {
        let remembered = session::quitting(cx);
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
            if let Some(written) = remembered {
                let _ = written.recv().await;
            }
        }
    })
    .detach();
}

/// The application quits: the next run opens what is open now (REL-3).
fn quit_process(cx: &mut App) {
    // The file is written in the background, and the quitting of GPUI waits for it.
    let _ = session::quitting(cx);
    let quit = process(cx).quit;
    quit(cx);
}

pub(crate) fn process(cx: &App) -> Process {
    cx.global::<Projects>().process.clone()
}

/// The project is one of the set from now on; one that waited in its window keeps its place among them.
pub(crate) fn add(app: Application, runtime: ProjectRuntime, cx: &mut App) {
    let open = &mut cx.global_mut::<Projects>().open;
    let here = app.window.window_id();
    if let Some(open) = open.iter_mut().find(|open| open.window.window_id() == here) {
        open.built = Some(Built { app, runtime });
        return;
    }
    open.push(Open {
        window: app.window,
        built: Some(Built { app, runtime }),
        real_root: None,
    });
}

/// The window of a project of the last run that waits for the user to look at it is one of the set from
/// now on (REL-3).
pub(crate) fn add_waiting(window: AnyWindowHandle, real_root: PathBuf, cx: &mut App) {
    let open = Open {
        window,
        built: None,
        real_root: Some(real_root),
    };
    cx.global_mut::<Projects>().open.push(open);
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
    start_process(Rc::new(App::quit), cx);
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
            if let Some((window, app)) = with_root(&real, cx) {
                // A project of the last run that waits is put together now (REL-3).
                let app = app.or_else(|| session::build(window, cx));
                return app.map(Opened::AlreadyOpen).ok_or_else(|| {
                    std::io::Error::other("the project that waits cannot be opened").into()
                });
            }
            // Where it was when it was closed, as it was (REL-3).
            let options = session::options_for(&real, cx);
            let app = open_now(startup, WindowFor::New(Box::new(options)), cx)?;
            let here = app.window.window_id();
            let open = cx.global_mut::<Projects>().open.iter_mut();
            if let Some(open) = open.rev().find(|open| open.window.window_id() == here) {
                open.real_root = Some(real.clone());
            }
            session::opened(&app, &real, cx);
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

/// The open project whose root is this directory: its window, and the project unless it waits.
fn with_root(real: &Path, cx: &App) -> Option<(AnyWindowHandle, Option<Application>)> {
    let open = cx.global::<Projects>().open.iter();
    let mut found = open.filter(|open| {
        let paths = open.app().map(|app| &app.paths);
        let roots = [
            open.real_root.as_deref(),
            paths.and_then(|paths| paths.real_root()),
            paths.map(|paths| paths.root()),
        ];
        roots.into_iter().flatten().any(|root| root == real)
    });
    found.next().map(|open| (open.window, open.app().cloned()))
}

/// The open projects, in the order they were opened; the ones that wait for the user to look at them are
/// not among them ([`project_windows`]).
pub fn projects(cx: &App) -> Vec<Application> {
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

/// The windows of the open projects in their order, also of the ones that wait for the user to look at them
/// (REL-3): the order of the next run.
pub fn project_windows(cx: &App) -> Vec<ProjectWindow> {
    let Some(projects) = cx.try_global::<Projects>() else {
        return Vec::new();
    };
    let windows = projects.open.iter().map(|open| {
        let app = open.app();
        let root = open.real_root.clone().or_else(|| {
            let paths = &app?.paths;
            Some(paths.real_root().unwrap_or(paths.root()).to_owned())
        });
        ProjectWindow {
            window: open.window,
            root: root.unwrap_or_default(),
            application: app.cloned(),
        }
    });
    windows.collect()
}

/// Puts together the project of a window that waits for the user to look at it, as its window does when it
/// is in front for the first time (REL-3); the project of a window that does not wait as it is.
pub fn build(window: WindowId, cx: &mut App) -> Option<Application> {
    if let Some(app) = project_of(window, cx) {
        return Some(app);
    }
    let projects = cx.try_global::<Projects>()?;
    let open = projects
        .open
        .iter()
        .find(|open| open.window.window_id() == window)?;
    let handle = open.window;
    session::build(handle, cx)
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
    ask_before_leaving(&[app.tabs], Leaving::CloseProject, close, window, cx);
}

/// The close button of a window: closes its project; the last one quits the application, with the same
/// question as the command (docs/decisions/0016).
pub(crate) fn close_button(window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let others = project_windows(cx)
        .iter()
        .any(|shown| shown.window.window_id() != here);
    match others && is_project_window(here, cx) {
        true => close_project(window, cx),
        false => quit_all(window, cx),
    }
}

/// Whether it is the window of an open project, also of one that waits.
fn is_project_window(window: WindowId, cx: &App) -> bool {
    let windows = project_windows(cx);
    windows
        .iter()
        .any(|shown| shown.window.window_id() == window)
}

/// Quitting by the command and by the close button of the last window: the documents of every project
/// decide whether to save first and whether to ask, in one question in this window (ED-5, decision 0031;
/// `ask_before_leaving`).
///
/// The system can end the application without asking it (the Dock, the end of a session): GPUI 0.3.14
/// on macOS does not let it refuse, so there is no question then. The documents that save themselves were
/// saved when the window lost the focus.
fn quit_all(window: &mut Window, cx: &mut App) {
    let tabs: Vec<_> = projects(cx).into_iter().map(|app| app.tabs).collect();
    let quit: Quit = Rc::new(quit_process);
    // Without the documents there is nothing to save.
    if tabs.is_empty() {
        return quit(cx);
    }
    ask_before_leaving(&tabs, Leaving::Quit, quit, window, cx);
}

/// Ends what is the project's and forgets it; nothing when it is not open.
fn teardown(window: WindowId, cx: &mut App) {
    // How it was left, for when it is opened again (REL-3).
    session::closing(window, cx);
    let projects = &mut cx.global_mut::<Projects>().open;
    let Some(index) = projects
        .iter()
        .position(|open| open.window.window_id() == window)
    else {
        return;
    };
    let Open { built, window, .. } = projects.remove(index);
    let Some(Built { app, runtime }) = built else {
        let _ = window.update(cx, |_, window, _| window.remove_window());
        return;
    };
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
}
