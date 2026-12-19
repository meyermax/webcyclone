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
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global, Pixels, Result, Task,
    WeakEntity, Window, WindowBounds, WindowId, WindowOptions, size,
};
use rust_i18n::t;
use webcyclone_core::{
    Paths, Registry, TrustLevel,
    api::{errors::ApiError, tool_windows::ToolWindow},
    writes::{self, Patience},
};
use webcyclone_editor::{EditorTabs, TabPlace};
use webcyclone_ui::{TreeState, alive::Alive};

pub(crate) use file::WindowPlace;
pub use waiting::{WAITING_ID, WAITING_RETRY_ID};

use self::{
    file::{ProjectState, Read, Saved},
    waiting::Waiting,
};
use crate::{
    active_project,
    application::{Application, Startup, open_now},
    open,
    projects::{self, Directory, WindowFor, process},
    tabs, welcome,
};

/// The setting that decides whether the start opens the projects of the last run (decision 11 of the plan).
pub const REOPEN_PROJECTS: &str = "app.reopen-projects";

/// How often the projects are looked at, and so how late the file has what changed: the caret moves many
/// times a second, a write a second would be one for every step of the user. Two seconds lose little after
/// a crash, and the look itself is a few reads of memory.
pub(crate) const INTERVAL: Duration = Duration::from_secs(2);

/// The carets and the scroll of the tabs alone are written at most this often (docs/decisions/0041, 0047):
/// they change at every step of the user, and every write makes a file and renames it onto the set — 1800
/// times an hour of typing with the look of two seconds. What else changes (projects, tabs, the tab and the
/// project in front, tool windows, the place of a window) is written at the next look, with the carets as
/// they are then; so is everything when the application quits, and at the first look after it went behind
/// other applications.
pub(crate) const CARETS_INTERVAL: Duration = Duration::from_secs(60);

/// The directories named at the start (UI-8): they open in front of the projects of the last run.
#[derive(Default)]
pub(crate) struct Named {
    /// The directory of the command line: opened as a project whatever is there, as before.
    pub command_line: Option<PathBuf>,
    /// What the system sent before the application finished launching: only a directory opens.
    pub from_the_system: Vec<PathBuf>,
    /// What the system sent that is not a file: the user is told.
    pub refused: Vec<ApiError>,
}

/// What [`restore`] opened.
pub(crate) enum Restored {
    /// The project in front, the others behind it; or why the one in front could not be opened (`start`).
    Opened(Box<Result<Application>>),
    /// Nothing: no directory was named, and no project of the last run is opened.
    Nothing,
    /// The projects of the last run wait in their windows: none was looked at within [`LOOK_LIMIT`]. The one
    /// that was in front is in front and looks again.
    Waits,
}

struct Session(Rc<RefCell<Inner>>);

impl Global for Session {}

/// What the user is to be told in the first project that opens, or in the window without a project: what
/// of the last run and of the named directories is not opened. Also when the run keeps no file.
#[derive(Default)]
struct Untold(Vec<ApiError>);

impl Global for Untold {}

struct Inner {
    file: PathBuf,
    /// A newer WebCyclone wrote the file, or it was not read in time: it stays as it is.
    keeps_file: bool,
    /// The lock of the file that says this process keeps the set (docs/decisions/0044): held while it runs,
    /// let go after the last write when it quits.
    owner: Option<std::fs::File>,
    /// How the projects that are not open were left, the most recent first.
    closed: Vec<ProjectState>,
    /// The projects whose windows wait for the user to look at them.
    waiting: HashMap<WindowId, Pending>,
    /// Where each window of a project is: only the window knows it, so it says when it moves.
    places: HashMap<WindowId, WindowPlace>,
    /// How a project whose tabs are still being opened again was left: what the set keeps of it until
    /// they are open (docs/decisions/0044).
    restoring: HashMap<WindowId, ProjectState>,
    /// The tabs of a project that could not be read again for another reason than that their file is gone
    /// (a disk that is away): kept in the set for the next run.
    kept: HashMap<WindowId, Vec<TabPlace>>,
    /// The window of a project that was in front last.
    active: Option<WindowId>,
    /// The application quits: what is open now is what the next run opens.
    is_frozen: bool,
    /// What was written last, not to write the same again.
    written: Option<String>,
    /// The same without the carets and the scroll of the tabs, and when it was written: carets alone wait
    /// for [`CARETS_INTERVAL`].
    written_shape: Option<String>,
    written_at: Option<std::time::Instant>,
    /// The height of the title of a window of a project above what it shows, without a bar of tabs.
    title_height: Option<Pixels>,
    /// The number of the last failed write that was looked at: then the pause before the next try grew.
    failure_seen: u64,
    /// How many looks are left out before the next try after a failure, and how many the next pause has.
    skipped: u32,
    pause: u32,
    writes: Writes,
}

/// The longest pause between two tries of a write that fails, in looks of [`INTERVAL`]: a minute. A try
/// costs a call of the system, and a program that protects the machine may count the refused ones
/// (docs/decisions/0047).
pub(crate) const LONGEST_PAUSE: u32 = 30;

/// Why the last write failed.
#[derive(Clone)]
struct Failed {
    /// Of the write.
    number: u64,
    reason: String,
    failure: webcyclone_core::writes::Failure,
}

/// A project that waits to be put together.
struct Pending {
    startup: Startup,
    state: ProjectState,
    /// What its window shows.
    view: WeakEntity<Waiting>,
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
    /// Why the last write failed, until a write works: the main thread says it and tries again later.
    failed: Arc<Mutex<Option<Failed>>>,
}

fn session(cx: &App) -> Option<Rc<RefCell<Inner>>> {
    cx.try_global::<Session>().map(|session| session.0.clone())
}

