//! The module `views` of the plugin `terminal`: the only one that draws (docs/decisions/0052), on Rune since stage R
//! (docs/decisions/0155, 0160). It sees `webcyclone-view-api`, Rune and the state of its own plugin; nothing of the
//! crates of the core.
//!
//! The window Terminal has tabs; each tab is a [`Session`]: the process of the core and the model of its screen. The
//! first tab opens when the window is shown the first time; a tab whose program ended says so with the code and stays;
//! closing a tab, the window of the project or the application ends its programs (the core hangs them up). The buttons
//! of the tabs are in the view itself.
//!
//! The view is a native view (`NativeView`) the window hosts in the tool window at the bottom. Its state is its own,
//! on the main thread; its handlers are the erased forms of Rune (`on_key_any`, `on_drag_any`, a press by
//! `TxHandler::any`…), which never see the state of the window. Its work off the main thread — the program and the
//! parsing of each tab, the questions to the core — runs on threads of its own (`tasks`), which tell the view what
//! happened and wake the window with the waker the window gave the view (`NativeView::connect`); the window asks the
//! view whether it changed when it polls.

mod find;
mod grid;
mod history;
pub mod keys;
mod palette;
mod tasks;
mod texts;

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use alacritty_terminal::{
    index::Side, selection::SelectionType, term::TermMode, vte::ansi::CursorShape,
};
use rune::{
    Drag, El, Ime, ImePurpose, Key, KeyEvent, Mods, Phase, PointerButton, PointerEvent, ScrollPos,
    ScrollSpec, TextEdit, TextStyle, Tx, TxHandler, WheelEvent, col, el, row, text,
};
use webcyclone_plugin_api::{
    Host, commands::Argument, errors::ApiError, processes::ProcessCommand, project::EntryKind,
    texts::Message,
};
use webcyclone_view_api::{
    Look, NativeView, NativeViews, Says as _, UI_TEXT_SIZE, ViewHost, not_open,
};

use find::Find;
pub use find::{FIND_BAR, FIND_CLOSE, FIND_COUNT, FIND_FIELD, find_button_key};
pub use grid::{Font, Metrics};
use grid::{MEASURE_TEXT, MEASURED, Rows};
use history::History;
use palette::{Palette, color};
use tasks::{Gate, Inbox, Passed, block_on, spawn, within};

use crate::{
    CLEAR, CLOSE_TAB, COPY, FIND, FIND_MATCH_CASE, FIND_NEXT, FIND_PREVIOUS, NEW_TAB, NEXT_TAB,
    PASTE, PREVIOUS_TAB, PROVIDER, Request, SHELL, Shared, WINDOW,
    links::{self, Target},
    session::{Behavior, Change, GridSize, Link, Session, Snapshot, Told, point_at},
    settings::Settings,
    shell,
};

/// The keys of the elements of the view, for the window, the tests and the scenarios.
pub const VIEW_KEY: &str = "terminal";
pub const SCREEN: &str = "terminal-screen";
pub const TABS: &str = "terminal-tabs";
pub const NEW_TAB_BUTTON: &str = "terminal-new-tab";
/// The line under the screen ([`Terminal::status_line`]).
pub const STATUS_ID: &str = "terminal-status";
/// What scrolls through the scrollback, with the bar beside it: the screen stays at its top ([`history`]).
pub const HISTORY: &str = "terminal-history";
/// The grid of the screen, and the text the font is measured with ([`MEASURED_CHARACTERS`] wide).
pub const GRID: &str = "terminal-grid";
pub const MEASURE: &str = "terminal-measure";
pub use grid::MEASURED as MEASURED_CHARACTERS;
const IME_CARET: &str = "terminal-ime";

/// The key of the tab `id` and of its button Close.
pub fn tab_key(id: usize) -> String {
    format!("terminal-tab-{id}")
}

pub fn close_key(id: usize) -> String {
    format!("terminal-close-tab-{id}")
}

/// The key of the mark of a tab whose program rang the bell.
pub fn bell_key(id: usize) -> String {
    format!("terminal-bell-{id}")
}

/// The key of the underline of a link under the pointer, its `n`-th line.
pub fn link_key(n: usize) -> String {
    format!("terminal-link-{n}")
}

/// The size of a tab before the window was laid out once.
const FIRST_SIZE: GridSize = GridSize {
    columns: 80,
    lines: 24,
};

/// How long the core may take to say whether the file of a path exists (AR-4): without an answer it is no link.
const LINK_CHECK: Duration = Duration::from_secs(2);

/// The cursor blinks while the window has the focus.
pub const BLINK: Duration = Duration::from_millis(500);

/// How often the window looks at what runs in the foreground of its tabs, for the question before the project closes
/// or the application quits (`leaving`, docs/decisions/0073).
pub const LEAVING_INTERVAL: Duration = Duration::from_millis(500);

/// The height of the bar of the tabs.
const TAB_BAR: f32 = 26.;
/// The room at the left of the text of the screen, as much as the title of the first tab has.
const LEFT: f32 = 10.;

/// The factory of the window.
pub fn views(shared: Arc<Shared>, host: Host) -> NativeViews {
    let mut views = NativeViews::new();
    NativeViews::add(&mut views, WINDOW, move |_key: &str| {
        Box::new(TerminalView::new(shared.clone(), host.clone())) as Box<dyn NativeView>
    });
    views
}

/// How a tab ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The code of the program; none when it was killed.
    Code(Option<i32>),
    /// The program could not start: why.
    Failed(String),
    /// The model of its screen failed and the program was ended (REL-1): why.
    Broken(String),
}

/// One tab: its session and what the view knows of it.
struct Tab {
    id: usize,
    session: Arc<Session>,
    /// "Local", "Local (2)", or the title another plugin gave its run.
    name: String,
    /// The title the program set (OSC 0/2).
    title: Option<String>,
    /// The run of another plugin (`terminals.run`).
    run: Option<u32>,
    ended: Option<Ended>,
    /// The last copy of the screen, drawn while the model is busy.
    last: Rc<Snapshot>,
    /// The model has something new since the last copy.
    fresh: bool,
    /// What the pointer with Cmd is over: the cells to underline.
    hovered: Option<Vec<(usize, usize, usize)>>,
    /// The link the pointer with Cmd was over last: a click opens it while the model is busy parsing.
    pointed: Option<Link>,
    /// What the link under the pointer opens, shown under the screen: the text of a link of OSC 8 need not be its
    /// address (finding 16 of the review B).
    target: Option<String>,
    /// The tab of a project that is not trusted, made when the window came back by itself at the start: its shell
    /// waits for a key or a click of the user (finding 14 of the review B).
    waiting: bool,
    /// Its program rang the bell, and nobody has looked at the tab since.
    rang: bool,
}

impl Tab {
    /// The title of the tab: the one of the program, else its name.
    fn title(&self) -> String {
        match &self.title {
            Some(title) if !title.trim().is_empty() => title.clone(),
            _ => self.name.clone(),
        }
    }
}

/// What the threads of the view tell it.
enum Event {
    /// Another plugin asked for something (`Shared::take_requests`).
    Requests,
    /// The session of a tab has something: what the model told, a new screen.
    Heard(usize),
    Root(PathBuf),
    /// The core said which file of the project a path names, or nothing in time.
    Checked {
        target: Target,
        directories: Vec<PathBuf>,
        found: Option<String>,
        /// The cells to underline when the pointer was over the link; `None`: open the file.
        underline: Option<Vec<(usize, usize, usize)>>,
    },
    Blink,
    /// The text of the clipboard, for a paste.
    Pasted(Option<String>),
}

/// What the main thread and the threads of the view share.
struct Background {
    inbox: Inbox<Event>,
    /// Opened when something may change what runs: the thread that marks `leaving` looks.
    look: Gate,
    /// Opened when the focus comes: the cursor blinks again.
    focus: Gate,
    /// Never opened, closed with the view: the pauses of the threads end with it.
    quiet: Gate,
    focused: AtomicBool,
    closed: AtomicBool,
    /// For each tab where a program may run: the name of the run of another plugin, else the number of its process.
    watched: Mutex<Vec<(Option<String>, Option<u32>)>>,
}

impl Background {
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.look.close();
        self.focus.close();
        self.quiet.close();
    }
}

