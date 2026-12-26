//! The windows of a program without a screen, for the tests of the set (docs/decisions/0164): each is a headless runtime
//! of its own, as the tests of the stations have one (`crate::testing`), and the desk does what the program asks of the
//! windows of the system: opens, closes, brings to the front, gives them a menu.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use rune::{CloseResponse, Env, QuitCleanupStatus, QuitReason, QuitResponse, Runtime, Shell, Tx};
use tempfile::TempDir;
use webcyclone_core::{
    Paths,
    api::{commands::Argument, errors::ApiError},
};

use super::{Frame, NewWindow, Program, Setup, Start, WindowKind, Windows, menu};
use crate::{
    project::{RegisterPlugins, RegisterPluginsWithViews, Startup},
    runtime::ThreadPool,
    testing::WAIT,
    window::{self, Opening, State},
};

/// What the program asked of the windows and nobody did yet.
enum Asks {
    Open(Box<NewWindow>),
    Close(String),
    Focus(String),
}

#[derive(Default)]
struct Asked {
    queue: RefCell<VecDeque<Asks>>,
    /// Where each window is, as the system would say.
    frames: RefCell<HashMap<String, Frame>>,
    menus: RefCell<HashMap<String, Vec<menu::Item>>>,
    has_tabs: Cell<bool>,
    is_full_screen: Cell<bool>,
}

struct Screen(Rc<Asked>);

impl Windows for Screen {
    fn open(&self, window: NewWindow) {
        let window = Asks::Open(Box::new(window));
        self.0.queue.borrow_mut().push_back(window);
    }

    fn close(&self, key: &str) {
        self.0.queue.borrow_mut().push_back(Asks::Close(key.into()));
    }

    fn focus(&self, key: &str) {
        self.0.queue.borrow_mut().push_back(Asks::Focus(key.into()));
    }

    fn frame(&self, key: &str) -> Option<Frame> {
        self.0.frames.borrow().get(key).cloned()
    }

    fn has_tabs(&self) -> bool {
        self.0.has_tabs.get()
    }

    fn forget(&self, key: &str) {
        self.0.frames.borrow_mut().remove(key);
        self.0.menus.borrow_mut().remove(key);
    }

    fn set_menu(&self, key: &str, items: Vec<menu::Item>) {
        self.0.menus.borrow_mut().insert(key.into(), items);
    }

    fn is_full_screen(&self, _key: &str) -> bool {
        self.0.is_full_screen.get()
    }
}

/// The files of the person of a test: a temporary directory that goes when it is dropped, so two runs of the program one
/// after the other have the same set.
pub struct Person(TempDir);

impl Default for Person {
    fn default() -> Self {
        Self::new()
    }
}

impl Person {
    pub fn new() -> Self {
        let made = tempfile::Builder::new().prefix("config-").tempdir();
        Self(made.expect("a temporary configuration"))
    }

    pub fn paths(&self) -> Paths {
        Paths::new(self.0.path())
    }

    /// The settings of the person.
    pub fn settings(self, toml: &str) -> Self {
        std::fs::write(self.paths().settings(), toml).expect("the settings are written");
        self
    }

    /// The file of the set of projects.
    pub fn set(&self) -> PathBuf {
        self.paths().data_dir().join(super::file::FILE)
    }

    /// Writes the set of a last run by hand: the projects open in this order, `active` in front, each with one tab
    /// `f.ts` and its caret on the line of its place among them.
    pub fn write_set(&self, open: &[&Path], active: &Path) {
        let quoted = |root: &Path| format!("{:?}", root.to_str().expect("the path is a text"));
        let roots: Vec<String> = open.iter().map(|root| quoted(root)).collect();
        let mut text = format!(
            "version = 1\nopen = [{}]\nactive = {}\n",
            roots.join(", "),
            quoted(active)
        );
        for (line, root) in open.iter().enumerate() {
            text.push_str(&format!(
                "[[project]]\nroot = {}\nactive-tab = \"f.ts\"\ntab = [{{ path = \"f.ts\", line = {line} }}]\n",
                quoted(root)
            ));
        }
        std::fs::create_dir_all(self.paths().data_dir()).expect("the directory of the data");
        std::fs::write(self.set(), text).expect("the set is written");
    }