/// How long the start waits for what it reads before it opens its windows (AR-4, docs/decisions/0044): the
/// file of the set, the settings of the user, the named directories and the directories of the projects of
/// the last run. Each is read on its own, so one that does not answer — a network volume that hangs, a disk
/// that is asleep — does not hold the others. On this machine all of it takes a few milliseconds (the record
/// has the numbers); a second is far beyond that and still a start the user sees as one. What is not read
/// by then is said, and nothing of the set is lost: a project not looked at waits in its window, a set not
/// read is not written over.
pub(crate) const LOOK_LIMIT: Duration = Duration::from_secs(1);

/// Opens what the last run left open and what the start names, as the start does it (decisions 5–7 of the
/// plan): the projects of the last run in their order, the one that was in front in front; the named
/// directories after them, or where they were if they are among them, and the last one in front. The one in
/// front and the named ones are put together at once, the others when they are first looked at. With
/// `app.reopen-projects` off in the settings of the user nothing of the last run is opened but how a project
/// that is opened was left. The file and the disk are read in the background (AR-4), for
/// [`LOOK_LIMIT`] at most. The process is started: its files of the user and the way it starts a project are
/// the ones of the projects.
///
/// `remember`: whether this run keeps the file at all; a run that measures itself does not
/// (`--benchmark`), so that one measurement does not depend on another. Nor does a run that finds the set
/// kept by another WebCyclone that runs (docs/decisions/0044): it opens only the named directories.
pub(crate) fn restore(named: Named, remember: bool, cx: &mut App) -> Task<Restored> {
    let paths = process(cx).user;
    let Named {
        command_line,
        from_the_system,
        refused,
    } = named;
    cx.default_global::<Untold>().0.extend(refused);
    let mut given: Vec<Given> = Vec::new();
    given.extend(command_line.map(|path| Given {
        path,
        from_the_system: false,
    }));
    given.extend(from_the_system.into_iter().map(|path| Given {
        path,
        from_the_system: true,
    }));
    let file = paths.as_ref().filter(|_| remember);
    let file = file.map(|paths| paths.data_dir().join(file::FILE));
    let settings = paths.as_ref().map(Paths::settings);
    let looking = look(file, settings, given, cx);
    cx.spawn(async move |cx| {
        let found = looking.await;
        cx.update(|cx| open_found(found, cx))
    })
}

/// A directory named at the start: the one of the command line opens whatever is there, as before; one the
/// system sent opens if it is a directory.
struct Given {
    path: PathBuf,
    from_the_system: bool,
}

/// What one part of the look found.
enum Looked {
    /// The file of the set, and whether this process keeps it.
    Set(Read, file::Owner),
    /// What `app.reopen-projects` of the user says.
    Reopens(bool),
    /// A named directory: where it really is, or why it is not opened.
    Named(usize, Result<Directory, ApiError>),
    /// A project of the last run: its directory, or `None` when it is not there any more.
    Root(usize, Option<Directory>),
    /// [`LOOK_LIMIT`] is over.
    Deadline,
}

/// Reads each part in the background, the directories of the set once the set is read, and ends when all
/// are read or when [`LOOK_LIMIT`] is over.
fn look(
    file: Option<PathBuf>,
    settings: Option<PathBuf>,
    given: Vec<Given>,
    cx: &mut App,
) -> Task<Found> {
    let (sent, events) = async_channel::unbounded::<Looked>();
    let send = |looked: Looked, sent: &async_channel::Sender<Looked>| {
        // The look may be over: then nobody listens.
        let _ = sent.try_send(looked);
    };
    if let Some(file) = file.clone() {
        let sent = sent.clone();
        cx.background_spawn(async move {
            let owner = file::own(&file);
            let read = match owner {
                file::Owner::Other(_) => Read::Nothing,
                file::Owner::Mine(_) => file::read(&file),
            };
            send(Looked::Set(read, owner), &sent);
        })
        .detach();
    }
    if let Some(settings) = settings.clone() {
        let sent = sent.clone();
        cx.background_spawn(async move { send(Looked::Reopens(reopens(&settings)), &sent) })
            .detach();
    }
    for (at, given) in given.iter().enumerate() {
        let (path, from_the_system, sent) =
            (given.path.clone(), given.from_the_system, sent.clone());
        cx.background_spawn(async move {
            let found = match (from_the_system, std::fs::metadata(&path)) {
                (false, _) => Ok(projects::directory(&path)),
                (true, Ok(found)) if found.is_dir() => Ok(projects::directory(&path)),
                (true, Ok(_)) => Err(open::not_opened(&path, None)),
                (true, Err(error)) => Err(open::not_opened(&path, Some(error))),
            };
            send(Looked::Named(at, found), &sent);
        })
        .detach();
    }
    let deadline = cx.background_executor().timer(LOOK_LIMIT);
    let late = sent.clone();
    cx.background_spawn(async move {
        deadline.await;
        send(Looked::Deadline, &late);
    })
    .detach();
    let mut looking = Looking::new(file, settings.is_some(), given);
    cx.spawn(async move |cx| {
        while !looking.is_done() {
            let Ok(looked) = events.recv().await else {
                break;
            };
            if let Looked::Deadline = looked {
                break;
            }
            for (at, root) in looking.take(looked) {
                let sent = sent.clone();
                let checking = async move {
                    let found = root.canonicalize().ok().filter(|real| real.is_dir());
                    let found = found.map(|real| projects::directory(&real));
                    send(Looked::Root(at, found), &sent);
                };
                cx.background_executor().spawn(checking).detach();
            }
        }
        looking.found()
    })
}

/// What the look has so far.
struct Looking {
    file: Option<PathBuf>,
    set: Option<(Read, file::Owner)>,
    has_settings: bool,
    reopens: Option<bool>,
    given: Vec<Given>,
    named: Vec<Option<Result<Directory, ApiError>>>,
    /// The projects of the last run, once the set is read, each with what was found of it.
    roots: Vec<(PathBuf, Option<Option<Directory>>)>,
}

impl Looking {
    fn new(file: Option<PathBuf>, has_settings: bool, given: Vec<Given>) -> Self {
        let named = given.iter().map(|_| None).collect();
        Self {
            file,
            set: None,
            has_settings,
            reopens: None,
            given,
            named,
            roots: Vec::new(),
        }
    }

