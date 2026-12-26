//! The windows of the program (UI-8, REL-3, the station S3 of stage S, docs/decisions/0164): a window for every open
//! project, all in one process, or the window without a project when none is open. The rules are the ones of `main`
//! (docs/decisions/0038, 0040, 0041, 0043, 0044, 0048), whose windows were GPUI's:
//!
//! - a project opens in a window of its own unless its directory is open already, by any of its names ([`directory`]):
//!   then its window comes to the front. The window without a project goes when a project opens, and comes back before
//!   the last project closes;
//! - the projects of the last run open again as they were left ([`session`]): the one in front is put together at the
//!   start, the others wait in their windows until the person looks at them;
//! - the commands of the set of projects are the ones of the plugin `app` ([`plugin`]), in every window and in the menu
//!   of the system ([`menu`]).
//!
//! [`Program`] is the set. It lives on the main thread, and every window has a clone of it. A window of Rune owns its
//! state, and nothing reaches it but its own handlers and its `poll`: so the program leaves a window its [`Mail`] and
//! rings its bell, and what the threads of the background find comes back through a channel that any window drains.
//! The windows themselves are behind [`Windows`]: the ones of the system in the program ([`native`]), a list of what was
//! asked in the tests.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    Paths, Registry, Runtime,
    api::errors::ApiError,
    writes::{Failure, Patience},
};

use crate::{
    bell::Bell,
    editor::visits::Visit,
    jobs::{self, Jobs, MainThread},
    palettes::actions,
    program::{Program as Behind, Starting},
    project::{Project, Shared, Startup},
    shell::recent::RecentFile,
    switcher::mark::Mark,
    window::{Opening, State},
};

mod branch_tabs;
pub mod clone;
#[cfg(any(test, feature = "testing"))]
pub mod desk;
pub mod directory;
mod files;
mod here;
pub mod logs;
pub mod menu;
pub mod native;
pub mod new;
pub mod plugin;
mod process;
pub(crate) mod session;
mod single;
pub mod titles;
pub(crate) mod trust;
mod waiting;
pub(crate) mod welcome;
pub(crate) mod where_to;

#[cfg(test)]
mod tests;

pub use branch_tabs::branch_of_the_tabs;
pub use directory::Directory;
pub use files::Outside;
pub use here::{
    Here, before_closing, closed, dropped, dropped_on_an_editor, focused, on_key,
    open_from_outside, opened_by_the_system, overlay, placed, poll, put_together_behind, run,
    run_bound, without_project,
};
pub(crate) use here::{
    come_to_the_front, confirms, end, is_confirmed, last_write, leave, put_together, quits_again,
    stays,
};
pub use trust::{KEEP_UNTRUSTED_ID, TRUST_FOLDER_ID, TRUST_ID, TRUST_QUESTION_ID};
pub use waiting::{WAITING_ID, WAITING_RETRY_ID};
pub use welcome::{WELCOME_ID, WELCOME_OPEN_ID};

use process::Process;
use session::{
    file::{self, ProjectState, Read, Rect, Saved, WindowPlace},
    look::Found,
    said,
    writer::{Next, Writer},
};

/// The key of the window without a project.
pub const WELCOME: &str = "welcome";

/// How long after the start the windows of the projects that wait may take the focus without being put together: the
/// system gives it to each window that opens, and the one the person left comes to the front last.
const STARTS: Duration = Duration::from_secs(2);

/// Runs `work` on a thread of its own: a disk that does not answer holds that thread, not the ones of the core.
pub(crate) fn aside(work: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new()
        .name("webcyclone-disk".into())
        .spawn(work);
    // Without a thread the work is not done, as on a disk that never answers: the windows go on.
    drop(started);
}

/// The windows of the system, or the ones of a test.
pub trait Windows {
    /// Opens a window and brings it to the front.
    fn open(&self, window: NewWindow);
    /// Closes a window without asking it; nothing when it is gone.
    fn close(&self, key: &str);
    /// Brings a window to the front.
    fn focus(&self, key: &str);
    /// Where a window is; `None` when it is not known.
    fn frame(&self, key: &str) -> Option<Frame>;
    /// The system puts the windows of the projects together as tabs of one.
    fn has_tabs(&self) -> bool;
    /// The window is closed, by the program or by the system: nothing is kept of it.
    fn forget(&self, key: &str);

    /// The items of the menu of the system while this window is in front.
    fn set_menu(&self, key: &str, items: Vec<menu::Item>);
    /// Whether a window fills the screen.
    fn is_full_screen(&self, key: &str) -> bool;
}

/// Where a window is.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The bounds in points among all the displays: the windows that are tabs of one have the same.
    pub bounds: [f32; 4],
    /// The place for the next run; `None` while the window fills the screen or is hidden.
    pub(crate) place: Option<WindowPlace>,
}

/// How high the row of the tabs of the system is.
const TAB_BAR: f32 = 36.;

/// A window to open.
pub struct NewWindow {
    pub key: String,
    pub kind: WindowKind,
    pub state: State,
    pub title: String,
    /// Where it was the last time; the middle of the screen without it.
    pub(crate) place: Option<WindowPlace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Project,
    /// The window without a project.
    Welcome,
}

/// What the program is started with.
pub struct Setup {
    /// How a project opens: the files of the person, the built-in plugins.
    pub opening: Opening,
    /// The files of the person, for what is the process's: the settings and the keys of a window without a project, the
    /// recent projects, the set.
    pub paths: Option<Paths>,
    /// Registers the themes of the build, for the windows without a project.
    pub register_themes: fn(&Registry) -> Vec<ApiError>,
    /// Where the tasks of the process run: they outlive every project.
    pub runtime: Arc<dyn Runtime>,
    /// The program behind the windows — the third-party plugins, the control API — starts with the set of them
    /// (docs/decisions/0165); `None`: there is none, as in the tests of the windows alone.
    pub behind: Option<Starting>,
}

/// The set of windows. A clone is the same set.
#[derive(Clone)]
pub struct Program(Rc<Inner>);

struct Inner {
    setup: Setup,
    behind: Option<Arc<dyn Behind>>,
    /// The jobs of the program behind the windows that are about no window: any of the set does them.
    jobs: Jobs,
    windows: Box<dyn Windows>,
    set: RefCell<Set>,
    /// What the windows are left, until they poll.
    mail: RefCell<HashMap<String, Vec<Mail>>>,
    /// What a new project does once it is open, by its directory (UI-04).
    begins: RefCell<HashMap<PathBuf, new::Begin>>,
    rings: Rings,
    say: Sender<News>,
    news: Receiver<News>,
    process: OnceCell<Process>,
    shared: OnceCell<Shared>,
    began: Instant,
    /// The number of the newest write of the set that is on the disk.
    order: Arc<Mutex<u64>>,
    /// The work with the file of the recent projects.
    turns: Arc<Turns>,
    /// How often the set is looked at; the tests take less.
    interval: Cell<Duration>,
    /// How many times a window that let the program go asked to quit again: Rune shows a test nothing of it.
    /// The person said in a window that the program quits, whatever the other ones ask yet (UI-128).
    is_quit_confirmed: Cell<bool>,
    #[cfg(any(test, feature = "testing"))]
    quits_asked: Cell<usize>,
}