    /// The roots in the list of the recent projects, the last opened first.
    pub fn recent(&self) -> Vec<PathBuf> {
        let file = crate::shell::recent::RecentFile::of(Some(&self.paths()));
        file.read().unwrap_or_default()
    }
}

/// A directory of a project with the name, inside a temporary one of its own.
pub struct Directory {
    _holder: TempDir,
    root: PathBuf,
}

impl Directory {
    pub fn new(name: &str) -> Self {
        let made = tempfile::Builder::new().prefix("work-").tempdir();
        let holder = made.expect("a temporary directory");
        // The path as the system says it: the tests compare roots.
        let root = holder
            .path()
            .canonicalize()
            .expect("it is there")
            .join(name);
        std::fs::create_dir(&root).expect("the directory of the project");
        Self {
            _holder: holder,
            root,
        }
    }

    /// A file of the project with its text; the directories are made.
    pub fn file(self, path: &str, text: &str) -> Self {
        let file = self.root.join(path);
        std::fs::create_dir_all(file.parent().expect("a file in a directory"))
            .expect("the directory is made");
        std::fs::write(file, text).expect("the file is written");
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).expect("the file is read")
    }
}

thread_local! {
    /// The files of the person and the plugins of the desk of this test: the program opens a project with a plain
    /// function (`Opening`).
    static OF_THE_TEST: RefCell<Option<(Paths, RegisterPlugins, RegisterPluginsWithViews, bool)>> =
        const { RefCell::new(None) };
}

fn opening(path: PathBuf) -> Startup {
    let mut startup = crate::testing::startup_without_person(path);
    OF_THE_TEST.with_borrow(|test| {
        if let Some((paths, plugins, with_views, watches)) = test {
            startup.paths = Ok(paths.clone());
            startup.register_plugins = *plugins;
            startup.register_plugins_with_views = *with_views;
            startup.watch_the_disk = *watches;
        }
    });
    startup
}

/// How a desk is made: the plugins of the projects, the interval of the looks at the set.
pub struct Making {
    pub plugins: RegisterPlugins,
    pub with_views: RegisterPluginsWithViews,
    /// How the projects open; the default is the one of the tests, with `plugins`.
    pub opening: Opening,
    pub remembers: bool,
    /// The projects watch the disk, as in the program; without it a test tells the watcher itself.
    pub watches: bool,
    /// The program starts behind other ones: no window of the start has the focus.
    pub is_behind: bool,
    /// The program has the directories of the person; without them it keeps nothing between the runs.
    pub has_files: bool,
    /// The program behind the windows (`crate::program`): the tests of `webcyclone-app` give theirs.
    pub behind: Option<crate::program::Starting>,
}

impl Default for Making {
    fn default() -> Self {
        Self {
            plugins: |_, _| Vec::new(),
            with_views: |_, _| (Vec::new(), Vec::new()),
            opening,
            remembers: true,
            watches: false,
            is_behind: false,
            has_files: true,
            behind: None,
        }
    }
}

/// A window on the desk.
pub struct Window {
    pub key: String,
    pub kind: WindowKind,
    pub title: String,
    pub rt: Runtime<State>,
    /// Where the program opened it: where it was the last time.
    #[cfg(test)]
    pub(super) place: Option<super::file::WindowPlace>,
}

/// The program with its windows.
pub struct Desk {
    pub program: Program,
    pub windows: Vec<Window>,
    /// The window in front.
    pub front: Option<String>,
    asked: Rc<Asked>,
    /// How many times the windows had asked to quit again by the last time somebody looked.
    quits_seen: usize,
}

impl Desk {
    /// Starts the program: the directory of the command line and the set of the last run of the person.
    pub fn start(person: &Person, named: Option<&Path>) -> Self {
        Self::start_as(person, named, Making::default())
    }

    pub fn start_as(person: &Person, named: Option<&Path>, making: Making) -> Self {
        OF_THE_TEST.replace(Some((
            person.paths(),
            making.plugins,
            making.with_views,
            making.watches,
        )));
        let asked = Rc::<Asked>::default();
        let setup = Setup {
            opening: making.opening,
            paths: making.has_files.then(|| person.paths()),
            register_themes: |_| Vec::new(),
            runtime: Arc::new(ThreadPool::shared()),
            behind: making.behind,
        };
        let program = Program::new(setup, Screen(asked.clone()));
        // The tests do not wait two seconds for a look.
        program.0.interval.set(Duration::from_millis(100));
        let mut desk = Self {
            windows: Vec::new(),
            front: None,
            asked,
            quits_seen: 0,
            program,
        };
        let windows = desk.program.start(Start {
            named: named.map(Path::to_owned),
            remembers: making.remembers,
        });
        for window in windows {
            let key = window.key.clone();
            desk.show(window);
            if !making.is_behind {
                desk.focus(&key);
            }
        }
        desk.frame();
        desk
    }