    /// Takes what a part found; the directories of the set to look at, once it is read.
    fn take(&mut self, looked: Looked) -> Vec<(usize, PathBuf)> {
        match looked {
            Looked::Set(read, owner) => {
                if let Read::Saved(saved) = &read {
                    self.roots = saved.open.iter().map(|root| (root.clone(), None)).collect();
                }
                self.set = Some((read, owner));
                let roots = self.roots.iter().enumerate();
                return roots.map(|(at, (root, _))| (at, root.clone())).collect();
            }
            Looked::Reopens(reopens) => self.reopens = Some(reopens),
            Looked::Named(at, found) => {
                if let Some(named) = self.named.get_mut(at) {
                    *named = Some(found);
                }
            }
            Looked::Root(at, found) => {
                if let Some((_, root)) = self.roots.get_mut(at) {
                    *root = Some(found);
                }
            }
            Looked::Deadline => {}
        }
        Vec::new()
    }

    fn is_done(&self) -> bool {
        let set = self.file.is_none() || self.set.is_some();
        let settings = !self.has_settings || self.reopens.is_some();
        let named = self.named.iter().all(Option::is_some);
        // The directories of the set count only if they are opened.
        let roots =
            self.reopens == Some(false) || self.roots.iter().all(|(_, root)| root.is_some());
        set && settings && named && roots
    }

    /// What was found, and what is said about what was not, by [`LOOK_LIMIT`] if it is over.
    fn found(self) -> Found {
        let seconds = LOOK_LIMIT.as_secs().to_string();
        let mut found = Found {
            file: self.file.clone(),
            reopens: true,
            ..Found::default()
        };
        match (self.file, self.set) {
            (None, _) => {}
            (Some(file), None) => {
                found.set_late = true;
                found.untold.push(late_file(&file, &seconds));
            }
            (Some(_), Some((read, owner))) => {
                found.read = read;
                match owner {
                    file::Owner::Mine(handle) => found.owner = handle,
                    file::Owner::Other(lock) => {
                        found.file = None;
                        found.untold.push(kept_by_another(&lock));
                    }
                }
            }
        }
        match self.reopens {
            Some(reopens) => found.reopens = reopens,
            None if self.has_settings => found.untold.push(late_settings(&seconds)),
            None => {}
        }
        for (given, named) in self.given.into_iter().zip(self.named) {
            match named {
                Some(Ok(directory)) => found.named.push((given.path, directory)),
                Some(Err(error)) => found.untold.push(error),
                // The command line opens its directory whatever is there, as before.
                None if !given.from_the_system => {
                    let real = std::path::absolute(&given.path).unwrap_or(given.path.clone());
                    let directory = Directory {
                        real,
                        identity: None,
                    };
                    found.named.push((given.path, directory));
                }
                None => found.untold.push(late_named(&given.path, &seconds)),
            }
        }
        if found.reopens && matches!(found.read, Read::Saved(_)) {
            for (root, looked) in self.roots {
                match looked {
                    Some(Some(directory)) => {
                        let identity = directory.identity;
                        let known = found.there.iter().any(|(_, other)| {
                            other
                                .as_ref()
                                .is_some_and(|other| other.is(&directory.real, identity))
                        });
                        if !known {
                            found.there.push((directory.real.clone(), Some(directory)));
                        }
                    }
                    Some(None) => found.gone.push(root),
                    None => {
                        found.untold.push(late_project(&root, &seconds));
                        found.there.push((root, None));
                    }
                }
            }
        }
        found
    }
}

