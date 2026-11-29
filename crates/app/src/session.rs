//! What the user had open is open again (REL-3, UI-8, decisions 5–9 and 11 of the plan of stage 2a,
//! docs/decisions/0041): the projects of the last run in their order, the one in front in front, and in
//! each project its tabs with the caret and the scroll, its tool windows and its window where they were.
//!
//! One file in the directory of the data of the user (`file`), outside of every project. A process that
//! [`restore`] started keeps it: it looks at the projects every [`INTERVAL`] and writes the file in the
//! background when something changed, and once more when it quits. The project in front is put together at
//! once; the others wait in windows of their own until the user looks at them (`waiting`). How a project
//! was left is kept by its root also when it is closed, so that it is opened the same way again.

mod file;
mod waiting;

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use async_channel::Receiver;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global, Pixels, Result, Task, Window,
    WindowBounds, WindowId, WindowOptions, size,
};
use webcyclone_core::{Paths, api::errors::ApiError};
use webcyclone_editor::EditorTabs;

pub use waiting::WAITING_ID;

use self::{
    file::{ProjectState, Read, Saved, WindowPlace},
    waiting::Waiting,
};
use crate::{
    application::{Application, Startup, open_now},
    projects::{self, WindowFor},
};

/// The setting that decides whether the start opens the projects of the last run (decision 11 of the plan).
pub const REOPEN_PROJECTS: &str = "app.reopen-projects";

/// How often the projects are looked at, and so how late the file has what changed: the caret moves many
/// times a second, a write a second would be one for every step of the user. Two seconds lose little after
/// a crash, and the look itself is a few reads of memory.
pub(crate) const INTERVAL: Duration = Duration::from_secs(2);

/// What [`restore`] opened.
pub(crate) enum Restored {
    /// The project in front, the others of the last run behind it; or why the one in front could not be
    /// opened (`start`).
    Opened(Box<Result<Application>>),
    /// Nothing: no directory was named, and no project of the last run is opened.
    Nothing(Startup),
}

struct Session(Rc<RefCell<Inner>>);

impl Global for Session {}

struct Inner {
    file: PathBuf,
    /// A newer WebCyclone wrote the file: it stays as it is.
    keeps_file: bool,
    /// How the projects that are not open were left, the most recent first.
    closed: Vec<ProjectState>,
    /// The projects whose windows wait for the user to look at them.
    waiting: HashMap<WindowId, Pending>,
    /// Where each window of a project is: only the window knows it, so it says when it moves.
    places: HashMap<WindowId, WindowPlace>,
    /// The window of a project that was in front last.
    active: Option<WindowId>,
    /// What the user is to be told in the first project that opens: what of the last run is not opened.
    untold: Vec<ApiError>,
    /// The application quits: what is open now is what the next run opens.
    is_frozen: bool,
    /// What was written last, not to write the same again.
    written: Option<String>,
    writes: Writes,
}

/// A project that waits to be put together.
struct Pending {
    startup: Startup,
    state: ProjectState,
}

#[derive(Default)]
struct Writes {
    /// The number of the last write that was started.
    started: u64,
    /// The number of the last one that is on the disk; held while one is written, so they never mix and an
    /// older one never comes after a newer one.
    done: Arc<Mutex<u64>>,
    /// Closed when the last write that was started ends.
    last: Option<Receiver<()>>,
}

fn session(cx: &App) -> Option<Rc<RefCell<Inner>>> {
    cx.try_global::<Session>().map(|session| session.0.clone())
}

/// Opens what the last run left open, as the start does it (decisions 5–7 of the plan): without a named
/// directory the projects of the last run in their order, the one that was in front in front; with one the
/// same, and the directory too, in front, unless it is one of them, which is then the one in front. The one
/// in front is put together at once, the others when they are first looked at. With `app.reopen-projects`
/// off in the settings of the user nothing of the last run is opened but how a project that is opened was
/// left. The file and the disk are read in the background (AR-4).
///
/// `remember`: whether this run keeps the file at all; a run that measures itself does not
/// (`--benchmark`), so that one measurement does not depend on another.
pub(crate) fn restore(startup: Startup, remember: bool, cx: &mut App) -> Task<Restored> {
    let paths = startup.paths.as_ref().ok().cloned();
    let named = startup.named.then(|| startup.project.clone());
    let looking = cx.background_spawn(async move { Found::look(paths, named, remember) });
    cx.spawn(async move |cx| {
        let found = looking.await;
        cx.update(|cx| open_found(startup, found, cx))
    })
}