/// The window Terminal: the native view the factory makes.
pub struct TerminalView {
    state: Rc<RefCell<Terminal>>,
    /// The field of the search: Rune types into it ([`NativeView::field`]).
    query: RefCell<TextEdit>,
}

/// A button of the mouse that is down, whose press a program heard.
struct Held {
    button: keys::MouseButton,
    /// The tab of the program: another one in front hears nothing of it.
    tab: usize,
    /// The cell of the last report.
    cell: (usize, usize),
}

/// The state of the window Terminal, on the main thread.
struct Terminal {
    host: Host,
    /// The window of the project, once it gave itself to the view: the bar of the scrollback is its.
    window: Option<Rc<dyn ViewHost>>,
    shared: Arc<Shared>,
    background: Arc<Background>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: usize,
    /// How many shells were opened: "Local (n)".
    shells: usize,
    /// The grid of the window, the same for all tabs.
    size: GridSize,
    /// The size of the screen in points, as it was laid out last.
    screen: Option<(f32, f32)>,
    font: Font,
    metrics: Metrics,
    palette: Option<Palette>,
    rows: Rows,
    cursor_on: bool,
    focused: bool,
    selecting: bool,
    /// The buttons of the mouse a program heard the press of and not yet the release.
    held: Vec<Held>,
    /// The part of a line the wheel moved that is not a line yet.
    wheel: f32,
    /// Where the bar of the scrollback stands.
    history: History,
    /// The bar of the search in the output.
    find: Find,
    /// The root of the project, for the paths of the links (RUN-3).
    root: Option<PathBuf>,
    /// The last link the core was asked about, and the file it found.
    checked: Option<(Target, Vec<PathBuf>, Option<String>)>,
    /// What the input method composes now: a dead key, a syllable of an IME. It goes to the program when it is done.
    marked: Option<String>,
    /// The tab whose close waits for the user: a program runs in it (finding 13 of the review B).
    confirming: Option<usize>,
    /// What the window tells the user until the next key, such as a paste the program did not take.
    notice: Option<String>,
    /// The code of the view panicked: its programs were ended and it shows why (REL-1).
    failed: bool,
    /// The view has to be built again: the window hears it when it polls.
    changed: bool,
    /// How long the last builds of the view took, for the measures (AR-4).
    builds: Vec<Duration>,
}

impl TerminalView {
    fn new(shared: Arc<Shared>, host: Host) -> Self {
        // The settings as they are now, before the first tab.
        shared.read_settings(&host);
        let background = Arc::new(Background {
            inbox: Inbox::new(),
            look: Gate::default(),
            focus: Gate::default(),
            quiet: Gate::default(),
            focused: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            watched: Mutex::default(),
        });
        listen_to_requests(&shared, &background);
        find_the_root(&host, &background);
        blink(&background);
        follow_what_runs(&host, &background);
        // The first view says which font the window has.
        let font = font_of(&shared.settings(), &Look::default());
        let mut terminal = Terminal {
            metrics: Metrics::estimate(font.size),
            font,
            host,
            window: None,
            shared,
            background,
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            shells: 0,
            size: FIRST_SIZE,
            screen: None,
            palette: None,
            rows: Rows::default(),
            cursor_on: true,
            focused: false,
            selecting: false,
            held: Vec::new(),
            wheel: 0.,
            history: History::default(),
            find: Find::default(),
            root: None,
            checked: None,
            marked: None,
            confirming: None,
            notice: None,
            failed: false,
            changed: true,
            builds: Vec::new(),
        };
        // The runs that other plugins asked for before the window was shown, then the shell. The user shows the window
        // (its command, its button: `Request::Shown`); a window that came back by itself at the start of a project that
        // is not trusted waits for the user before it runs anything (finding 14).
        let asked = terminal.take_requests();
        if terminal.tabs.is_empty() {
            match asked || terminal.host.project.is_trusted() {
                true => terminal.new_tab(),
                false => terminal.waiting_tab(),
            }
        }
        Self {
            state: Rc::new(RefCell::new(terminal)),
            query: RefCell::default(),
        }
    }

    /// Code of the view that Rune or the window runs: a panic in it ends the programs of the window and shows why,
    /// instead of ending the application with every project (REL-1, finding 1 of the review B).
    fn guarded<R>(&self, default: R, work: impl FnOnce(&mut Terminal) -> R) -> R {
        guarded(&self.state, default, work)
    }
}

fn guarded<R>(
    state: &Rc<RefCell<Terminal>>,
    default: R,
    work: impl FnOnce(&mut Terminal) -> R,
) -> R {
    let Ok(mut terminal) = state.try_borrow_mut() else {
        return default;
    };
    if terminal.failed {
        return default;
    }
    match catch_unwind(AssertUnwindSafe(|| work(&mut terminal))) {
        Ok(value) => value,
        Err(_) => {
            terminal.fail();
            default
        }
    }
}

impl NativeView for TerminalView {
    fn title(&self) -> String {
        texts::text("tool_windows.terminal")
    }

    fn view(&self, look: &Look) -> El {
        let started = Instant::now();
        let query = self.query.borrow();
        let built = self.guarded(None, |terminal| {
            Some(terminal.view(look, &query, &self.state))
        });
        let view = built.unwrap_or_else(|| failed_view(look));
        if let Ok(mut terminal) = self.state.try_borrow_mut() {
            if terminal.builds.len() >= 1000 {
                terminal.builds.remove(0);
            }
            terminal.builds.push(started.elapsed());
        }
        view
    }

    fn poll(&self, _now: f64) -> bool {
        let changed = self.guarded(false, Terminal::poll);
        // A view that failed is drawn once more, saying so.
        changed
            || self
                .state
                .try_borrow_mut()
                .is_ok_and(|mut terminal| std::mem::take(&mut terminal.changed))
    }

    /// The bar of the scrollback goes where the screen went by the keys, the wheel, the output or another tab.
    fn settle(&self, tx: &mut Tx) {
        if let Some(offset) = self.guarded(None, Terminal::bar_behind) {
            tx.scroll_to_instant(HISTORY, 0., offset);
        }
        if self.guarded(false, Terminal::field_takes_focus) {
            tx.focus_when_shown(FIND_FIELD, false);
        }
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        (key == FIND_FIELD).then(|| self.query.get_mut())
    }

    fn typed(&self, key: &str) {
        if key == FIND_FIELD {
            let text = self.query.borrow().text.clone();
            self.guarded((), |terminal| terminal.find_typed(text));
        }
    }

    fn host(&self, window: Rc<dyn ViewHost>) {
        self.guarded((), |terminal| terminal.window = Some(window));
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        let known = [
            NEW_TAB,
            CLOSE_TAB,
            NEXT_TAB,
            PREVIOUS_TAB,
            COPY,
            PASTE,
            CLEAR,
            FIND,
            FIND_NEXT,
            FIND_PREVIOUS,
            FIND_MATCH_CASE,
        ];
        if !known.contains(&command) {
            return Err(not_open(command));
        }
        let mut query = self.query.borrow_mut();
        self.guarded((), |terminal| {
            match command {
                NEW_TAB => terminal.new_tab(),
                CLOSE_TAB => terminal.close_tab(terminal.active),
                NEXT_TAB => terminal.step(1),
                PREVIOUS_TAB => terminal.step(-1),
                COPY => terminal.copy(),
                PASTE => terminal.paste(),
                FIND => terminal.open_find(&mut query),
                FIND_NEXT => terminal.find_next(true, &mut query),
                FIND_PREVIOUS => terminal.find_next(false, &mut query),
                FIND_MATCH_CASE => terminal.toggle_match_case(),
                _ => terminal.clear(),
            }
            terminal.changed = true;
        });
        // The window builds the view again at its next poll.
        if let Ok(terminal) = self.state.try_borrow() {
            terminal.background.inbox.ring();
        }
        Ok(())
    }

    /// The window gave the view its waker: the threads of the view wake the window with it.
    fn connect(&self, wake: rune::Waker) {
        if let Ok(terminal) = self.state.try_borrow() {
            terminal.background.inbox.connect(wake);
        }
    }

    /// The screen takes the focus when the window gets it: the keys and the input method are its.
    fn focus_key(&self) -> Option<String> {
        Some(SCREEN.into())
    }

    /// The input method composes at the cursor (docs/decisions/0055): what it composes is shown underlined in place of
    /// the cursor and goes to the program when it is done.
    fn ime(&self, ime: &Ime) -> bool {
        self.guarded(false, |terminal| terminal.ime(ime))
    }
}