/// What [`restore`] finds on the disk within [`LOOK_LIMIT`].
#[derive(Default)]
struct Found {
    /// The file of the set, when this run keeps it.
    file: Option<PathBuf>,
    read: Read,
    /// The lock that says this process keeps the set, while it runs.
    owner: Option<std::fs::File>,
    /// The file was not read in time: this run does not write over it.
    set_late: bool,
    /// What `app.reopen-projects` of the user says.
    reopens: bool,
    /// The named directories as given, each with where it really is, in their order.
    named: Vec<(PathBuf, Directory)>,
    /// The projects of the last run that are there, by their real roots, in their order, with their
    /// directories; `None` for one that was not looked at in time. The ones that are not there.
    there: Vec<(PathBuf, Option<Directory>)>,
    gone: Vec<PathBuf>,
    /// What the user is told: directories of the system that are not opened, what was not read in time.
    untold: Vec<ApiError>,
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

/// How a project opens at the start: a project of the last run waits, or is the one in front; a named
/// directory is put together, and the user opened it.
enum Role {
    Waits,
    InFront,
    Named(PathBuf),
}

fn open_found(found: Found, cx: &mut App) -> Restored {
    let Found {
        file,
        read,
        owner,
        set_late,
        reopens,
        named,
        there,
        gone,
        untold,
    } = found;
    let mut untold = untold;
    let mut saved = Saved::default();
    let mut keeps_file = set_late;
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
    cx.default_global::<Untold>().0.extend(untold);
    if let Some(file) = file {
        install(
            Inner {
                file,
                keeps_file,
                owner,
                closed: saved.projects.clone(),
                waiting: HashMap::new(),
                places: HashMap::new(),
                restoring: HashMap::new(),
                kept: HashMap::new(),
                active: None,
                is_frozen: false,
                written: None,
                written_shape: None,
                written_at: None,
                title_height: None,
                failure_seen: 0,
                skipped: 0,
                pause: 1,
                writes: Writes::default(),
            },
            cx,
        );
    }

    // The projects to open in their order, each with its directory (`None`: not looked at in time) and
    // what it is at the start.
    let mut roots: Vec<(PathBuf, Option<Directory>, Role)> = match reopens {
        true => there
            .into_iter()
            .map(|(root, directory)| (root, directory, Role::Waits))
            .collect(),
        false => Vec::new(),
    };
    // A directory named twice opens once.
    for (given, directory) in named {
        let known = roots.iter_mut().find(|(root, found, _)| {
            directory.is(root, found.as_ref().and_then(|found| found.identity))
        });
        match known {
            Some((_, found, role)) => {
                *role = Role::Named(given);
                *found = Some(directory);
            }
            None => roots.push((directory.real.clone(), Some(directory), Role::Named(given))),
        }
    }
    let last_named = roots
        .iter()
        .rposition(|(_, _, role)| matches!(role, Role::Named(_)));
    let front = match last_named {
        Some(front) => front,
        None => {
            // The one that was in front, if it was looked at in time; else the first one that was.
            let looked = |at: &usize| roots[*at].1.is_some();
            let active = saved
                .active
                .as_ref()
                .and_then(|active| roots.iter().position(|(root, _, _)| root == active));
            let checked = active
                .filter(looked)
                .or_else(|| (0..roots.len()).find(looked));
            match checked {
                Some(front) => {
                    roots[front].2 = Role::InFront;
                    front
                }
                // None was looked at in time: the one in front waits too, in front.
                None => match active.or_else(|| (!roots.is_empty()).then_some(0)) {
                    Some(front) => front,
                    None => return Restored::Nothing,
                },
            }
        }
    };
    let state_of = |root: &Path| {
        let known = saved.projects.iter().find(|state| state.root == root);
        known
            .cloned()
            .unwrap_or_else(|| ProjectState::new(root.to_owned()))
    };
    let opening = process(cx).opening;
    let mut in_front: Option<Application> = None;
    let mut waits_in_front: Option<AnyWindowHandle> = None;
    // The tabs of one window, made at the end (UI-8, docs/decisions/0043).
    tabs::begin_gathering(cx);
    for (at, (root, directory, role)) in roots.into_iter().enumerate() {
        let state = state_of(&root);
        let looked = directory.is_some();
        let directory = directory.unwrap_or_else(|| Directory {
            real: root.clone(),
            identity: None,
        });
        // Opened meanwhile another way, such as a directory the system sent while the start looked.
        if let Some((window, app)) = projects::with_directory(&directory, cx) {
            if at == front {
                match app.or_else(|| build(window, cx)) {
                    Some(app) => in_front = Some(app),
                    None => waits_in_front = Some(window),
                }
            }
            continue;
        }
        let (startup, remember) = match role {
            Role::Waits | Role::InFront if !looked => {
                let window = open_waiting(opening(root), state, directory, cx);
                if at == front {
                    waits_in_front = window;
                }
                continue;
            }
            Role::Waits => {
                open_waiting(opening(root), state, directory, cx);
                continue;
            }
            Role::InFront => (opening(root.clone()), false),
            Role::Named(given) => (opening(given), true),
        };
        let place = state.window.clone();
        match open_now(startup, WindowFor::New { place, remember }, cx) {
            Ok(app) => {
                projects::know(app.window.window_id(), directory, cx);
                put_back(&app, state, cx);
                if at == front {
                    in_front = Some(app);
                }
            }
            Err(error) if at == front => {
                tabs::gather(None, cx);
                return Restored::Opened(Box::new(Err(error)));
            }
            Err(error) => {
                let place = format!("project {}", root.display());
                eprintln!("webcyclone: {place}: {error:#}");
            }
        }
    }
    let shown = in_front.as_ref().map(|app| app.window).or(waits_in_front);
    tabs::gather(shown, cx);
    let Some(app) = in_front else {
        // Not looked at in time: its window comes to the front and looks again (`show`).
        if let Some(window) = waits_in_front {
            if let Some(session) = session(cx) {
                session.borrow_mut().active = Some(window.window_id());
            }
            let _ = window.update(cx, |_, window, _| window.activate_window());
            return Restored::Waits;
        }
        // The one in front is among the ones to open.
        let none = std::io::Error::other(t!("session.no_front").into_owned());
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

/// What the user is to be told with what is not opened: what went wrong before the projects of the start
/// were looked at, such as a file of the data that could not move (docs/decisions/0073).
pub(crate) fn tell_later(errors: Vec<ApiError>, cx: &mut App) {
    cx.default_global::<Untold>().0.extend(errors);
}

fn take_untold(cx: &mut App) -> Vec<ApiError> {
    match cx.has_global::<Untold>() {
        true => std::mem::take(&mut cx.global_mut::<Untold>().0),
        false => Vec::new(),
    }
}

/// Tells the user what is not opened, if nobody was told yet: in the project in front, else in the window
/// without a project, which opens if it is not there.
pub(crate) fn tell_untold(cx: &mut App) {
    let untold = take_untold(cx);
    if untold.is_empty() {
        return;
    }
    match active_project(cx) {
        Some(app) => app.messages.not_used(untold),
        None => {
            welcome::open_without_project(cx);
            for error in untold {
                welcome::tell(error, cx);
            }
        }
    }
}

fn install(inner: Inner, cx: &mut App) {
    cx.set_global(Session(Rc::new(RefCell::new(inner))));
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(INTERVAL).await;
            if !alive.is_alive() {
                return;
            }
            let goes_on = cx.update(|cx| {
                save(false, cx);
                session(cx).is_some_and(|session| !session.borrow().is_frozen)
            });
            if !goes_on {
                return;
            }
        }
    })
    .detach();
}

/// Opens the window of a project that waits for the user to look at it: with the title of the project, where
/// it was, and without taking the focus, which would put it together at once.
fn open_waiting(
    startup: Startup,
    state: ProjectState,
    directory: Directory,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let root = state.root.clone();
    let open_roots = projects::roots_in_open_order(cx).into_iter();
    let mut roots: Vec<PathBuf> = open_roots.map(|(_, root)| root).collect();
    roots.push(root.clone());
    let title = tabs::titles(&roots).pop().unwrap_or_default();
    let mut options = placed(
        projects::window_options(&title, cx),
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
            return None;
        }
    };
    projects::add_waiting(window, directory, cx);
    if let Some(session) = session(cx) {
        let pending = Pending {
            startup,
            state,
            view: view.downgrade(),
        };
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
    Some(window)
}