/// What [`restore`] finds on the disk.
struct Found {
    file: Option<PathBuf>,
    read: Read,
    /// What `app.reopen-projects` of the user says.
    reopens: bool,
    /// The real path of the named directory.
    named: Option<PathBuf>,
    /// The projects of the last run that are there, by their real roots, in their order; the ones that are
    /// not.
    there: Vec<PathBuf>,
    gone: Vec<PathBuf>,
}

impl Found {
    fn look(paths: Option<Paths>, named: Option<PathBuf>, remember: bool) -> Self {
        let file = paths.as_ref().filter(|_| remember);
        let file = file.map(|paths| paths.data_dir().join(file::FILE));
        let read = file.as_deref().map_or(Read::Nothing, file::read);
        let reopens = paths
            .as_ref()
            .is_none_or(|paths| reopens(&paths.settings()));
        let named = named.map(|named| projects::real_path(&named));
        let (mut there, mut gone) = (Vec::new(), Vec::new());
        if let (Read::Saved(saved), true) = (&read, reopens) {
            for root in &saved.open {
                match root.canonicalize() {
                    Ok(real) if real.is_dir() && !there.contains(&real) => there.push(real),
                    Ok(real) if real.is_dir() => {}
                    _ => gone.push(root.clone()),
                }
            }
        }
        Self {
            file,
            read,
            reopens,
            named,
            there,
            gone,
        }
    }
}

/// What the settings of the user say about [`REOPEN_PROJECTS`]: on, unless they say off. The setting of a
/// project does not count: which projects open is not for one of them to say, and no project is known yet.
fn reopens(settings: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(settings) else {
        return true;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return true; // the store says what is wrong with it
    };
    let (group, key) = REOPEN_PROJECTS.split_once('.').unwrap_or_default();
    let value = table.get(group).and_then(|group| group.get(key));
    value.and_then(toml::Value::as_bool).unwrap_or(true)
}

fn open_found(startup: Startup, found: Found, cx: &mut App) -> Restored {
    let Found {
        file,
        read,
        reopens,
        named,
        there,
        gone,
    } = found;
    let mut untold = Vec::new();
    let mut saved = Saved::default();
    let mut keeps_file = false;
    let shown = file.as_deref().unwrap_or(Path::new(file::FILE));
    match read {
        Read::Nothing => {}
        Read::Saved(read) => saved = read,
        Read::Newer(version) => {
            keeps_file = true;
            untold.push(newer_file(shown, version));
        }
        Read::Unreadable(reason) => untold.push(unreadable_file(shown, &reason)),
    }
    untold.extend(gone.iter().map(|root| project_gone(root)));
    for error in &untold {
        eprintln!("webcyclone: {}: {}", error.place, error.message);
    }
    if let Some(file) = file {
        install(
            Inner {
                file,
                keeps_file,
                closed: saved.projects.clone(),
                waiting: HashMap::new(),
                places: HashMap::new(),
                active: None,
                untold,
                is_frozen: false,
                written: None,
                writes: Writes::default(),
            },
            cx,
        );
    }

    // The projects to open in their order, and the one in front.
    let mut roots = match reopens {
        true => there,
        false => Vec::new(),
    };
    let front = match &named {
        Some(named) => {
            if !roots.contains(named) {
                roots.push(named.clone());
            }
            named.clone()
        }
        None => {
            let active = saved.active.as_ref().and_then(|active| {
                let real = active.canonicalize().unwrap_or_else(|_| active.clone());
                roots.iter().find(|root| **root == real).cloned()
            });
            match active.or_else(|| roots.first().cloned()) {
                Some(front) => front,
                None => return Restored::Nothing(startup),
            }
        }
    };
    let state_of = |root: &Path| {
        let known = saved.projects.iter().find(|state| state.root == root);
        known
            .cloned()
            .unwrap_or_else(|| ProjectState::new(root.to_owned()))
    };
    // The others start as the named one does, with the files of the same user.
    let mut startups: Vec<Option<Startup>> = roots
        .iter()
        .map(|root| {
            (Some(root) != named.as_ref()).then(|| (startup.another)(&startup, root.clone()))
        })
        .collect();
    if let Some(at) = startups.iter().position(Option::is_none) {
        startups[at] = Some(startup);
    }
    let mut opened = None;
    for (root, startup) in roots.iter().zip(startups) {
        let Some(startup) = startup else {
            continue;
        };
        let state = state_of(root);
        if *root != front {
            open_waiting(startup, state, cx);
            continue;
        }
        let options = placed(
            projects::window_options(&project_title(), cx),
            state.window.as_ref(),
            cx,
        );
        match open_now(startup, WindowFor::New(Box::new(options)), cx) {
            Ok(app) => {
                put_back(&app, state, cx);
                opened = Some(app);
            }
            Err(error) => return Restored::Opened(Box::new(Err(error))),
        }
    }
    let Some(app) = opened else {
        // The one in front is among the ones to open.
        let none = std::io::Error::other("the project in front is not among the open ones");
        return Restored::Opened(Box::new(Err(none.into())));
    };
    // In front of the windows that wait, which opened without taking the focus.
    let here = app.window.window_id();
    if let Some(session) = session(cx) {
        session.borrow_mut().active = Some(here);
    }
    let _ = app
        .window
        .update(cx, |_, window, _| window.activate_window());
    Restored::Opened(Box::new(Ok(app)))
}

