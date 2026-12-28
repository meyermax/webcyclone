//! The program on the headless runtime of its window for the tests of agents: what `tests/application/support.rs` of
//! `main` is on GPUI (stage S, docs/decisions/0165). The names are the same, so the tests came over with their words.
//!
//! The threads of the core, of the host of plugins and of the server of the control API are real; the window runs when
//! the test draws a frame. [`Running::settle`] lets everything run that began; what takes longer a test waits for with
//! [`Running::until`].

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use rune::{Ime, Key, KeyEvent, Mods, Runtime, clipboard::MemoryClipboard};
use webcyclone_app::{
    program::{PluginStartup, Program, ProgramStartup},
    projects::{Application, active_project},
};
use webcyclone_core::{
    ContextKeys, Keys, Paths, Runtime as CoreRuntime, UserPath,
    api::{
        BoxFuture,
        commands::{Argument, Commands as _},
        settings::Settings as _,
        values::Value,
    },
};
use webcyclone_ui::{
    Startup, State, palettes,
    seen::{self, Seen},
    shell,
    testing::{self, TestProject},
};

/// The files of the project of a [`Profile`].
pub const FILE: &str = "src/main.ts";
pub const OTHER_FILE: &str = "src/other.ts";
pub const NOTES_FILE: &str = "src/notes.txt";
pub const THIRD_FILE: &str = "src/third.txt";

/// How long a test waits for the threads of the program.
const WAIT: Duration = Duration::from_secs(20);

/// The size of the frames of a test, in seconds of the clock of the window.
const FRAME: f64 = 1. / 60.;

/// The files of a user and of a project.
pub struct Profile {
    files: TestProject,
}

/// The threads and the time of the program, and a wait of minutes that takes a moment: the timers of the program that end
/// in it end at once.
pub struct Clock {
    real: Arc<dyn CoreRuntime>,
    time: Mutex<Ahead>,
}

/// What a test moved the clock by, and the timers that wait: when each ends, and the channel closed then.
#[derive(Default)]
struct Ahead {
    by: Duration,
    timers: Vec<(Instant, async_channel::Sender<()>)>,
}

impl Clock {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            real: Arc::new(webcyclone_ui::runtime::ThreadPool::shared()),
            time: Mutex::default(),
        })
    }

    pub fn wait(&self, time: Duration) {
        let mut ahead = self.time.lock().unwrap();
        ahead.by += time;
        let now = Instant::now() + ahead.by;
        // A timer whose channel is closed is over.
        ahead.timers.retain(|(end, _)| *end > now);
    }
}

impl CoreRuntime for Clock {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.real.spawn(task);
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (sender, receiver) = async_channel::bounded::<()>(1);
        let end = self.now() + duration;
        self.time.lock().unwrap().timers.push((end, sender));
        let real = self.real.timer(duration);
        Box::pin(futures_lite::future::or(real, async move {
            let _ = receiver.recv().await;
        }))
    }

    fn now(&self) -> Instant {
        Instant::now() + self.time.lock().unwrap().by
    }

    /// The core waits with [`CoreRuntime::timer`], not with a thread of its own that knows the real time only.
    fn is_real_time(&self) -> bool {
        false
    }
}

/// How a program starts: the window, the plugins and the control API, which a test starts itself as a rule.
pub struct Starting {
    pub window: Startup,
    pub plugins: PluginStartup,
}

impl Profile {
    /// The project has [`FILE`] and three more.
    pub fn new() -> Rc<Self> {
        let files = TestProject::new()
            .with_plugins(
                webcyclone_app::register_builtin_plugins,
                webcyclone_app::register_builtin_views,
            )
            .file(FILE, "let a;\n")
            .file(OTHER_FILE, "let o;\n")
            .file(NOTES_FILE, "let o;\n")
            .file(THIRD_FILE, "let t;\n");
        Rc::new(Self { files })
    }

    pub fn project(&self) -> &Path {
        self.files.root()
    }

    /// The directory of the settings of the user, and of the data.
    pub fn config(&self) -> PathBuf {
        self.settings().parent().expect("a directory").to_owned()
    }

    pub fn settings(&self) -> PathBuf {
        self.files.paths().settings()
    }

    pub fn keymap(&self) -> PathBuf {
        self.files.paths().keymap()
    }

    /// The folder of the global third-party plugins of the user (PL-20).
    pub fn plugins(&self) -> PathBuf {
        self.files.paths().plugins()
    }

    pub fn paths(&self) -> Paths {
        self.files.paths()
    }

