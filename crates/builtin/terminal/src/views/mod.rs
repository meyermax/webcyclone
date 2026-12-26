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

mod completion;
mod dropped;
mod editor_tab;
mod find;
mod grid;
mod history;
mod keeping;
pub mod keys;
mod palette;
mod panes;
mod sessions;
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
    Drag, El, Ime, ImePurpose, Key, KeyEvent, Mods, Phase, PointerButton, PointerEvent,
    PointerHandler, ScrollPos, ScrollSpec, TextEdit, TextStyle, Tx, TxHandler, WheelEvent, col, el,
    row, text,
};
use webcyclone_plugin_api::{
    Host, commands::Argument, errors::ApiError, processes::ProcessCommand, project::EntryKind,
    texts::Message,
};
use webcyclone_view_api::{
    Dropped, Glyph, Look, NativeView, NativeViews, OVERLAYS, Says as _, UI_TEXT_SIZE, ViewHost,
    not_open,
};

use completion::Completion;
pub use completion::{COMPLETIONS, completion_key};
use editor_tab::{Common, Hearer, Home};
pub use editor_tab::{OF_THE_RUNS, in_editor_tab};
use find::Find;
pub use find::{FIND_BAR, FIND_CLOSE, FIND_COUNT, FIND_FIELD, find_button_key};
pub use grid::{Font, Metrics};
use grid::{MEASURE_TEXT, MEASURED, Rows};
use palette::{Palette, color};
use panes::{Group, Place, Slot};
pub use panes::{divider_key, in_slot};
use tasks::{Gate, Inbox, Passed, block_on, spawn, within};

use crate::{
    CLEAR, CLOSE_OTHERS, CLOSE_TAB, COMPLETE, COPY, COPY_COMMAND, COPY_OUTPUT, EDITOR_TAB, EXPLAIN,
    EXPLAIN_OUTPUT, FIND, FIND_MATCH_CASE, FIND_NEXT, FIND_PREVIOUS, FOLD_OUTPUT, KEYS, MOVE_DOWN,
    MOVE_RIGHT, NEW_TAB, NEXT_COMMAND, NEXT_FRAME, NEXT_PANE, NEXT_TAB, OF_THE_TERMINAL,
    OPEN_AS_EDITOR_TAB, PASTE, PAUSE, PIN, PREVIOUS_COMMAND, PREVIOUS_FRAME, PREVIOUS_PANE,
    PREVIOUS_TAB, PROVIDER, RENAME_TAB, RENAME_TAB_TO, RERUN, RERUN_OF_THE_CORE, RETURN_TO_WINDOW,
    RUN_WINDOW, Request, SCROLL_TO_END, SELECT_OUTPUT, SHELL, SPLIT_DOWN, SPLIT_RIGHT,
    STOP_PROGRAM, Shared, Signal, UNSPLIT, WINDOW,
    blocks::Which,
    frames, integration,
    kept::{self, Kept},
    links::{self, Target},
    rang,
    session::{Behavior, Change, GridSize, Link, Session, Snapshot, Told, point_at},
    sessions::Runs,
    settings::Settings,
    shell,
};

/// The keys of the elements of the view, for the window, the tests and the scenarios.
pub const VIEW_KEY: &str = "terminal";
pub const SCREEN: &str = "terminal-screen";
pub const TABS: &str = "terminal-tabs";
pub const NEW_TAB_BUTTON: &str = "terminal-new-tab";
/// The arrow beside it: the list of the other shells and of the servers (U55).
pub const SESSIONS_BUTTON: &str = "terminal-new-session";
/// The buttons of the window Run.
pub const RERUN_BUTTON: &str = "terminal-rerun";
pub const STOP_BUTTON: &str = "terminal-stop";
/// The line under the screen ([`Terminal::status_line`]).
pub const STATUS_ID: &str = "terminal-status";
/// What scrolls through the scrollback, with the bar beside it: the screen stays at its top ([`history`]).
pub const HISTORY: &str = "terminal-history";
/// The grid of the screen, and the text the font is measured with ([`MEASURED_CHARACTERS`] wide).
pub const GRID: &str = "terminal-grid";
pub const MEASURE: &str = "terminal-measure";
pub use grid::MEASURED as MEASURED_CHARACTERS;
const IME_CARET: &str = "terminal-ime";

/// The core says so of a file that is there and is too big to be read.
const TOO_BIG: &str = "documents.too-big";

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