/// The window of a project that waits is in front (REL-3): its directory is looked at in the background
/// (AR-4), and the project is put together in it if the directory is there. If it is not — a disk that is
/// away — the window says so and offers to try again; the project keeps waiting, and the set keeps how it
/// was left (docs/decisions/0044).
pub(crate) fn show(window: AnyWindowHandle, cx: &mut App) {
    let Some(inner) = session(cx) else {
        return;
    };
    let root = {
        let inner = inner.borrow();
        let pending = inner.waiting.get(&window.window_id());
        pending.map(|pending| pending.state.root.clone())
    };
    let Some(root) = root else {
        return;
    };
    let looking = cx.background_spawn(async move {
        // Where it really is too: the same directory may be open by another name (docs/decisions/0044).
        std::fs::read_dir(&root).map(|_| projects::directory(&root))
    });
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        let found = looking.await;
        if !alive.is_alive() {
            return;
        }
        cx.update(|cx| match found {
            Ok(directory) => {
                projects::know(window.window_id(), directory, cx);
                build(window, cx);
            }
            Err(error) => {
                let view = {
                    let inner = inner.borrow();
                    let pending = inner.waiting.get(&window.window_id());
                    pending.map(|pending| pending.view.clone())
                };
                if let Some(view) = view {
                    let reason = error.to_string();
                    let _ = view.update(cx, |view, cx| view.unreachable(reason, cx));
                }
            }
        });
    })
    .detach();
}

/// Puts the project of a window that waits together in it, as it was left (REL-3): the window is in front
/// for the first time and its directory is there ([`show`]). Nothing when the window does not wait.
pub(crate) fn build(window: AnyWindowHandle, cx: &mut App) -> Option<Application> {
    let here = window.window_id();
    if !session(cx)?.borrow().waiting.contains_key(&here) {
        return None;
    }
    // The same directory is open already, by another name that the start could not look at in time: this
    // window goes, its tabs open there, and that project comes to the front (docs/decisions/0044).
    if let Some((other, app)) = projects::same_directory_elsewhere(here, cx) {
        let pending = session(cx)?.borrow_mut().waiting.remove(&here)?;
        // Gone first: the other one, if it waits too, must not find this one.
        projects::forget(here, cx);
        let app = app.or_else(|| build(other, cx));
        if let Some(app) = &app {
            let tabs = app.tabs.clone();
            let _ = app.window.update(cx, |_, window, cx| {
                EditorTabs::reopen(&tabs, pending.state.tabs, window, cx).detach();
            });
        }
        tabs::activate_window(other, cx);
        return app;
    }
    let pending = session(cx)?.borrow_mut().waiting.remove(&here)?;
    let Pending { startup, state, .. } = pending;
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

/// Whether the tabs of the project of the window are still being opened again (REL-3): what its editor has is not all
/// it will have.
pub(crate) fn is_restoring(window: WindowId, cx: &App) -> bool {
    session(cx).is_some_and(|session| session.borrow().restoring.contains_key(&window))
}

/// Where the window of a project that opens was when it was closed, if that is known.
pub(crate) fn place_of(root: &Path, cx: &App) -> Option<WindowPlace> {
    let session = session(cx)?;
    let session = session.borrow();
    let known = session.closed.iter().find(|state| state.root == root);
    known.and_then(|state| state.window.clone())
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

/// The tool windows and the tabs as they were left, and from now on the window says where it is. Until the
/// tabs are open again the set keeps the state they come from: quitting, closing the project or the write
/// every [`INTERVAL`] meanwhile do not replace it with what is open so far (docs/decisions/0044).
fn put_back(app: &Application, state: ProjectState, cx: &mut App) {
    let here = app.window.window_id();
    if let Some(session) = session(cx) {
        session.borrow_mut().restoring.insert(here, state.clone());
    }
    let (main_window, tabs) = (app.main_window.clone(), app.tabs.clone());
    let reopening = app.window.update(cx, |_, window, cx| {
        main_window.update(cx, |main_window, cx| {
            main_window.restore_places(&state.places, &state.windows, window, cx);
            main_window.restore_trees(&of_built_in(&app.registry, state.trees.clone()), cx);
            // The tabs of the content of the windows of the built-in plugins (docs/decisions/0150).
            main_window.restore_content_tabs(&state.content_tabs, window, cx);
        });
        let reopening = EditorTabs::reopen(&tabs, state.tabs, window, cx);
        follow(&main_window, window, cx);
        reopening
    });
    match reopening {
        Ok(reopening) => {
            let alive = Alive::of(cx);
            cx.spawn(async move |cx| {
                let kept = reopening.await;
                if !alive.is_alive() {
                    return;
                }
                cx.update(|cx| {
                    if let Some(session) = session(cx) {
                        let mut session = session.borrow_mut();
                        session.restoring.remove(&here);
                        if !kept.is_empty() {
                            session.kept.insert(here, kept);
                        }
                    }
                });
            })
            .detach();
        }
        Err(_) => {
            if let Some(session) = session(cx) {
                session.borrow_mut().restoring.remove(&here);
            }
        }
    }
    let untold = take_untold(cx);
    app.messages.not_used(untold);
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
                // The tab in front is the window on the screen: its frame is the one of its group.
                record_place(here, window, cx);
            }
        })
        .detach();
    });
}