/// The window of the project closes, or the plugin goes: the programs of the tabs go with it.
impl Drop for TerminalView {
    fn drop(&mut self) {
        let Ok(mut terminal) = self.state.try_borrow_mut() else {
            return;
        };
        terminal.background.close();
        // The thread that listens to the plugin waits for its signal: it wakes and sees the view is gone.
        terminal.shared.signal.notify();
        for tab in std::mem::take(&mut terminal.tabs) {
            close(&terminal.host, tab);
        }
    }
}

/// The thread that hears what the other plugins ask for (`Shared::signal`) until the view is gone.
fn listen_to_requests(shared: &Arc<Shared>, background: &Arc<Background>) {
    let (shared, background) = (shared.clone(), background.clone());
    spawn("requests", move || {
        while block_on(shared.signal.wait()) {
            if background.closed.load(Ordering::Acquire) {
                return;
            }
            background.inbox.tell(Event::Requests);
        }
    });
}

fn find_the_root(host: &Host, background: &Arc<Background>) {
    let (project, background) = (host.project.clone(), background.clone());
    spawn("root", move || {
        let root = block_on(project.root());
        background.inbox.tell(Event::Root(PathBuf::from(root)));
    });
}

/// The cursor blinks while the window has the focus. Without the focus — another window in front, the window hidden —
/// the cursor stays and nothing wakes for it until the focus comes (review B, finding 5).
fn blink(background: &Arc<Background>) {
    let background = background.clone();
    spawn("blink", move || {
        loop {
            if !background.focused.load(Ordering::Acquire) {
                if background.focus.wait(None) == Passed::Closed {
                    return;
                }
                continue;
            }
            if background.quiet.wait(Some(BLINK)) == Passed::Closed {
                return;
            }
            // Focus lost meanwhile: this one blink is ignored by the view, the next turn waits for the focus.
            background.inbox.tell(Event::Blink);
        }
    });
}

/// Marks that closing the project or quitting would end a program (`leaving`, question 51 of 0050): the core asks the
/// user then, with the documents, and calls no plugin. In the quiet the thread does nothing: it looks when there is a
/// reason — a key, an output, a tab or a run that came or went ([`Terminal::look_again`]) — now and once more
/// [`LEAVING_INTERVAL`] later, since a program the shell starts comes a moment after its key; and every interval while
/// a program other than the shell runs, to see it end (review B, finding 5).
fn follow_what_runs(host: &Host, background: &Arc<Background>) {
    let (processes, leaving) = (host.processes.clone(), host.leaving.clone());
    let background = background.clone();
    spawn("leaving", move || {
        let mut marked: Vec<String> = Vec::new();
        let mut again = false;
        loop {
            let passed = match (marked.is_empty(), again) {
                (true, false) => {
                    again = true;
                    background.look.wait(None)
                }
                (true, true) => {
                    again = false;
                    background.quiet.wait(Some(LEAVING_INTERVAL))
                }
                (false, _) => background.quiet.wait(Some(LEAVING_INTERVAL)),
            };
            if passed == Passed::Closed {
                return;
            }
            let watched = background
                .watched
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let running = watched.into_iter().map(|(run, process)| match run {
                Some(name) => Some(name),
                None => {
                    let foreground = processes.foreground(process?).ok()??;
                    (!foreground.leader).then_some(foreground.program)
                }
            });
            let running: Vec<String> = running.flatten().collect();
            if running == marked {
                continue;
            }
            let doing = (!running.is_empty())
                .then(|| Message::new("leaving.running").with("programs", running.join(", ")));
            // A mark that is refused leaves the last one; the next look tries again.
            if leaving.mark(doing).is_ok() {
                marked = running;
            }
        }
    });
}

/// The font of the terminal: the one of its settings (`terminal.font-family`, `terminal.font-size`), else the font of the
/// code of the window, the one of the editor (UI-15).
fn font_of(settings: &Settings, look: &Look) -> Font {
    Font {
        family: settings
            .font_family
            .clone()
            .unwrap_or_else(|| look.code_family.clone()),
        size: settings.font_size.unwrap_or(look.code_size),
    }
}

impl Terminal {
    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// A new tab with the shell of the user.
    fn new_tab(&mut self) {
        let name = self.shell_name();
        let command = shell::command(&self.shared.settings(), self.size.terminal());
        self.open(name, command, None);
    }

    /// The name of the next shell: "Local", "Local (2)"…
    fn shell_name(&mut self) -> String {
        self.shells += 1;
        let name = self.shared.settings().tab_name;
        let name = name.unwrap_or_else(|| texts::text("tab.local"));
        match self.shells {
            1 => name,
            number => texts::message(
                &Message::new("tab.local_numbered")
                    .with("name", name)
                    .with("number", number.to_string()),
            ),
        }
    }