/// Work on one file: threads of their own do it, one after another in the order it was asked.
#[derive(Default)]
struct Turns {
    asked: Mutex<VecDeque<Work>>,
    works: Mutex<()>,
}

type Work = Box<dyn FnOnce() -> News + Send>;

impl Turns {
    fn add(&self, work: Work) {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push_back(work);
    }

    /// Does what was asked first and nobody did yet.
    fn next(&self) -> Option<News> {
        let _turn = self.works.lock().unwrap_or_else(PoisonError::into_inner);
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let work = asked.pop_front();
        drop(asked);
        work.map(|work| work())
    }
}

/// The bells of the windows, for the threads that have news: any window that polls hears them.
#[derive(Clone, Default)]
struct Rings(Arc<Mutex<Vec<(String, Bell)>>>);

impl Rings {
    fn add(&self, key: &str, bell: Bell) {
        let mut rings = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        rings.retain(|(known, _)| known != key);
        rings.push((key.to_owned(), bell));
    }

    fn remove(&self, key: &str) {
        let mut rings = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        rings.retain(|(known, _)| known != key);
    }

    fn ring(&self, key: &str) {
        let rings = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, bell)) = rings.iter().find(|(known, _)| known == key) {
            bell.ring();
        }
    }

    fn ring_all(&self) {
        let rings = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, bell) in rings.iter() {
            bell.ring();
        }
    }

    /// Rings one that does what any of them can: the part without a window, which draws nothing, else every window.
    fn ring_any(&self) {
        let rings = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match rings.iter().find(|(known, _)| known == native::HOST) {
            Some((_, bell)) => bell.ring(),
            None => rings.iter().for_each(|(_, bell)| bell.ring()),
        }
    }
}

/// What the background found.
enum News {
    /// A directory to open: where it really is, and the roots of the open projects that are not there any more.
    Looked {
        path: PathBuf,
        found: Result<(Directory, Vec<PathBuf>), ApiError>,
        /// Who waits until the project closes (U49).
        visit: Option<Visit>,
        /// The window whose project closes for this one (UI-06).
        instead: Option<String>,
    },
    /// A file to open, as it came from outside the windows (U20), and the directory of the terminal.
    File {
        file: files::File,
        near: Option<files::File>,
        outside: Outside,
        /// The directory of the window of the files ([`single`]), when no window was open that the file could come into.
        of_files: Option<Directory>,
    },
    /// The directory of a project that waits and is in front now.
    Reached {
        key: String,
        found: Result<Directory, String>,
    },
    /// A write of the set ended.
    Written {
        number: u64,
        failed: Option<(String, Failure)>,
    },
    /// The recent projects as the disk has them now, and what was wrong with the file.
    Recent {
        list: Result<Vec<PathBuf>, String>,
        unwritten: Option<(ApiError, Failure)>,
    },
    /// An error that nobody waits for, for the window in front.
    Told(ApiError),
    /// What was asked for together, in its order.
    Many(Vec<News>),
    /// Something that one window asked for.
    For(String, Box<Mail>),
}

/// What the program tells a window.
pub(crate) enum Mail {
    /// The project of this window, which waited, is put together: its directory is there.
    Build,
    /// The directory of the project that waits cannot be reached: why.
    Unreachable(String),
    /// A command could not be done.
    Refused(ApiError),
    /// Something in the background did not work.
    Failed(ApiError),
    /// What is not used as it is set up, or not opened.
    NotUsed(Vec<ApiError>),
    /// Tabs of the same project that waited in another window under another name.
    Tabs(file::TabPlaces),
    /// A file from outside the windows (U20).
    Open(Outside),
    /// Somebody waits until the project closes (U49).
    Visit(Visit),
    /// The person chose this in the menu while no window was in front.
    Run(String),
    /// The person chose this directory in the dialog of the system for a project.
    Chosen(PathBuf),
    /// About a new project, or a template of one (UI-04, UI-05).
    New(new::Heard),
    /// The program does not quit after all: somebody answered Cancel.
    Stay,
}

/// An open project.
struct Open {
    key: String,
    /// The main thread of the window, for the program behind the windows.
    main: MainThread,
    /// The project, once it is put together, for the program behind the windows.
    project: Option<Project>,
    /// The directory as it was opened: the titles are of it.
    root: PathBuf,
    directory: Directory,
    title: String,
    /// The project is put together in its window; else it waits for the person to look at it.
    is_built: bool,
    /// The window of the files that are opened without a project ([`single`]).
    is_of_files: bool,
    /// Its window is about to close.
    is_leaving: bool,
    /// How it is, for the next run: as it was left until its window says more.
    state: ProjectState,
    /// Where the window is.
    bounds: Option<[f32; 4]>,
}

/// What is open and what is kept of it.
#[derive(Default)]
struct Set {
    /// In the order they were opened.
    open: Vec<Open>,
    has_welcome: bool,
    /// The window of the project that was in front last.
    front: Option<String>,
    opened: u64,
    /// The dialog of the system that asks for a directory is open.
    is_choosing: bool,
    /// The program quits: nothing opens any more.
    is_quitting: bool,
    /// The last write is somebody's already.
    is_over: bool,
    /// Until this time the focus of a window that waits does not put it together.
    starts_until: Option<Duration>,
    /// The projects the person opened, the last one first.
    recent: Vec<PathBuf>,
    recent_problem: Option<String>,
    /// The commands the person ran from the lists of actions, the last one first (U16).
    actions: Vec<String>,
    /// How the person marked the projects, open or not, the last marked first (U24).
    marks: Vec<(PathBuf, Mark)>,
    /// How many times the file of the recent projects was asked and did not answer yet.
    recent_asked: usize,
    recent_was_told: bool,
    /// Told to nobody yet: what the start could not open.
    untold: Vec<ApiError>,
    /// Of the set on the disk.
    file: Option<PathBuf>,
    /// The lock that says that this process keeps the set.
    owner: Option<std::fs::File>,
    /// The file is not this version's to write over, or was not read in time.
    keeps_file: bool,
    /// How the projects that are not open were left, the last closed first.
    closed: Vec<ProjectState>,
    writer: Writer,
}

impl Set {
    fn at(&self, key: &str) -> Option<usize> {
        self.open.iter().position(|open| open.key == key)
    }