/// A window in full screen keeps the place it had before.
///
/// The size is the one of what the window shows without the bar of tabs: GPUI opens a window of that size,
/// the frame with its title is around it, and the bar of tabs comes inside the same frame when the windows
/// become tabs of one — the frame stays from run to run, whatever number of tabs it has (docs/decisions/0044).
/// The tabs of one window share its frame, and the system changes it only for the tab in front, which is the
/// window this is called for when it moves or comes to the front: the place is the group's.
fn record_place(here: WindowId, window: &Window, cx: &App) {
    let WindowBounds::Windowed(bounds) = window.window_bounds() else {
        return;
    };
    let Some(session) = session(cx) else {
        return;
    };
    let viewport = window.viewport_size();
    // A window that draws its title bar shows its content under the title bar of the system too (UI-9): the
    // place is kept without it, as before, and the frame stays from run to run (docs/decisions/0048).
    let under_the_title = webcyclone_ui::title_bar::drawn_under_the_title_bar(cx);
    let above = bounds.size.height - viewport.height + under_the_title;
    let mut session = session.borrow_mut();
    // The title above what a window shows: the same for every window of a project, taken from the first one
    // seen, which opens on its own before it becomes a tab (`tabs::gather`, `join_front_group`). Not from the
    // bar of tabs: when the windows merge, the system makes what they show smaller before it says the bar is
    // there.
    let title = *session.title_height.get_or_insert(above);
    let display = window.display(cx).and_then(|display| display.uuid().ok());
    let place = WindowPlace {
        bounds: Bounds::new(
            bounds.origin,
            size(viewport.width, bounds.size.height - title),
        ),
        display: display.map(|display| display.to_string()),
    };
    let group = window.tabbed_windows().unwrap_or_default();
    let tabs = group.iter().map(|tab| tab.id).filter(|tab| *tab != here);
    for tab in tabs.collect::<Vec<_>>() {
        session.places.insert(tab, place.clone());
    }
    session.places.insert(here, place);
}

/// Where a window opens: where it was, on the display it was on; on the main one when that one is not
/// there. A window that does not fit is moved, and made smaller if it has to be, so that it is whole in
/// the part of the display that windows may take.
pub(crate) fn placed(
    mut options: WindowOptions,
    place: Option<&WindowPlace>,
    cx: &App,
) -> WindowOptions {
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
    // The window that draws its title bar opens that much higher (UI-9, `record_place`).
    let mut bounds = place.bounds;
    bounds.size.height += webcyclone_ui::title_bar::drawn_under_the_title_bar(cx);
    options.window_bounds = Some(WindowBounds::Windowed(fit(bounds, free)));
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
            capture(&app, window, &session, cx)
        }),
    };
    let mut session = session.borrow_mut();
    session.places.remove(&window);
    session.restoring.remove(&window);
    session.kept.remove(&window);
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
        save(true, cx);
        session.borrow_mut().is_frozen = true;
    }
    let last = session.borrow().writes.last.clone();
    // The set is another process's to keep once the last write is on the disk.
    if let Some(owner) = session.borrow_mut().owner.take() {
        let written = last.clone();
        cx.background_spawn(async move {
            if let Some(written) = written {
                let _ = written.recv().await;
            }
            drop(owner);
        })
        .detach();
    }
    last
}

/// Writes the file in the background when what is open is not what was written: at once when more than the
/// carets and the scroll changed, else after [`CARETS_INTERVAL`] since the last write — at once too when the
/// application quits or is behind other applications. After a write that failed the next try waits a pause
/// that grows to a minute; quitting tries once more whatever the pause.
fn save(at_quit: bool, cx: &mut App) {
    let Some(session) = session(cx) else {
        return;
    };
    {
        let inner = session.borrow();
        if inner.is_frozen || inner.keeps_file {
            return;
        }
    }
    if !told_failure(&session, cx) && !at_quit {
        return;
    }
    // The order of the tabs of the system is asked of the windows: not while the session is borrowed.
    let windows = projects::project_windows(cx);
    let in_front = projects::active_project_window(cx);
    let saved = snapshot(&session.borrow(), windows, in_front, cx);
    let text = file::text(&saved);
    let mut inner = session.borrow_mut();
    if inner.written.as_deref() == Some(text.as_str()) {
        return;
    }
    let shape = file::text(&without_carets(saved));
    let now = cx.background_executor().now();
    let carets_only = inner.written_shape.as_deref() == Some(shape.as_str());
    let lately = inner
        .written_at
        .is_some_and(|at| now.saturating_duration_since(at) < CARETS_INTERVAL);
    // The user went to another application: nothing moves here until they come back.
    let behind = cx.active_window().is_none();
    if carets_only && lately && !at_quit && !behind {
        return;
    }
    inner.written = Some(text.clone());
    inner.written_shape = Some(shape);
    inner.written_at = Some(now);
    inner.writes.started += 1;
    let (number, done, file) = (
        inner.writes.started,
        inner.writes.done.clone(),
        inner.file.clone(),
    );
    let failed = inner.writes.failed.clone();
    // After a write whose tries ended, the writes are tried once, at the pace of the looks (docs/decisions/0047); the
    // application quits without waiting for a pause (docs/decisions/0114).
    let failing = failed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some();
    let patience = match at_quit || failing {
        true => Patience::Once,
        false => Patience::Again,
    };
    let (end, ended) = async_channel::bounded::<()>(1);
    inner.writes.last = Some(ended);
    drop(inner);
    cx.background_spawn(async move {
        // The first try under the lock: an older write never comes after a newer one, and a newer one takes the place
        // of an older one that waits for its next try.
        let written = {
            let mut last = done.lock().unwrap_or_else(PoisonError::into_inner);
            if *last >= number {
                return drop(end);
            }
            *last = number;
            file::write(&file, &text, patience)
        };
        let written = written.await;
        if let Err(error) = &written {
            if writes::is_replaced(error) {
                return drop(end);
            }
            eprintln!(
                "webcyclone: file {}: the open projects cannot be remembered: {error}",
                file.display()
            );
        }
        // Only the end of the newest write says how the file is.
        if *done.lock().unwrap_or_else(PoisonError::into_inner) == number {
            *failed.lock().unwrap_or_else(PoisonError::into_inner) =
                written.err().map(|error| Failed {
                    number,
                    reason: error.to_string(),
                    failure: writes::Failure::found_in(&error).unwrap_or(writes::Failure::Other),
                });
        }
        drop(end);
    })
    .detach();
}