    pub fn startup(&self) -> Starting {
        Starting {
            window: Startup {
                // What changes on the disk the tests say themselves.
                watch_the_disk: false,
                ..self.files.startup()
            },
            plugins: PluginStartup {
                cache: Some(cache()),
                user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
                // No test opens the file manager of the system.
                reveal: Some(Arc::new(|_: &Path| {})),
                ..PluginStartup::default()
            },
        }
    }

    pub fn start(self: &Rc<Self>) -> Running {
        self.start_with(self.startup())
    }

    pub fn start_with(self: &Rc<Self>, startup: Starting) -> Running {
        let running = self.start_and_look(startup);
        // Until then every setting is the default one.
        running.until("the files of the person are read", |running| {
            let rt = running.rt.borrow();
            let project = rt.state.project.as_ref();
            project.is_some_and(|project| project.configuration_read.is_closed())
        });
        running.settle();
        running
    }

    /// Right after the start: the window has drawn its first frame, and nothing waited for the threads yet.
    pub fn start_and_look(self: &Rc<Self>, startup: Starting) -> Running {
        let mut state = State::without_project(None);
        let program = Program::start(
            state.main_thread(),
            ProgramStartup {
                user: Some(self.paths()),
                plugins: startup.plugins,
                control: None,
                runtime: startup.window.runtime.clone(),
                secrets: None,
            },
        );
        state.program = Some(program);
        state.open(startup.window);
        let mut rt = testing::headless(state, false);
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        let app = active_project(&rt.state)
            .unwrap_or_else(|| panic!("the project opens: {:?}", rt.state.open_error));
        Running {
            app,
            rt: RefCell::new(rt),
            clipboard,
            profile: self.clone(),
        }
    }
}

/// The engine and the converter of plugins, compiled once for the tests of a run.
pub fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// A program with the project of a [`Profile`] open in its window.
pub struct Running {
    pub app: Application,
    pub rt: RefCell<Runtime<State>>,
    clipboard: MemoryClipboard,
    /// The files are there as long as the program works with them.
    profile: Rc<Profile>,
}

impl Running {
    /// Does something with the window as the main thread does it.
    pub fn update<R>(&self, update: impl FnOnce(&mut State) -> R) -> R {
        let mut made = None;
        self.rt.borrow_mut().update(|s, tx| {
            // As for a job of the window: a handler asks what a command needs to be available.
            s.place_keys = palettes::place_keys(s, tx);
            made = Some(update(s));
        });
        made.expect("the window ran it")
    }

    /// The screen stops showing the window — covered, minimized, on another Space — or shows it again.
    pub fn show(&self, visible: bool) {
        self.rt.borrow_mut().set_live_visible(visible);
    }

    /// A turn of the window: what came to it from the other threads runs, and it draws.
    pub fn frame(&self) {
        self.rt.borrow_mut().frame(FRAME);
    }

    /// Lets everything run that began and that no other program is waited for: turns of the window with the threads of
    /// the core between them.
    pub fn settle(&self) {
        for _ in 0..12 {
            self.frame();
            std::thread::sleep(Duration::from_millis(4));
        }
        self.frame();
    }