    fn get(&self, key: &str) -> Option<&Open> {
        self.open.iter().find(|open| open.key == key)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Open> {
        self.open.iter_mut().find(|open| open.key == key)
    }

    /// The open project of a directory, by any of its paths or by its file; not the one with the key `but`.
    fn of_directory(&self, directory: &Directory, but: Option<&str>) -> Option<&Open> {
        let mut open = self
            .open
            .iter()
            .filter(|open| Some(open.key.as_str()) != but);
        open.find(|open| {
            directory.is(&open.directory.real, open.directory.identity)
                || directory.is(&open.root, None)
        })
    }

    fn retitle(&mut self) {
        let roots: Vec<PathBuf> = self.open.iter().map(|open| open.root.clone()).collect();
        // The titles are of the directories as they were opened, the marks of the real ones.
        let names = self.open.iter().filter_map(|open| {
            let mark = self.marks.iter();
            let mut mark = mark.filter(|(root, _)| *root == open.directory.real);
            Some((open.root.clone(), mark.next()?.1.name.clone()?))
        });
        let names: Vec<(PathBuf, String)> = names.collect();
        for (open, title) in self.open.iter_mut().zip(titles::titles(&roots, &names)) {
            open.title = match open.is_of_files {
                true => t!("open.files_title").into_owned(),
                false => title,
            };
        }
    }

    /// The window of the project nearest to the front: the one that was there last, else the one opened last.
    fn front(&self) -> Option<&Open> {
        let front = self.front.as_deref().and_then(|front| self.get(front));
        front.or_else(|| self.open.last())
    }

    /// What is open now and how, and how the closed projects were left.
    fn saved(&self) -> Saved {
        let mut open: Vec<&ProjectState> = Vec::new();
        let kept = self.open.iter().filter(|open| !open.is_of_files);
        for state in kept.map(|open| &open.state) {
            if !open.iter().any(|known| known.root == state.root) {
                open.push(state);
            }
        }
        let roots: Vec<PathBuf> = open.iter().map(|state| state.root.clone()).collect();
        let front = self.front.as_deref().and_then(|front| self.get(front));
        let front = front.filter(|open| !open.is_of_files);
        let front = front.map(|open| open.state.root.clone());
        let closed = self
            .closed
            .iter()
            .filter(|state| !roots.contains(&state.root));
        Saved {
            active: front.or_else(|| roots.first().cloned()),
            projects: open
                .into_iter()
                .chain(closed)
                .take(file::REMEMBERED)
                .cloned()
                .collect(),
            open: roots,
            actions: self.actions.clone(),
            marks: self.marks.clone(),
        }
    }

    /// How a project was left the last time.
    fn left(&self, root: &Path) -> ProjectState {
        let known = self.closed.iter().find(|state| state.root == root);
        known
            .cloned()
            .unwrap_or_else(|| ProjectState::new(root.to_owned()))
    }
}

/// A mark takes the place of the one its project had; one that says nothing is not kept.
fn put_mark(marks: &mut Vec<(PathBuf, Mark)>, root: &Path, mark: Mark) {
    marks.retain(|(known, _)| known != root);
    if !mark.is_empty() {
        marks.insert(0, (root.to_owned(), mark));
        marks.truncate(file::REMEMBERED);
    }
}

/// Whether the focus of the window of a project that waits is the person looking at it.
enum Looks {
    Now,
    /// Not before the windows of the start are there.
    Later(Duration),
}

/// An open project, for the switcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenProject {
    pub key: String,
    /// Its real root, as far as it is known.
    pub root: PathBuf,
    pub title: String,
}

/// What the program is asked to open first.
pub struct Start {
    /// The directory of the command line.
    pub named: Option<PathBuf>,
    /// The projects of the last run open again, and this run keeps its own for the next one.
    pub remembers: bool,
}

impl Program {
    pub fn new(mut setup: Setup, windows: impl Windows + 'static) -> Self {
        let (say, news) = async_channel::unbounded();
        let rings = Rings::default();
        let any = rings.clone();
        let jobs = Jobs::ringing(move || any.ring_any());
        let behind = setup.behind.take().map(|start| start(jobs.main_thread()));
        Self(Rc::new(Inner {
            is_quit_confirmed: Cell::new(false),
            setup,
            behind,
            jobs,
            windows: Box::new(windows),
            set: RefCell::default(),
            mail: RefCell::default(),
            begins: RefCell::default(),
            rings,
            say,
            news,
            process: OnceCell::new(),
            shared: OnceCell::new(),
            began: Instant::now(),
            order: Arc::default(),
            turns: Arc::default(),
            interval: Cell::new(session::writer::INTERVAL),
            #[cfg(any(test, feature = "testing"))]
            quits_asked: Cell::new(0),
        }))
    }

    /// The time of the program.
    fn now(&self) -> Duration {
        self.0.began.elapsed()
    }

    /// Runs `work` aside and tells the windows what it found.
    fn find_out(&self, work: impl FnOnce() -> News + Send + 'static) {
        let (say, rings) = (self.0.say.clone(), self.0.rings.clone());
        aside(move || {
            let news = work();
            let _ = say.try_send(news);
            rings.ring_all();
        });
    }

    /// Leaves a window its mail and rings it.
    fn post(&self, key: &str, mail: Mail) {
        let mut box_ = self.0.mail.borrow_mut();
        box_.entry(key.to_owned()).or_default().push(mail);
        drop(box_);
        self.0.rings.ring(key);
    }

    /// The mail of a window.
    pub(crate) fn mail(&self, key: &str) -> Vec<Mail> {
        self.0.mail.borrow_mut().remove(key).unwrap_or_default()
    }

    /// What the windows without a project work with, made for the first of them.
    pub(crate) fn process(&self) -> &Process {
        let setup = &self.0.setup;
        self.0.process.get_or_init(|| {
            Process::new(
                setup.paths.as_ref(),
                setup.runtime.clone(),
                setup.register_themes,
            )
        })
    }

    /// How a project opens in a window of this process: with what the process has one of for all of them (PL-13, SEC-2).
    pub(crate) fn startup(&self, root: PathBuf) -> Startup {
        let mut startup = (self.0.setup.opening)(root);
        let shared = self.0.shared.get_or_init(|| {
            let (say, rings) = (self.0.say.clone(), self.0.rings.clone());
            let tell = move |error| {
                let _ = say.try_send(News::Told(error));
                rings.ring_all();
            };
            Shared::new(
                startup.paths.as_ref().ok(),
                self.0.behind.as_ref().map(|behind| behind.trusted()),
                Arc::new(tell),
                self.0.setup.runtime.clone(),
            )
        });
        startup.shared = Some(shared.clone());
        startup
    }

    /// The state of a window of this program.
    fn state(&self, key: &str, kind: WindowKind) -> State {
        let mut state = State::without_project(Some(Here::new(self.clone(), key, kind)));
        state.program = self.0.behind.clone();
        self.0.rings.add(key, state.bell.clone());
        if kind == WindowKind::Welcome {
            here::follow_the_person(&mut state);
        }
        state
    }

    // The program behind the windows.

    /// Does the jobs of the program that are about no window, with the window at hand; whether there were any.
    pub(crate) fn do_jobs(&self, s: &mut State, tx: &mut Tx) -> bool {
        jobs::run(self.0.jobs.waiting(), s, tx)
    }

    /// The program behind the windows knows the open projects: after every change of them.
    fn tell_behind(&self) {
        let Some(behind) = self.0.behind.clone() else {
            return;
        };
        let open = {
            let set = self.0.set.borrow();
            let front = set.front().map(|open| open.key.clone());
            let open = set.open.iter().map(|open| crate::program::Open {
                root: open.root.clone(),
                main: open.main.clone(),
                project: open.project.clone(),
                is_front: front.as_ref() == Some(&open.key),
            });
            open.collect()
        };
        behind.projects_changed(open);
    }

    /// The window put its project together.
    fn put_together(&self, key: &str, project: Project) {
        {
            let mut set = self.0.set.borrow_mut();
            let Some(open) = set.get_mut(key) else {
                // The window opens with its project: it is not in the set yet.
                return;
            };
            open.is_built = true;
            open.project = Some(project);
        }
        self.tell_behind();
    }