    /// The windows of the projects are the tabs of one window, as on macOS.
    pub fn with_tabs(self) -> Self {
        self.asked.has_tabs.set(true);
        self
    }

    fn show(&mut self, window: NewWindow) {
        let NewWindow {
            key,
            kind,
            state,
            title,
            #[cfg(test)]
            place,
            #[cfg(not(test))]
                place: _,
        } = window;
        let size = match kind {
            WindowKind::Project => window::SIZE,
            WindowKind::Welcome => super::welcome::SIZE,
        };
        let app = window::app_of(state, title.clone(), size);
        // Nothing is said about the focus, as on the screen: the system tells a window that gets it or loses it, and one
        // that opens behind another hears nothing.
        let rt = app.headless_runtime(size, Env::new(false, 2.));
        self.windows.push(Window {
            key,
            kind,
            title,
            rt,
            #[cfg(test)]
            place,
        });
    }

    /// The system gives the focus to a window: the person chose it, or it opened.
    pub fn focus(&mut self, key: &str) {
        for window in &mut self.windows {
            if window.key != key && window.rt.window_focused() {
                window.rt.window_focus(false);
                window.rt.frame(0.);
            }
        }
        if let Some(window) = self.windows.iter_mut().find(|window| window.key == key) {
            window.rt.window_focus(true);
            // The window hears of it in its frame.
            window.rt.frame(0.);
            self.front = Some(key.to_owned());
        }
    }

    /// The program goes behind other applications.
    pub fn go_behind(&mut self) {
        for window in &mut self.windows {
            window.rt.window_focus(false);
            window.rt.frame(0.);
        }
    }

    /// Says where a window is, with the place for the next run.
    #[cfg(test)]
    pub(super) fn place_for_the_next_run(&mut self, key: &str, place: super::file::WindowPlace) {
        let frame = Frame {
            bounds: [0., 0., place.bounds.width, place.bounds.height],
            place: Some(place),
        };
        self.asked.frames.borrow_mut().insert(key.to_owned(), frame);
        self.program.look_where();
    }

    /// Says where a window is, as the system does when it moved.
    pub fn place(&mut self, key: &str, bounds: [f32; 4]) {
        let frame = Frame {
            bounds,
            place: None,
        };
        self.asked.frames.borrow_mut().insert(key.to_owned(), frame);
        self.program.look_where();
    }

    /// A frame of every window, and what the program asked meanwhile.
    pub fn frame(&mut self) {
        for at in 0..self.windows.len() {
            self.windows[at].rt.frame(1. / 60.);
        }
        self.closes();
        loop {
            let asks = self.asked.queue.borrow_mut().pop_front();
            match asks {
                Some(Asks::Open(window)) => {
                    let key = window.key.clone();
                    self.show(*window);
                    self.focus(&key);
                }
                Some(Asks::Close(key)) => self.closed(&key),
                Some(Asks::Focus(key)) => self.focus(&key),
                None => break,
            }
        }
    }

    /// The windows that asked to close (`Tx::close_window`) go.
    fn closes(&mut self) {
        let mut gone = Vec::new();
        for window in &mut self.windows {
            if window.rt.take_shell_request() == Some(Shell::Close) {
                gone.push(window.key.clone());
            }
        }
        for key in gone {
            self.closed(&key);
        }
    }

    /// The system closes a window without asking it.
    pub fn closed(&mut self, key: &str) {
        let Some(at) = self.windows.iter().position(|window| window.key == key) else {
            return;
        };
        let mut window = self.windows.remove(at);
        window.rt.update(|s, _tx| super::closed(s));
        drop(window);
        if self.front.as_deref() == Some(key) {
            self.front = None;
            // The system gives the focus to the next window.
            if let Some(next) = self.windows.last().map(|window| window.key.clone()) {
                self.focus(&next);
            }
        }
    }