    /// Turns of the window until `done`; fails the test with `what` after 20 s.
    pub fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        self.until_within(WAIT, what, done);
    }

    /// The same after what builds a module of Rust and compares it with the recordings: that alone takes 15 s.
    pub fn until_built(&self, what: &str, done: impl Fn(&Self) -> bool) {
        self.until_within(3 * WAIT, what, done);
        self.settle();
    }

    fn until_within(&self, limit: Duration, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + limit;
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "waited {limit:?} in vain: {what}; notifications {:?}; plugins {:?}",
                self.notifications(),
                self.app.plugins.statuses()
            );
            self.frame();
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// Runs `future` with the turns of the window until it has an answer.
    pub fn wait<T: Send + 'static>(&self, future: impl Future<Output = T> + Send + 'static) -> T {
        let (put, made) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = put.send(webcyclone_core::testing::wait(future));
        });
        let deadline = Instant::now() + 3 * WAIT;
        loop {
            match made.try_recv() {
                Ok(value) => return value,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("the future panicked"),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
            assert!(Instant::now() < deadline, "no answer in {:?}", 3 * WAIT);
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Runs a command as a plugin does.
    pub fn execute(&self, command: &str, args: Vec<Argument>) {
        self.app.runner.execute(command.into(), args).unwrap();
        self.settle();
    }

    /// Runs a command as the person does from Find Action, the keys or a button.
    pub fn execute_by_person(&self, command: &str, args: Vec<Argument>) {
        let runner = &self.app.runner;
        runner.execute_by_person(command.into(), args).unwrap();
        self.settle();
    }

    pub fn open_file(&self, path: &str) {
        testing::open_file(&mut self.rt.borrow_mut(), path);
    }

    /// Writes a file of the project, as another program does, and lets the watcher see it.
    pub fn write(&self, path: &str, text: &str) {
        let file = self.profile.project().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        self.app.watcher.saw(&file, false);
        self.settle();
    }

    pub fn project(&self) -> &Path {
        self.profile.project()
    }

    pub fn setting(&self, key: &str) -> Value {
        self.app.settings.get(key.into()).unwrap()
    }

    /// The files of the user changed on the disk: the stores read them again, as the watcher tells them to.
    pub fn read_files_again(&self) {
        let _ = self.wait(self.app.settings.reload());
        let _ = self.wait(self.app.keymap.reload());
        self.settle();
    }

    /// What the person is told in the window: what is not used, and what the commands could not do.
    pub fn messages(&self) -> Vec<String> {
        let rt = self.rt.borrow();
        let cards = &rt.state.shell.cards;
        let not_used = cards.not_used.iter().flat_map(|message| &message.errors);
        not_used
            .map(webcyclone_ui::messages::error_line)
            .chain(cards.commands.iter().map(|card| card.text.clone()))
            .collect()
    }

    /// The only message there is, once it is there: what went wrong on another thread is told a little later.
    pub fn the_message(&self) -> String {
        self.until("a message", |running| !running.messages().is_empty());
        let mut messages = self.messages();
        assert_eq!(messages.len(), 1, "{messages:?}");
        messages.remove(0)
    }

    /// The notifications on the screen: `id: text [buttons]`.
    pub fn notifications(&self) -> Vec<String> {
        let shown = self.app.services.notifications.shown("en").into_iter();
        shown
            .map(|shown| {
                let actions = shown.actions.into_iter();
                let buttons: Vec<String> = actions.map(|action| action.title).collect();
                format!("{}: {} {buttons:?}", shown.id, shown.text)
            })
            .collect()
    }

    /// The text of the open document.
    pub fn text(&self, path: &str) -> Option<String> {
        let rt = self.rt.borrow();
        let tab = rt.state.editor.named(path)?;
        Some(tab.edit.text.clone())
    }

    /// The open documents by their names: the text, whether it has changes and a conflict with the disk.
    pub fn documents(&self) -> Vec<(String, String, bool, bool)> {
        let rt = self.rt.borrow();
        let tabs = rt.state.editor.tabs.iter();
        let mut documents: Vec<_> = tabs
            .map(|tab| {
                let state = (tab.is_modified(), tab.conflict.is_some());
                (tab.name.clone(), tab.edit.text.clone(), state.0, state.1)
            })
            .collect();
        documents.sort();
        documents
    }

    /// Selects a range of the document in front, as the pointer does.
    pub fn select(&self, range: std::ops::Range<usize>) {
        testing::select(&mut self.rt.borrow_mut(), range);
        self.settle();
    }

    /// What the person sees and has: the elements of the window, the documents, the notifications, the clipboard, the
    /// focus.
    pub fn state(&self) -> String {
        format!(
            "{}\n{:?}\n{:?}\n{:?}\n{:?}",
            testing::tree_text(&self.rt.borrow()),
            self.documents(),
            self.notifications(),
            self.clipboard(),
            self.context(),
        )
    }

    /// The person allows a plugin what it asks for, and its later code too. The answer is written on another thread, and the plugin asks until then.
    pub fn allow(&self, plugin: &str) {
        let asks = |running: &Self| {
            let statuses = running.app.plugins.statuses().into_iter();
            let asked = statuses.filter(|status| status.id == plugin);
            asked
                .map(|it| format!("{:?}", it.asking))
                .collect::<String>()
        };
        let before = asks(self);
        // Whatever its code will be: what an agent does to it later is what the tests are about.
        let all = |requested: &webcyclone_core::api::manifest::Permissions| {
            webcyclone_app::permissions::Said::Allowed {
                what: webcyclone_core::Permission::all(requested),
                follows_edits: true,
            }
        };
        self.update(|s| webcyclone_app::permissions::answer(s, plugin, all));
        if before.contains("Some") {
            self.until("the answer of the person", |running| {
                asks(running) != before
            });
        }
        self.settle();
    }

    /// What an agent sees of the window.
    pub fn seen(&self) -> Seen {
        let slot = Rc::new(RefCell::new(None));
        let put = slot.clone();
        self.rt
            .borrow_mut()
            .update(|_, tx| seen::look(tx, move |seen| *put.borrow_mut() = Some(seen)));
        self.frame();
        slot.take().expect("the window was read")
    }

    /// The focus goes into a tool window, as when the person clicks in it.
    pub fn focus_tool_window(&self, window: &str) {
        let key = webcyclone_ui::tool_windows::content_key(window);
        let mut rt = self.rt.borrow_mut();
        rt.update(|_, tx| tx.focus(key, false));
        drop(rt);
        self.settle();
    }

    pub fn is_tool_window_open(&self, window: &str) -> bool {
        shell::is_tool_window_open(&self.rt.borrow().state, window) == Some(true)
    }

    /// The rows of a tool window with the role, as the window draws them: their names, `*` after the selected one.
    pub fn drawn(&self, window: &str, role: &str) -> Vec<String> {
        let seen = self.seen();
        let content = seen.under(&webcyclone_ui::tool_windows::content_key(window));
        let rows = content.unwrap_or_default().iter();
        // The titles of the columns of a table are a row too.
        let titles = format!("tool-window-table-header-{window}");
        rows.filter(|row| row.role == role && row.id.as_deref() != Some(&titles))
            .map(|row| {
                let selected = if row.selected { "*" } else { "" };
                format!("{}{selected}", row.name.clone().unwrap_or_default())
            })
            .collect()
    }

    /// The row of a plugin in the window Plugins, found by the id among its texts; `None`: not in sight.
    pub fn plugin_row(&self, plugin: &str) -> Option<String> {
        let rows = self.drawn("plugins.list", "row").into_iter();
        let mut rows = rows.filter(|row| row.split(", ").any(|text| text == plugin));
        rows.next()
    }

    /// The rows of the palette that is open.
    pub fn palette_labels(&self) -> Vec<String> {
        palettes::labels(&self.rt.borrow().state)
    }

    /// The titles of the tabs of the terminal the window draws: an agent does not read them.
    pub fn terminal_tabs(&self) -> Vec<String> {
        let rt = self.rt.borrow();
        let elements = rt.elements();
        let tabs = elements.iter().filter(|element| {
            let key = element.key.as_deref().unwrap_or_default();
            element.role == "tab" && key.starts_with("terminal-")
        });
        tabs.filter_map(|tab| tab.accessible_name.clone()).collect()
    }

    /// The first keys of a command.
    pub fn shortcut(&self, command: &str) -> Keys {
        let keymap = self.app.keymap.keymap();
        let keys = keymap.shortcuts(command).first();
        keys.unwrap_or_else(|| panic!("{command} has no shortcut"))
            .clone()
    }

    /// Types into what has the focus.
    pub fn type_text(&self, text: &str) {
        self.rt.borrow_mut().ime(Ime::Commit(text.into()));
        self.settle();
    }

    /// Presses keys as a keymap writes them, `ctrl-k ctrl-s`.
    pub fn press(&self, keys: &str) {
        let keys = Keys::parse(keys).expect("keys");
        for keystroke in keys.keystrokes() {
            self.rt.borrow_mut().key(event(keystroke));
            self.frame();
        }
        self.settle();
    }

    /// Where the focus is.
    pub fn context(&self) -> ContextKeys {
        shell::context_keys(&self.rt.borrow().state)
    }

    pub fn clipboard(&self) -> Option<String> {
        self.clipboard.text().map(|text| text.to_string())
    }

    /// The person copied a text in another program.
    pub fn copy(&self, text: &str) {
        self.clipboard.set_text(text);
    }

    /// The document the person is asked about before its tab closes.
    pub fn dialog(&self) -> Option<u64> {
        self.rt.borrow().state.editor.closing
    }

    pub fn is_palette_open(&self) -> bool {
        self.rt.borrow().state.palettes.open.is_some()
    }

    /// Whether an element with this key is in the window.
    pub fn shows(&self, key: &str) -> bool {
        self.rt.borrow().find(key).is_some()
    }

    pub fn click(&self, key: &str) {
        testing::click(&mut self.rt.borrow_mut(), key);
        self.settle();
    }

    /// The person quits: the recordings are written, the server of the control API ends.
    pub fn quit(&self) {
        // What the window asked for last is done before.
        self.settle();
        self.update(testing::quit);
    }
}

/// The key event Rune gives for a keystroke of a keymap of the core on macOS: what the tests press has a modifier.
fn event(keystroke: &webcyclone_core::Keystroke) -> KeyEvent {
    let modifiers = keystroke.modifiers;
    let mods = Mods {
        shift: modifiers.shift,
        cmd: modifiers.cmd,
        alt: modifiers.alt,
        ctrl: modifiers.ctrl,
        logo: modifiers.cmd,
    };
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "down" => Key::Down,
        "up" => Key::Up,
        character if modifiers.cmd => Key::Command(character.chars().next().unwrap()),
        character if modifiers.shift => Key::Text(character.to_uppercase()),
        character => Key::Text(character.into()),
    };
    KeyEvent { key, mods }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.quit();
        }
    }
}