    /// Whether the directory of a project that waits is open in another window, by another name, and the project there
    /// if it is put together.
    fn elsewhere(&self, key: &str) -> Option<Option<Project>> {
        let set = self.0.set.borrow();
        let other = set.of_directory(&set.get(key)?.directory, Some(key))?;
        Some(other.project.clone())
    }

    // Opening.

    /// The windows of the start (REL-3): the named project and the ones of the last run, else the window without a
    /// project. Waits for the disk for [`session::look::LOOK_LIMIT`] at most.
    pub fn start(&self, start: Start) -> Vec<NewWindow> {
        let paths = self.0.setup.paths.as_ref();
        let file = paths
            .filter(|_| start.remembers)
            .map(|paths| paths.data_dir().join(file::FILE));
        let settings = file.is_some().then(|| paths.map(Paths::settings)).flatten();
        let found = session::look::look(file, settings, start.named, session::look::LOOK_LIMIT);
        self.read_recent();
        self.open_found(found)
    }

    /// The windows of what the look of the start found (docs/decisions/0041, 0044).
    fn open_found(&self, found: Found) -> Vec<NewWindow> {
        let Found {
            file,
            read,
            owner,
            set_late,
            reopens,
            named,
            there,
            gone,
            mut untold,
            opens: file_to_open,
        } = found;

        let mut saved = Saved::default();
        let mut keeps_file = set_late;
        let shown = file.as_deref().unwrap_or(Path::new(file::FILE));
        match read {
            Read::Nothing => {}
            Read::Saved(read) => saved = read,
            Read::Newer(version) => {
                keeps_file = true;
                untold.push(said::newer_file(shown, version));
            }
            Read::Unreadable(reason) => untold.push(said::unreadable_file(shown, &reason)),
        }
        untold.extend(gone.iter().map(|root| said::project_gone(root)));
        for error in &untold {
            eprintln!("webcyclone: {}: {}", error.place, error.message);
        }
        {
            let mut set = self.0.set.borrow_mut();
            set.file = file;
            set.owner = owner;
            set.keeps_file = keeps_file;
            set.closed = saved.projects.clone();
            // The person may have run one while the file was read.
            let ran = std::mem::take(&mut set.actions);
            set.actions = saved.actions;
            for command in ran.iter().rev() {
                actions::put_first(&mut set.actions, command);
            }
            // And have marked one.
            let marked = std::mem::replace(&mut set.marks, saved.marks);
            for (root, mark) in marked.into_iter().rev() {
                put_mark(&mut set.marks, &root, mark);
            }
            set.untold = untold;
        }
        let opens = session::to_open(
            if reopens { there } else { Vec::new() },
            named,
            saved.active,
        );
        let mut windows = Vec::new();
        for (at, open) in opens.projects.into_iter().enumerate() {
            let is_front = Some(at) == opens.front;
            let window = self.new_project(open, is_front);
            // The one in front opens last, so that it is in front.
            match is_front {
                true => windows.push((1, window)),
                false => windows.push((0, window)),
            }
        }
        windows.sort_by_key(|(front, _)| *front);
        let mut windows: Vec<NewWindow> = windows
            .into_iter()
            .filter_map(|(_, window)| window)
            .collect();
        let mut set = self.0.set.borrow_mut();
        set.retitle();
        for window in &mut windows {
            if let Some(open) = set.get(&window.key) {
                window.title = open.title.clone();
            }
        }
        // A project that did not open leaves the others; without any there is the window without a project.
        if set.front.is_none() {
            set.front = set.open.last().map(|open| open.key.clone());
        }
        if windows.len() > 1 {
            set.starts_until = Some(self.now() + STARTS);
        }
        drop(set);
        self.tell_behind();
        if windows.is_empty() {
            windows.push(self.new_welcome());
        }
        self.tell_untold();
        if let Some(file) = file_to_open {
            self.open_single(file);
        }
        windows
    }

    /// The window of a project of the start: put together when it is the one in front or was named, else it waits.
    fn new_project(&self, open: session::ToOpen, is_front: bool) -> Option<NewWindow> {
        let session::ToOpen {
            root,
            given,
            directory,
        } = open;
        let is_looked_at = directory.is_some();
        let directory = directory.unwrap_or_else(|| Directory::unseen(&root));
        let builds = is_looked_at && (is_front || given.is_some());
        let is_opened_by_person = given.is_some();
        let opened = given.unwrap_or_else(|| root.clone());
        let window = self.add(opened, directory, builds)?;
        if is_front {
            self.0.set.borrow_mut().front = Some(window.key.clone());
        }
        if is_opened_by_person {
            self.remember(root);
        }
        Some(window)
    }

    /// A window for a project that is not open: put together at once (`builds`), or waiting. `None` when it could not be
    /// put together: the person is told why.
    fn add(&self, root: PathBuf, directory: Directory, builds: bool) -> Option<NewWindow> {
        let root = std::path::absolute(&root).unwrap_or(root);
        let (key, left) = {
            let mut set = self.0.set.borrow_mut();
            set.opened += 1;
            (format!("project-{}", set.opened), set.left(&directory.real))
        };
        let mut state = self.state(&key, WindowKind::Project);
        let is_of_files = root == self.directory_of_files();
        if builds {
            state.open(self.startup(root.clone()));
            if let Some(error) = state.open_error.take() {
                self.0.rings.remove(&key);
                self.0.set.borrow_mut().untold.push(error);
                return None;
            }
            here::put_back(&mut state, left.clone());
            if is_of_files {
                single::prepare(&mut state);
            }
        } else {
            state.projects.wait(&root);
            // Until the system says so: behind other programs, and as a tab behind another one, it never does, and nobody
            // looks at the project.
            state.has_focus = false;
            here::follow_the_person(&mut state);
        }
        logs::project(&directory.real, true);
        let place = left.window.clone();
        let mut set = self.0.set.borrow_mut();
        set.open.push(Open {
            key: key.clone(),
            main: state.main_thread(),
            project: state.project.clone(),
            root,
            directory,
            title: String::new(),
            is_built: builds,
            is_of_files,
            is_leaving: false,
            state: left,
            bounds: None,
        });
        set.retitle();
        let title = set.get(&key).map(|open| open.title.clone());
        drop(set);
        self.tell_behind();
        Some(NewWindow {
            key,
            kind: WindowKind::Project,
            state,
            title: title.unwrap_or_default(),
            place,
        })
    }

    fn new_welcome(&self) -> NewWindow {
        self.process().reload();
        self.0.set.borrow_mut().has_welcome = true;
        NewWindow {
            key: WELCOME.into(),
            kind: WindowKind::Welcome,
            state: self.state(WELCOME, WindowKind::Welcome),
            title: crate::t_app_name(),
            place: None,
        }
    }

    /// Opens a directory as a project, in a window of its own; the window of the project comes to the front when the
    /// directory is open already (UI-8). The directory is looked at aside (AR-4).
    pub fn open_directory(&self, path: PathBuf) {
        self.open_for(path, None);
    }

    /// The same, and the project of the window `key` closes once the other one is there (UI-06): it asks about its documents
    /// first, and stays when the person does not let them go.
    pub(crate) fn open_instead(&self, path: PathBuf, key: &str) {
        self.open_for(path, Some(key.to_owned()));
    }

    fn open_for(&self, path: PathBuf, instead: Option<String>) {
        let roots = self.built_roots();
        self.find_out(move || {
            let found = directory::look(&path).map(|found| (found, gone_of(&roots)));
            News::Looked {
                path,
                found,
                visit: None,
                instead,
            }
        });
    }