/// The title of the window of a project that is put together: the same as before (UI-8). Step 2 of the
/// stage gives the windows the names of their projects.
fn project_title() -> String {
    rust_i18n::t!("application.name").into_owned()
}

fn install(inner: Inner, cx: &mut App) {
    cx.set_global(Session(Rc::new(RefCell::new(inner))));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(INTERVAL).await;
            let goes_on = cx.update(|cx| {
                save(cx);
                session(cx).is_some_and(|session| !session.borrow().is_frozen)
            });
            if !goes_on {
                return;
            }
        }
    })
    .detach();
}

/// Opens the window of a project that waits for the user to look at it: with its name, where it was, and
/// without taking the focus, which would put it together at once.
fn open_waiting(startup: Startup, state: ProjectState, cx: &mut App) {
    let root = state.root.clone();
    let mut options = placed(
        projects::window_options(&name_of(&root), cx),
        state.window.as_ref(),
        cx,
    );
    options.focus = false;
    let shown = root.clone();
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Waiting::new(&shown, window, cx))
    });
    let (window, view) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            eprintln!("webcyclone: project {}: {error:#}", root.display());
            return;
        }
    };
    projects::add_waiting(window, root, cx);
    if let Some(session) = session(cx) {
        let pending = Pending { startup, state };
        session
            .borrow_mut()
            .waiting
            .insert(window.window_id(), pending);
    }
    let _ = window.update(cx, |_, window, cx| {
        follow(&view, window, cx);
        window.on_window_should_close(cx, |window, cx| {
            projects::close_button(window, cx);
            false
        });
    });
}

/// Puts the project of a window that waits together in it, as it was left (REL-3): the window is in front
/// for the first time. Nothing when the window does not wait.
pub(crate) fn build(window: AnyWindowHandle, cx: &mut App) -> Option<Application> {
    let pending = session(cx)?
        .borrow_mut()
        .waiting
        .remove(&window.window_id())?;
    let Pending { startup, state } = pending;
    let root = state.root.clone();
    match open_now(startup, WindowFor::Waiting(window), cx) {
        Ok(app) => {
            put_back(&app, state, cx);
            Some(app)
        }
        Err(error) => {
            eprintln!("webcyclone: project {}: {error:#}", root.display());
            None
        }
    }
}

/// The options of the window of a project that opens: where its window was when it was closed, if it was.
pub(crate) fn options_for(root: &Path, cx: &App) -> WindowOptions {
    let options = projects::window_options(&project_title(), cx);
    let Some(session) = session(cx) else {
        return options;
    };
    let session = session.borrow();
    let known = session.closed.iter().find(|state| state.root == root);
    let place = known.and_then(|state| state.window.clone());
    drop(session);
    placed(options, place.as_ref(), cx)
}

/// A project opened another way than at the start (Open Project, `open_project`) is the way it was left
/// when it was closed, if it was (REL-3).
pub(crate) fn opened(app: &Application, root: &Path, cx: &mut App) {
    let Some(session) = session(cx) else {
        return;
    };
    let known = session
        .borrow()
        .closed
        .iter()
        .find(|state| state.root == root)
        .cloned();
    put_back(
        app,
        known.unwrap_or_else(|| ProjectState::new(root.to_owned())),
        cx,
    );
}

/// The tool windows and the tabs as they were left, and from now on the window says where it is.
fn put_back(app: &Application, state: ProjectState, cx: &mut App) {
    let (main_window, tabs) = (app.main_window.clone(), app.tabs.clone());
    let _ = app.window.update(cx, |_, window, cx| {
        main_window.update(cx, |main_window, cx| {
            main_window.restore_places(&state.places, window, cx);
        });
        EditorTabs::reopen(&tabs, state.tabs, window, cx);
        follow(&main_window, window, cx);
    });
    let untold = session(cx).map(|session| std::mem::take(&mut session.borrow_mut().untold));
    app.messages.not_used(untold.unwrap_or_default());
}