/// The key of the line over the row of the screen where a command begins.
pub fn border_key(row: usize) -> String {
    format!("terminal-border-{row}")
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

/// The columns of a program whose lines are not wrapped (R6). A longer line is wrapped all the same: every line of the
/// scrollback has a place for each column, and ten thousand lines of this take a hundred megabytes.
const WIDE: usize = 400;
/// The height of the bar of the tabs.
const TAB_BAR: f32 = 26.;
/// The room at the left of the text of the screen, as much as the title of the first tab has.
const LEFT: f32 = 10.;

/// The factories of the window and of a tab of the editors.
pub fn views(shared: Arc<Shared>, host: Host) -> NativeViews {
    let mut views = NativeViews::new();
    let common = Rc::new(Common::default());
    let make = move |home: Home| {
        let (shared, host, common) = (shared.clone(), host.clone(), common.clone());
        let view = TerminalView::new(shared, host, common, home);
        Box::new(view) as Box<dyn NativeView>
    };
    let (make_the_window, make_the_runs) = (make.clone(), make.clone());
    NativeViews::add(&mut views, WINDOW, move |_key: &str| {
        make_the_window(Home::Window)
    });
    NativeViews::add(&mut views, RUN_WINDOW, move |_key: &str| {
        make_the_runs(Home::Runs)
    });
    NativeViews::add(&mut views, EDITOR_TAB, move |key: &str| {
        make(Home::Editor(key.to_owned()))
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
    /// There was none: the tab only shows a text (R19).
    NoProgram,
}

/// One terminal of the window: its session and what the view knows of it. A tab has one or more ([`panes::Group`]).
struct Tab {
    id: usize,
    session: Arc<Session>,
    hearer: Hearer,
    /// "Local", "Local (2)", or the title another plugin gave its run.
    name: String,
    /// The title the program set (OSC 0/2).
    title: Option<String>,
    /// The run of another plugin (`terminals.run`).
    run: Option<u32>,
    /// What a person runs (R5): its tab is one of the window Run.
    is_of_the_runs: bool,
    /// The person asked the program to stop: the next time it is ended.
    is_asked_to_stop: bool,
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
    /// The grid of the terminal, and the size of its screen in points, as it was laid out last.
    size: GridSize,
    screen: Option<(f32, f32)>,
    /// It was kept in the last run (U27): its shell starts by itself once the tab is in front.
    came_back: bool,
    /// The directory of the shell when the one of a new tab is not meant: the one it was in.
    directory: Option<String>,
    /// What it runs (U55); of no meaning for the run of another plugin.
    runs: Runs,
    /// Its program wrote something since its output was kept.
    unkept: bool,
}

impl Tab {
    /// A terminal of the shell, before its program is started.
    fn new(
        id: usize,
        session: Arc<Session>,
        name: String,
        size: GridSize,
        view: &Arc<Background>,
    ) -> Self {
        Self {
            id,
            session,
            hearer: Hearer::new(view),
            name,
            title: None,
            run: None,
            is_of_the_runs: false,
            is_asked_to_stop: false,
            ended: None,
            last: grid::empty(size),
            fresh: true,
            hovered: None,
            pointed: None,
            target: None,
            waiting: false,
            rang: false,
            size,
            screen: None,
            came_back: false,
            directory: None,
            runs: Runs::Shell,
            unkept: false,
        }
    }

    /// It comes back in the next run: the program of another plugin does not, nor does a text that was only shown.
    fn is_kept(&self) -> bool {
        self.run.is_none() && self.ended != Some(Ended::NoProgram)
    }

    /// The title of the tab: the one of the program, else its name.
    fn title(&self) -> String {
        match &self.title {
            Some(title) if !title.trim().is_empty() => title.clone(),
            _ => self.name.clone(),
        }
    }
}

/// The cells of a link on the screen of a terminal, by its id: the line, the first column and the one after the last.
type Underline = (usize, Vec<(usize, usize, usize)>);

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
        /// What to underline when the pointer was over the link; `None`: open the file.
        underline: Option<Underline>,
    },
    Blink,
    /// The text of the clipboard, for a paste.
    Pasted(Option<String>),
    /// What was kept of the tabs, once the store of the plugin was read.
    Kept(Option<Kept>),
    /// What changed since the last time is to be kept.
    Keep,
}

/// What the main thread and the threads of the view share.
struct Background {
    inbox: Inbox<Event>,
    /// Opened when something may change what runs: the thread that marks `leaving` looks.
    look: Gate,
    /// Opened when the focus comes: the cursor blinks again.
    focus: Gate,
    /// Opened when something changes that comes back in the next run.
    unkept: Gate,
    /// Never opened, closed with the view: the pauses of the threads end with it.
    quiet: Gate,
    focused: AtomicBool,
    closed: AtomicBool,
    /// For each tab where a program may run: the name of the run of another plugin, else the number of its process.
    watched: Mutex<Vec<(Option<String>, Option<u32>)>>,
}

impl Background {
    fn new() -> Self {
        Self {
            inbox: Inbox::new(),
            look: Gate::default(),
            focus: Gate::default(),
            unkept: Gate::default(),
            quiet: Gate::default(),
            focused: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            watched: Mutex::default(),
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.look.close();
        self.focus.close();
        self.unkept.close();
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
    common: Rc<Common>,
    background: Arc<Background>,
    home: Home,
    /// The terminals of the window.
    tabs: Vec<Tab>,
    /// The one that has the keys, among them.
    active: usize,
    /// The tabs, with where the terminals of each are.
    groups: Vec<Group>,
    /// The grid of a tab with one terminal: a new one starts with it.
    size: GridSize,
    font: Font,
    metrics: Metrics,
    palette: Option<Palette>,
    /// What is kept for the places of the terminals in the tab in front.
    slots: Vec<Slot>,
    /// How long the split parts of that tab are together, by the numbers of the splits.
    lengths: Vec<f32>,
    cursor_on: bool,
    focused: bool,
    /// The slot whose screen has the focus or had it last.
    focused_slot: usize,
    /// The terminal that had the focus is drawn in another place of the window now, where Rune does not know it: the
    /// focus has to be asked for again.
    asks_focus: bool,
    selecting: bool,
    /// The buttons of the mouse a program heard the press of and not yet the release.
    held: Vec<Held>,
    /// The part of a line the wheel moved that is not a line yet.
    wheel: f32,
    /// The list at the cursor of the shell.
    completion: Option<Completion>,
    /// The number of the command that the menu was opened at.
    pointed_command: Option<u32>,
    /// The bar of the search in the output.
    find: Find,
    /// The root of the project, for the paths of the links (RUN-3).
    root: Option<PathBuf>,
    /// The last link the core was asked about, and the file it found.
    checked: Option<(Target, Vec<PathBuf>, Option<String>)>,
    /// What the input method composes now: a dead key, a syllable of an IME. It goes to the program when it is done.
    marked: Option<String>,
    /// The terminals whose close waits for the user: a program runs in them (finding 13 of the review B).
    confirming: Option<Vec<usize>>,
    /// What the window tells the user until the next key, such as a paste the program did not take.
    notice: Option<String>,
    /// The store of the plugin is not read yet: the first tabs come with [`Event::Kept`].
    reading: bool,
    /// The view was in the last frame.
    is_shown: bool,
    /// The tab of the editors that opens once the window has hidden, and how many frames it waits.
    opens: Option<(String, u32)>,
    /// The tab of the editors asked to be closed; its terminals went back into the window, which is shown then.
    closes: bool,
    returns: Option<&'static str>,
    /// [`Shared::changes_of_the_settings`] as the view saw it last.
    settings_seen: usize,
    /// The code of the view panicked: its programs were ended and it shows why (REL-1).
    failed: bool,
    /// The view has to be built again: the window hears it when it polls.
    changed: bool,
    /// How long the last builds of the view took, for the measures (AR-4).
    builds: Vec<Duration>,
}

impl TerminalView {
    fn new(shared: Arc<Shared>, host: Host, common: Rc<Common>, home: Home) -> Self {
        // The settings as they are now, before the first tab.
        shared.read_settings(&host);
        let background = Arc::new(Background::new());
        find_the_root(&host, &background);
        blink(&background);
        follow_what_runs(&host, &shared, common.view(), &background);
        match home {
            Home::Window => {
                listen_to_requests(&shared, &background, |shared| &shared.signal);
                keeping::keep_later(&background, keeping::KEEP_INTERVAL);
                common.has_window(&background);
            }
            Home::Runs => {
                listen_to_requests(&shared, &background, |shared| &shared.signal_of_the_runs);
                common.has_runs(&background);
            }
            Home::Editor(_) => {}
        }
        // The first view says which font the window has.
        let font = font_of(&shared.settings(), &Look::default());
        let mut terminal = Terminal {
            metrics: Metrics::estimate(font.size),
            font,
            host,
            window: None,
            settings_seen: shared.changes_of_the_settings(),
            shared,
            common: common.clone(),
            background,
            home: home.clone(),
            tabs: Vec::new(),
            active: 0,
            groups: Vec::new(),
            size: FIRST_SIZE,
            palette: None,
            slots: Vec::new(),
            lengths: Vec::new(),
            cursor_on: true,
            focused: false,
            focused_slot: 0,
            asks_focus: false,
            selecting: false,
            held: Vec::new(),
            wheel: 0.,
            completion: None,
            pointed_command: None,
            find: Find::default(),
            root: None,
            checked: None,
            marked: None,
            confirming: None,
            notice: None,
            reading: false,
            is_shown: false,
            opens: None,
            closes: false,
            returns: None,
            failed: false,
            changed: true,
            builds: Vec::new(),
        };
        match home {
            Home::Window => terminal.begin(),
            Home::Runs => {
                terminal.take_in();
                terminal.take_requests();
            }
            Home::Editor(_) => terminal.take_in(),
        }
        let state = Rc::new(RefCell::new(terminal));
        if matches!(home, Home::Editor(_)) {
            common.has_editor_tab(&state);
        }
        Self {
            state,
            query: RefCell::default(),
        }
    }

    /// What the view shows when its code failed (REL-1).
    fn failed_view(&self, look: &Look) -> El {
        let state = self.state.try_borrow().ok();
        let key = |key: &str| match &state {
            Some(terminal) => terminal.key_of(key),
            None => key.to_owned(),
        };
        let failed = match &state {
            Some(terminal) => terminal.failed_text(),
            None => texts::text("window.failed"),
        };
        let says = text(failed.clone())
            .key(key(STATUS_ID))
            .role("status")
            .label(failed)
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.muted())
            .wrap();
        col()
            .key(key(VIEW_KEY))
            .w_full()
            .h_full()
            .px(12.)
            .py(12.)
            .child(says)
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
    /// Of a tab of the editors the title of the terminal, with a dot while nobody has looked since its program rang the
    /// bell.
    fn title(&self) -> String {
        let of_the_tab = self.state.try_borrow().ok().and_then(|terminal| {
            let group = terminal.groups.first()?;
            let shows_it = terminal.is_in_the_editors() && !terminal.failed;
            shows_it.then(|| {
                let title = terminal.title_of(group);
                match terminal.tabs.iter().any(|tab| tab.rang) {
                    true => format!("• {title}"),
                    false => title,
                }
            })
        });
        of_the_tab.unwrap_or_else(|| {
            let is_run = self.state.try_borrow();
            let is_run = is_run.is_ok_and(|terminal| terminal.home == Home::Runs);
            texts::text(match is_run {
                true => "tool_windows.run",
                false => "tool_windows.terminal",
            })
        })
    }

    fn view(&self, look: &Look) -> El {
        let started = Instant::now();
        let query = self.query.borrow();
        let built = self.guarded(None, |terminal| {
            Some(terminal.view(look, &query, &self.state))
        });
        let view = built.unwrap_or_else(|| self.failed_view(look));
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

    /// The bars of the scrollback go where the screens went by the keys, the wheel, the output or another tab, and the
    /// focus to the terminal that has the keys now.
    fn settle(&self, tx: &mut Tx) {
        self.guarded((), |terminal| {
            terminal.is_shown = true;
            for (slot, [x, y]) in terminal.bars_behind() {
                tx.scroll_to_instant(terminal.key_in(HISTORY, slot), x, y);
            }
            if let Some(slot) = terminal.focus_behind() {
                tx.focus_when_shown(terminal.key_in(SCREEN, slot), false);
            }
            if terminal.field_takes_focus() {
                tx.focus_when_shown(terminal.key_of(FIND_FIELD), false);
            }
        });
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

    fn take_files(&self, key: &str, files: &[Dropped]) {
        self.guarded((), |terminal| terminal.files_dropped(key, files));
    }

    fn closes(&self) {
        self.guarded((), |terminal| terminal.keep(true));
    }

    /// A program that runs asks first, as at the button of a tab of the window.
    fn may_close(&self) -> bool {
        self.guarded(true, |terminal| {
            let ids: Vec<usize> = terminal.tabs.iter().map(|tab| tab.id).collect();
            !terminal.asks_first(&ids)
        })
    }

    fn run(&self, command: &str, args: Vec<Argument>) -> Result<(), ApiError> {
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
            SPLIT_RIGHT,
            SPLIT_DOWN,
            MOVE_RIGHT,
            MOVE_DOWN,
            UNSPLIT,
            NEXT_PANE,
            PREVIOUS_PANE,
            RENAME_TAB,
            RENAME_TAB_TO,
            OPEN_AS_EDITOR_TAB,
            RETURN_TO_WINDOW,
            PREVIOUS_COMMAND,
            NEXT_COMMAND,
            SELECT_OUTPUT,
            COPY_OUTPUT,
            EXPLAIN,
            COPY_COMMAND,
            FOLD_OUTPUT,
            COMPLETE,
            PREVIOUS_FRAME,
            NEXT_FRAME,
            PAUSE,
            SCROLL_TO_END,
            RERUN,
            STOP_PROGRAM,
            PIN,
            CLOSE_OTHERS,
        ];
        // A tab of the editors has no tabs of its own: the window does what is about them.
        let of_the_window = [
            NEW_TAB,
            NEXT_TAB,
            PREVIOUS_TAB,
            MOVE_RIGHT,
            MOVE_DOWN,
            UNSPLIT,
            OPEN_AS_EDITOR_TAB,
            RERUN,
            STOP_PROGRAM,
            PIN,
            CLOSE_OTHERS,
        ];
        let home = self.guarded(Home::Window, |terminal| terminal.home.clone());
        let is_of_another = match home {
            Home::Editor(_) => of_the_window.contains(&command),
            // The window Run has no shells.
            Home::Runs => [RETURN_TO_WINDOW, NEW_TAB].contains(&command),
            Home::Window => [RETURN_TO_WINDOW, RERUN, STOP_PROGRAM].contains(&command),
        };
        if !known.contains(&command) || is_of_another {
            return Err(not_open(command));
        }
        let mut query = self.query.borrow_mut();
        let done = self.guarded(Ok(()), |terminal| {
            match command {
                NEW_TAB => terminal.new_tab(),
                RERUN => return terminal.rerun(),
                STOP_PROGRAM => terminal.stop_the_program(),
                PIN => terminal.pin(),
                CLOSE_OTHERS => terminal.close_others(),
                CLOSE_TAB => {
                    let pane = terminal.active_tab().map(|tab| tab.id);
                    terminal.close_panes(pane.into_iter().collect());
                }
                SPLIT_RIGHT => terminal.split(true),
                SPLIT_DOWN => terminal.split(false),
                MOVE_RIGHT => terminal.move_into_the_tab_before(true),
                MOVE_DOWN => terminal.move_into_the_tab_before(false),
                UNSPLIT => terminal.unsplit(),
                NEXT_PANE => terminal.step_in_the_tab(1),
                PREVIOUS_PANE => terminal.step_in_the_tab(-1),
                NEXT_TAB => terminal.step(1),
                PREVIOUS_TAB => terminal.step(-1),
                COPY => terminal.copy(),
                EXPLAIN => terminal.explain(),
                PASTE => terminal.paste(),
                FIND => terminal.open_find(&mut query),
                FIND_NEXT => terminal.find_next(true, &mut query),
                FIND_PREVIOUS => terminal.find_next(false, &mut query),
                FIND_MATCH_CASE => terminal.toggle_match_case(),
                RENAME_TAB => return terminal.ask_name(),
                RENAME_TAB_TO => return terminal.rename(&args),
                OPEN_AS_EDITOR_TAB => return terminal.open_in_the_editors(),
                RETURN_TO_WINDOW => terminal.return_to_the_window(),
                COMPLETE => terminal.complete(),
                PAUSE => terminal.toggle_pause(),
                SCROLL_TO_END => terminal.change_in_front(Change::ScrollToBottom),
                PREVIOUS_FRAME => terminal.change_in_front(Change::GoToFrame { is_up: true }),
                NEXT_FRAME => terminal.change_in_front(Change::GoToFrame { is_up: false }),
                PREVIOUS_COMMAND | NEXT_COMMAND | SELECT_OUTPUT | COPY_OUTPUT | COPY_COMMAND
                | FOLD_OUTPUT => terminal.act_on_a_command(command),
                _ => terminal.clear(),
            }
            terminal.changed = true;
            Ok(())
        });
        // The window builds the view again at its next poll.
        if let Ok(terminal) = self.state.try_borrow() {
            terminal.background.inbox.ring();
        }
        done
    }

    /// The window gave the view its waker: the threads of the view wake the window with it.
    fn connect(&self, wake: rune::Waker) {
        if let Ok(terminal) = self.state.try_borrow() {
            terminal.background.inbox.connect(wake);
        }
    }

    /// The screen takes the focus when the window gets it: the keys and the input method are its.
    fn focus_key(&self) -> Option<String> {
        let terminal = self.state.try_borrow().ok()?;
        Some(terminal.key_in(SCREEN, terminal.active_slot()))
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
        terminal.shared.signal_of_the_runs.notify();
        let mut tabs = std::mem::take(&mut terminal.tabs);
        if !terminal.is_in_the_editors() {
            tabs.extend(terminal.common.left_on_the_way());
        }
        for tab in tabs {
            close(&terminal.host, tab);
        }
        // The window keeps what is left.
        terminal.unkept();
        if let Some(window) = terminal.returns {
            let _ = terminal.host.tool_windows.show(window.into(), true);
        }
    }
}

/// The thread that hears what the other plugins ask for (`Shared::signal`) until the view is gone.
fn listen_to_requests(
    shared: &Arc<Shared>,
    background: &Arc<Background>,
    signal: fn(&Shared) -> &Signal,
) {
    let (shared, background) = (shared.clone(), background.clone());
    spawn("requests", move || {
        while block_on(signal(&shared).wait()) {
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
fn follow_what_runs(host: &Host, shared: &Arc<Shared>, view: usize, background: &Arc<Background>) {
    let (host, shared, background) = (host.clone(), shared.clone(), background.clone());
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
                shared.runs(&host, view, Vec::new());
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
                    let foreground = host.processes.foreground(process?).ok()??;
                    (!foreground.leader).then_some(foreground.program)
                }
            });
            let running: Vec<String> = running.flatten().collect();
            if running == marked {
                continue;
            }
            // A mark that is refused leaves the last one; the next look tries again.
            if shared.runs(&host, view, running.clone()) {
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
        self.new_session(Runs::Shell);
    }

    /// The name of the next shell: "Local", "Local (2)"…
    fn shell_name(&mut self) -> String {
        let shells = self.common.shells.get() + 1;
        self.common.shells.set(shells);
        let name = self.shared.settings().tab_name;
        let name = name.unwrap_or_else(|| texts::text("tab.local"));
        match shells {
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
        let id = self.common.id();
        let mut tab = Tab::new(id, session, name, self.size, &self.background);
        tab.waiting = true;
        self.tabs.push(tab);
        self.groups.push(Group::new(id));
        self.active = self.tabs.len() - 1;
        self.changed = true;
    }

    /// The user acted in a waiting tab, or one that came back is in front: its shell starts now, after the output the tab
    /// has.
    fn start_waiting(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index).filter(|tab| tab.waiting) else {
            return;
        };
        let mut command = self.command_of(&tab.runs, tab.size.terminal());
        command.directory = tab.directory.clone().or(command.directory);
        self.start_session(tab, command, None);
        self.tabs[index].waiting = false;
        self.find_again();
        self.look_again();
        self.changed = true;
    }

    /// Opens a tab and starts its program; it becomes the active one.
    fn open(&mut self, name: String, command: ProcessCommand, run: Option<u32>) {
        let id = self.start(name, command, run);
        self.in_a_new_tab(id);
    }

    fn in_a_new_tab(&mut self, id: usize) {
        self.groups.push(Group::new(id));
        self.bring(id);
        self.look_again();
    }

    /// Starts a program in a terminal that is in no tab yet: its id.
    fn start(&mut self, name: String, command: ProcessCommand, run: Option<u32>) -> usize {
        let id = self.common.id();
        let session = Arc::new(Session::new(self.host.processes.clone(), self.size));
        let mut tab = Tab::new(id, session, name, self.size, &self.background);
        tab.run = run;
        self.start_session(&tab, command, run);
        self.tabs.push(tab);
        self.cursor_on = true;
        self.changed = true;
        id
    }

    /// Starts the session of a tab with its two threads: the program and its parsing, and the one that wakes the view when
    /// the session has something. Closing the tab lets the first one read the end of the program, so that the core
    /// forgets it (finding 4 of the review B); the second one ends with the tab.
    fn start_session(&self, tab: &Tab, command: ProcessCommand, run: Option<u32>) {
        let session = &tab.session;
        self.make_ready(session);
        let notifications = self.host.notifications.clone();
        let rang = rang::teller(notifications, self.shared.clone(), tab.name.clone());
        session.shared().on_bell(rang);
        let processes = self.host.processes.clone();
        let has_marks = run.is_none() && self.shared.settings().shell_integration;
        let terminals = run.map(|run| (self.host.terminals.clone(), run));
        let (shared, model) = (session.shared().clone(), session.model.clone());
        spawn("parsing", move || {
            let (command, token) = match has_marks {
                true => integration::with_marks(command),
                false => (command, None),
            };
            if let Some(token) = token {
                shared.expects(token);
            }
            block_on(async move {
                let started = processes.start(SHELL.into(), command).await;
                Session::run(shared, model, started, terminals).await;
            });
        });
        Self::hear(tab);
    }

    /// A new session knows the colors, the size of a cell and the settings.
    fn make_ready(&self, session: &Session) {
        if let Some(palette) = &self.palette {
            session.set_palette(palette.table());
        }
        let (width, height) = self.metrics.cell;
        session.set_cell(width as u16, height as u16);
        session.change(Change::Behave(Behavior::from(&self.shared.settings())));
    }

    /// The thread that wakes the view when the session of a tab has something.
    fn hear(tab: &Tab) {
        let (id, signal, hearer) = (tab.id, tab.session.shared().clone(), tab.hearer.clone());
        spawn("hearing", move || {
            while block_on(signal.signal.wait()) {
                hearer.tell(Event::Heard(id));
            }
        });
    }

    /// A new tab that shows a text from its beginning, without a program (R19): the links, the search and the selection are
    /// the ones of any output.
    fn show_a_text(&mut self, name: String, text: Vec<u8>) {
        let id = self.common.id();
        let session = Arc::new(Session::new(self.host.processes.clone(), self.size));
        self.make_ready(&session);
        let mut tab = Tab::new(id, session.clone(), name, self.size, &self.background);
        tab.ended = Some(Ended::NoProgram);
        spawn("parsing", move || {
            session.feed(&text);
            session.change(Change::End(true));
            let (shared, model) = (session.shared().clone(), session.model.clone());
            // The tab alone has its session from now on.
            drop(session);
            block_on(Session::stay(shared, model));
        });
        Self::hear(&tab);
        self.tabs.push(tab);
        self.changed = true;
        self.in_a_new_tab(id);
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
        let watched = tabs.map(|tab| (tab.always_runs(), tab.session.process()));
        *self
            .background
            .watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = watched.collect();
        self.background.look.open();
    }

    /// What runs in a tab that closing it would end: the program in the foreground, when it is not the shell waiting
    /// for a command, the run of another plugin or a connection to a server. Asked of the core once, at the close.
    fn running_program(&self, tab: &Tab) -> Option<String> {
        if tab.ended.is_some() || tab.waiting {
            return None;
        }
        let process = tab.session.process()?;
        if let Some(program) = tab.always_runs() {
            return Some(program);
        }
        let foreground = self.host.processes.foreground(process).ok()??;
        (!foreground.leader).then_some(foreground.program)
    }

    /// Clears the screen and the scrollback of the active tab, as Cmd+K does in the terminals of macOS; the line of the
    /// cursor stays as the first one (review C of stage 3, finding 3).
    fn clear(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.session.change(Change::Clear);
            tab.fresh = true;
            // What a person cleared does not come back, and it goes from the disk now.
            tab.came_back = false;
            tab.unkept = true;
            kept::keep_output(&*self.host.storage, tab.id, None);
            self.changed = true;
            self.unkept();
        }
    }

    /// The selection of the active tab to the clipboard; while the model is busy, after its part.
    fn copy(&mut self) {
        self.change_in_front(Change::Copy);
    }

    fn change_in_front(&mut self, change: Change) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.fresh = true;
        if let Some(text) = tab.session.change(change) {
            self.write_clipboard(text);
        }
    }

    /// Stops the output of the terminal in front, or lets it go on (R6). A program that ended writes nothing more.
    fn toggle_pause(&mut self) {
        if let Some(tab) = self.active_tab().filter(|tab| tab.ended.is_none()) {
            tab.session.pause(!tab.session.is_paused());
            self.changed = true;
        }
    }

    /// The commands about a command of the shell (U29).
    fn act_on_a_command(&mut self, command: &str) {
        let pointed = self.pointed_command.take();
        let which = pointed.map_or(Which::Near, Which::Number);
        self.change_in_front(match command {
            PREVIOUS_COMMAND => Change::Go { is_up: true },
            NEXT_COMMAND => Change::Go { is_up: false },
            SELECT_OUTPUT => Change::SelectOutput(which),
            COPY_OUTPUT => Change::CopyOutput(which),
            COPY_COMMAND => Change::CopyCommand(which),
            _ => fold(which),
        });
    }

    /// What is selected, or the output of the command at hand, goes to the agent of the person (LG-126).
    fn explain(&mut self) {
        let pointed = self.pointed_command.take();
        let which = pointed.map_or(Which::Near, Which::Number);
        let tab = self.tabs.get(self.active);
        if let Some(text) = tab.and_then(|tab| tab.session.change(Change::Explain(which))) {
            self.tell_the_agent(text);
        }
    }

    fn tell_the_agent(&self, text: String) {
        let arguments = vec![Argument::new(crate::TEXT, text)];
        // The item is there with the plugin of the agents only.
        let _ = self.host.commands.execute(EXPLAIN_OUTPUT.into(), arguments);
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
        let bytes = keys::paste(&text, tab.last.mode);
        let written = tab.session.write(bytes.clone());
        tab.session.change(Change::ScrollToBottom);
        tab.fresh = true;
        self.typed_in_the_shell(&bytes, false);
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
        // The first tabs come before what is asked for.
        if self.reading {
            return asked;
        }
        let requests = match self.home {
            Home::Runs => self.shared.take_requests_of_the_runs(),
            _ => self.shared.take_requests(),
        };
        for request in requests {
            asked |= matches!(
                request,
                Request::Run { .. }
                    | Request::Shown
                    | Request::ShellIn(_)
                    | Request::Session(_)
                    | Request::Text(_)
            );
            match request {
                Request::Run {
                    run,
                    title,
                    command,
                } => {
                    // By its name through the shell of the user, with its PATH (docs/decisions/0060); by its absolute
                    // path, as every program of a third-party plugin comes, as it is (docs/decisions/0090).
                    let command = self.command_by_the_shell(command, self.size.terminal());
                    match self.home {
                        Home::Runs => self.open_the_run(title, command, run),
                        _ => self.open(title, command, Some(run)),
                    }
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
                    } else if self
                        .active_tab()
                        .is_some_and(|tab| tab.waiting && !tab.is_to_a_server())
                    {
                        self.start_waiting(self.active);
                    }
                }
                Request::Stop(run) => {
                    self.stop_the_run(run);
                    for editor in self.common.editor_tabs() {
                        if let Ok(editor) = editor.try_borrow() {
                            editor.stop_the_run(run);
                        }
                    }
                }
                Request::Ring(run) => self.is_rung(run),
                Request::ShowRun(run) => self.go_to_the_run(run, None),
                Request::TypeIntoRun(run, text) => self.go_to_the_run(run, Some(text)),
                // Open in Terminal of the window Project (UI-23): the shell of a tab, in the directory; the root is the
                // empty one.
                Request::ShellIn(directory) => {
                    let name = self.shell_name();
                    let mut command = shell::command(&self.shared.settings(), self.size.terminal());
                    command.directory = (!directory.is_empty()).then_some(directory);
                    self.open(name, command, None);
                }
                Request::Session(runs) => self.new_session(runs),
                Request::Text(text) => {
                    let name = texts::text("tab.stack_trace");
                    self.show_a_text(name, frames::from_a_text(&text));
                }
            }
        }
        asked
    }

    /// The tab of a run gets the mark of a bell, here or among the editors (L38).
    fn is_rung(&mut self, run: u32) {
        let is_wanted = self.shared.settings().bell;
        let marks = |tabs: &mut [Tab]| {
            let of_the_run = tabs.iter_mut().find(|tab| tab.run == Some(run));
            of_the_run.is_some_and(|tab| {
                tab.rang |= is_wanted;
                true
            })
        };
        if marks(&mut self.tabs) {
            self.changed = true;
            return;
        }
        for editor in self.common.editor_tabs() {
            if let Ok(mut editor) = editor.try_borrow_mut()
                && marks(&mut editor.tabs)
            {
                editor.changed = true;
                return;
            }
        }
    }

    /// The tab of a run comes to the front with its window, here or among the editors, and its program gets the text (L10,
    /// R20).
    fn go_to_the_run(&mut self, run: u32, text: Option<String>) {
        if self.take_to_the_run(run, text.as_deref()) {
            let _ = (self.host.tool_windows).show(self.window_id().into(), true);
            return;
        }
        for editor in self.common.editor_tabs() {
            let Ok(mut editor) = editor.try_borrow_mut() else {
                continue;
            };
            if editor.take_to_the_run(run, text.as_deref()) {
                if let Home::Editor(key) = editor.home.clone() {
                    let _ = (self.host.native_views).open(EDITOR_TAB.into(), key, true);
                }
                return;
            }
        }
    }

    /// `false`: the run is not in this view, or it is over and cannot take the text.
    fn take_to_the_run(&mut self, run: u32, text: Option<&str>) -> bool {
        let of_the_run =
            |tab: &&Tab| tab.run == Some(run) && (text.is_none() || tab.ended.is_none());
        let Some(id) = self.tabs.iter().find(of_the_run).map(|tab| tab.id) else {
            return false;
        };
        self.bring(id);
        if let Some(text) = text {
            self.pasted(text.to_owned());
        }
        true
    }

    /// A run of the window Run: in the tab that the last run of the name has, when that is over and nobody pinned it; else in
    /// a new one (R5, RN-29).
    fn open_the_run(&mut self, title: String, command: ProcessCommand, run: u32) {
        let is_free = |tab: &Tab| {
            let mut groups = self.groups.iter();
            let group = groups.find(|group| group.place.panes().contains(&tab.id));
            let is_pinned = group.is_some_and(|group| group.is_pinned);
            tab.name == title && tab.ended.is_some() && !is_pinned
        };
        let Some(index) = self.tabs.iter().position(is_free) else {
            let id = self.start(title, command, Some(run));
            if let Some(tab) = self.tabs.last_mut() {
                tab.is_of_the_runs = true;
            }
            return self.in_a_new_tab(id);
        };
        let (id, size) = (self.tabs[index].id, self.tabs[index].size);
        let session = Arc::new(Session::new(self.host.processes.clone(), size));
        let mut tab = Tab::new(id, session, title, size, &self.background);
        tab.run = Some(run);
        tab.is_of_the_runs = true;
        tab.screen = self.tabs[index].screen;
        self.start_session(&tab, command, Some(run));
        let before = std::mem::replace(&mut self.tabs[index], tab);
        close(&self.host, before);
        self.find_again();
        self.cursor_on = true;
        self.bring(id);
        self.look_again();
        self.changed = true;
    }

    /// The run of the tab in front is started again by whoever knows what it is: the runs of the core.
    fn rerun(&mut self) -> Result<(), ApiError> {
        let Some(run) = self.active_tab().and_then(|tab| tab.run) else {
            return Ok(());
        };
        let which = vec![Argument::new(OF_THE_TERMINAL, run.to_string())];
        self.host.commands.execute(RERUN_OF_THE_CORE.into(), which)
    }

    /// The program of the tab in front gets Ctrl+C, as from the keyboard; the second time it is ended (RN-29).
    fn stop_the_program(&mut self) {
        let index = self.active;
        let Some(tab) = self.tabs.get_mut(index).filter(|tab| tab.ended.is_none()) else {
            return;
        };
        match std::mem::replace(&mut tab.is_asked_to_stop, true) {
            false => self.write_to_the_program(Some(vec![3])),
            true => tab.session.stop(),
        }
    }

    /// The tab in front is pinned, or not any more (RN-28).
    fn pin(&mut self) {
        if let Some(front) = self.front() {
            let group = &mut self.groups[front];
            group.is_pinned = !group.is_pinned;
            self.changed = true;
        }
    }

    /// Closes every tab but the one in front and the pinned ones.
    fn close_others(&mut self) {
        let front = self.front();
        let others = self.groups.iter().enumerate();
        let others = others.filter(|(at, group)| Some(*at) != front && !group.is_pinned);
        let others: Vec<usize> = others.flat_map(|(_, group)| group.place.panes()).collect();
        if !others.is_empty() {
            self.close_panes(others);
        }
    }

    fn stop_the_run(&self, run: u32) {
        if let Some(tab) = self.tabs.iter().find(|tab| tab.run == Some(run)) {
            tab.session.stop();
        }
    }

    /// The view reads the font and the contrast again, the models their scrollback and cursor; the rest is read when it
    /// is needed.
    fn follow_the_settings(&mut self) {
        let changes = self.shared.changes_of_the_settings();
        if std::mem::replace(&mut self.settings_seen, changes) == changes {
            return;
        }
        let behavior = Behavior::from(&self.shared.settings());
        for tab in &self.tabs {
            tab.session.behave(behavior);
        }
        self.relayout();
        self.changed = true;
        self.unkept();
    }

    /// The start of a frame: what the threads told the view, and the new copy of the screen of the active tab — never
    /// waiting for the model. Returns whether the view has to be built again.
    fn poll(&mut self) -> bool {
        self.follow_the_settings();
        self.go_on_with_the_move();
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
                Event::Kept(kept) => self.first_tabs(kept),
                Event::Keep => self.keep(false),
            }
        }
        // The person sees what the bell was about.
        if self.focused
            && let Some(id) = self.active_tab().map(|tab| tab.id)
        {
            self.seen(id);
        }
        self.start_the_shown();
        self.follow_the_tab();
        self.follow_the_shell();
        let shown = self.shown();
        for tab in &mut self.tabs {
            if !tab.fresh || !shown.contains(&tab.id) {
                continue;
            }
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
        self.close_the_empty_tab();
        std::mem::take(&mut self.changed)
    }

    /// A person looks at the tab of this terminal: its bells have done their work.
    fn seen(&mut self, id: usize) {
        let mut groups = self.groups.iter().map(|group| group.place.panes());
        let seen = groups.find(|panes| panes.contains(&id));
        for id in seen.unwrap_or_default() {
            if let Some(index) = self.index_of(id) {
                self.changed |= std::mem::take(&mut self.tabs[index].rang);
            }
        }
    }

    /// The shell of a tab ended by itself and the settings have its tab closed. The last tab hides the window as when a
    /// person closes it, which only the window with the focus can do: another one keeps the tab.
    fn close_the_ended(&mut self, index: usize) {
        let may_go = self.tabs.len() > 1 || self.focused || self.is_in_the_editors();
        if self.tabs[index].run.is_none() && may_go {
            self.close_panes(vec![self.tabs[index].id]);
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
        // The answer to what the view asked for: nothing new, and nothing more to keep.
        let is_answer = |told: &Told| matches!(told, Told::Output(_));
        if told.is_empty() || !told.iter().all(is_answer) {
            self.tabs[index].unkept = true;
            self.unkept();
        }
        // A tab behind the one in front draws nothing: only what it told shows (its title, its end).
        if !told.iter().all(is_answer) {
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
                Told::Explained(text) => self.tell_the_agent(text),
                Told::Bell => self.tabs[index].rang |= settings.bell,
                Told::Frame(link) => self.open_link(link),
                Told::Completions(found) => self.completed(id, found),
                Told::Output(output) => self.keep_output(id, output),
                Told::Failed(reason) => {
                    if self.start_elsewhere(index) {
                        return;
                    }
                    self.tabs[index].ended = Some(Ended::Failed(reason));
                }
                Told::Broken(reason) => self.tabs[index].ended = Some(Ended::Broken(reason)),
                Told::Ended(code) => {
                    let tab = &mut self.tabs[index];
                    if tab.ended.is_none() {
                        tab.ended = Some(Ended::Code(code));
                        closes = settings.close_on_exit && !tab.has_failed_to_connect(code);
                    }
                }
            }
        }
        if closes {
            self.close_the_ended(index);
        }
    }

    /// The size follows the panel: the model and the pseudoterminal of a terminal get it. The tabs with one terminal have
    /// the same room, so the ones that are not in front get it too.
    fn lay_out(&mut self, id: usize, width: f32, height: f32) {
        let alone = self.groups.iter().filter_map(|group| match group.place {
            Place::Pane(pane) => Some(pane),
            Place::Split(_) => None,
        });
        let mut panes: Vec<usize> = alone.collect();
        match panes.contains(&id) {
            true => self.size = self.grid_of(width, height),
            false => panes = vec![id],
        }
        for tab in &mut self.tabs {
            if panes.contains(&tab.id) {
                tab.screen = Some((width, height));
            }
        }
        self.relayout();
    }

    /// Whether the lines of the programs are not wrapped (R6): only in the window Run, where the width of the window is
    /// nothing that a program lays its page out by.
    fn is_wide(&self) -> bool {
        self.home == Home::Runs && !self.shared.settings().run_soft_wrap
    }

    /// The grid of a room. Without the wraps it has [`WIDE`] columns for the program and for the screen alike: both count
    /// the same lines, so what a program draws over itself stays right.
    fn grid_of(&self, width: f32, height: f32) -> GridSize {
        let size = self.metrics.grid(width, height);
        match self.is_wide() {
            true => GridSize {
                columns: size.columns.max(WIDE),
                ..size
            },
            false => size,
        }
    }

    /// The grid of every screen as it was laid out last: the panel has another size, the font was measured or changed.
    fn relayout(&mut self) {
        let (cell_width, cell_height) = self.metrics.cell;
        let rooms = self.tabs.iter().map(|tab| tab.screen);
        let sizes = rooms.map(|room| room.map(|(width, height)| self.grid_of(width, height)));
        let sizes: Vec<Option<GridSize>> = sizes.collect();
        for (tab, size) in self.tabs.iter_mut().zip(sizes) {
            tab.session.set_cell(cell_width as u16, cell_height as u16);
            let Some(size) = size else {
                continue;
            };
            if size == tab.size {
                continue;
            }
            tab.size = size;
            // The reflow of the scrollback is the task's, off the frame (finding 11 of the review B).
            tab.session.resize(size);
            tab.fresh = true;
            if let Some(process) = tab.session.process()
                && tab.ended.is_none()
            {
                let _ = self.host.processes.resize(process, size.terminal());
            }
            self.changed = true;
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
        self.pointed_command = None;
        // Such a key is no answer to the question of a close: Cmd+W once more would ask again.
        if self.is_kept(event) || keys::has_cmd(event) || matches!(event.key, Key::Modifier { .. })
        {
            return false;
        }
        let plain = event.mods == Mods::NONE;
        if let Some(confirming) = self.confirming.clone() {
            if plain && event.key == Key::Enter {
                self.close_panes(confirming);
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
        if self.key_of_the_completions(event) {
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
        // Whoever types wants to see what comes of it.
        if tab.session.is_paused() {
            tab.session.pause(false);
        }
        tab.session.change(Change::ScrollToBottom);
        tab.session.change(Change::ClearSelection);
        // A program that does not read loses what is typed over 16 MiB; nobody types that much.
        let _ = tab.session.write(bytes.clone());
        tab.hovered = None;
        tab.target = None;
        tab.pointed = None;
        tab.fresh = true;
        self.cursor_on = true;
        let is_text = matches!(event.key, Key::Text(_)) && !m.ctrl && !m.alt;
        self.typed_in_the_shell(&bytes, is_text);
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
                    self.typed_in_the_shell(text.as_bytes(), true);
                }
            }
            _ => return false,
        }
        self.changed = true;
        true
    }

    /// The cell under a point of a screen: the point of the model, the side of the cell, the column and the line.
    fn cell_at(
        &self,
        tab: &Tab,
        x: f32,
        y: f32,
    ) -> (alacritty_terminal::index::Point, Side, usize, usize) {
        let (width, height) = self.metrics.cell;
        // The room at the left belongs to the first column: a selection can start in it.
        let (x, y) = ((x - LEFT).max(0.), y.max(0.));
        let column = ((x / width) as usize).min(tab.size.columns.saturating_sub(1));
        let line = ((y / height) as usize).min(tab.size.lines.saturating_sub(1));
        let fraction = x / width - column as f32;
        let side = if fraction < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let point = point_at(tab.last.display_offset, line, column);
        (point, side, column, line)
    }

    /// The mode of the mouse of the program, unless Shift asks for the selection of the terminal.
    fn mouse_mode(&self, tab: &Tab, shift: bool) -> Option<TermMode> {
        let mode = tab.last.mode;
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
    /// its moves with it and its release (docs/decisions/0171). The press gives the terminal the keys.
    fn drag(&mut self, id: usize, drag: &Drag, tx: &mut Tx) {
        if drag.phase == Phase::Down {
            self.bring(id);
        }
        let Some(tab) = self.index_of(id).map(|index| &self.tabs[index]) else {
            return;
        };
        let mods = tx.mods();
        let primary = tx.button() == PointerButton::Primary;
        let button = match tx.button() {
            PointerButton::Primary => keys::MouseButton::Left,
            PointerButton::Middle => keys::MouseButton::Middle,
            _ => keys::MouseButton::Right,
        };
        let (point, side, column, line) = self.cell_at(tab, drag.x, drag.y);
        let mouse = self.mouse_mode(tab, mods.shift);
        match drag.phase {
            Phase::Down => {
                self.pointed_command = tab.session.command_at(line);
                self.completion = None;
                if !primary {
                    // Rune gives the focus with the primary button only.
                    tx.focus(self.key_in(SCREEN, self.active_slot()), false);
                }
                if primary && self.active_tab().is_some_and(|tab| tab.waiting) {
                    self.start_waiting(self.active);
                    return;
                }
                if let Some(mode) = mouse {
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
                if button == keys::MouseButton::Right {
                    let [x, y] = drag.window;
                    self.open_menu((x, y), false);
                }
                if !primary {
                    return;
                }
                if mods.cmd || mods.logo {
                    self.open_link_at(line, column);
                    return;
                }
                let tab = self.active_tab();
                if let Some(folded) = tab.and_then(|tab| tab.session.folded_at(line, column)) {
                    self.change_in_front(fold(Which::Number(folded)));
                    self.changed = true;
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

    /// The pointer over a screen without a button: with Cmd the link under it is underlined.
    fn pointer_moved(&mut self, id: usize, event: &PointerEvent, tx: &mut Tx) {
        if event.pressing {
            return;
        }
        let Some(index) = self.index_of(id) else {
            return;
        };
        let mods = tx.mods();
        let (_, _, column, line) = self.cell_at(&self.tabs[index], event.x, event.y);
        let link = match mods.cmd || mods.logo {
            true => self.tabs[index].session.link_at(line, column),
            false => None,
        };
        self.hover(index, link);
    }

    /// The wheel: to the program that asked for the mouse, as arrows on the second screen (less, vim without the
    /// mouse), else through the scrollback. A terminal without the keys scrolls too, and does not get them.
    fn wheel(&mut self, id: usize, event: &WheelEvent) -> bool {
        let Some(index) = self.index_of(id) else {
            return false;
        };
        // To the side the viewport goes itself.
        if self.is_wide() && event.dx.abs() > event.dy.abs() {
            return false;
        }
        self.close_completions();
        let height = self.metrics.cell.1;
        self.wheel += event.dy / height;
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        let lines = lines as i32;
        let (_, _, column, line) = self.cell_at(&self.tabs[index], event.x, event.y);
        let mouse = self.mouse_mode(&self.tabs[index], event.mods.shift);
        let tab = &mut self.tabs[index];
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

    /// The bar of a scrollback moved. By the hand of a person: the screen goes there with it.
    fn bar_moved(&mut self, id: Option<usize>, slot: usize, at: ScrollPos) {
        let height = self.metrics.cell.1;
        let mut tabs = self.tabs.iter_mut();
        let Some(tab) = tabs.find(|tab| Some(tab.id) == id) else {
            return;
        };
        let Some(slot) = self.slots.get_mut(slot) else {
            return;
        };
        let Some(line) = slot.history.moved(at, height, &tab.last) else {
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

    /// Where the bars have to go to show what the screens show, by the slots. While a new copy of a screen is on its way,
    /// the last one says nothing of it.
    fn bars_behind(&mut self) -> Vec<(usize, [f32; 2])> {
        let height = self.metrics.cell.1;
        let shown = self.shown();
        let slots = self.slots.iter_mut().enumerate().zip(shown);
        let behind = slots.filter_map(|((number, slot), id)| {
            let tab = self.tabs.iter().find(|tab| tab.id == id && !tab.fresh)?;
            let y = slot.history.behind(height, &tab.last)?;
            Some((number, [slot.history.sideways(), y]))
        });
        behind.collect()
    }

    /// The slot whose screen has to get the focus: the keys went to another terminal of the window than the one that has
    /// the focus, or this one is drawn in another place now.
    fn focus_behind(&mut self) -> Option<usize> {
        let slot = self.active_slot();
        // The window without a terminal hides, and the focus goes elsewhere.
        let asks = std::mem::take(&mut self.asks_focus) && !self.tabs.is_empty();
        let is_behind = asks || (self.focused && self.focused_slot != slot);
        is_behind.then(|| {
            self.focused_slot = slot;
            slot
        })
    }

    /// The focus came to a screen or left it: the terminal has the keys, the cursor blinks only with the focus, and the
    /// input method is the screen's. The slot says which terminal it is: the one that was drawn there may have gone since.
    fn focus(&mut self, slot: usize, focused: bool) {
        match focused {
            true => {
                self.focused_slot = slot;
                if let Some(&id) = self.shown().get(slot) {
                    self.bring(id);
                }
            }
            // It went on to another screen of the window already.
            false if self.focused_slot != slot => return,
            false => {}
        }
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
    fn hover(&mut self, index: usize, link: Option<Link>) {
        let id = self.tabs[index].id;
        self.tabs[index].pointed = link.clone();
        let shown = match link {
            None => None,
            Some(Link {
                cells,
                target: Target::Url(url),
                ..
            }) => {
                let is_opened =
                    links::is_opened_by_the_system(&url) || links::is_an_inspector(&url);
                is_opened.then_some((cells, url))
            }
            Some(Link {
                cells,
                target,
                directories,
            }) => match &self.checked {
                Some((checked, from, file)) if *checked == target && *from == directories => {
                    file.as_ref().map(|file| (cells, place_text(file, &target)))
                }
                _ => {
                    self.check(target, directories, Some((id, cells)));
                    None
                }
            },
        };
        let (cells, target) = shown.unzip();
        let tab = &mut self.tabs[index];
        if tab.hovered != cells || tab.target != target {
            tab.hovered = cells;
            tab.target = target;
            self.changed = true;
        }
    }

    /// Asks the core in the background which file a path names, one of the project or out of it, with a limit (AR-4); then
    /// underlines it, if the pointer is still there, or opens it.
    fn check(&mut self, target: Target, directories: Vec<PathBuf>, underline: Option<Underline>) {
        let Target::File { path, .. } = target.clone() else {
            return;
        };
        let Some(root) = self.root.clone() else {
            return;
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = links::candidates(&path, &directories, &root, home.as_deref());
        let (project, background) = (self.host.project.clone(), self.background.clone());
        let documents = self.host.documents.clone();
        spawn("link", move || {
            let finding = move || {
                block_on(async move {
                    for name in candidates {
                        // Out of the project only the documents of the core say whether a file is there.
                        if name.starts_with('/') {
                            let is_there = match documents.read(name.clone()).await {
                                Ok(_) => true,
                                Err(error) => error.code == TOO_BIG,
                            };
                            if is_there {
                                return Some(name);
                            }
                            continue;
                        }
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
        underline: Option<Underline>,
    ) {
        self.checked = Some((target.clone(), directories, found.clone()));
        let Some(file) = found else {
            return;
        };
        match underline {
            Some((id, cells)) => {
                let shown = place_text(&file, &target);
                if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) {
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
        if let Some(link) = link {
            self.open_link(link);
        }
    }

    fn open_link(&mut self, link: Link) {
        match link.target {
            Target::Url(url) if links::is_an_inspector(&url) => {
                // The debugger of the core: what keeps it from the program it says itself.
                let arguments = vec![Argument::new("text", url)];
                let commands = &self.host.commands;
                let _ = commands.execute("debugger.attach-to".into(), arguments);
            }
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
            Ended::NoProgram => Message::new("tab.only_a_text"),
        };
        texts::message(&message)
    }

    /// The line under the screen: the question of a close or another notice, the address of the link under the
    /// pointer, a tab that waits for the user, the end of the program.
    fn status_line(&self) -> Option<String> {
        if self.failed {
            return Some(self.failed_text());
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
            return Some(tab.waiting_text());
        }
        if tab.session.is_paused() && tab.ended.is_none() {
            return Some(texts::text("window.paused"));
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
        let bar = self.find_bar(query, look, state);
        let front = self.tab_in_front(look, &palette, bar, state);
        let mut window = col()
            .key(self.key_of(VIEW_KEY))
            .test_id(webcyclone_view_api::PRIVATE)
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(background);
        window = match self.is_in_the_editors() {
            // The window of the project says it of the tool window; the editors have the tab in their own bar.
            true => window.key_context(KEYS),
            false => window
                .child(self.tab_strip(look, state))
                .child(el().h(1.).w_full().fill(look.border())),
        };
        window = window.child(front);
        if let Some(status) = self.status_line() {
            window = window.child(
                text(status.clone())
                    .key(self.key_of(STATUS_ID))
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
        let front = self.front();
        let tabs = self.groups.iter().enumerate().map(|(at, group)| {
            let is_active = Some(at) == front;
            let (id, last, panes) = (group.id, group.last, group.place.panes());
            let of_the_tab = || self.tabs.iter().filter(|tab| panes.contains(&tab.id));
            let has_rung = of_the_tab().any(|tab| tab.rang);
            let has_ended = of_the_tab().all(|tab| tab.ended.is_some());
            let title = self.title_of(group);
            let pin = group.is_pinned.then(|| {
                let window = self.window.as_ref()?;
                let pin = window.glyph(Glyph::Pin, 12., look.dark, Some(look.muted()));
                Some(pin.a11y_hidden())
            });
            let label = match has_rung {
                true => texts::message(&Message::new("tab.rang").with("title", title.clone())),
                false => title.clone(),
            };
            let bell = has_rung.then(|| {
                el().key(bell_key(id))
                    .size(6., 6.)
                    .radius(3.)
                    .fill(look.accent())
                    .a11y_hidden()
            });
            let close_state = state.clone();
            let close = el()
                .key(close_key(id))
                .role("button")
                .label(texts::text("window.close_tab"))
                .size(16., 16.)
                .center()
                .radius(4.)
                .hover_fill(look.hover())
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    guarded(&close_state, (), |terminal| {
                        // The tab in front stays there: only a question brings the tab it is about.
                        terminal.close_panes(panes.clone());
                    });
                }))
                .child(text("×").font(style).color(look.muted()).a11y_hidden());
            let (select_state, menu_state) = (state.clone(), state.clone());
            let mut tab_element = row()
                .key(tab_key(id))
                .role("tab")
                .label(label)
                .says_selected(is_active)
                .h_full()
                .pl(10.)
                .pr(4.)
                .gap(6.)
                .items_center()
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    guarded(&select_state, (), |terminal| terminal.bring(last));
                }))
                .on_secondary_press_local_handler(PointerHandler::any(
                    move |press, _tx: &mut Tx| {
                        let at = press.window();
                        guarded(&menu_state, (), |terminal| {
                            terminal.bring(last);
                            terminal.open_menu((at.x, at.y), true);
                        });
                    },
                ))
                .children(pin.flatten())
                .children(bell)
                .child(
                    text(title)
                        .font(style)
                        .color(match has_ended {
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
        let button = |key: &str, label: &str, width, face, press: fn(&mut Terminal)| {
            let state = state.clone();
            el().key(key)
                .role("button")
                .label(texts::text(label))
                .size(width, 22.)
                .center()
                .radius(4.)
                .hover_fill(look.hover())
                .on_press(TxHandler::any(move |_tx: &mut Tx| {
                    guarded(&state, (), press);
                }))
                .child(face)
        };
        let face = text("+").font(style).color(look.muted()).a11y_hidden();
        let new_tab = button(
            NEW_TAB_BUTTON,
            "window.new_tab",
            22.,
            face,
            Terminal::new_tab,
        );
        let sessions = self.window.as_ref().map(|window| {
            let tint = Some(look.muted());
            let arrow = window.glyph(Glyph::Expanded, 12., look.dark, tint);
            let arrow = arrow.a11y_hidden();
            button(
                SESSIONS_BUTTON,
                "commands.new_session",
                16.,
                arrow,
                Terminal::choose_a_session,
            )
        });
        if self.home == Home::Runs {
            let of_the_program = self.buttons_of_the_program(look, state);
            return row()
                .key(self.key_of(TABS))
                .keeps_text_selection()
                .role("tablist")
                .label(texts::text("window.tabs"))
                .h(TAB_BAR)
                .w_full()
                .items_center()
                .children(of_the_program)
                .children(tabs);
        }
        let strip = row()
            .key(TABS)
            // A press on a tab or on a button leaves the keys with the screen.
            .keeps_text_selection()
            .role("tablist")
            .label(texts::text("window.tabs"))
            .h(TAB_BAR)
            .w_full()
            .items_center()
            .children(tabs)
            .child(row().px(4.).child(new_tab).children(sessions));
        self.with_files(TABS, strip, look)
    }

    /// Rerun and Stop, before the tabs of the window Run (RN-29).
    fn buttons_of_the_program(&self, look: &Look, state: &Rc<RefCell<Terminal>>) -> Vec<El> {
        let Some(window) = &self.window else {
            return Vec::new();
        };
        let tab = self.active_tab();
        let runs = tab.is_some_and(|tab| tab.ended.is_none());
        let button =
            |key: &str, label: &str, glyph, is_available, press: fn(&mut Terminal)| {
                let state = state.clone();
                let face = window.glyph(glyph, 16., look.dark, None).a11y_hidden();
                let button = el()
                    .key(key)
                    .role("button")
                    .label(texts::text(label))
                    .help(texts::text(label))
                    .size(24., 22.)
                    .center()
                    .radius(4.)
                    .child(face);
                match is_available {
                    true => button.hover_fill(look.hover()).on_press(TxHandler::any(
                        move |_tx: &mut Tx| {
                            guarded(&state, (), press);
                        },
                    )),
                    false => button.opacity(0.4).disabled(true),
                }
            };
        let has_run = tab.is_some_and(|tab| tab.run.is_some());
        vec![
            button(
                RERUN_BUTTON,
                "commands.rerun",
                Glyph::Rerun,
                has_run,
                |it| {
                    // The command says what keeps the run from starting.
                    let _ = it.rerun();
                },
            ),
            button(
                STOP_BUTTON,
                "commands.stop_program",
                Glyph::Stop,
                runs,
                Terminal::stop_the_program,
            ),
        ]
    }

    /// The screen in the scrollback of its tab: what scrolls is as high as all the lines, and the screen stays at the top
    /// of what is in sight, so that the bar of the window beside it says where the screen is.
    fn scrollback(
        &mut self,
        index: Option<usize>,
        slot: usize,
        look: &Look,
        palette: &Palette,
        state: &Rc<RefCell<Terminal>>,
    ) -> El {
        let line_height = self.metrics.cell.1;
        let tab = index.map(|index| &self.tabs[index]);
        let id = tab.map(|tab| tab.id);
        let height = match tab.and_then(|tab| tab.screen) {
            Some((_, height)) => height,
            None => tab.map_or(self.size, |tab| tab.size).lines as f32 * line_height,
        };
        let above = tab.map_or(0., |tab| tab.last.history as f32 * line_height);
        let columns = tab.map_or(self.size, |tab| tab.size).columns;
        let wide = self
            .is_wide()
            .then_some(LEFT + columns as f32 * self.metrics.cell.0);
        let screen = self.screen(index, slot, look, palette, state);
        let screen = screen.h(height).sticky_top(0.);
        let lines = col()
            .key(self.key_in("terminal-lines", slot))
            .h(above + height)
            .child(screen);
        let lines = match wide {
            Some(width) => lines.w(width).shrink_by(0.),
            None => lines.w_full(),
        };
        let bar_state = state.clone();
        let viewport = col()
            .key(self.key_in(HISTORY, slot))
            .w_full()
            .h_full()
            .min_h(0.);
        let viewport = match wide {
            Some(_) => viewport.scroll_xy(),
            None => viewport.scroll(ScrollSpec::default()),
        };
        let viewport = viewport
            .on_scroll_offset_handler(move |_, at, tx| {
                // The view is built again when the window polls, and not for a bar that only moved.
                tx.live_only();
                guarded(&bar_state, (), |terminal| terminal.bar_moved(id, slot, at));
            })
            .child(lines);
        let viewport = match &self.window {
            Some(window) => window.scroll_bar(viewport, wide.is_some(), look),
            None => viewport,
        };
        // The room of a terminal is said once it is shown and when it changes: another terminal in the same place, which
        // would change nothing of the place itself, is told too.
        let layout_state = state.clone();
        let room = id.map(|id| {
            el().key(format!("terminal-room-{id}"))
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .a11y_hidden()
                .on_layout_any(move |[_, _, width, height], _tx| {
                    guarded(&layout_state, (), |terminal| {
                        terminal.lay_out(id, (width - LEFT).max(0.), height);
                    });
                })
        });
        let place = col()
            .key(self.key_in("terminal-place", slot))
            .grow(1.)
            .min_h(0.)
            .w_full()
            .children(room)
            .child(viewport);
        match id {
            Some(id) => self.with_files(&dropped::place_of(id), place, look),
            None => place,
        }
    }

    /// The screen of a terminal: Rune's grid of its rows, the cursor and the link under the pointer over it, the caret of
    /// the input method, and the handlers of the keys, the mouse and the size.
    fn screen(
        &mut self,
        index: Option<usize>,
        slot: usize,
        look: &Look,
        palette: &Palette,
        state: &Rc<RefCell<Terminal>>,
    ) -> El {
        let (cell_width, cell_height) = self.metrics.cell;
        let style = self.font.style(&self.metrics);
        let tab = index.map(|index| &self.tabs[index]);
        let id = tab.map(|tab| tab.id);
        let size = tab.map_or(self.size, |tab| tab.size);
        let snapshot = match tab {
            Some(tab) => tab.last.clone(),
            None => grid::empty(self.size),
        };
        // One terminal of the tab has the keys, the cursor that blinks and the input method.
        let focused = self.focused && index == Some(self.active);
        let marked = self.marked.as_ref().filter(|_| focused);
        let option_as_meta = self.shared.settings().is_option_meta();
        let (cursor_line, cursor_column) = snapshot.cursor;
        let cursor_line = usize::try_from(cursor_line).ok();
        let shows_cursor = snapshot.cursor_shape != CursorShape::Hidden
            && (self.cursor_on || !focused)
            && marked.is_none()
            && cursor_line.is_some_and(|line| line < snapshot.rows.len());
        let shape = match focused {
            true => snapshot.cursor_shape,
            false => CursorShape::HollowBlock,
        };
        let block = match (shows_cursor, shape) {
            (true, CursorShape::Block) => cursor_line.map(|line| (line, cursor_column)),
            _ => None,
        };
        let grid_key = self.key_in(GRID, slot);
        let rows = &mut self.slots[slot].rows;
        let rows = rows.of(&snapshot, palette, style, block);
        let columns = u16::try_from(size.columns).unwrap_or(u16::MAX);
        let mut screen_grid = rune::grid(columns, cell_width, cell_height, rows)
            .key(grid_key)
            .ml(LEFT);
        if let Some(line) = cursor_line
            && snapshot.cursor_shape != CursorShape::Hidden
        {
            screen_grid = screen_grid.grid_caret(
                u16::try_from(cursor_column).unwrap_or(u16::MAX),
                u16::try_from(line).unwrap_or(u16::MAX),
            );
        }
        let label = tab
            .map(|tab| texts::message(&Message::new("window.screen").with("title", tab.title())));
        let mut screen = el()
            .key(self.key_in(SCREEN, slot))
            .w_full()
            .focusable(true)
            .no_focus_ring()
            .child(screen_grid);
        if let Some(label) = label {
            screen = screen.label(label);
        }
        // The font is measured by its own text, laid out and never seen.
        let measure_state = state.clone();
        let measured = (slot == 0).then(|| {
            text(MEASURE_TEXT)
                .key(self.key_of(MEASURE))
                .font(self.font.measuring())
                .absolute(0., 0.)
                .opacity(0.)
                .a11y_hidden()
                .on_layout_any(move |[_, _, width, _], _tx| {
                    guarded(&measure_state, (), |terminal| terminal.measured(width));
                })
        });
        screen = screen.children(measured);
        let cell_rect = |line: usize, column: usize| {
            (LEFT + column as f32 * cell_width, line as f32 * cell_height)
        };
        // A line between two commands of the shell (U29).
        let width = tab.and_then(|tab| tab.screen).map(|(width, _)| width);
        let width = width.filter(|_| !self.is_wide());
        let width = width.unwrap_or(size.columns as f32 * cell_width) + LEFT;
        for &line in &snapshot.borders {
            screen = screen.child(
                el().key(self.key_in(&border_key(line), slot))
                    .absolute(0., line as f32 * cell_height)
                    .size(width, 1.)
                    .fill(color(palette.foreground).alpha(0.18))
                    .a11y_hidden(),
            );
        }
        if let Some(line) = cursor_line
            && let Some((column, list)) = self.completions_at(id, cursor_column, look, style, state)
        {
            let (x, y) = cell_rect(line, column);
            let place = el().absolute(x, y).size(cell_width, cell_height);
            screen = screen
                .child(place.key(self.key_of(completion::PLACE)).a11y_hidden())
                .portal(OVERLAYS, list);
        }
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
                let key = self.key_in("terminal-cursor", slot);
                screen = screen.child(overlay.key(key).a11y_hidden());
            }
        }
        if let Some(cells) = tab.and_then(|tab| tab.hovered.as_ref()) {
            let link_color = color(palette.ansi[12]);
            for (n, &(line, start, end)) in cells.iter().enumerate() {
                let (x, y) = cell_rect(line, start);
                screen = screen.child(
                    el().key(self.key_in(&link_key(n), slot))
                        .absolute(x, y + cell_height - 2.)
                        .size(cell_width * (end - start) as f32, 1.)
                        .fill(link_color)
                        .a11y_hidden(),
                );
            }
        }
        // The caret of the input method: while the screen has the focus, the window turns the input method on at the
        // cursor and gives the view what it composes (`NativeView::ime`).
        let accepts = tab.is_some_and(|tab| tab.ended.is_none() && !tab.waiting);
        if focused
            && accepts
            && let Some(line) = cursor_line
        {
            let (x, y) = cell_rect(line, cursor_column);
            screen = screen.child(
                el().key(self.key_of(IME_CARET))
                    .absolute(x, y)
                    .size(cell_width, cell_height)
                    .ime_cursor()
                    .ime_purpose(ImePurpose::Terminal)
                    .ime_option_as_alt(option_as_meta)
                    .a11y_hidden(),
            );
        }
        if let (Some(marked), Some(line)) = (marked, cursor_line) {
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
                guarded(&drag_state, (), |terminal| {
                    if let Some(id) = id {
                        terminal.drag(id, drag, tx);
                    }
                })
            })
            .on_pointer_move_any(move |event, tx| {
                guarded(&move_state, (), |terminal| {
                    if let Some(id) = id {
                        terminal.pointer_moved(id, &event, tx);
                    }
                });
            })
            .on_wheel_any(move |event, _tx| {
                guarded(&wheel_state, false, |terminal| {
                    id.is_some_and(|id| terminal.wheel(id, &event))
                })
            })
            .on_focus_change_any(move |focused, _tx| {
                guarded(&focus_state, (), |terminal| {
                    terminal.focus(slot, focused);
                });
            })
    }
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

fn fold(which: Which) -> Change {
    let title = texts::text("window.folded_lines");
    Change::Fold { which, title }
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