    /// Opens what came from outside the windows ([`files`]), one after another: a directory as a project, a file in the
    /// project that has it, with the caret at its place. The window of the last one is in front.
    pub fn open_from_outside(&self, all: Vec<Outside>) {
        self.open_those(all, |_| true);
    }

    /// Opens what `is_wanted` of them; it is asked on another thread and may look at the disk.
    fn open_those(&self, all: Vec<Outside>, is_wanted: fn(&Outside) -> bool) {
        let roots = self.built_roots();
        let of_files = self.directory_of_files();
        let has_window = self.front().is_some();
        self.find_out(move || {
            let home = std::env::home_dir().map(|home| directory::real_path(&home));
            let home = home.as_deref();
            let wanted = all.into_iter().filter(is_wanted);
            let found = wanted.map(|outside| {
                let found = match files::look(outside.looked_at(), home) {
                    Ok(files::Found::File(file)) => {
                        let near = outside.near.as_deref();
                        return News::File {
                            file,
                            near: near.and_then(|near| files::near(near, home)),
                            outside,
                            of_files: (!has_window).then(|| single::directory(&of_files)),
                        };
                    }
                    Ok(files::Found::Directory(directory)) => Ok((directory, gone_of(&roots))),
                    Err(error) => {
                        outside.failed(&error);
                        Err(error)
                    }
                };
                News::Looked {
                    path: outside.path,
                    found,
                    visit: outside.visit,
                    instead: None,
                }
            });
            News::Many(found.collect())
        });
    }

    /// Opens the directories among the paths, each as a project.
    fn open_directories_among(&self, paths: &[PathBuf]) {
        let all = paths.iter().cloned().map(Outside::new).collect();
        self.open_those(all, |outside| outside.path.is_dir());
    }

    /// The directories of the projects that are put together.
    fn built_roots(&self) -> Vec<PathBuf> {
        let set = self.0.set.borrow();
        let built = set.open.iter().filter(|open| open.is_built);
        built.map(|open| open.root.clone()).collect()
    }

    fn open_file(
        &self,
        file: files::File,
        near: Option<files::File>,
        outside: Outside,
        of_files: Option<Directory>,
    ) {
        let known = {
            let set = self.0.set.borrow();
            if set.is_quitting {
                return;
            }
            let projects = || {
                let open = set.open.iter();
                open.map(|open| (open.root.as_path(), open.directory.real.as_path()))
            };
            let near = || near.as_ref()?.place_in(projects());
            match file.place_in(projects()) {
                Some((at, path)) => Some((set.open[at].key.clone(), path)),
                None => near()
                    .map(|(at, _)| set.open[at].key.clone())
                    .or_else(|| set.front().map(|it| it.key.clone()))
                    .map(|key| (key, file.real.clone())),
            }
        };
        // git compares copies in the directory for temporary files, which is no project.
        let compared = near.filter(|_| outside.against.is_some());
        let project = compared.and_then(|near| near.project).or(file.project);
        let project = project.filter(|_| !outside.is_single);
        let (key, path) = match (known, project) {
            (Some((key, path)), _) => {
                self.go_to(&key);
                (key, path)
            }
            (None, Some(project)) => {
                let directory = Directory::of(&project);
                self.open_looked(project, directory, &[]);
                let Some(key) = self.front() else {
                    return;
                };
                (key, file.real)
            }
            (None, None) => {
                let Some(directory) = of_files else {
                    // The window closed meanwhile: looked at again, with a directory for the files.
                    return self.open_from_outside(vec![outside]);
                };
                let Some(key) = self.open_window_of_files(directory) else {
                    return;
                };
                (key, file.real)
            }
        };
        let path = match outside.is_nothing() {
            true => outside.path,
            false => path,
        };
        self.post(&key, Mail::Open(Outside { path, ..outside }));
    }

    /// Whether a window opened: the project was not open yet.
    fn open_looked(&self, path: PathBuf, directory: Directory, gone: &[PathBuf]) -> bool {
        let known = {
            let set = self.0.set.borrow();
            if set.is_quitting {
                return false;
            }
            let known = set.of_directory(&directory, None);
            known.map(|open| (open.key.clone(), open.root.clone()))
        };
        if let Some((key, root)) = known {
            // Open under the name it had before, which is not there any more: the project says so (docs/decisions/0044).
            if gone.contains(&root) {
                self.post(&key, Mail::Refused(said::renamed(&directory.real, &root)));
            }
            self.go_to(&key);
            return false;
        }
        let real = directory.real.clone();
        let Some(window) = self.add(path, directory, true) else {
            self.tell_untold();
            return false;
        };
        self.remember(real);
        self.0.set.borrow_mut().front = Some(window.key.clone());
        self.tell_behind();
        self.0.windows.open(window);
        self.close_welcome();
        self.0.rings.ring_all();
        true
    }

    /// The window without a project goes: a project is open.
    fn close_welcome(&self) {
        let had = std::mem::take(&mut self.0.set.borrow_mut().has_welcome);
        if had {
            self.0.windows.close(WELCOME);
            self.forget(WELCOME);
        }
    }

    /// Nothing is left of a window that goes.
    fn forget(&self, key: &str) {
        self.0.rings.remove(key);
        self.0.mail.borrow_mut().remove(key);
    }

    /// Opens the window without a project, or brings it to the front.
    fn show_welcome(&self) {
        if self.0.set.borrow().has_welcome {
            self.0.windows.focus(WELCOME);
            return;
        }
        let window = self.new_welcome();
        self.0.windows.open(window);
    }

    /// The system was asked for the program while none of its windows is shown, such as by a click on its icon in the
    /// Dock: the window of the project nearest to the front, else the window without a project (UI-8, macOS).
    pub fn reopen(&self) {
        let front = self.front();
        match front {
            Some(key) => self.go_to(&key),
            None => self.show_welcome(),
        }
    }

    /// The key of the window of the project nearest to the front, also of one that waits.
    fn front(&self) -> Option<String> {
        let set = self.0.set.borrow();
        set.front().map(|open| open.key.clone())
    }

    /// A command of the menu while no window of the program is in front (docs/decisions/0044): Open Project… needs none,
    /// the others go to the window of the project nearest to the front, Recent Projects and Clone Repository… without a
    /// project to the window without one. Whether the program quits: Quit asks every window.
    pub fn run_without_window(&self, command: &str) {
        match self.front() {
            Some(key) => {
                self.go_to(&key);
                self.post(&key, Mail::Run(command.to_owned()));
            }
            None if matches!(
                command,
                plugin::RECENT_PROJECTS | plugin::CLONE | plugin::NEW_PROJECT
            ) =>
            {
                self.show_welcome();
                self.post(WELCOME, Mail::Run(command.to_owned()));
            }
            None => {}
        }
    }

    /// The dialog of the system may open: one at a time.
    fn begins_choosing(&self) -> bool {
        !std::mem::replace(&mut self.0.set.borrow_mut().is_choosing, true)
    }