    /// The person presses the close button of a window that has nothing to ask. It may wait a frame for the last keys.
    pub fn close_by_the_button(&mut self, key: &str) {
        self.press_close(key);
        self.wait("the window closes", |desk| {
            desk.windows.iter().all(|window| window.key != key)
        });
    }

    /// The person presses the close button of a window; whether it closed at once.
    pub fn press_close(&mut self, key: &str) -> bool {
        let window = self.window(key);
        let closes = window.rt.request_close() == CloseResponse::Close;
        if closes {
            let at = self.windows.iter().position(|window| window.key == key);
            self.windows.remove(at.expect("the window"));
            self.front = self.front.take().filter(|front| front != key);
            self.frame();
        }
        closes
    }

    /// Frames until `condition` holds: the core and the disk work in real time.
    pub fn wait(&mut self, what: &str, mut condition: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            self.frame();
            if condition(self) {
                return;
            }
            assert!(Instant::now() < deadline, "waited {WAIT:?} in vain: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn settle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame();
        }
    }

    pub fn window(&mut self, key: &str) -> &mut Window {
        let window = self.windows.iter_mut().find(|window| window.key == key);
        window.unwrap_or_else(|| panic!("no window {key}"))
    }

    /// The window in front.
    pub fn front(&mut self) -> &mut Window {
        let front = self.front.clone().expect("a window in front");
        self.window(&front)
    }

    /// The window of a project, by the name of its directory; the title may say more.
    pub fn project(&mut self, root: &Path) -> &mut Window {
        let key = self.key_of(root);
        self.window(&key)
    }

    pub fn key_of(&self, root: &Path) -> String {
        let open = self.program.open_projects();
        let found = open.into_iter().find(|open| open.root == root);
        found
            .unwrap_or_else(|| panic!("{} is not open", root.display()))
            .key
    }

    /// Opens a directory as a project, as Open Project… and the list do, and waits for its window in front, with the files
    /// of the person read: until then every setting is the default one.
    pub fn open(&mut self, root: &Path) {
        self.program.open_directory(root.to_owned());
        let real = root.canonicalize().expect("the directory is there");
        self.wait("the project is in front", |desk| {
            let open = desk.program.open_projects().into_iter();
            let mut keys = open.filter(|open| open.root == real).map(|open| open.key);
            keys.next().is_some_and(|key| {
                let project = desk.window(&key).rt.state.project.as_ref();
                let is_read = project.is_some_and(|project| project.configuration_read.is_closed());
                desk.front.as_ref() == Some(&key) && is_read
            })
        });
        self.settle(2);
    }

    /// The roots of the open projects in their order.
    pub fn roots(&self) -> Vec<PathBuf> {
        let open = self.program.open_projects().into_iter();
        open.map(|open| open.root).collect()
    }

    /// Which of the open projects are put together.
    pub fn built(&self) -> Vec<bool> {
        let open = self.program.open_projects().into_iter();
        let built = open.map(|open| {
            let mut windows = self.windows.iter();
            let window = windows.find(|window| window.key == open.key);
            window.is_some_and(|window| window.rt.state.project.is_some())
        });
        built.collect()
    }

    pub fn has_welcome(&self) -> bool {
        self.windows
            .iter()
            .any(|window| window.kind == WindowKind::Welcome)
    }

    /// The titles of the open projects in their order.
    pub fn titles(&self) -> Vec<String> {
        let open = self.program.open_projects().into_iter();
        open.map(|open| open.title).collect()
    }

    /// The title of the window in front.
    pub fn front_title(&mut self) -> String {
        self.front().rt.state.title()
    }

    /// The windows fill the screen from now on, or do not.
    pub fn fill_the_screen(&self, is_full: bool) {
        self.asked.is_full_screen.set(is_full);
    }

    /// The menu of the system while the window is in front.
    pub fn menu(&self, key: &str) -> Vec<menu::Item> {
        let menus = self.asked.menus.borrow();
        menus.get(key).cloned().unwrap_or_default()
    }

    /// As if the system had no menu of the window: the next one is seen when it is set.
    pub fn forget_the_menu(&self, key: &str) {
        self.asked.menus.borrow_mut().remove(key);
    }