/// A write that failed is written again after a pause that doubles from one look to a minute
/// ([`LONGEST_PAUSE`]), and the user is told once for each reason (docs/decisions/0044, 0047); after a write
/// that works, a new failure is told again. `false` while the pause lasts: this look writes nothing.
fn told_failure(session: &Rc<RefCell<Inner>>, cx: &mut App) -> bool {
    let failed = session.borrow().writes.failed.clone();
    let failed = failed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let mut inner = session.borrow_mut();
    let Some(failed) = failed else {
        // The last write that ended worked.
        if inner.writes.last.as_ref().is_some_and(Receiver::is_closed) {
            inner.pause = 1;
            inner.skipped = 0;
        }
        return true;
    };
    if failed.number != inner.failure_seen {
        // Looked at for the first time: what is open is written again after the pause, the carets too.
        inner.failure_seen = failed.number;
        inner.written = None;
        inner.written_shape = None;
        inner.skipped = inner.pause - 1;
        inner.pause = (inner.pause * 2).min(LONGEST_PAUSE);
        let error = unwritable_file(&inner.file, &failed.reason, failed.failure);
        drop(inner);
        crate::unwritten::tell(error, failed.failure, cx);
        return false;
    }
    match inner.skipped {
        0 => true,
        _ => {
            inner.skipped -= 1;
            false
        }
    }
}

/// The set without the carets and the scroll of the tabs: what it is about besides where the user looks.
fn without_carets(mut saved: Saved) -> Saved {
    for project in &mut saved.projects {
        for tab in &mut project.tabs.tabs {
            tab.caret = webcyclone_core::api::text::Position::new(0, 0);
            tab.scroll = (0.0, 0.0);
        }
    }
    saved
}