    /// A tab of the shell that waits for the user (finding 14): no program until a key or a click.
    fn waiting_tab(&mut self) {
        let name = self.shell_name();
        let session = Arc::new(Session::new(self.host.processes.clone(), self.size));
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            session,
            name,
            title: None,
            run: None,
            ended: None,
            last: grid::empty(self.size),
            fresh: false,
            hovered: None,
            pointed: None,
            target: None,
            waiting: true,
            rang: false,
        });
        self.active = self.tabs.len() - 1;
        self.changed = true;
    }

    /// The user acted in a waiting tab: its shell starts now.
    fn start_waiting(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index).filter(|tab| tab.waiting) else {
            return;
        };
        let id = tab.id;
        let command = shell::command(&self.shared.settings(), self.size.terminal());
        let session = self.start_session(id, command, None);
        let tab = &mut self.tabs[index];
        tab.session = session;
        tab.waiting = false;
        self.find_again();
        self.look_again();
        self.changed = true;
    }

    /// Opens a tab and starts its program; it becomes the active one.
    fn open(&mut self, name: String, command: ProcessCommand, run: Option<u32>) {
        let id = self.next_id;
        self.next_id += 1;
        let session = self.start_session(id, command, run);
        self.tabs.push(Tab {
            id,
            session,
            name,
            title: None,
            run,
            ended: None,
            last: grid::empty(self.size),
            fresh: true,
            hovered: None,
            pointed: None,
            target: None,
            waiting: false,
            rang: false,
        });
        self.active = self.tabs.len() - 1;
        self.cursor_on = true;
        self.look_again();
        self.changed = true;
    }

    /// The session of a tab and its two threads: the program and its parsing, and the one that wakes the view when
    /// the session has something. Closing the tab lets the first one read the end of the program, so that the core
    /// forgets it (finding 4 of the review B); the second one ends with the tab.
    fn start_session(
        &mut self,
        id: usize,
        command: ProcessCommand,
        run: Option<u32>,
    ) -> Arc<Session> {
        let session = Arc::new(Session::new(self.host.processes.clone(), self.size));
        if let Some(palette) = &self.palette {
            session.set_palette(palette.table());
        }
        let (width, height) = self.metrics.cell;
        session.set_cell(width as u16, height as u16);
        session.change(Change::Behave(Behavior::from(&self.shared.settings())));
        let processes = self.host.processes.clone();
        let terminals = run.map(|run| (self.host.terminals.clone(), run));
        let (shared, model) = (session.shared().clone(), session.model.clone());
        spawn("parsing", move || {
            block_on(async move {
                let started = processes.start(SHELL.into(), command).await;
                Session::run(shared, model, started, terminals).await;
            });
        });
        let (signal, background) = (session.shared().clone(), self.background.clone());
        spawn("hearing", move || {
            while block_on(signal.signal.wait()) {
                background.inbox.tell(Event::Heard(id));
            }
        });
        session
    }

    /// Ends the program of a tab and closes it. The last tab hides the window: the next show opens a shell
    /// (`Request::Shown`). A tab where a program runs (not the shell waiting for a command) asks first; the same command
    /// again, Enter or the button Close answers yes (finding 13 of the review B).
    fn close_tab(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let id = tab.id;
        let asked = self.confirming == Some(id);
        if !asked && let Some(program) = self.running_program(tab) {
            self.select(index);
            self.confirming = Some(id);
            self.notice = Some(texts::message(
                &Message::new("window.close_running").with("program", program),
            ));
            self.changed = true;
            return;
        }
        self.confirming = None;
        self.notice = None;
        let tab = self.tabs.remove(index);
        close(&self.host, tab);
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.look_again();
        if self.tabs.is_empty() {
            let _ = self.host.tool_windows.toggle(WINDOW.into());
        }
        self.changed = true;
    }

    /// The question of a close is answered no.
    fn keep_tab(&mut self) {
        if self.confirming.take().is_some() {
            self.notice = None;
            self.changed = true;
        }
    }

    /// Something happened that may change what runs: the view tells the thread that marks `leaving` what it watches,
    /// and the thread looks.
    fn look_again(&self) {
        let tabs = self
            .tabs
            .iter()
            .filter(|tab| tab.ended.is_none() && !tab.waiting);
        let watched = tabs.map(|tab| (tab.run.map(|_| tab.name.clone()), tab.session.process()));
        *self
            .background
            .watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = watched.collect();
        self.background.look.open();
    }

    /// What runs in a tab that closing it would end: the program in the foreground, when it is not the shell waiting
    /// for a command, or the run of another plugin. Asked of the core once, at the close.
    fn running_program(&self, tab: &Tab) -> Option<String> {
        if tab.ended.is_some() || tab.waiting {
            return None;
        }
        let process = tab.session.process()?;
        if tab.run.is_some() {
            return Some(tab.name.clone());
        }
        let foreground = self.host.processes.foreground(process).ok()??;
        (!foreground.leader).then_some(foreground.program)
    }

    /// The next (`1`) or the previous (`-1`) tab, round.
    fn step(&mut self, by: isize) {
        let count = self.tabs.len();
        if count < 2 {
            return;
        }
        self.keep_tab();
        let at = self.active as isize + by;
        self.active = at.rem_euclid(count as isize) as usize;
        self.tabs[self.active].fresh = true;
        self.seen(self.active);
        self.cursor_on = true;
        self.changed = true;
    }

    fn select(&mut self, index: usize) {
        self.seen(index);
        if index < self.tabs.len() && index != self.active {
            self.keep_tab();
            self.active = index;
            self.tabs[index].fresh = true;
            self.changed = true;
        }
    }

    /// Clears the screen and the scrollback of the active tab, as Cmd+K does in the terminals of macOS; the line of the
    /// cursor stays as the first one (review C of stage 3, finding 3).
    fn clear(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.session.change(Change::Clear);
            tab.fresh = true;
            self.changed = true;
        }
    }

    /// The selection of the active tab to the clipboard; while the model is busy, after its part.
    fn copy(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(text) = tab.session.change(Change::Copy) {
            self.write_clipboard(text);
        }
    }

    /// Puts a text on the clipboard of the system, through the core (the window writes it).
    fn write_clipboard(&self, text: String) {
        let clipboard = self.host.clipboard.clone();
        spawn("copy", move || {
            let _ = block_on(clipboard.write_text(text));
        });
    }

    /// The text of the clipboard into the active tab, once the core has read it ([`Event::Pasted`]).
    fn paste(&mut self) {
        let (clipboard, background) = (self.host.clipboard.clone(), self.background.clone());
        spawn("paste", move || {
            let text = block_on(clipboard.read_text()).ok().flatten();
            background.inbox.tell(Event::Pasted(text));
        });
    }

    /// As the program asked for it: a bracketed paste cannot run a line before the user presses Enter.
    fn pasted(&mut self, text: String) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.ended.is_some() || tab.waiting {
            return;
        }
        let written = tab.session.write(keys::paste(&text, tab.last.mode));
        tab.session.change(Change::ScrollToBottom);
        tab.fresh = true;
        // The core keeps 16 MiB for a program that does not read: a paste over that is not sent, and the user hears
        // it (finding 17 of the review B).
        if let Err(error) = written {
            let size = format!("{:.1} MB", text.len() as f64 / 1_000_000.);
            let message = Message::new("window.paste_refused")
                .with("size", size)
                .with("reason", error.message.clone());
            self.notice = Some(texts::message(&message));
        }
        self.changed = true;
    }

    /// What the other plugins asked for: a run in a new tab, the end of one. Whether the user showed the window
    /// (`Request::Shown`) or another plugin ran something.
    fn take_requests(&mut self) -> bool {
        let mut asked = false;
        for request in self.shared.take_requests() {
            asked |= matches!(
                request,
                Request::Run { .. } | Request::Shown | Request::ShellIn(_)
            );
            match request {
                Request::Run {
                    run,
                    title,
                    command,
                } => {
                    // By its name through the shell of the user, with its PATH (docs/decisions/0060); by its absolute
                    // path, as every program of a third-party plugin comes, as it is (docs/decisions/0090).
                    let settings = self.shared.settings();
                    let not_found = Message::new("tab.not_found")
                        .with("program", command.program.clone())
                        .with("shell", shell::program(&settings));
                    let not_found = texts::message(&not_found);
                    let size = self.size.terminal();
                    let command = shell::run_command(&settings, command, size, &not_found);
                    self.open(title, command, Some(run));
                }
                // The window is shown again after its last tab was closed: a new shell. Shown by the user, a waiting
                // tab starts.
                Request::Shown => {
                    if self.failed {
                        self.failed = false;
                        self.notice = None;
                    }
                    if self.tabs.is_empty() {
                        self.new_tab();
                    } else if self.active_tab().is_some_and(|tab| tab.waiting) {
                        self.start_waiting(self.active);
                    }
                }
                Request::Stop(run) => {
                    if let Some(tab) = self.tabs.iter().find(|tab| tab.run == Some(run)) {
                        tab.session.stop();
                    }
                }
                // The view reads the font and the contrast again, the models their scrollback and cursor; the rest is
                // read when it is needed.
                Request::Settings => {
                    let behavior = Behavior::from(&self.shared.settings());
                    for tab in &self.tabs {
                        tab.session.behave(behavior);
                    }
                    self.changed = true;
                }
                // Open in Terminal of the window Project (UI-23): the shell of a tab, in the directory; the root is the
                // empty one.
                Request::ShellIn(directory) => {
                    let name = self.shell_name();
                    let mut command = shell::command(&self.shared.settings(), self.size.terminal());
                    command.directory = (!directory.is_empty()).then_some(directory);
                    self.open(name, command, None);
                }
            }
        }
        asked
    }

    /// The start of a frame: what the threads told the view, and the new copy of the screen of the active tab — never
    /// waiting for the model. Returns whether the view has to be built again.
    fn poll(&mut self) -> bool {
        for event in self.background.inbox.take() {
            match event {
                Event::Requests => {
                    self.take_requests();
                }
                Event::Heard(id) => self.heard(id),
                Event::Root(root) => self.root = Some(root),
                Event::Checked {
                    target,
                    directories,
                    found,
                    underline,
                } => self.checked(target, directories, found, underline),
                Event::Blink => {
                    if self.focused {
                        self.cursor_on = !self.cursor_on;
                        self.changed = true;
                    }
                }
                Event::Pasted(text) => {
                    if let Some(text) = text {
                        self.pasted(text);
                    }
                }
            }
        }
        // The person sees what the bell was about.
        if self.focused {
            self.seen(self.active);
        }
        self.follow_the_tab();
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.fresh
        {
            match tab.session.snapshot() {
                Some(fresh) => {
                    tab.last = Rc::new(fresh);
                    tab.fresh = false;
                    // The screen changed: what the pointer was over may be elsewhere now.
                    tab.pointed = None;
                    self.changed = true;
                }
                // The task that parses has the model: its copy comes with the next wake.
                None if tab.session.is_broken() => tab.fresh = false,
                None => {}
            }
        }
        std::mem::take(&mut self.changed)
    }

    /// The tab is looked at: its bell has done its work.
    fn seen(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index) {
            self.changed |= std::mem::take(&mut tab.rang);
        }
    }

    /// The shell of a tab ended by itself and the settings have its tab closed. The last tab hides the window as when a
    /// person closes it, which only the window with the focus can do: another one keeps the tab.
    fn close_the_ended(&mut self, index: usize) {
        if self.tabs[index].run.is_none() && (self.tabs.len() > 1 || self.focused) {
            self.close_tab(index);
        }
    }

    /// The session of a tab has something: what the model told, a new screen.
    fn heard(&mut self, id: usize) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        // The output of a program, its end: what runs may have changed.
        self.look_again();
        let told = self.tabs[index].session.take_told();
        // A tab behind the one in front draws nothing: only what it told shows (its title, its end).
        if !told.is_empty() {
            self.changed = true;
        }
        self.tabs[index].fresh = true;
        let settings = self.shared.settings();
        let mut closes = false;
        for told in told {
            match told {
                Told::Title(title) => self.tabs[index].title = title,
                Told::Clipboard(text) => {
                    // Off unless the setting says so (finding 3 of the review B). Reading the clipboard is never
                    // allowed (`session::Listener`).
                    if settings.programs_write_the_clipboard {
                        self.write_clipboard(text);
                    }
                }
                Told::Copied(text) => self.write_clipboard(text),
                Told::Bell => self.tabs[index].rang |= settings.bell,
                Told::Failed(reason) => self.tabs[index].ended = Some(Ended::Failed(reason)),
                Told::Broken(reason) => self.tabs[index].ended = Some(Ended::Broken(reason)),
                Told::Ended(code) => {
                    let tab = &mut self.tabs[index];
                    if tab.ended.is_none() {
                        tab.ended = Some(Ended::Code(code));
                        closes = settings.close_on_exit;
                    }
                }
            }
        }
        if closes {
            self.close_the_ended(index);
        }
    }

    /// The size follows the panel: the model and the pseudoterminals of every tab get it.
    fn lay_out(&mut self, width: f32, height: f32) {
        self.screen = Some((width, height));
        let size = self.metrics.grid(width, height);
        if size == self.size {
            return;
        }
        self.size = size;
        for tab in &mut self.tabs {
            // The reflow of the scrollback is the task's, off the frame (finding 11 of the review B).
            tab.session.resize(size);
            tab.fresh = true;
            if let Some(process) = tab.session.process()
                && tab.ended.is_none()
            {
                let _ = self.host.processes.resize(process, size.terminal());
            }
        }
        let (width, height) = self.metrics.cell;
        for tab in &self.tabs {
            tab.session.set_cell(width as u16, height as u16);
        }
        self.changed = true;
    }

    /// The font was measured or changed: the grid of the screen as it was laid out last.
    fn relayout(&mut self) {
        if let Some((width, height)) = self.screen {
            self.lay_out(width, height);
        }
    }

    /// The text of the font was laid out: a cell is the width of one of its characters.
    fn measured(&mut self, width: f32) {
        if width <= 0. {
            return;
        }
        let metrics = Metrics::measured(width / MEASURED as f32, self.font.size);
        if metrics != self.metrics {
            self.metrics = metrics;
            self.relayout();
            self.changed = true;
        }
    }

    /// The view failed: its programs end, the window says so.
    fn fail(&mut self) {
        self.failed = true;
        for tab in std::mem::take(&mut self.tabs) {
            close(&self.host, tab);
        }
        self.changed = true;
    }

    /// Every key the window gives the view while it has the focus: as the bytes of xterm into the program of the
    /// active tab. Shift with Page Up, Page Down, Home and End scrolls back on the main screen. While a close asks,
    /// Enter closes and any other key keeps the tab; a waiting tab starts on any key. The keys of the IDE — with Cmd,
    /// and the ones it keeps over the terminal — go on to the keymap of the window.
    fn key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if keys::is_kept_by_the_ide(event) || matches!(event.key, Key::Modifier { .. }) {
            return false;
        }
        let plain = event.mods == Mods::NONE;
        if let Some(confirming) = self.confirming {
            if plain && event.key == Key::Enter {
                let index = self.tabs.iter().position(|tab| tab.id == confirming);
                if let Some(index) = index {
                    self.close_tab(index);
                }
                return true;
            }
            self.keep_tab();
            if plain && event.key == Key::Escape {
                return true;
            }
        } else if self.notice.take().is_some() {
            self.changed = true;
        }
        if self.active_tab().is_some_and(|tab| tab.waiting) {
            self.start_waiting(self.active);
            return true;
        }
        let option_as_meta = self.shared.settings().is_option_meta();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if tab.ended.is_some() {
            return false;
        }
        let mode = tab.last.mode;
        let m = event.mods;
        let on_the_main_screen = !mode.contains(TermMode::ALT_SCREEN);
        if m.shift && !m.ctrl && !m.alt && !m.cmd && on_the_main_screen {
            let scrolled = match event.key {
                Key::PageUp => Some(Change::Page(true)),
                Key::PageDown => Some(Change::Page(false)),
                Key::Home => Some(Change::End(true)),
                Key::End => Some(Change::End(false)),
                _ => None,
            };
            if let Some(change) = scrolled {
                tab.session.change(change);
                tab.fresh = true;
                return true;
            }
        }
        let Some(bytes) = keys::to_bytes(event, tx.key_base(), mode, option_as_meta) else {
            return false;
        };
        tab.session.change(Change::ScrollToBottom);
        tab.session.change(Change::ClearSelection);
        // A program that does not read loses what is typed over 16 MiB; nobody types that much.
        let _ = tab.session.write(bytes);
        tab.hovered = None;
        tab.target = None;
        tab.pointed = None;
        tab.fresh = true;
        self.cursor_on = true;
        self.look_again();
        true
    }

    /// The input method: a composition is shown at the cursor, what it made goes to the program.
    fn ime(&mut self, ime: &Ime) -> bool {
        // The field of the search composes for itself.
        if !self.focused {
            return false;
        }
        match ime {
            Ime::Preedit(text, ..) => {
                self.marked = (!text.is_empty()).then(|| text.clone());
            }
            Ime::Commit(text) => {
                self.marked = None;
                if let Some(tab) = self.tabs.get_mut(self.active)
                    && tab.ended.is_none()
                    && !tab.waiting
                    && !text.is_empty()
                {
                    tab.session.change(Change::ScrollToBottom);
                    tab.session.change(Change::ClearSelection);
                    let _ = tab.session.write(text.as_bytes().to_vec());
                    tab.fresh = true;
                    self.cursor_on = true;
                }
            }
            _ => return false,
        }
        self.changed = true;
        true
    }

    /// The cell under a point of the screen: the point of the model, the side of the cell, the column and the line.
    fn cell_at(&self, x: f32, y: f32) -> (alacritty_terminal::index::Point, Side, usize, usize) {
        let (width, height) = self.metrics.cell;
        // The room at the left belongs to the first column: a selection can start in it.
        let (x, y) = ((x - LEFT).max(0.), y.max(0.));
        let column = ((x / width) as usize).min(self.size.columns.saturating_sub(1));
        let line = ((y / height) as usize).min(self.size.lines.saturating_sub(1));
        let fraction = x / width - column as f32;
        let side = if fraction < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let offset = self.active_tab().map_or(0, |tab| tab.last.display_offset);
        (point_at(offset, line, column), side, column, line)
    }

    /// The mode of the mouse of the program, unless Shift asks for the selection of the terminal.
    fn mouse_mode(&self, shift: bool) -> Option<TermMode> {
        let mode = self.active_tab()?.last.mode;
        let is_asked = mode.intersects(TermMode::MOUSE_MODE) && !shift;
        (is_asked && self.shared.settings().mouse_reporting).then_some(mode)
    }

    fn write_to_the_program(&self, bytes: Option<Vec<u8>>) {
        if let (Some(bytes), Some(tab)) = (bytes, self.active_tab()) {
            let _ = tab.session.write(bytes);
        }
    }

    /// A press, a drag and a release of a button on the screen: the mouse of the program that asked for it, else — of
    /// the primary button — the selection or a link with Cmd. As in xterm, a program hears of every button its press,
    /// its moves with it and its release (docs/decisions/0171).
    fn drag(&mut self, drag: &Drag, tx: &mut Tx) {
        let mods = tx.mods();
        let primary = tx.button() == PointerButton::Primary;
        let button = match tx.button() {
            PointerButton::Primary => keys::MouseButton::Left,
            PointerButton::Middle => keys::MouseButton::Middle,
            _ => keys::MouseButton::Right,
        };
        let (point, side, column, line) = self.cell_at(drag.x, drag.y);
        match drag.phase {
            Phase::Down => {
                if !primary {
                    // Rune gives the focus with the primary button only.
                    tx.focus(SCREEN, false);
                }
                if primary && self.active_tab().is_some_and(|tab| tab.waiting) {
                    self.start_waiting(self.active);
                    return;
                }
                if let Some(mode) = self.mouse_mode(mods.shift) {
                    let report = keys::mouse_report(button, true, false, column, line, mods, mode);
                    self.write_to_the_program(report);
                    let tab = self.active_tab().map(|tab| tab.id);
                    self.held.retain(|held| held.button != button);
                    self.held.extend(tab.map(|tab| Held {
                        button,
                        tab,
                        cell: (column, line),
                    }));
                    return;
                }
                if button == keys::MouseButton::Middle
                    && self.shared.settings().paste_on_middle_click
                {
                    self.paste();
                }
                if !primary {
                    return;
                }
                if mods.cmd || mods.logo {
                    self.open_link_at(line, column);
                    return;
                }
                let kind = match (drag.clicks, mods.alt) {
                    (2, _) => SelectionType::Semantic,
                    (3, _) => SelectionType::Lines,
                    // A rectangle, as the model gives it.
                    (_, true) => SelectionType::Block,
                    _ => SelectionType::Simple,
                };
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.session.change(Change::Select(kind, point, side));
                    tab.fresh = true;
                }
                self.selecting = true;
            }
            Phase::Move => {
                if self.selecting {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.session.change(Change::ExtendSelection(point, side));
                        tab.fresh = true;
                    }
                    return;
                }
                self.held_moved(button, column, line, mods);
            }
            Phase::Up => {
                self.held_released(button, column, line, mods);
                if !primary {
                    return;
                }
                let selected = std::mem::take(&mut self.selecting);
                if selected && self.shared.settings().copy_on_selection {
                    self.copy();
                }
            }
        }
        self.changed = true;
    }

    /// The mode of the mouse of the program in front that heard the press of this button; Shift, pressed since, does not
    /// take the rest of the drag from it: a program that heard a press waits for the release.
    fn mode_of_the_holder(&self, held: &Held) -> Option<TermMode> {
        let tab = self.active_tab().filter(|tab| tab.id == held.tab)?;
        let mode = tab.last.mode;
        mode.intersects(TermMode::MOUSE_MODE).then_some(mode)
    }

    /// The pointer moved with a button the program holds: it hears of every cell once, if it asked for the moves.
    fn held_moved(&mut self, button: keys::MouseButton, column: usize, line: usize, mods: Mods) {
        let Some(at) = self.held.iter().position(|held| held.button == button) else {
            return;
        };
        let moves = TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION;
        let mode = self.mode_of_the_holder(&self.held[at]);
        let Some(mode) = mode.filter(|mode| mode.intersects(moves)) else {
            return;
        };
        if std::mem::replace(&mut self.held[at].cell, (column, line)) != (column, line) {
            let report = keys::mouse_report(button, true, true, column, line, mods, mode);
            self.write_to_the_program(report);
        }
    }

    fn held_released(&mut self, button: keys::MouseButton, column: usize, line: usize, mods: Mods) {
        let Some(at) = self.held.iter().position(|held| held.button == button) else {
            return;
        };
        let held = self.held.swap_remove(at);
        if let Some(mode) = self.mode_of_the_holder(&held) {
            let report = keys::mouse_report(button, false, false, column, line, mods, mode);
            self.write_to_the_program(report);
        }
    }

    /// The pointer over the screen without a button: with Cmd the link under it is underlined.
    fn pointer_moved(&mut self, event: &PointerEvent, tx: &mut Tx) {
        if event.pressing {
            return;
        }
        let mods = tx.mods();
        let (_, _, column, line) = self.cell_at(event.x, event.y);
        let link = match mods.cmd || mods.logo {
            true => self
                .active_tab()
                .and_then(|tab| tab.session.link_at(line, column)),
            false => None,
        };
        self.hover(link);
    }

    /// The wheel: to the program that asked for the mouse, as arrows on the second screen (less, vim without the
    /// mouse), else through the scrollback.
    fn wheel(&mut self, event: &WheelEvent) -> bool {
        let height = self.metrics.cell.1;
        self.wheel += event.dy / height;
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        let lines = lines as i32;
        let (_, _, column, line) = self.cell_at(event.x, event.y);
        let mouse = self.mouse_mode(event.mods.shift);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if lines == 0 {
            return true;
        }
        let mode = tab.last.mode;
        if let Some(mode) = mouse {
            let button = match lines > 0 {
                true => keys::MouseButton::WheelUp,
                false => keys::MouseButton::WheelDown,
            };
            for _ in 0..lines.unsigned_abs() {
                let report =
                    keys::mouse_report(button, true, false, column, line, event.mods, mode);
                if let Some(bytes) = report {
                    let _ = tab.session.write(bytes);
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let key = if lines > 0 { "\x1bOA" } else { "\x1bOB" };
            let _ = tab
                .session
                .write(key.repeat(lines.unsigned_abs() as usize).into_bytes());
        } else {
            tab.session.change(Change::Scroll(lines));
            tab.fresh = true;
            self.changed = true;
        }
        true
    }

    /// The bar of the scrollback moved. By the hand of a person: the screen goes there with it.
    fn bar_moved(&mut self, at: ScrollPos) {
        let height = self.metrics.cell.1;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(line) = self.history.moved(at, height, &tab.last) else {
            return;
        };
        // The screen shows the line already, and nothing on its way to the view says otherwise.
        if line == history::first_line(&tab.last) && !tab.fresh {
            return;
        }
        // The end is the end of now: the program may have printed more since the last copy.
        tab.session.change(match line < tab.last.history {
            true => Change::ScrollTo(line),
            false => Change::ScrollToBottom,
        });
        tab.fresh = true;
        // The copy of the screen is taken when the window polls.
        self.background.inbox.ring();
    }

    /// Where the bar has to go to show what the screen shows. While a new copy of the screen is on its way, the last one
    /// says nothing of it.
    fn bar_behind(&mut self) -> Option<f32> {
        let tab = self.tabs.get(self.active).filter(|tab| !tab.fresh)?;
        self.history.behind(self.metrics.cell.1, &tab.last)
    }

    /// The focus came to the screen or left it: the cursor blinks only with it, and the input method is the screen's.
    fn focus(&mut self, focused: bool) {
        self.focused = focused;
        self.background.focused.store(focused, Ordering::Release);
        if focused {
            self.cursor_on = true;
            self.background.focus.open();
        }
        self.changed = true;
    }

    /// Underlines the link under the pointer: a URL at once, a path after the core said that its file is in the
    /// project.
    fn hover(&mut self, link: Option<Link>) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.pointed = link.clone();
        }
        let shown = match link {
            None => None,
            Some(Link {
                cells,
                target: Target::Url(url),
                ..
            }) => links::is_opened_by_the_system(&url).then_some((cells, url)),
            Some(Link {
                cells,
                target,
                directories,
            }) => match &self.checked {
                Some((checked, from, file)) if *checked == target && *from == directories => {
                    file.as_ref().map(|file| (cells, place_text(file, &target)))
                }
                _ => {
                    self.check(target, directories, Some(cells));
                    None
                }
            },
        };
        let (cells, target) = shown.unzip();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.hovered != cells || tab.target != target {
            tab.hovered = cells;
            tab.target = target;
            self.changed = true;
        }
    }

    /// Asks the core in the background which file of the project a path names, with a limit (AR-4); then underlines
    /// it, if the pointer is still there, or opens it.
    fn check(
        &mut self,
        target: Target,
        directories: Vec<PathBuf>,
        underline: Option<Vec<(usize, usize, usize)>>,
    ) {
        let Target::File { path, .. } = target.clone() else {
            return;
        };
        let Some(root) = self.root.clone() else {
            return;
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = links::candidates(&path, &directories, &root, home.as_deref());
        let (project, background) = (self.host.project.clone(), self.background.clone());
        spawn("link", move || {
            let finding = move || {
                block_on(async move {
                    for name in candidates {
                        let (directory, file) = match name.rsplit_once('/') {
                            Some((directory, file)) => (directory.to_owned(), file.to_owned()),
                            None => (String::new(), name.clone()),
                        };
                        let Ok(entries) = project.read_directory(directory).await else {
                            continue;
                        };
                        let is_there = entries
                            .iter()
                            .any(|entry| entry.name == file && entry.kind == EntryKind::File);
                        if is_there {
                            return Some(name);
                        }
                    }
                    None
                })
            };
            let found = within(LINK_CHECK, finding).flatten();
            background.inbox.tell(Event::Checked {
                target,
                directories,
                found,
                underline,
            });
        });
    }

    /// The core answered: the file of a link is underlined or opened.
    fn checked(
        &mut self,
        target: Target,
        directories: Vec<PathBuf>,
        found: Option<String>,
        underline: Option<Vec<(usize, usize, usize)>>,
    ) {
        self.checked = Some((target.clone(), directories, found.clone()));
        let Some(file) = found else {
            return;
        };
        match underline {
            Some(cells) => {
                let shown = place_text(&file, &target);
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.hovered = Some(cells);
                    tab.target = Some(shown);
                    self.changed = true;
                }
            }
            None => {
                if let Target::File { line, column, .. } = target {
                    self.open_file(file, line, column);
                }
            }
        }
    }

    /// Cmd+click: a URL with the system, a file of the project in the editor at its place.
    fn open_link_at(&mut self, line: usize, column: usize) {
        // The model gives the link when it is free; while it parses, the one the pointer was over, if it is there.
        let link = self.active_tab().and_then(|tab| {
            let pointed = tab.pointed.clone().filter(|link| {
                let cells = link.cells.iter();
                cells
                    .clone()
                    .any(|&(at, start, end)| at == line && (start..end).contains(&column))
            });
            tab.session.link_at(line, column).or(pointed)
        });
        let Some(link) = link else {
            return;
        };
        match link.target {
            Target::Url(url) => {
                if !links::is_opened_by_the_system(&url) {
                    return;
                }
                // The system takes its time; a link it refuses was not one.
                let system = self.host.system.clone();
                spawn("open", move || {
                    let _ = block_on(system.open_url(url));
                });
            }
            Target::File { line, column, .. } => {
                let known = self.checked.as_ref().filter(|(checked, from, _)| {
                    *checked == link.target && *from == link.directories
                });
                match known {
                    Some((_, _, Some(file))) => self.open_file(file.clone(), line, column),
                    Some((_, _, None)) => {}
                    None => self.check(link.target.clone(), link.directories, None),
                }
            }
        }
    }

    /// The file in the editor at its place: the command `editor.open-file` of the editor (the seam of the station R3,
    /// called by its id through the registry).
    fn open_file(&self, file: String, line: Option<u32>, column: Option<u32>) {
        let place = links::place(file, line, column);
        let mut arguments = vec![Argument::new("path", place.path)];
        if let Some(line) = place.line {
            arguments.push(Argument::new("line", i64::from(line)));
        }
        if let Some(character) = place.character {
            arguments.push(Argument::new("character", i64::from(character)));
        }
        // A command of the core: it opens the file in the editor, the error is the user's to see.
        let _ = self
            .host
            .commands
            .execute("editor.open-file".into(), arguments);
    }

    /// What a tab says at its end.
    fn ended_text(ended: &Ended) -> String {
        let message = match ended {
            Ended::Code(Some(code)) => Message::new("tab.ended").with("code", code.to_string()),
            Ended::Code(None) => Message::new("tab.killed"),
            Ended::Failed(reason) => Message::new("tab.failed").with("reason", reason.clone()),
            Ended::Broken(reason) => Message::new("tab.broken").with("reason", reason.clone()),
        };
        texts::message(&message)
    }

    /// The line under the screen: the question of a close or another notice, the address of the link under the
    /// pointer, a tab that waits for the user, the end of the program.
    fn status_line(&self) -> Option<String> {
        if self.failed {
            return Some(texts::text("window.failed"));
        }
        if let Some(notice) = &self.notice {
            return Some(notice.clone());
        }
        let tab = self.active_tab()?;
        if let Some(target) = &tab.target {
            let message = Message::new("window.link").with("target", target.clone());
            return Some(texts::message(&message));
        }
        if tab.waiting {
            return Some(texts::text("tab.waiting"));
        }
        tab.ended.as_ref().map(Self::ended_text)
    }

    /// The element tree of the window: the tabs, the screen, the line under it.
    fn view(&mut self, look: &Look, query: &TextEdit, state: &Rc<RefCell<Terminal>>) -> El {
        let settings = self.shared.settings();
        let palette = Palette {
            contrast: settings.minimum_contrast,
            ..Palette::of(look)
        };
        if self.palette != Some(palette) {
            for tab in &self.tabs {
                tab.session.set_palette(palette.table());
            }
            self.palette = Some(palette);
        }
        let font = font_of(&settings, look);
        if font != self.font {
            self.metrics = Metrics::estimate(font.size);
            self.font = font;
            self.relayout();
        }
        let background = color(palette.background);
        let mut window = col()
            .key(VIEW_KEY)
            .test_id(webcyclone_view_api::PRIVATE)
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(background)
            .child(self.tab_strip(look, state))
            .child(el().h(1.).w_full().fill(look.border()))
            .child(
                self.scrollback(look, &palette, state)
                    .children(self.find_bar(query, look, state)),
            );
        if let Some(status) = self.status_line() {
            window = window.child(
                text(status.clone())
                    .key(STATUS_ID)
                    .role("status")
                    .label(status)
                    .font(TextStyle::new(UI_TEXT_SIZE, 400.))
                    .color(look.muted())
                    .px(8.)
                    .py(4.)
                    .w_full()
                    .truncate(),
            );
        }
        window
    }

    fn tab_strip(&self, look: &Look, state: &Rc<RefCell<Terminal>>) -> El {
        let style = TextStyle::new(UI_TEXT_SIZE, 400.);
        let tabs = self.tabs.iter().enumerate().map(|(index, tab)| {
            let is_active = index == self.active;
            let title = tab.title();
            let label = match tab.rang {
                true => texts::message(&Message::new("tab.rang").with("title", title.clone())),
                false => title.clone(),
            };
            let bell = tab.rang.then(|| {
                el().key(bell_key(tab.id))
                    .size(6., 6.)
                    .radius(3.)
                    .fill(look.accent())
                    .a11y_hidden()
            });
            let close_state = state.clone();
            let close = el()
                .key(close_key(tab.id))
                .role("button")
                .label(texts::text("window.close_tab"))
                .size(16., 16.)
                .center()
                .radius(4.)
                .hover_fill(look.hover())
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    guarded(&close_state, (), |terminal| {
                        terminal.select(index);
                        terminal.close_tab(index);
                    });
                }))
                .child(text("×").font(style).color(look.muted()).a11y_hidden());
            let select_state = state.clone();
            let mut tab_element = row()
                .key(tab_key(tab.id))
                .role("tab")
                .label(label)
                .says_selected(is_active)
                .h_full()
                .pl(10.)
                .pr(4.)
                .gap(6.)
                .items_center()
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    guarded(&select_state, (), |terminal| terminal.select(index));
                }))
                .children(bell)
                .child(
                    text(title)
                        .font(style)
                        .color(match tab.ended.is_some() {
                            true => look.muted(),
                            false => look.text(),
                        })
                        .a11y_hidden(),
                )
                .child(close);
            if is_active {
                tab_element = tab_element.fill(look.selected_row());
            }
            tab_element
        });
        let new_state = state.clone();
        let new_tab = el()
            .key(NEW_TAB_BUTTON)
            .role("button")
            .label(texts::text("window.new_tab"))
            .size(22., 22.)
            .center()
            .radius(4.)
            .hover_fill(look.hover())
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                guarded(&new_state, (), Terminal::new_tab);
            }))
            .child(text("+").font(style).color(look.muted()).a11y_hidden());
        row()
            .key(TABS)
            // A press on a tab or on a button leaves the keys with the screen.
            .keeps_text_selection()
            .role("tablist")
            .label(texts::text("window.tabs"))
            .h(TAB_BAR)
            .w_full()
            .items_center()
            .children(tabs)
            .child(el().px(4.).child(new_tab))
    }

    /// The screen in the scrollback of its tab: what scrolls is as high as all the lines, and the screen stays at the top
    /// of what is in sight, so that the bar of the window beside it says where the screen is.
    fn scrollback(&mut self, look: &Look, palette: &Palette, state: &Rc<RefCell<Terminal>>) -> El {
        let line_height = self.metrics.cell.1;
        let height = match self.screen {
            Some((_, height)) => height,
            None => self.size.lines as f32 * line_height,
        };
        let above = self
            .active_tab()
            .map_or(0., |tab| tab.last.history as f32 * line_height);
        let screen = self.screen(palette, state).h(height).sticky_top(0.);
        let lines = col()
            .key("terminal-lines")
            .w_full()
            .h(above + height)
            .child(screen);
        let bar_state = state.clone();
        let viewport = col()
            .key(HISTORY)
            .w_full()
            .h_full()
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .on_scroll_offset_handler(move |_, at, tx| {
                // The view is built again when the window polls, and not for a bar that only moved.
                tx.live_only();
                guarded(&bar_state, (), |terminal| terminal.bar_moved(at));
            })
            .child(lines);
        let viewport = match &self.window {
            Some(window) => window.scroll_bar(viewport, false, look),
            None => viewport,
        };
        let layout_state = state.clone();
        col()
            .key("terminal-place")
            .grow(1.)
            .min_h(0.)
            .w_full()
            .on_layout_any(move |[_, _, width, height], _tx| {
                guarded(&layout_state, (), |terminal| {
                    terminal.lay_out((width - LEFT).max(0.), height)
                });
            })
            .child(viewport)
    }

    /// The screen of the active tab: Rune's grid of its rows, the cursor and the link under the pointer over it, the
    /// caret of the input method, and the handlers of the keys, the mouse and the size.
    fn screen(&mut self, palette: &Palette, state: &Rc<RefCell<Terminal>>) -> El {
        let (cell_width, cell_height) = self.metrics.cell;
        let style = self.font.style(&self.metrics);
        let snapshot = match self.tabs.get(self.active) {
            Some(tab) => tab.last.clone(),
            None => grid::empty(self.size),
        };
        let option_as_meta = self.shared.settings().is_option_meta();
        let (cursor_line, cursor_column) = snapshot.cursor;
        let cursor_line = usize::try_from(cursor_line).ok();
        let shows_cursor = snapshot.cursor_shape != CursorShape::Hidden
            && (self.cursor_on || !self.focused)
            && self.marked.is_none()
            && cursor_line.is_some_and(|line| line < snapshot.rows.len());
        let shape = match self.focused {
            true => snapshot.cursor_shape,
            false => CursorShape::HollowBlock,
        };
        let block = match (shows_cursor, shape) {
            (true, CursorShape::Block) => cursor_line.map(|line| (line, cursor_column)),
            _ => None,
        };
        let rows = self.rows.of(&snapshot, palette, style, block);
        let columns = u16::try_from(self.size.columns).unwrap_or(u16::MAX);
        let mut screen_grid = rune::grid(columns, cell_width, cell_height, rows)
            .key(GRID)
            .ml(LEFT);
        if let Some(line) = cursor_line
            && snapshot.cursor_shape != CursorShape::Hidden
        {
            screen_grid = screen_grid.grid_caret(
                u16::try_from(cursor_column).unwrap_or(u16::MAX),
                u16::try_from(line).unwrap_or(u16::MAX),
            );
        }
        let label = self
            .active_tab()
            .map(|tab| texts::message(&Message::new("window.screen").with("title", tab.title())));
        let mut screen = el()
            .key(SCREEN)
            .w_full()
            .focusable(true)
            .no_focus_ring()
            .child(screen_grid);
        if let Some(label) = label {
            screen = screen.label(label);
        }
        // The font is measured by its own text, laid out and never seen.
        let measure_state = state.clone();
        screen = screen.child(
            text(MEASURE_TEXT)
                .key(MEASURE)
                .font(self.font.measuring())
                .absolute(0., 0.)
                .opacity(0.)
                .a11y_hidden()
                .on_layout_any(move |[_, _, width, _], _tx| {
                    guarded(&measure_state, (), |terminal| terminal.measured(width));
                }),
        );
        let cell_rect = |line: usize, column: usize| {
            (LEFT + column as f32 * cell_width, line as f32 * cell_height)
        };
        let cursor_color = color(palette.cursor);
        if shows_cursor && let Some(line) = cursor_line {
            let (x, y) = cell_rect(line, cursor_column);
            let overlay = match shape {
                CursorShape::Beam => {
                    Some(el().absolute(x, y).size(2., cell_height).fill(cursor_color))
                }
                CursorShape::Underline => Some(
                    el().absolute(x, y + cell_height - 2.)
                        .size(cell_width, 2.)
                        .fill(cursor_color),
                ),
                CursorShape::HollowBlock => Some(
                    el().absolute(x, y)
                        .size(cell_width, cell_height)
                        .border(1., cursor_color),
                ),
                _ => None,
            };
            if let Some(overlay) = overlay {
                screen = screen.child(overlay.key("terminal-cursor").a11y_hidden());
            }
        }
        if let Some(cells) = self.active_tab().and_then(|tab| tab.hovered.as_ref()) {
            let link_color = color(palette.ansi[12]);
            for (n, &(line, start, end)) in cells.iter().enumerate() {
                let (x, y) = cell_rect(line, start);
                screen = screen.child(
                    el().key(link_key(n))
                        .absolute(x, y + cell_height - 2.)
                        .size(cell_width * (end - start) as f32, 1.)
                        .fill(link_color)
                        .a11y_hidden(),
                );
            }
        }
        // The caret of the input method: while the screen has the focus, the window turns the input method on at the
        // cursor and gives the view what it composes (`NativeView::ime`).
        let accepts = self
            .active_tab()
            .is_some_and(|tab| tab.ended.is_none() && !tab.waiting);
        if self.focused
            && accepts
            && let Some(line) = cursor_line
        {
            let (x, y) = cell_rect(line, cursor_column);
            screen = screen.child(
                el().key(IME_CARET)
                    .absolute(x, y)
                    .size(cell_width, cell_height)
                    .ime_cursor()
                    .ime_purpose(ImePurpose::Terminal)
                    .ime_option_as_alt(option_as_meta)
                    .a11y_hidden(),
            );
        }
        if let (Some(marked), Some(line)) = (&self.marked, cursor_line) {
            let (x, y) = cell_rect(line, cursor_column);
            let ink = color(palette.foreground);
            screen = screen.child(
                col()
                    .key("terminal-composing")
                    .absolute(x, y)
                    .fill(color(palette.background))
                    .child(text(marked.clone()).font(style).color(ink))
                    .child(el().h(1.).w_full().fill(ink))
                    .a11y_hidden(),
            );
        }
        let key_state = state.clone();
        let drag_state = state.clone();
        let move_state = state.clone();
        let wheel_state = state.clone();
        let focus_state = state.clone();
        screen
            .on_key_any(move |event, tx| {
                guarded(&key_state, false, |terminal| terminal.key(event, tx))
            })
            .pointer_buttons([PointerButton::Middle, PointerButton::Secondary])
            .on_drag_any(move |drag, tx| {
                guarded(&drag_state, (), |terminal| terminal.drag(drag, tx))
            })
            .on_pointer_move_any(move |event, tx| {
                guarded(&move_state, (), |terminal| {
                    terminal.pointer_moved(&event, tx)
                });
            })
            .on_wheel_any(move |event, _tx| {
                guarded(&wheel_state, false, |terminal| terminal.wheel(&event))
            })
            .on_focus_change_any(move |focused, _tx| {
                guarded(&focus_state, (), |terminal| terminal.focus(focused));
            })
    }
}