    /// The person chose a directory for a project in the dialog of the window `key`, which knows where it opens (UI-06).
    fn chosen_in(&self, key: &str, chosen: rune::FileDialogResult) {
        match chosen {
            Ok(Some(path)) if self.0.set.borrow().get(key).is_some() => {
                self.0.set.borrow_mut().is_choosing = false;
                self.post(key, Mail::Chosen(path));
            }
            chosen => self.chosen(chosen),
        }
    }

    /// What the person chose in it: nothing when they closed it; why, when it could not be shown.
    fn chosen(&self, chosen: rune::FileDialogResult) {
        self.0.set.borrow_mut().is_choosing = false;
        match chosen {
            Ok(Some(chosen)) => self.open_single(chosen),
            Ok(None) => {}
            Err(error) => self.tell(Mail::Failed(directory::no_dialog(&error.to_string()))),
        }
    }

    // The windows of the projects that wait.

    /// A window has the focus. A project that waits is put together now that the person looks at it, unless its window
    /// only opened with the others of the start.
    fn focused(&self, key: &str) -> Looks {
        let waits = {
            let mut set = self.0.set.borrow_mut();
            if let Some(until) = set.starts_until {
                let is_front = set.front.as_deref() == Some(key);
                let left = until.saturating_sub(self.now());
                if !left.is_zero() && !is_front {
                    return Looks::Later(left);
                }
                set.starts_until = None;
            }
            let Some(open) = set.get(key) else {
                return Looks::Now;
            };
            let waits = !open.is_built;
            let had = set.front.replace(key.to_owned());
            drop(set);
            if had.as_deref() != Some(key) {
                self.tell_behind();
            }
            waits
        };
        if waits {
            self.reach(key);
        }
        Looks::Now
    }

    /// Looks for the directory of a project that waits.
    fn reach(&self, key: &str) {
        let Some(root) = self.0.set.borrow().get(key).map(|open| open.root.clone()) else {
            return;
        };
        let key = key.to_owned();
        self.find_out(move || {
            let found = std::fs::read_dir(&root).map(|_| Directory::of(&root));
            News::Reached {
                key,
                found: found.map_err(|error| error.to_string()),
            }
        });
    }

    fn reached(&self, key: String, found: Result<Directory, String>) {
        let directory = match found {
            Ok(directory) => directory,
            Err(reason) => return self.post(&key, Mail::Unreachable(reason)),
        };
        let mut set = self.0.set.borrow_mut();
        // The same directory is open already, by another name that the start could not look at in time: this window goes,
        // its tabs open there, and that project comes to the front (docs/decisions/0044).
        let other = set
            .of_directory(&directory, Some(&key))
            .map(|open| open.key.clone());
        let Some(at) = set.at(&key) else {
            return;
        };
        if let Some(other) = other {
            let here = set.open.remove(at);
            set.retitle();
            if let Some(open) = set.get_mut(&other)
                && !open.is_built
            {
                add_tabs(&mut open.state.tabs, here.state.tabs.clone());
            }
            let is_built = set.get(&other).is_some_and(|open| open.is_built);
            drop(set);
            self.tell_behind();
            self.forget(&key);
            self.0.windows.close(&key);
            if is_built {
                self.post(&other, Mail::Tabs(here.state.tabs));
            }
            self.go_to(&other);
            return;
        }
        let open = &mut set.open[at];
        if open.is_built {
            return;
        }
        open.directory = directory;
        open.is_built = true;
        drop(set);
        self.post(&key, Mail::Build);
    }

    /// The window of a project that waited could not put it together: it waits again.
    fn waits_again(&self, key: &str) {
        if let Some(open) = self.0.set.borrow_mut().get_mut(key) {
            open.is_built = false;
        }
    }

    /// The directory a project was opened with, and how it was left.
    fn project(&self, key: &str) -> Option<(PathBuf, ProjectState)> {
        let set = self.0.set.borrow();
        set.get(key)
            .map(|open| (open.root.clone(), open.state.clone()))
    }

    // The set as the person sees it.

    /// The open projects in their order.
    pub fn open_projects(&self) -> Vec<OpenProject> {
        let set = self.0.set.borrow();
        let open = set.open.iter().map(|open| OpenProject {
            key: open.key.clone(),
            root: open.directory.real.clone(),
            title: open.title.clone(),
        });
        open.collect()
    }

    /// The projects the person opened, the last one first, and what is wrong with their file.
    pub fn recent(&self) -> (Vec<PathBuf>, Option<String>) {
        let set = self.0.set.borrow();
        (set.recent.clone(), set.recent_problem.clone())
    }

    /// The commands the person ran from the lists of actions, the last one first.
    pub(crate) fn actions(&self) -> Vec<String> {
        self.0.set.borrow().actions.clone()
    }

    /// The person ran a command from a list.
    pub(crate) fn ran_action(&self, command: &str) {
        actions::put_first(&mut self.0.set.borrow_mut().actions, command);
    }

    /// How the person marked the project with this real root (U24).
    pub(crate) fn mark_of(&self, root: &Path) -> Mark {
        let set = self.0.set.borrow();
        let mark = set.marks.iter().find(|(known, _)| known == root);
        mark.map(|(_, mark)| mark.clone()).unwrap_or_default()
    }

    /// The person marked a project. Another name is in the titles of every window at once.
    pub(crate) fn mark(&self, root: &Path, mark: Mark) {
        let mut set = self.0.set.borrow_mut();
        put_mark(&mut set.marks, root, mark);
        set.retitle();
        drop(set);
        self.0.rings.ring_all();
    }

    /// The names that the person gave to projects (UI-10), by their real roots.
    pub(crate) fn names(&self) -> Vec<(PathBuf, String)> {
        let set = self.0.set.borrow();
        let named = set.marks.iter();
        let named = named.filter_map(|(root, mark)| Some((root.clone(), mark.name.clone()?)));
        named.collect()
    }

    /// The title of the window of a project.
    pub fn title_of(&self, key: &str) -> Option<String> {
        self.0.set.borrow().get(key).map(|open| open.title.clone())
    }

    /// Brings the window of a project to the front.
    pub fn go_to(&self, key: &str) {
        self.0.set.borrow_mut().starts_until = None;
        self.0.windows.focus(key);
    }

    /// Brings the project `by` places after the one of the window to the front, round.
    fn step(&self, key: &str, by: isize) {
        let next = {
            let set = self.0.set.borrow();
            let count = set.open.len() as isize;
            let Some(at) = set.at(key).filter(|_| count > 1) else {
                return;
            };
            set.open[(at as isize + by).rem_euclid(count) as usize]
                .key
                .clone()
        };
        self.go_to(&next);
    }

    // Closing and quitting.

    /// Close All Projects, and Close Other Projects with the window that stays (U41): each window closes as with Close
    /// Project, so each asks about its own documents, and the ones that stay open are the ones where the person said so.
    fn close_all(&self, but: Option<&str>) {
        for open in self.open_projects() {
            if but != Some(open.key.as_str()) {
                self.post(&open.key, Mail::Run(plugin::CLOSE_PROJECT.to_owned()));
            }
        }
    }

    /// The window of a project is about to close: the last one leaves the window without a project, opened first, so the
    /// program is never without a window (UI-8).
    fn closing(&self, key: &str) {
        let is_last = {
            let mut set = self.0.set.borrow_mut();
            let Some(open) = set.get_mut(key) else {
                return;
            };
            open.is_leaving = true;
            // Several of them may close at once (Close All Projects).
            set.open.iter().all(|open| open.is_leaving) && !set.is_quitting
        };
        if is_last {
            self.show_welcome();
        }
    }