/// Remembers where the window is, now and whenever it moves or changes its size, and when it is the one in
/// front.
fn follow<T: 'static>(view: &Entity<T>, window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    record_place(here, window, cx);
    view.update(cx, |_, cx| {
        cx.observe_window_bounds(window, move |_, window, cx| record_place(here, window, cx))
            .detach();
        cx.observe_window_activation(window, move |_, window, cx| {
            if window.is_window_active()
                && let Some(session) = session(cx)
            {
                session.borrow_mut().active = Some(here);
            }
        })
        .detach();
    });
}

/// A window in full screen keeps the place it had before.
fn record_place(here: WindowId, window: &Window, cx: &App) {
    let WindowBounds::Windowed(bounds) = window.window_bounds() else {
        return;
    };
    let Some(session) = session(cx) else {
        return;
    };
    let display = window.display(cx).and_then(|display| display.uuid().ok());
    let place = WindowPlace {
        // The size of what it shows: GPUI opens a window of that size, the frame is around it.
        bounds: Bounds::new(bounds.origin, window.viewport_size()),
        display: display.map(|display| display.to_string()),
    };
    session.borrow_mut().places.insert(here, place);
}

/// Where a window opens: where it was, on the display it was on; on the main one when that one is not
/// there. A window that does not fit is moved, and made smaller if it has to be, so that it is whole in
/// the part of the display that windows may take.
fn placed(mut options: WindowOptions, place: Option<&WindowPlace>, cx: &App) -> WindowOptions {
    let Some(place) = place else {
        return options;
    };
    let displays = cx.displays();
    let same = displays.iter().find(|display| {
        let id = display.uuid().ok().map(|id| id.to_string());
        id.is_some() && id == place.display
    });
    let Some(display) = same.cloned().or_else(|| cx.primary_display()) else {
        return options;
    };
    let (whole, free) = (display.bounds(), display.visible_bounds());
    let free = Bounds::new(free.origin - whole.origin, free.size);
    options.window_bounds = Some(WindowBounds::Windowed(fit(place.bounds, free)));
    options.display_id = Some(display.id());
    options
}

/// `bounds` moved into `area`, and made smaller if they are bigger than it.
fn fit(bounds: Bounds<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let size = size(
        bounds.size.width.min(area.size.width),
        bounds.size.height.min(area.size.height),
    );
    let mut origin = bounds.origin;
    origin.x = origin.x.min(area.right() - size.width).max(area.left());
    origin.y = origin.y.min(area.bottom() - size.height).max(area.top());
    Bounds::new(origin, size)
}

/// How a project that is closed was left, for when it is opened again; it is not among the open ones from
/// now on.
pub(crate) fn closing(window: WindowId, cx: &App) {
    let Some(session) = session(cx) else {
        return;
    };
    if session.borrow().is_frozen {
        return;
    }
    let pending = session.borrow_mut().waiting.remove(&window);
    let state = match pending {
        Some(pending) => Some(pending.state),
        None => projects::project_of(window, cx).map(|app| {
            let session = session.borrow();
            capture(&app, session.places.get(&window), cx)
        }),
    };
    let mut session = session.borrow_mut();
    session.places.remove(&window);
    if session.active == Some(window) {
        session.active = None;
    }
    if let Some(state) = state {
        session.closed.retain(|known| known.root != state.root);
        session.closed.insert(0, state);
    }
}

/// The application quits: the file gets what is open now, and nothing after that. Closed when the write
/// ends.
pub(crate) fn quitting(cx: &mut App) -> Option<Receiver<()>> {
    let session = session(cx)?;
    if !session.borrow().is_frozen {
        save(cx);
        session.borrow_mut().is_frozen = true;
    }
    session.borrow().writes.last.clone()
}

/// Writes the file in the background when what is open is not what was written.
fn save(cx: &mut App) {
    let Some(session) = session(cx) else {
        return;
    };
    let text = {
        let inner = session.borrow();
        if inner.is_frozen || inner.keeps_file {
            return;
        }
        file::text(&snapshot(&inner, cx))
    };
    let mut inner = session.borrow_mut();
    if inner.written.as_deref() == Some(text.as_str()) {
        return;
    }
    inner.written = Some(text.clone());
    inner.writes.started += 1;
    let (number, done, file) = (
        inner.writes.started,
        inner.writes.done.clone(),
        inner.file.clone(),
    );
    let (end, ended) = async_channel::bounded::<()>(1);
    inner.writes.last = Some(ended);
    drop(inner);
    cx.background_spawn(async move {
        let mut last = done.lock().unwrap_or_else(PoisonError::into_inner);
        if *last < number {
            if let Err(error) = file::write(&file, &text) {
                eprintln!(
                    "webcyclone: file {}: the open projects cannot be remembered: {error}",
                    file.display()
                );
            }
            *last = number;
        }
        drop(end);
    })
    .detach();
}