    /// The person chooses the item of a command in the menu of the window in front.
    pub fn choose_in_the_menu(&mut self, command: &str) {
        let key = self.front().key.clone();
        let item = menu::find(&self.menu(&key), command);
        assert!(item.is_some_and(|item| item.is_enabled), "{command}");
        let command = command.to_owned();
        let run = move |s: &mut State, tx: &mut Tx| super::here::run_from_the_menu(s, &command, tx);
        self.front().rt.update(run);
        self.settle(3);
    }

    /// Runs a command for the person in the window in front, and the frame that does it.
    pub fn run(&mut self, command: &str) {
        self.run_with(command, Vec::new());
    }

    pub fn run_with(&mut self, command: &str, args: Vec<Argument>) {
        let command = command.to_owned();
        self.front().rt.update(move |s, tx| match args.is_empty() {
            true => super::run_bound(s, &command, &webcyclone_core::ContextKeys::default(), tx),
            false => drop(window::run_command(s, &command, args, tx)),
        });
        self.settle(3);
    }

    /// The person chooses a directory in the dialog of the system, or closes it.
    pub fn choose(&mut self, directory: Option<&Path>) {
        let directory = directory.map(Path::to_owned);
        let front = self.front();
        assert!(front.rt.file_dialog().is_some(), "the dialog is open");
        let chosen = front.rt.resolve_file_dialog(directory);
        assert!(chosen.is_ok(), "{chosen:?}");
        self.frame();
    }

    /// Opens a file of the project of the window in front, as a person does.
    pub fn open_file(&mut self, path: &str) {
        crate::testing::open_file(&mut self.front().rt, path);
    }

    /// Asks every window whether the program may quit, as the system does (Cmd+Q), and quits when every one lets it. A
    /// window that saves its documents asks again by itself: `wait_for_the_quit` goes on from here.
    pub fn ask_to_quit(&mut self, reason: QuitReason) -> bool {
        for window in &mut self.windows {
            let answer = Rc::new(Cell::new(false));
            let told = answer.clone();
            window
                .rt
                .update(move |s, _tx| told.set(window::may_quit(s, reason)));
            if !answer.get() {
                return false;
            }
        }
        // Every window tells how its project is before the first of them has the set written: Rune calls `App::on_quit` of
        // them all, then what waits for the end, and here each window has a runtime of its own.
        for window in &mut self.windows {
            window.rt.update(|s, _tx| super::end(s));
        }
        for window in &mut self.windows {
            // Rune asks the windows of one runtime itself: they answered above.
            window.rt.update(|s, _tx| s.projects.let_go = true);
            assert_eq!(window.rt.request_quit(reason), QuitResponse::Quit);
        }
        true
    }

    /// Quits: a frame after a frame until every window let the program go and what it does at its end is over.
    pub fn quit(mut self) {
        if !self.ask_to_quit(QuitReason::User) {
            self.goes_on_quitting();
        }
        self.ends();
    }

    /// The windows that saved their documents ask to quit again (`Tx::request_quit`).
    pub fn goes_on_quitting(&mut self) {
        let deadline = Instant::now() + WAIT;
        loop {
            self.frame();
            if self.quits_again() {
                return;
            }
            assert!(Instant::now() < deadline, "the program does not quit");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A window whose documents are safe since the last time has every window asked again, once, as `Tx::request_quit`
    /// does; whether the program quits.
    pub fn quits_again(&mut self) -> bool {
        let asked = self.program.0.quits_asked.get();
        let is_new = std::mem::replace(&mut self.quits_seen, asked) != asked;
        is_new && self.ask_to_quit(QuitReason::User)
    }

    /// What the end of the program waits for is over.
    pub fn ends(mut self) {
        let deadline = Instant::now() + WAIT;
        let waits = |window: &Window| window.rt.quit_cleanup_status() == QuitCleanupStatus::Waiting;
        while self.windows.iter().any(waits) {
            assert!(Instant::now() < deadline, "the end takes too long");
            // Without time: the limit of the end is in seconds of the window.
            for window in &mut self.windows {
                window.rt.frame(0.);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The process ends without a word: a crash.
    pub fn crashes(self) {}
}

/// The errors on the cards of a window.
pub fn cards(rt: &Runtime<State>) -> Vec<ApiError> {
    let messages = rt.state.shell.messages.iter();
    messages
        .flat_map(|message| message.errors.clone())
        .collect()
}