    /// A window closed. When the program quits its project stays one of the open ones.
    fn closed(&self, key: &str) {
        if self.0.set.borrow().is_quitting || rune::quitting() {
            return;
        }
        self.forget(key);
        self.0.windows.forget(key);
        let mut set = self.0.set.borrow_mut();
        if key == WELCOME {
            set.has_welcome = false;
            return;
        }
        let Some(at) = set.at(key) else {
            return;
        };
        let open = set.open.remove(at);
        logs::project(&open.directory.real, false);
        if !open.is_of_files {
            set.closed.retain(|known| known.root != open.state.root);
            set.closed.insert(0, open.state);
        }
        set.retitle();
        if set.front.as_deref() == Some(key) {
            set.front = None;
        }
        drop(set);
        self.tell_behind();
        self.look_where();
        self.0.rings.ring_all();
    }

    /// Whether a window is open.
    pub fn has_windows(&self) -> bool {
        let set = self.0.set.borrow();
        set.has_welcome || !set.open.is_empty()
    }

    /// The program quits: what is open stays open for the next run.
    fn quits(&self) {
        self.0.set.borrow_mut().is_quitting = true;
    }

    /// Somebody answered Cancel: every window goes on.
    fn stays(&self) {
        self.0.is_quit_confirmed.set(false);
        let keys: Vec<String> = {
            let set = self.0.set.borrow();
            set.open.iter().map(|open| open.key.clone()).collect()
        };
        for key in keys {
            self.post(&key, Mail::Stay);
        }
    }

    // The set on the disk.

    /// How the project of a window is now; whether it changed since the set was told last.
    fn deposit(&self, key: &str, state: ProjectState) -> bool {
        let mut set = self.0.set.borrow_mut();
        let Some(open) = set.get_mut(key) else {
            return false;
        };
        // Where the window is comes another way.
        let window = open.state.window.clone();
        let state = ProjectState { window, ..state };
        let changed = open.state != state;
        open.state = state;
        changed
    }

    /// The last write of the set failed, and a window has to look at it again.
    fn tries_again(&self) -> bool {
        self.0.set.borrow().writer.tries_again()
    }

    /// Looks where the windows are: one of them moved, opened or closed. The tabs of one window of the system move with
    /// the one in front, and only that one hears of it.
    fn look_where(&self) {
        let mut moved = false;
        let mut set = self.0.set.borrow_mut();
        for open in &mut set.open {
            let Some(frame) = self.0.windows.frame(&open.key) else {
                continue;
            };
            moved |= open.bounds != Some(frame.bounds);
            open.bounds = Some(frame.bounds);
            open.state.window = frame.place.or(open.state.window.take());
        }
        drop(set);
        if moved {
            self.0.rings.ring_all();
        }
    }

    /// How high the row of the tabs of the system over the window is, when it has one: the windows of the projects are
    /// tabs of one window (UI-8). Rune does not say it: the windows with the same bounds are the tabs of one; a window
    /// that just opened comes into it.
    fn tab_bar(&self, key: &str) -> Option<f32> {
        let set = self.0.set.borrow();
        let here = set.get(key)?;
        let is_beside = |open: &&Open| {
            open.key != key
                && (here.bounds.is_none() || open.bounds.is_none() || open.bounds == here.bounds)
        };
        let has_tabs = self.0.windows.has_tabs() && set.open.iter().any(|open| is_beside(&open));
        has_tabs.then_some(TAB_BAR)
    }

    /// Writes the set when it is not what was written; when to look again.
    fn save(&self, at_once: bool) -> Option<Duration> {
        let now = self.now();
        let (next, file) = {
            let mut set = self.0.set.borrow_mut();
            let file = set.file.clone().filter(|_| !set.keeps_file)?;
            let saved = set.saved();
            (set.writer.look(saved, now, at_once, false), file)
        };
        match next {
            Next::Nothing => None,
            Next::Later(at) => Some(at.saturating_sub(now)),
            Next::Write { number, text, once } => {
                let patience = if once {
                    Patience::Once
                } else {
                    Patience::Again
                };
                let order = self.0.order.clone();
                self.find_out(move || News::Written {
                    number,
                    failed: written(&file, &text, number, &order, patience),
                });
                None
            }
        }
    }

    /// Writes what is open now, on this thread: the session of the person ends, and nothing waits for another one.
    fn write_now(&self) {
        let now = self.now();
        let mut set = self.0.set.borrow_mut();
        let Some(file) = set.file.clone().filter(|_| !set.keeps_file) else {
            return;
        };
        let saved = set.saved();
        if let Next::Write { number, text, .. } = set.writer.look(saved, now, true, true) {
            let _ = written(&file, &text, number, &self.0.order, Patience::Once);
        }
    }