/// What is open now and how, and how the closed projects were left: `windows` in their order, `in_front`
/// the window in front, if the system says one.
fn snapshot(
    inner: &Inner,
    windows: Vec<projects::ProjectWindow>,
    in_front: Option<WindowId>,
    cx: &App,
) -> Saved {
    let mut open: Vec<(WindowId, ProjectState)> = Vec::new();
    for shown in windows {
        let here = shown.window.window_id();
        let place = inner.places.get(&here);
        let state = match &shown.application {
            Some(app) => capture(app, here, inner, cx),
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
    // The window in front, else the one that was active last.
    let active = [in_front, inner.active]
        .into_iter()
        .flatten()
        .find_map(|active| {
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

/// How a project that is put together is now: while its tabs are still being opened again, as it was left;
/// with the tabs that could not be read again because their disk was away.
fn capture(app: &Application, here: WindowId, inner: &Inner, cx: &App) -> ProjectState {
    let place = inner.places.get(&here).cloned();
    if let Some(left) = inner.restoring.get(&here) {
        let window = place.or_else(|| left.window.clone());
        return ProjectState {
            window,
            ..left.clone()
        };
    }
    let root = app.paths.real_root().unwrap_or(app.paths.root());
    let mut tabs = app.tabs.read(cx).places(cx);
    for kept in inner.kept.get(&here).into_iter().flatten() {
        if !tabs.tabs.iter().any(|tab| tab.path == kept.path) {
            tabs.tabs.push(kept.clone());
        }
    }
    ProjectState {
        root: root.to_owned(),
        tabs,
        places: app.main_window.read(cx).place_states(cx),
        windows: app.main_window.read(cx).known_tool_windows(),
        window: place,
        trees: of_built_in(&app.registry, app.main_window.read(cx).tree_states(cx)),
        content_tabs: app.main_window.read(cx).content_tab_states(cx),
    }
}

/// The trees of the tool windows of the core and of the built-in plugins (docs/decisions/0140): a window of a
/// third-party plugin, or one that is not there, is not kept and not put back.
fn of_built_in(registry: &Registry, trees: impl IntoIterator<Item = TreeState>) -> Vec<TreeState> {
    let built_in = |state: &TreeState| {
        let entry = registry.find::<ToolWindow>(&state.window);
        let plugin = entry.and_then(|entry| registry.plugin(entry.plugin.as_str()));
        plugin.is_some_and(|plugin| plugin.trust != TrustLevel::ThirdParty)
    };
    trees.into_iter().filter(built_in).collect()
}

/// The name of a project: the name of its directory.
pub(crate) fn name_of(root: &Path) -> String {
    let name = root.file_name().unwrap_or(root.as_os_str());
    name.to_string_lossy().into_owned()
}

/// What the user is told about the set and its projects (QA-4: the texts are resources).
fn told(code: &str, place: String, texts: [std::borrow::Cow<'_, str>; 3]) -> ApiError {
    let [message, expected, fix] = texts.map(std::borrow::Cow::into_owned);
    ApiError {
        code: code.into(),
        place,
        message,
        expected,
        fix,
        source: None,
    }
}

fn place_of_file(file: &Path) -> String {
    t!("session.place_file", path = file.display().to_string()).into_owned()
}

fn place_of_project(root: &Path) -> String {
    t!("session.place_project", path = root.display().to_string()).into_owned()
}

fn project_gone(root: &Path) -> ApiError {
    let texts = [
        t!("session.gone"),
        t!("session.gone_expected"),
        t!("session.gone_fix"),
    ];
    told("app.project-gone", place_of_project(root), texts)
}

fn unreadable_file(file: &Path, reason: &str) -> ApiError {
    let texts = [
        t!("session.unreadable_file", reason = reason),
        t!("session.unreadable_file_expected"),
        t!("session.unreadable_file_fix"),
    ];
    told("app.session-unreadable", place_of_file(file), texts)
}

fn newer_file(file: &Path, version: i64) -> ApiError {
    let texts = [
        t!("session.newer", version = version.to_string()),
        t!(
            "session.newer_expected",
            version = file::VERSION.to_string()
        ),
        t!("session.newer_fix"),
    ];
    told("app.session-newer", place_of_file(file), texts)
}

fn unwritable_file(
    file: &Path,
    reason: &str,
    failure: webcyclone_core::writes::Failure,
) -> ApiError {
    let texts = [
        t!("session.unwritable", reason = reason),
        t!("session.unwritable_expected"),
        crate::unwritten::fix(failure).into(),
    ];
    told("app.session-unwritable", place_of_file(file), texts)
}

fn kept_by_another(lock: &Path) -> ApiError {
    let texts = [
        t!("session.kept_by_another"),
        t!("session.kept_by_another_expected"),
        t!("session.kept_by_another_fix"),
    ];
    told("app.session-kept", place_of_file(lock), texts)
}

fn late_file(file: &Path, seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_file", seconds = seconds),
        t!("session.late_file_expected"),
        t!("session.late_file_fix"),
    ];
    told("app.session-late", place_of_file(file), texts)
}

fn late_settings(seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_settings", seconds = seconds),
        t!("session.late_settings_expected"),
        t!("session.late_settings_fix"),
    ];
    told(
        "app.settings-late",
        t!("session.place_settings").into_owned(),
        texts,
    )
}

fn late_named(directory: &Path, seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_named", seconds = seconds),
        t!("session.late_named_expected"),
        t!("session.late_named_fix"),
    ];
    told("app.directory-late", place_of_project(directory), texts)
}

fn late_project(root: &Path, seconds: &str) -> ApiError {
    let texts = [
        t!("session.late_project", seconds = seconds),
        t!("session.late_project_expected"),
        t!("session.late_project_fix"),
    ];
    told("app.project-late", place_of_project(root), texts)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px};
    use webcyclone_core::{
        api::{Plugin, tool_windows::ContentKind},
        testing::{handlers, plugin, tool_window, with_toggle},
    };
    use webcyclone_ui::KeptTree;

    use super::*;

    /// REL-3, UI-13 (docs/decisions/0140): the trees of the windows of the core and of the built-in plugins are kept
    /// and put back; the one of a window of a third-party plugin, or of a window that is not there, is not.
    #[test]
    fn ui13_rel3_only_the_trees_of_built_in_plugins_are_kept() {
        let registry = Registry::new();
        let with_handlers = |id: &str, window: &str| Plugin {
            handlers: handlers(|_| async { Ok(()) }),
            ..plugin(
                id,
                with_toggle(tool_window(window, ContentKind::Tree)).into(),
            )
        };
        let built_in = with_handlers("files", "files.tree");
        registry.register(built_in, TrustLevel::BuiltIn).unwrap();
        let theirs = with_handlers("acme.todo", "acme.todo.tree");
        registry.register(theirs, TrustLevel::ThirdParty).unwrap();
        let tree = |window: &str| TreeState {
            window: window.into(),
            tree: KeptTree {
                expanded: vec!["src".into()],
                collapsed: Vec::new(),
                selected: Some("src/main.ts".into()),
            },
        };
        let trees = ["files.tree", "acme.todo.tree", "gone.tree"].map(tree);
        assert_eq!(of_built_in(&registry, trees), [tree("files.tree")]);
    }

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

    fn codes(found: &Found) -> Vec<&str> {
        found
            .untold
            .iter()
            .map(|error| error.code.as_str())
            .collect()
    }

    /// AR-4, REL-3: when [`LOOK_LIMIT`] is over, the start opens what was read and says what was not;
    /// nothing of the set is lost: a project that was not looked at waits in its window (docs/decisions/0044).
    #[test]
    fn ar4_rel3_what_is_not_read_in_time_is_said_and_nothing_of_the_set_is_lost() {
        let file = PathBuf::from("/data/session.toml");
        let given = vec![
            Given {
                path: "/work/named".into(),
                from_the_system: false,
            },
            Given {
                path: "/work/sent".into(),
                from_the_system: true,
            },
        ];
        let mut looking = Looking::new(Some(file), true, given);
        let saved = Saved {
            open: vec!["/work/a".into(), "/work/b".into()],
            active: Some("/work/b".into()),
            projects: Vec::new(),
        };
        let roots = looking.take(Looked::Set(Read::Saved(saved), file::Owner::Mine(None)));
        assert_eq!(roots, [(0, "/work/a".into()), (1, "/work/b".into())]);
        let a = Directory {
            real: "/work/a".into(),
            identity: Some((1, 2)),
        };
        looking.take(Looked::Root(0, Some(a)));
        assert!(
            !looking.is_done(),
            "the settings, two named directories and B are not read"
        );
        let found = looking.found();
        assert!(!found.set_late);
        assert!(found.reopens, "as by default");
        let named: Vec<_> = found.named.iter().map(|(given, _)| given.clone()).collect();
        assert_eq!(
            named,
            [PathBuf::from("/work/named")],
            "the command line opens its directory"
        );
        let there: Vec<_> = found
            .there
            .iter()
            .map(|(root, looked)| (root.clone(), looked.is_some()))
            .collect();
        assert_eq!(
            there,
            [("/work/a".into(), true), ("/work/b".into(), false)],
            "B waits, not looked at"
        );
        assert_eq!(
            codes(&found),
            [
                "app.settings-late",
                "app.directory-late",
                "app.project-late"
            ]
        );

        // The file of the set itself is not read in time: nothing of it opens, and it is not written over.
        let looking = Looking::new(Some("/data/session.toml".into()), false, Vec::new());
        assert!(!looking.is_done());
        let found = looking.found();
        assert!(found.set_late);
        assert_eq!(codes(&found), ["app.session-late"]);

        // Everything read: done, nothing to say.
        let mut looking = Looking::new(Some("/data/session.toml".into()), true, Vec::new());
        looking.take(Looked::Set(Read::Nothing, file::Owner::Mine(None)));
        looking.take(Looked::Reopens(false));
        assert!(looking.is_done());
        assert!(looking.found().untold.is_empty());
    }

    /// UI-8: a set kept by another WebCyclone that runs is neither read nor written by this one, which says so
    /// (docs/decisions/0044).
    #[test]
    fn ui8_a_set_kept_by_another_process_is_not_this_one_s() {
        let mut looking = Looking::new(Some("/data/session.toml".into()), false, Vec::new());
        let lock = PathBuf::from("/data/session.lock");
        looking.take(Looked::Set(Read::Nothing, file::Owner::Other(lock)));
        assert!(looking.is_done());
        let found = looking.found();
        assert!(found.file.is_none(), "not written");
        assert!(found.there.is_empty());
        assert_eq!(codes(&found), ["app.session-kept"]);
    }
}