/// What the window shows when the code of the view failed (REL-1).
fn failed_view(look: &Look) -> El {
    let failed = texts::text("window.failed");
    col().key(VIEW_KEY).w_full().h_full().px(12.).py(12.).child(
        text(failed.clone())
            .key(STATUS_ID)
            .role("status")
            .label(failed)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.muted())
            .wrap(),
    )
}

/// The end of a tab: its program is hung up by the core, also one that is still starting; a run of another plugin is
/// said to have ended, so that nobody waits for it. The thread that parses goes on alone until it has read the end of
/// the program: the core forgets a process once its end is read (finding 4 of the review B). The thread that hears the
/// tab ends.
fn close(host: &Host, tab: Tab) {
    tab.session.stop();
    tab.session.close();
    tab.session.shared().signal.close();
    if let Some(run) = tab.run
        && tab.ended.is_none()
    {
        let _ = host.terminals.ended(PROVIDER.into(), run, None);
    }
}

/// What a link to a file of the project shows under the screen: its path from the root and the place.
fn place_text(file: &str, target: &Target) -> String {
    match target {
        Target::File {
            line: Some(line),
            column: Some(column),
            ..
        } => format!("{file}:{line}:{column}"),
        Target::File {
            line: Some(line), ..
        } => format!("{file}:{line}"),
        _ => file.to_owned(),
    }
}