/// What is open now and how, and how the closed projects were left.
fn snapshot(inner: &Inner, cx: &App) -> Saved {
    let mut open: Vec<(WindowId, ProjectState)> = Vec::new();
    for shown in projects::project_windows(cx) {
        let here = shown.window.window_id();
        let place = inner.places.get(&here);
        let state = match &shown.application {
            Some(app) => capture(app, place, cx),
            None => match inner.waiting.get(&here) {
                Some(pending) => ProjectState {
                    window: place.cloned().or_else(|| pending.state.window.clone()),
                    ..pending.state.clone()
                },
                None => continue,
            },
        };
        if !open.iter().any(|(_, known)| known.root == state.root) {
            open.push((here, state));
        }
    }
    let active = inner.active.and_then(|active| {
        let found = open.iter().find(|(here, _)| *here == active);
        found.map(|(_, state)| state.root.clone())
    });
    let roots: Vec<PathBuf> = open.iter().map(|(_, state)| state.root.clone()).collect();
    let closed = inner
        .closed
        .iter()
        .filter(|state| !roots.contains(&state.root));
    let projects = open.into_iter().map(|(_, state)| state);
    Saved {
        active: active.or_else(|| roots.first().cloned()),
        open: roots.clone(),
        projects: projects
            .chain(closed.cloned())
            .take(file::REMEMBERED)
            .collect(),
    }
}

/// How a project that is put together is now.
fn capture(app: &Application, place: Option<&WindowPlace>, cx: &App) -> ProjectState {
    let root = app.paths.real_root().unwrap_or(app.paths.root());
    ProjectState {
        root: root.to_owned(),
        tabs: app.tabs.read(cx).places(cx),
        places: app.main_window.read(cx).place_states(cx),
        window: place.cloned(),
    }
}

/// The name of a project: the name of its directory.
pub(crate) fn name_of(root: &Path) -> String {
    let name = root.file_name().unwrap_or(root.as_os_str());
    name.to_string_lossy().into_owned()
}

fn project_gone(root: &Path) -> ApiError {
    ApiError {
        code: "app.project-gone".into(),
        place: format!("project {}", root.display()),
        message: "it was open when WebCyclone quit, and the directory is not there any more; it is not opened".into(),
        expected: "the directory of a project".into(),
        fix: "if the directory is somewhere else now, open it from there".into(),
    }
}

fn unreadable_file(file: &Path, reason: &str) -> ApiError {
    ApiError {
        code: "app.session-unreadable".into(),
        place: format!("file {}", file.display()),
        message: format!(
            "the projects that were open cannot be read: {reason}; none of them is opened, and the file is written anew"
        ),
        expected: "the file that WebCyclone writes when it quits".into(),
        fix: "open the projects again; nothing else is needed".into(),
    }
}

fn newer_file(file: &Path, version: i64) -> ApiError {
    ApiError {
        code: "app.session-newer".into(),
        place: format!("file {}", file.display()),
        message: format!(
            "a newer WebCyclone wrote it (version {version} of the file); the projects in it are not opened, and this WebCyclone does not write over it"
        ),
        expected: format!("version {} of the file", file::VERSION),
        fix: "use the newer WebCyclone, or delete the file to start anew".into(),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px};

    use super::*;

    /// REL-3: a window that fits stays where it was; one beyond the edge is moved in, one bigger than the
    /// display is made smaller.
    #[test]
    fn rel3_a_window_opens_whole_on_the_display() {
        let area = Bounds::new(point(px(0.), px(25.)), size(px(1920.), px(1055.)));
        let at = |x: f32, y: f32, width: f32, height: f32| {
            Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
        };
        assert_eq!(
            fit(at(100., 200., 800., 600.), area),
            at(100., 200., 800., 600.)
        );
        assert_eq!(
            fit(at(1500., 900., 800., 600.), area),
            at(1120., 480., 800., 600.)
        );
        assert_eq!(
            fit(at(-3000., -50., 800., 600.), area),
            at(0., 25., 800., 600.)
        );
        assert_eq!(
            fit(at(10., 10., 4000., 3000.), area),
            at(0., 25., 1920., 1055.)
        );
    }
}