    /// The last write of this run, for a thread that the end of the program waits for: what is open now, and the recent
    /// projects that are not written yet.
    fn last_write(&self) -> Option<impl FnOnce() + Send + 'static + use<>> {
        let now = self.now();
        let mut set = self.0.set.borrow_mut();
        if std::mem::replace(&mut set.is_over, true) {
            return None;
        }
        // The set is another process's to keep once the last write is on the disk.
        let owner = set.owner.take();
        let file = set.file.take().filter(|_| !set.keeps_file);
        let next = file.map(|file| {
            let saved = set.saved();
            (file, set.writer.look(saved, now, true, true))
        });
        let (order, turns) = (self.0.order.clone(), self.0.turns.clone());
        Some(move || {
            if let Some((file, Next::Write { number, text, .. })) = next {
                let _ = written(&file, &text, number, &order, Patience::Once);
            }
            while turns.next().is_some() {}
            drop(owner);
        })
    }

    /// Works with the file of the recent projects after what was asked before: two threads would write the projects in
    /// any order.
    fn ask_recent(&self, work: impl FnOnce() -> News + Send + 'static) {
        self.0.set.borrow_mut().recent_asked += 1;
        let (say, rings) = (self.0.say.clone(), self.0.rings.clone());
        let turns = self.0.turns.clone();
        turns.add(Box::new(work));
        aside(move || {
            if let Some(news) = turns.next() {
                let _ = say.try_send(news);
                rings.ring_all();
            }
        });
    }

    /// The recent projects of the disk.
    fn read_recent(&self) {
        let file = RecentFile::of(self.0.setup.paths.as_ref());
        if file.path().is_none() {
            return;
        }
        self.ask_recent(move || News::Recent {
            list: file.read(),
            unwritten: None,
        });
    }

    /// The person opened a project: it is the first of the recent ones, by its real path. One started without the files
    /// of a person has the list of this run.
    fn remember(&self, root: PathBuf) {
        {
            let mut set = self.0.set.borrow_mut();
            set.recent.retain(|known| *known != root);
            set.recent.insert(0, root.clone());
        }
        self.change_recent(move |file| file.add(&root));
    }

    /// The person wants the project out of the list of the recent ones (U21).
    pub(crate) fn forget_project(&self, root: &Path) {
        self.0.set.borrow_mut().recent.retain(|known| known != root);
        let root = root.to_owned();
        self.change_recent(move |file| file.remove(&root));
    }

    /// Changes the file of the recent projects; without the files of a person there is none.
    fn change_recent(
        &self,
        change: impl Fn(&RecentFile) -> std::io::Result<Vec<PathBuf>> + Send + 'static,
    ) {
        let file = RecentFile::of(self.0.setup.paths.as_ref());
        let Some(place) = file.path().map(Path::to_owned) else {
            return;
        };
        self.ask_recent(move || {
            let read = file.read();
            // What the system refused is done again (docs/decisions/0114); the projects opened since wait for their turn.
            let changed = file.clone();
            let written = webcyclone_core::writes::write(
                &place,
                webcyclone_core::writes::Place::Data,
                webcyclone_core::writes::Kind::Change,
                Patience::Again,
                None,
                move || change(&changed),
            );
            match futures_lite::future::block_on(written) {
                // Written anew, also when it could not be read.
                Ok(list) => News::Recent {
                    list: Ok(list),
                    unwritten: None,
                },
                Err(error) => {
                    let failure = Failure::of(&error, &place);
                    let told = said::recent(file.path(), &error.to_string(), failure);
                    News::Recent {
                        list: read,
                        unwritten: Some((told, failure)),
                    }
                }
            }
        });
    }

    // What the background found.

    /// Does what the background found since the last time; a window calls it at the start of its frame.
    pub fn hear(&self) {
        while let Ok(news) = self.0.news.try_recv() {
            self.hears(news);
        }
    }

    fn hears(&self, news: News) {
        match news {
            News::Looked {
                path,
                found,
                visit,
                instead,
            } => match found {
                Ok((directory, gone)) => {
                    let is_new = self.open_looked(path, directory, &gone);
                    if let Some(key) = instead.filter(|_| is_new) {
                        self.post(&key, Mail::Run(plugin::CLOSE_PROJECT.to_owned()));
                    }
                    if let (Some(visit), Some(key)) = (visit, self.front()) {
                        self.post(&key, Mail::Visit(visit));
                    }
                }
                Err(error) => self.tell(Mail::Refused(error)),
            },
            News::File {
                file,
                near,
                outside,
                of_files,
            } => self.open_file(file, near, outside, of_files),
            News::Reached { key, found } => self.reached(key, found),
            News::Written { number, failed } => self.wrote(number, failed),
            News::Recent { list, unwritten } => self.hear_recent(list, unwritten),
            News::Told(error) => self.tell(Mail::Failed(error)),
            News::Many(all) => all.into_iter().for_each(|news| self.hears(news)),
            News::For(key, mail) => self.post(&key, *mail),
        }
    }

    fn wrote(&self, number: u64, failed: Option<(String, Failure)>) {
        let now = self.now();
        let mut set = self.0.set.borrow_mut();
        set.writer.ended(number, failed.is_none(), now);
        let Some((reason, failure)) = failed else {
            return;
        };
        let Some(file) = set.file.clone() else {
            return;
        };
        drop(set);
        if webcyclone_core::writes::is_news(webcyclone_core::writes::Place::Data, failure) {
            self.tell(Mail::NotUsed(vec![said::unwritable_file(
                &file, &reason, failure,
            )]));
        }
    }

    fn hear_recent(
        &self,
        list: Result<Vec<PathBuf>, String>,
        unwritten: Option<(ApiError, Failure)>,
    ) {
        let mut set = self.0.set.borrow_mut();
        set.recent_asked -= 1;
        match list {
            // A project opened since is not in this list yet: the next one has it.
            Ok(_) if set.recent_asked > 0 => {}
            // The projects of this run stay first when the file does not have them.
            Ok(list) if unwritten.is_some() => {
                let new = list.into_iter().filter(|root| !set.recent.contains(root));
                let new: Vec<PathBuf> = new.collect();
                set.recent.extend(new);
            }
            Ok(list) => {
                set.recent = list;
                set.recent_problem = None;
            }
            Err(problem) => set.recent_problem = Some(problem),
        }
        let Some((error, failure)) = unwritten else {
            return;
        };
        if std::mem::replace(&mut set.recent_was_told, true) {
            return;
        }
        drop(set);
        if webcyclone_core::writes::is_news(webcyclone_core::writes::Place::Data, failure) {
            self.tell(Mail::NotUsed(vec![error]));
        }
    }

    /// Tells the person something in the window of the project in front, else in the one without a project, which opens
    /// if it is not there.
    fn tell(&self, mail: Mail) {
        let front = {
            let set = self.0.set.borrow();
            let front = set.front().filter(|open| open.is_built);
            let built = front.or_else(|| set.open.iter().rev().find(|open| open.is_built));
            let front = built.or_else(|| set.front());
            front.map(|open| open.key.clone())
        };
        match front {
            Some(key) => self.post(&key, mail),
            None => {
                if !self.0.set.borrow().has_welcome {
                    self.show_welcome();
                }
                self.post(WELCOME, mail);
            }
        }
    }

    /// Tells what the start or an opening could not open, if nobody was told yet.
    fn tell_untold(&self) {
        let untold = std::mem::take(&mut self.0.set.borrow_mut().untold);
        if !untold.is_empty() {
            self.tell(Mail::NotUsed(untold));
        }
    }
}

/// Writes the set; why it was not written.
fn written(
    file: &Path,
    text: &str,
    number: u64,
    order: &Arc<Mutex<u64>>,
    patience: Patience,
) -> Option<(String, Failure)> {
    let write = file::write(file, text, number, order, patience);
    let error = futures_lite::future::block_on(write).err()?;
    // A newer write of the set took the place of this one.
    let is_news = !webcyclone_core::writes::is_replaced(&error);
    is_news.then(|| (error.to_string(), Failure::of(&error, file)))
}

/// The directories that are not there any more.
fn gone_of(roots: &[PathBuf]) -> Vec<PathBuf> {
    let gone = roots.iter().filter(|root| !root.exists());
    gone.cloned().collect()
}

/// The tabs of `more` that `tabs` does not have.
fn add_tabs(tabs: &mut file::TabPlaces, more: file::TabPlaces) {
    for tab in more.tabs {
        if !tabs.tabs.iter().any(|known| known.path == tab.path) {
            tabs.tabs.push(tab);
        }
    }
    tabs.active = tabs.active.take().or(more.active);
    tabs.splits = tabs.splits.take().or(more.splits);
}

/// `bounds` moved into `area`, and made smaller if they are bigger than it: a window opens whole on its display.
pub(crate) fn fit(bounds: Rect, area: Rect) -> Rect {
    let width = bounds.width.min(area.width);
    let height = bounds.height.min(area.height);
    Rect::new(
        bounds.x.min(area.x + area.width - width).max(area.x),
        bounds.y.min(area.y + area.height - height).max(area.y),
        width,
        height,
    )
}

/// The scenes of the windows of the program.
pub const SCENES: &[crate::window::Scene] = &[
    ("s3-welcome", |s| here::scene_welcome(s)),
    ("s3-welcome-dark", |s| {
        here::scene_welcome(s);
        crate::window::set_dark(s, true);
    }),
    ("s3-waiting", |s| here::scene_waiting(s)),
    ("s3-trust", trust::scene),
    ("s3-running", crate::leaving::scene_running),
    ("s3-running-dark", |s| {
        crate::leaving::scene_running(s);
        crate::window::set_dark(s, true);
    }),
];
