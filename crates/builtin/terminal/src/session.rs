//! One tab of the terminal without GPUI: the model of the screen (`alacritty_terminal`), the task that parses
//! what the program writes, and what the view asks of the model.
//!
//! The frame never waits for the model (AR-4, report of the probe of the terminal, item 3): the view takes the
//! model with `try_lock`; when the task that parses has it, the view draws the last copy of the screen and
//! asks for a new one, which the task makes between two parts of the output. What the view changes in the
//! model — the scrolling, the selection, the size — is done at once when the model is free, else by the task
//! after its part ([`Session::change`]), or at once when it waits for the output ([`Session::resize`]).
//!
//! What the program writes may not make the tab keep or draw without a limit ([`crate::limits`]), and a panic
//! of the model breaks the tab, not the application (REL-1; docs/decisions/0063).

use std::{
    any::Any,
    collections::VecDeque,
    future::poll_fn,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::Poll,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{
        Config, Term, TermMode,
        cell::{Flags, Hyperlink},
        color::Colors,
        viewport_to_point,
    },
    vte::ansi::{self, CursorShape, CursorStyle, Rgb, StdSyncHandler},
};
use webcyclone_plugin_api::{
    errors::ApiError,
    processes::{ProcessOutput, Processes, TerminalSize},
    terminals::Terminals,
};

use crate::{
    PROVIDER, Signal,
    blocks::{self, Blocks, Which},
    frames, kept,
    limits::{MARKS_LIMIT, OutputFilter, RawMark},
    links::{self, Found, Target},
    marks::{Completions, Mark, Own},
    rang::Rang,
    search::{Count, Query, Search},
    settings::Settings,
};

/// How often a stream wakes the view at most: about a frame of 120 Hz. The last part of a stream wakes it at
/// once, when there is nothing more to read.
const WAKE_INTERVAL: Duration = Duration::from_millis(8);

/// How often the task that parses asks the system what runs in the foreground and where (RUN-3).
const DIRECTORY_INTERVAL: Duration = Duration::from_millis(200);

/// How many changes of the directory a tab remembers for its lines.
const DIRECTORIES: usize = 256;

/// The size of the grid in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub columns: usize,
    pub lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

impl GridSize {
    pub fn of_terminal(size: TerminalSize) -> Self {
        Self {
            columns: usize::from(size.columns),
            lines: usize::from(size.rows),
        }
    }

    pub fn terminal(self) -> TerminalSize {
        let clamp = |value: usize| u16::try_from(value).unwrap_or(u16::MAX).max(1);
        TerminalSize {
            columns: clamp(self.columns),
            rows: clamp(self.lines),
        }
    }
}

/// What the model tells the view.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// The program named itself (OSC 0/2); `None` takes the name back.
    Title(Option<String>),
    /// The program put a text on the clipboard (OSC 52).
    Clipboard(String),
    /// The text of the selection that [`Change::Copy`] asked for.
    Copied(String),
    /// The text that [`Change::Explain`] asked for: it is for an agent, not for the clipboard.
    Explained(String),
    /// The end of the output that [`Change::Keep`] asked for ([`kept::output_of`]).
    Output(String),
    /// The program rang the bell (BEL).
    Bell,
    /// The frame of a stack trace that [`Change::GoToFrame`] went to: it opens in the editor.
    Frame(Link),
    /// The shell answered [`crate::marks::ASK`].
    Completions(Completions),
    /// The program ended: its code, none when it was killed or could not start.
    Ended(Option<i32>),
    /// The program could not start: why.
    Failed(String),
    /// The model of the screen failed (a panic of `alacritty_terminal`): the tab shows nothing more and its
    /// program is ended; the application goes on (REL-1).
    Broken(String),
}

/// What the view changes in the model.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Back to the bottom: the user types.
    ScrollToBottom,
    /// Lines up (positive) or down (negative) through the scrollback.
    Scroll(i32),
    /// So that a line, counted from the first one of the scrollback, is the first one on the screen.
    ScrollTo(usize),
    /// A page up or down.
    Page(bool),
    /// To the first or the last line of the scrollback.
    End(bool),
    Select(SelectionType, Point, Side),
    ExtendSelection(Point, Side),
    ClearSelection,
    Resize(GridSize),
    /// The text of the selection, as [`Told::Copied`].
    Copy,
    /// The end of the output, as [`Told::Output`].
    Keep,
    /// Clear (Cmd+K, as the terminals of macOS do): the scrollback goes and the line of the cursor becomes the
    /// first one of the screen, the lines below it are emptied; the program gets nothing. On the second screen
    /// of a program such as `vim` only the scrollback of the main screen goes (review C of stage 3, finding 3).
    Clear,
    /// Looks for a text in the whole output and, if `goes`, goes to the nearest match; without a text the search ends
    /// (U4).
    Find {
        query: Option<Query>,
        goes: bool,
    },
    /// Goes to the next match, or to the previous one.
    FindNext(bool),
    /// What the settings say of the model (U30).
    Behave(Behavior),
    /// To the beginning of the command above what is in sight, or of the next one (U29, [`crate::blocks`]).
    Go {
        is_up: bool,
    },
    /// To the frame of a stack trace above or below (R19, [`crate::frames`]), as [`Told::Frame`].
    GoToFrame {
        is_up: bool,
    },
    SelectOutput(Which),
    /// The output of a command, as [`Told::Copied`].
    CopyOutput(Which),
    /// The command itself, as [`Told::Copied`].
    CopyCommand(Which),
    /// What somebody is asked to explain, as [`Told::Explained`]: the selection, else the output of a command, else the end of
    /// what a program without a shell has written.
    Explain(Which),
    /// Folds the output of a command into the line `title`, or puts it back ([`Blocks::fold`]).
    Fold {
        which: Which,
        title: String,
    },
}

/// What the settings say of the model: the lines it keeps above the screen, the cursor of the programs that do not
/// choose one, and whether the marks of the shell say where its commands are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behavior {
    pub scrollback: usize,
    pub cursor_shape: CursorShape,
    pub follows_commands: bool,
}

impl From<&Settings> for Behavior {
    fn from(settings: &Settings) -> Self {
        Self {
            scrollback: settings.scrollback,
            cursor_shape: settings.cursor_shape,
            follows_commands: settings.shell_integration,
        }
    }
}

impl Behavior {
    fn config(self) -> Config {
        Config {
            scrolling_history: self.scrollback,
            default_cursor_style: CursorStyle {
                shape: self.cursor_shape,
                blinking: false,
            },
            ..Config::default()
        }
    }
}

/// A cell as the frame draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub c: char,
    /// Combining marks of the cell.
    pub zerowidth: Option<Vec<char>>,
    pub fg: ansi::Color,
    pub bg: ansi::Color,
    pub flags: Flags,
    pub selected: bool,
    /// It is in a match of the search.
    pub found: bool,
}

impl Cell {
    /// An empty cell in the colors of the terminal.
    pub fn blank() -> Self {
        Self {
            c: ' ',
            zerowidth: None,
            fg: ansi::Color::Named(ansi::NamedColor::Foreground),
            bg: ansi::Color::Named(ansi::NamedColor::Background),
            flags: Flags::empty(),
            selected: false,
            found: false,
        }
    }
}

/// A copy of what the screen shows.
#[derive(Clone)]
pub struct Snapshot {
    /// The rows of the screen, top first.
    pub rows: Vec<Vec<Cell>>,
    /// The line of the screen and the column of the cursor; the line is negative when it is above the screen.
    pub cursor: (i32, usize),
    pub cursor_shape: CursorShape,
    pub mode: TermMode,
    /// The colors the program set (OSC 4, 10, 11).
    pub colors: Colors,
    /// How far the screen is scrolled back.
    pub display_offset: usize,
    pub history: usize,
    /// What the search found, while there is one.
    pub found: Option<Count>,
    /// The rows of the screen where a prompt begins (U29).
    pub borders: Vec<usize>,
    pub made: Instant,
}

impl Snapshot {
    fn empty(size: GridSize) -> Self {
        Self {
            rows: vec![Vec::new(); size.lines],
            cursor: (0, 0),
            cursor_shape: CursorShape::Hidden,
            mode: TermMode::default(),
            colors: Colors::default(),
            display_offset: 0,
            history: 0,
            found: None,
            borders: Vec::new(),
            made: Instant::now(),
        }
    }

    /// The text of the screen, rows joined with `\n`, the spaces at their ends cut: for the tests and for
    /// what the screen says to the accessibility of the system.
    pub fn text(&self) -> String {
        let rows = self.rows.iter().map(|row| {
            let cells = row.iter().filter(|cell| {
                !cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            });
            let text: String = cells.map(|cell| cell.c).collect();
            text.trim_end().to_owned()
        });
        let text = rows.collect::<Vec<_>>().join("\n");
        text.trim_end().to_owned()
    }
}

/// A link under the pointer: per line of the screen the columns `[start, end)` that are underlined — a
/// wrapped one has several — and what it opens.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub cells: Vec<(usize, usize, usize)>,
    pub target: Target,
    /// Where a relative path of the line is looked for, in this order (RUN-3).
    pub directories: Vec<PathBuf>,
}

/// One tab: the model and the program in its pseudoterminal.
pub struct Session {
    pub model: Arc<FairMutex<Term<Listener>>>,
    shared: Arc<SessionShared>,
}

/// What the model, the task that parses and the view share.
pub struct SessionShared {
    processes: Arc<dyn Processes>,
    /// The number of the process, once the core started it.
    process: OnceLock<u32>,
    /// What was typed before the process started: it gets it then.
    early: Mutex<Vec<u8>>,
    /// The program is to end, also when it has not started yet (`terminals.stop` of a run that just began).
    stop_asked: AtomicBool,
    /// A person gave the program something ([`Session::is_used`]).
    used: AtomicBool,
    told: Mutex<VecDeque<Told>>,
    /// Who hears the bell at once, on the thread that parses (U40, [`crate::rang`]).
    bell: OnceLock<Rang>,
    /// Wakes the view: there is something to draw or to read.
    pub signal: Signal,
    snapshot_wanted: AtomicBool,
    snapshot: Mutex<Option<Snapshot>>,
    changes: Mutex<Vec<Change>>,
    /// Wakes the task that parses: the view queued changes while the model was busy, and they are made
    /// without waiting for the next output (finding 1 of the review B). Closed with the tab: the task ends
    /// once it has read the end of its program.
    changed: Signal,
    /// The model panicked: nothing touches it any more.
    broken: AtomicBool,
    /// The colors and the size of the view, for the answers to the program (OSC 10/11, CSI 14 t).
    palette: Mutex<Vec<Rgb>>,
    window: Mutex<WindowSize>,
    places: Mutex<Places>,
    /// The search in the output. It is taken with the model in hand only, so a frame never waits for it.
    search: Mutex<Option<Search>>,
    /// A thread waits until the output is to be looked through again.
    looks_later: AtomicBool,
    /// The commands in the output, with the model in hand only as [`Self::search`].
    blocks: Mutex<Blocks>,
    /// The person stopped the output (R6): what the program writes waits.
    paused: AtomicBool,
    /// The setting has the marks of the shell heard.
    follows_commands: AtomicBool,
    /// What the script of the terminal in its own shell says with its marks ([`Own`]).
    token: OnceLock<String>,
    /// That shell reads a line now.
    reads: AtomicBool,
}

/// Where the lines of the output were written (RUN-3): the directory of the group in the foreground at the
/// time, by the absolute row of the cursor after the part, and the directory of the shell.
#[derive(Default)]
struct Places {
    rows: VecDeque<(usize, PathBuf)>,
    shell: Option<PathBuf>,
    asked: Option<Instant>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the model says while it parses: answers to the program go back at once, the rest to the view.
#[derive(Clone)]
pub struct Listener(Arc<SessionShared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let shared = &self.0;
        match event {
            // Answers to the questions of the program (the attributes of the device, the place of the cursor):
            // back from the task that parses, without the view.
            Event::PtyWrite(text) => shared.write(text.into_bytes()),
            Event::ColorRequest(index, answer) => {
                let color = lock(&shared.palette).get(index).copied();
                if let Some(color) = color {
                    shared.write(answer(color).into_bytes());
                }
            }
            Event::TextAreaSizeRequest(answer) => {
                let size = *lock(&shared.window);
                shared.write(answer(size).into_bytes());
            }
            Event::Title(title) => shared.tell(Told::Title(Some(title))),
            Event::ResetTitle => shared.tell(Told::Title(None)),
            Event::ClipboardStore(_, text) => shared.tell(Told::Clipboard(text)),
            // The program does not read the clipboard of the user (OSC 52): a program of the project could take
            // what the user copied elsewhere.
            Event::ClipboardLoad(..) => {}
            // The view hears of it with the part of the output it is in, and once of many.
            Event::Bell => {
                if let Some(rang) = shared.bell.get() {
                    rang();
                }
                let mut told = lock(&shared.told);
                if told.back() != Some(&Told::Bell) {
                    told.push_back(Told::Bell);
                }
            }
            _ => {}
        }
    }
}

impl SessionShared {
    /// `rang` hears every bell from now on; the first one that asks stays.
    pub(crate) fn on_bell(&self, rang: Rang) {
        let _ = self.bell.set(rang);
    }

    /// The shell of the tab runs with the script of the terminal, whose marks have this token.
    pub fn expects(&self, token: String) {
        let _ = self.token.set(token);
    }

    fn write(&self, bytes: Vec<u8>) {
        let process = {
            let mut early = lock(&self.early);
            match self.process.get() {
                Some(&process) => process,
                None => return early.extend(bytes),
            }
        };
        // A program that has ended or does not read loses it: it asked and left.
        let _ = self.processes.write(process, bytes);
    }

    /// The same for what the user gives at once (a paste): the error of the core comes back.
    fn write_checked(&self, bytes: Vec<u8>) -> Result<(), ApiError> {
        let process = {
            let mut early = lock(&self.early);
            match self.process.get() {
                Some(&process) => process,
                None => {
                    early.extend(bytes);
                    return Ok(());
                }
            }
        };
        self.processes.write(process, bytes)
    }

    /// The process started: it gets what was typed before, or its end when that was asked for meanwhile.
    fn started(&self, process: u32) {
        let early = {
            let mut early = lock(&self.early);
            let _ = self.process.set(process);
            std::mem::take(&mut *early)
        };
        if self.stop_asked.load(Ordering::Acquire) {
            let _ = self.processes.kill(process);
        } else if !early.is_empty() {
            let _ = self.processes.write(process, early);
        }
    }

    /// Ends the program: now when it runs, as soon as it starts otherwise.
    fn stop(&self) {
        let process = {
            let _early = lock(&self.early);
            self.stop_asked.store(true, Ordering::Release);
            self.process.get().copied()
        };
        if let Some(process) = process {
            let _ = self.processes.kill(process);
        }
    }

    fn tell(&self, told: Told) {
        lock(&self.told).push_back(told);
        self.signal.notify();
    }

    fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Acquire)
    }

    /// The model panicked: the tab says why and its program ends; the model is not touched again.
    fn break_down(&self, panic: &(dyn Any + Send)) {
        if self.broken.swap(true, Ordering::AcqRel) {
            return;
        }
        let reason = panic
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic without a message".to_owned());
        self.tell(Told::Broken(reason));
        self.stop();
    }

    /// Work on the model that may panic in `alacritty_terminal`: the panic breaks this tab only.
    fn contained<R>(&self, work: impl FnOnce() -> R) -> Option<R> {
        if self.is_broken() {
            return None;
        }
        match catch_unwind(AssertUnwindSafe(work)) {
            Ok(value) => Some(value),
            Err(panic) => {
                self.break_down(&*panic);
                None
            }
        }
    }
}

impl Session {
    pub fn new(processes: Arc<dyn Processes>, size: GridSize) -> Self {
        let shared = Arc::new(SessionShared {
            processes,
            process: OnceLock::new(),
            early: Mutex::default(),
            stop_asked: AtomicBool::new(false),
            used: AtomicBool::new(false),
            told: Mutex::default(),
            bell: OnceLock::new(),
            signal: Signal::default(),
            snapshot_wanted: AtomicBool::new(false),
            snapshot: Mutex::default(),
            changes: Mutex::default(),
            changed: Signal::default(),
            broken: AtomicBool::new(false),
            palette: Mutex::default(),
            window: Mutex::new(WindowSize {
                num_lines: size.terminal().rows,
                num_cols: size.terminal().columns,
                cell_width: 8,
                cell_height: 16,
            }),
            places: Mutex::default(),
            search: Mutex::default(),
            looks_later: AtomicBool::new(false),
            blocks: Mutex::default(),
            paused: AtomicBool::new(false),
            follows_commands: AtomicBool::new(true),
            token: OnceLock::new(),
            reads: AtomicBool::new(false),
        });
        let config = Behavior::from(&Settings::default()).config();
        let term = Term::new(config, &size, Listener(shared.clone()));
        Self {
            model: Arc::new(FairMutex::new(term)),
            shared,
        }
    }

    pub fn shared(&self) -> &Arc<SessionShared> {
        &self.shared
    }

    /// The number of the process, once it started.
    pub fn process(&self) -> Option<u32> {
        self.shared.process.get().copied()
    }

    /// Whether the shell reads a line and may be asked for the completions ([`crate::marks::ASK`]).
    pub fn reads_a_line(&self) -> bool {
        self.shared.reads.load(Ordering::Acquire)
    }

    /// The number of the command that a row of the screen is of, when the model is free.
    pub fn command_at(&self, line: usize) -> Option<u32> {
        let term = self.model.try_lock_unfair()?;
        let point = Self::within_the_model(&term, line, 0)?;
        let number = || lock(&self.shared.blocks).number_at(&term, point.line);
        self.shared.contained(number).flatten()
    }

    /// The number of the command whose output is folded into the line at a cell of the screen, when the model is free.
    pub fn folded_at(&self, line: usize, column: usize) -> Option<u32> {
        let term = self.model.try_lock_unfair()?;
        blocks::folded_at(&term, Self::within_the_model(&term, line, column)?)
    }

    /// The view may already have a size that the model gets later (finding 1 of the review B).
    fn within_the_model<T>(term: &Term<T>, line: usize, column: usize) -> Option<Point> {
        let is_there = line < term.screen_lines() && column < term.columns();
        is_there.then(|| point_at(term.grid().display_offset(), line, column))
    }

    /// Ends the program of the tab, also one that is still starting (`terminals.stop`).
    pub fn stop(&self) {
        self.shared.stop();
    }

    /// Typing and pastes: into the queue of the input of the process, at once. The error says that the core
    /// did not take it (its queue for a program that does not read is full): the view tells the user.
    pub fn write(&self, bytes: Vec<u8>) -> Result<(), ApiError> {
        if bytes.is_empty() {
            return Ok(());
        }
        // The line goes to the shell: until its next prompt whatever is typed may be for a program. Written down before the
        // shell has the line: a quick one shows that prompt before this thread goes on.
        if bytes.contains(&b'\r') {
            self.shared.reads.store(false, Ordering::Release);
        }
        self.shared.used.store(true, Ordering::Release);
        self.shared.write_checked(bytes)
    }

    /// Stops the output, or lets it go on (R6): the screen stays as it is, and the program waits once what it writes has no
    /// more room, as after Ctrl+S.
    pub fn pause(&self, is_paused: bool) {
        self.shared.paused.store(is_paused, Ordering::Release);
        self.shared.changed.notify();
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Acquire)
    }

    /// Whether a person gave the program something: a key, a paste, the mouse.
    pub fn is_used(&self) -> bool {
        self.shared.used.load(Ordering::Acquire)
    }

    /// Where the shell is: now, when it has the terminal, else where it was the last time.
    pub fn directory(&self) -> Option<PathBuf> {
        let foreground = self
            .process()
            .map(|it| self.shared.processes.foreground(it));
        let foreground = foreground.and_then(Result::ok).flatten();
        let now = foreground
            .filter(|it| it.leader)
            .and_then(|it| it.directory);
        now.map(PathBuf::from)
            .or_else(|| lock(&self.shared.places).shell.clone())
    }

    /// The end of the output for the next run, off the main thread: [`Told::Output`].
    pub fn keep_output(&self) {
        let mut changes = lock(&self.shared.changes);
        changes.retain(|change| *change != Change::Keep);
        changes.push(Change::Keep);
        drop(changes);
        self.shared.changed.notify();
    }

    /// The same at once, when the model is free, for a terminal that closes: the output is taken from behind the second
    /// screen too, which is gone then.
    pub fn last_output(&self) -> Option<String> {
        let mut term = self.model.try_lock_unfair()?;
        let output = self.shared.contained(|| {
            if term.mode().contains(TermMode::ALT_SCREEN) {
                term.swap_alt();
            }
            kept::output_of(&term, &lock(&self.shared.blocks))
        });
        output.flatten()
    }

    /// The tab is closed: the task that parses reads the end of its program (so that the core forgets it) and
    /// ends.
    pub fn close(&self) {
        self.shared.changed.close();
    }

    /// Whether the model failed ([`Told::Broken`]).
    pub fn is_broken(&self) -> bool {
        self.shared.is_broken()
    }

    /// Parses bytes into the model as if the program wrote them: for the measures of the frame and for what
    /// has no program. Waits for the model.
    pub fn feed(&self, bytes: &[u8]) {
        let mut parser: ansi::Processor<StdSyncHandler> = ansi::Processor::new();
        let mut filter = OutputFilter::default();
        let bytes = filter.filter(bytes).into_owned();
        let marks = filter.take_marks();
        let model = &self.model;
        self.shared.contained(|| {
            let mut term = model.lock();
            let mut blocks = lock(&self.shared.blocks);
            blocks.advance(&mut parser, &mut *term, &bytes, &marks);
        });
        self.shared.signal.notify();
    }

    /// What the model told since the last time.
    pub fn take_told(&self) -> Vec<Told> {
        lock(&self.shared.told).drain(..).collect()
    }

    /// For the answers to the program: the colors of the view, 0–255 and the foreground, the background and
    /// the cursor at their places of `alacritty_terminal` (256, 257, 258).
    pub fn set_palette(&self, palette: Vec<Rgb>) {
        *lock(&self.shared.palette) = palette;
    }

    pub fn set_cell(&self, width: u16, height: u16) {
        let mut window = lock(&self.shared.window);
        window.cell_width = width;
        window.cell_height = height;
    }

    /// Changes the model now if it is free, else after the part the task parses. Returns what [`Change::Copy`]
    /// copied when it was done now.
    pub fn change(&self, change: Change) -> Option<String> {
        if self.shared.is_broken() {
            return None;
        }
        match self.model.try_lock_unfair() {
            Some(mut term) => self
                .shared
                .contained(|| apply(&mut term, &self.shared, change))
                .flatten(),
            None => {
                lock(&self.shared.changes).push(change);
                self.shared.changed.notify();
                None
            }
        }
    }

    /// A new size of the grid: the task that parses reflows the model (the whole scrollback) off the main
    /// thread, at once when it waits for the output and after its part otherwise; sizes that came before it
    /// got to them are one (finding 11 of the review B). The frame meanwhile draws the last copy.
    pub fn resize(&self, size: GridSize) {
        let mut changes = lock(&self.shared.changes);
        changes.retain(|change| !matches!(change, Change::Resize(_)));
        changes.push(Change::Resize(size));
        drop(changes);
        self.shared.changed.notify();
    }

    /// The search in the output, off the main thread always: the whole scrollback is looked through. Of the texts that
    /// come before the task gets to them the last one counts.
    pub fn find(&self, query: Option<Query>, goes: bool) {
        let mut changes = lock(&self.shared.changes);
        changes.retain(|change| !matches!(change, Change::Find { .. }));
        changes.push(Change::Find { query, goes });
        drop(changes);
        self.shared.changed.notify();
    }

    /// Goes to the next match or to the previous one, off the main thread as [`Session::find`].
    pub fn find_next(&self, is_forward: bool) {
        lock(&self.shared.changes).push(Change::FindNext(is_forward));
        self.shared.changed.notify();
    }

    /// The settings changed, off the main thread: a scrollback of fewer lines throws the oldest ones away.
    pub fn behave(&self, behavior: Behavior) {
        lock(&self.shared.changes).push(Change::Behave(behavior));
        self.shared.changed.notify();
    }

    /// The text that is selected, when the model is free.
    pub fn selected(&self) -> Option<String> {
        let term = self.model.try_lock_unfair()?;
        self.shared
            .contained(|| term.selection_to_string())
            .flatten()
    }

    /// The copy of the screen for a frame: a new one when the model is free, else the last one the task made,
    /// with a new one asked for. `None` when there is no new copy: draw the last one.
    pub fn snapshot(&self) -> Option<Snapshot> {
        if self.shared.is_broken() {
            return None;
        }
        match self.model.try_lock_unfair() {
            Some(term) => self.shared.contained(|| picture(&term, &self.shared)),
            None => {
                self.shared.snapshot_wanted.store(true, Ordering::Release);
                lock(&self.shared.snapshot).take()
            }
        }
    }

    /// An empty screen of the size, before the first copy.
    pub fn empty(size: GridSize) -> Snapshot {
        Snapshot::empty(size)
    }

    /// The link at a cell of the screen, when the model is free: OSC 8 first, then what [`links::find`] finds
    /// in the logical line (rows joined by their wrapping); a row of ESLint takes the path above it.
    pub fn link_at(&self, line: usize, column: usize) -> Option<Link> {
        if self.shared.is_broken() {
            return None;
        }
        let term = self.model.try_lock_unfair()?;
        // A cell the model does not have is no link.
        Self::within_the_model(&term, line, column)?;
        let found = self
            .shared
            .contained(|| link_in(&term, line, column))
            .flatten()?;
        let line = point_at(term.grid().display_offset(), line, column).line;
        Some(Link {
            directories: directories_of(&term, &self.shared, line),
            ..found
        })
    }

    /// Starts the program: the core gives it its pseudoterminal. The task that parses its output runs until it
    /// ends; a run of another plugin says its end to the core.
    pub async fn run(
        shared: Arc<SessionShared>,
        model: Arc<FairMutex<Term<Listener>>>,
        started: Result<u32, ApiError>,
        run: Option<(Arc<dyn Terminals>, u32)>,
    ) {
        let code = match started {
            Ok(process) => {
                shared.started(process);
                // The panel may have been laid out while the program started: it gets the size of now.
                serve(&shared, &model);
                let size = shared.contained(|| {
                    let term = model.lock();
                    GridSize {
                        columns: term.columns(),
                        lines: term.screen_lines(),
                    }
                });
                if let Some(size) = size {
                    let _ = shared.processes.resize(process, size.terminal());
                }
                parse(&shared, &model, process).await
            }
            Err(error) => {
                shared.tell(Told::Failed(error.message));
                None
            }
        };
        shared.tell(Told::Ended(code));
        if let Some((terminals, run)) = run {
            // The core forgets a run of a provider that is gone: nothing to tell then.
            let _ = terminals.ended(PROVIDER.into(), run, code);
        }
        // The screen of an ended program stays.
        Self::stay(shared, model).await;
    }

    /// The size, the scrolling and the selection of a screen without a program still change, off the main thread, until the
    /// tab is closed.
    pub async fn stay(shared: Arc<SessionShared>, model: Arc<FairMutex<Term<Listener>>>) {
        while shared.changed.wait().await {
            serve(&shared, &model);
        }
    }
}

/// Reads the output of the process and parses it into the model until the process ends: its code.
async fn parse(
    shared: &Arc<SessionShared>,
    model: &FairMutex<Term<Listener>>,
    process: u32,
) -> Option<i32> {
    let mut parser: ansi::Processor<StdSyncHandler> = ansi::Processor::new();
    let mut filter = OutputFilter::default();
    // A stream wakes the main thread about once a frame, not once a part (AR-4): a part that was not told
    // yet is told when the output stops, before the task waits for more.
    let mut woken = Instant::now();
    let mut untold = false;
    loop {
        let mut reading = std::pin::pin!(shared.processes.read(process));
        let read = poll_fn(|cx| {
            // What the view queued while this task had the model: now, not with the next output, which a
            // silent program may never write (finding 1 of the review B).
            while let Poll::Ready(true) = shared.changed.poll_wait(cx) {
                serve(shared, model);
            }
            let poll = reading.as_mut().poll(cx);
            if poll.is_pending() && untold {
                untold = false;
                shared.signal.notify();
            }
            poll
        })
        .await;
        let bytes = match read {
            Ok(ProcessOutput::Standard(bytes) | ProcessOutput::Error(bytes)) => bytes,
            Ok(ProcessOutput::Exited(code)) => return code,
            Err(_) => return None,
        };
        // The part that came while the output was stopped waits here, with all that is after it. A tab that closes goes on
        // to the end of its program.
        while shared.paused.load(Ordering::Acquire) && shared.changed.wait().await {
            serve(shared, model);
        }
        // A broken model reads to the end of its program, which the core then forgets, and parses nothing.
        let bytes = filter.filter(&bytes);
        let mut marks = filter.take_marks();
        if !shared.follows_commands.load(Ordering::Acquire) {
            marks.clear();
        }
        let parsed = shared.contained(|| {
            let mut term = model.lock();
            if parser
                .sync_timeout()
                .sync_timeout()
                .is_some_and(|at| at <= Instant::now())
            {
                parser.stop_sync(&mut *term);
            }
            lock(&shared.blocks).advance(&mut parser, &mut *term, &bytes, &marks);
            // With the model in hand: whoever sees the prompt on the screen may ask the shell already.
            hear_the_shell(shared, &marks);
            if let Some(search) = lock(&shared.search).as_mut() {
                search.outdate();
            }
            apply_queued(&mut term, shared);
            term.grid().history_size()
                + usize::try_from(term.grid().cursor.point.line.0).unwrap_or(0)
        });
        let Some(row) = parsed else {
            continue;
        };
        remember_place(shared, process, row);
        // A program that is in the middle of a synchronized update is drawn when it ends.
        if parser.sync_bytes_count() < bytes.len() {
            if woken.elapsed() >= WAKE_INTERVAL {
                woken = Instant::now();
                untold = false;
                shared.signal.notify();
            } else {
                untold = true;
            }
        }
    }
}

/// What the marks say of the shell itself: whether it reads a line, and its completions.
fn hear_the_shell(shared: &SessionShared, marks: &[RawMark]) {
    for mark in marks {
        if matches!(Mark::read(mark), Some(Mark::Output(_))) {
            shared.reads.store(false, Ordering::Release);
        }
        let token = shared.token.get();
        match token.and_then(|token| Own::read(mark, token)) {
            Some(Own::Reads) => shared.reads.store(true, Ordering::Release),
            Some(Own::Completions(found)) => shared.tell(Told::Completions(found)),
            None => {}
        }
    }
}

/// The changes the view queued, the search in what is new and the copy of the screen the view asked for, under the lock
/// of the model.
fn apply_queued(term: &mut Term<Listener>, shared: &Arc<SessionShared>) {
    let changes: Vec<Change> = lock(&shared.changes).drain(..).collect();
    for change in changes {
        let is_explained = matches!(change, Change::Explain(_));
        if let Some(text) = apply(term, shared, change) {
            shared.tell(match is_explained {
                true => Told::Explained(text),
                false => Told::Copied(text),
            });
        }
    }
    if let Some(search) = lock(&shared.search).as_mut() {
        match search.is_due_in() {
            None => {}
            Some(wait) if wait.is_zero() => search.look(term),
            Some(wait) => look_later(shared, wait),
        }
    }
    if shared.snapshot_wanted.swap(false, Ordering::AcqRel) {
        *lock(&shared.snapshot) = Some(picture(term, shared));
    }
}

/// Wakes the task that parses when the output is to be looked through again.
fn look_later(shared: &Arc<SessionShared>, wait: Duration) {
    if shared.looks_later.swap(true, Ordering::AcqRel) {
        return;
    }
    let of_the_tab = shared.clone();
    let waits = std::thread::Builder::new()
        .name("terminal search".to_owned())
        .spawn(move || {
            std::thread::sleep(wait);
            of_the_tab.looks_later.store(false, Ordering::Release);
            of_the_tab.changed.notify();
        });
    if waits.is_err() {
        shared.looks_later.store(false, Ordering::Release);
    }
}

/// Makes what the view queued while the model was busy, between two parts of the output or while there is
/// none, and wakes the view to draw it.
fn serve(shared: &Arc<SessionShared>, model: &FairMutex<Term<Listener>>) {
    let served = shared.contained(|| {
        let mut term = model.lock();
        apply_queued(&mut term, shared);
    });
    if served.is_some() {
        shared.signal.notify();
    }
}

/// Every [`DIRECTORY_INTERVAL`]: the directory of the group in the foreground for the rows written since, and
/// of the shell when it is in the foreground. Two calls to the system (`processes.foreground`).
fn remember_place(shared: &SessionShared, process: u32, row: usize) {
    let mut places = lock(&shared.places);
    if places
        .asked
        .is_some_and(|asked| asked.elapsed() < DIRECTORY_INTERVAL)
    {
        if let Some(last) = places.rows.back_mut() {
            last.0 = last.0.max(row);
        }
        return;
    }
    places.asked = Some(Instant::now());
    let Ok(Some(foreground)) = shared.processes.foreground(process) else {
        return;
    };
    let Some(directory) = foreground.directory.map(PathBuf::from) else {
        return;
    };
    if foreground.leader {
        places.shell = Some(directory.clone());
    }
    match places.rows.back_mut() {
        Some(last) if last.1 == directory => last.0 = last.0.max(row),
        _ => places.rows.push_back((row, directory)),
    }
    if places.rows.len() > DIRECTORIES {
        places.rows.pop_front();
    }
}

fn apply(term: &mut Term<Listener>, shared: &SessionShared, change: Change) -> Option<String> {
    match change {
        Change::ScrollToBottom => term.scroll_display(Scroll::Bottom),
        Change::Scroll(lines) => term.scroll_display(Scroll::Delta(lines)),
        Change::ScrollTo(line) => {
            let grid = term.grid();
            let offset = grid.history_size().saturating_sub(line);
            let lines = offset as i32 - grid.display_offset() as i32;
            term.scroll_display(Scroll::Delta(lines));
        }
        Change::Page(up) => term.scroll_display(match up {
            true => Scroll::PageUp,
            false => Scroll::PageDown,
        }),
        Change::End(top) => term.scroll_display(match top {
            true => Scroll::Top,
            false => Scroll::Bottom,
        }),
        Change::Select(kind, point, side) => {
            term.selection = Some(Selection::new(kind, within(term, point), side))
        }
        Change::ExtendSelection(point, side) => {
            let point = within(term, point);
            if let Some(selection) = term.selection.as_mut() {
                selection.update(point, side);
            }
        }
        Change::ClearSelection => term.selection = None,
        Change::Resize(size) => {
            term.resize(size);
            let mut window = lock(&shared.window);
            window.num_cols = size.terminal().columns;
            window.num_lines = size.terminal().rows;
            drop(window);
            look_again(shared);
        }
        Change::Copy => return term.selection_to_string(),
        Change::Keep => {
            if let Some(output) = kept::output_of(term, &lock(&shared.blocks)) {
                shared.tell(Told::Output(output));
            }
        }
        Change::Clear => {
            clear(term);
            if !term.mode().contains(TermMode::ALT_SCREEN) {
                lock(&shared.blocks).clear();
            }
            look_again(shared);
        }
        Change::Find { query, goes } => {
            // The text is looked for in the folded outputs too.
            if query.is_some() {
                lock(&shared.blocks).unfold_all(term);
            }
            let mut search = lock(&shared.search);
            *search = query.as_ref().and_then(Search::new);
            match search.as_mut() {
                Some(search) if goes => search.select_the_nearest(term),
                Some(search) => search.look(term),
                None => {}
            }
        }
        Change::FindNext(is_forward) => {
            if let Some(search) = lock(&shared.search).as_mut() {
                search.step(term, is_forward);
            }
        }
        Change::Behave(behavior) => {
            term.set_options(behavior.config());
            let mut blocks = lock(&shared.blocks);
            blocks.scrollback = behavior.scrollback;
            if !behavior.follows_commands {
                blocks.unfold_all(term);
                blocks.stop(term);
                shared.reads.store(false, Ordering::Release);
            }
            drop(blocks);
            let follows = behavior.follows_commands;
            (shared.follows_commands).store(follows, Ordering::Release);
            look_again(shared);
        }
        Change::Go { is_up } => lock(&shared.blocks).go(term, is_up),
        Change::GoToFrame { is_up } => {
            if let Some((line, target)) = frames::go(term, is_up) {
                shared.tell(Told::Frame(Link {
                    cells: Vec::new(),
                    target,
                    directories: directories_of(term, shared, line),
                }));
            }
        }
        Change::SelectOutput(which) => lock(&shared.blocks).select(term, which),
        Change::CopyOutput(which) => return lock(&shared.blocks).output(term, which),
        Change::CopyCommand(which) => return lock(&shared.blocks).command(term, which),
        Change::Explain(which) => {
            let is_text = |text: &String| !text.trim().is_empty();
            let selected = term.selection_to_string().filter(is_text);
            let of_a_command = || lock(&shared.blocks).output(term, which).filter(is_text);
            let last = || last_lines(term).filter(is_text);
            return selected.or_else(of_a_command).or_else(last);
        }
        Change::Fold { which, title } => {
            lock(&shared.blocks).fold(term, which, &title);
            look_again(shared);
        }
    }
    None
}

/// The end of what a program has written; `None`: it draws the whole screen itself.
fn last_lines(term: &Term<Listener>) -> Option<String> {
    const LAST: i32 = 200;
    if term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let bottom = term.bottommost_line();
    let top = term.topmost_line().max(bottom - LAST);
    let (start, end) = (
        Point::new(top, Column(0)),
        Point::new(bottom, term.last_column()),
    );
    Some(term.bounds_to_string(start, end))
}

/// The lines went elsewhere: the task that parses looks through them again.
fn look_again(shared: &SessionShared) {
    if let Some(search) = lock(&shared.search).as_mut() {
        search.outdate();
        shared.changed.notify();
    }
}

/// [`Change::Clear`].
fn clear(term: &mut Term<Listener>) {
    use alacritty_terminal::vte::ansi::{ClearMode, Handler as _};

    term.selection = None;
    term.scroll_display(Scroll::Bottom);
    if !term.mode().contains(TermMode::ALT_SCREEN) {
        let lines = term.screen_lines();
        let cursor = usize::try_from(term.grid().cursor.point.line.0).unwrap_or(0);
        if cursor > 0 {
            let region = Line(0)..Line(i32::try_from(lines).unwrap_or(i32::MAX));
            term.grid_mut().scroll_up(&region, cursor);
            term.grid_mut().cursor.point.line = Line(0);
        }
        let blank = alacritty_terminal::term::cell::Cell::default();
        for line in 1..lines {
            let line = Line(i32::try_from(line).unwrap_or(i32::MAX));
            term.grid_mut()[line].reset(&blank);
        }
    }
    term.clear_screen(ClearMode::Saved);
}

/// A point the view made with its size, inside the grid of the model, which may still have the size before
/// (finding 1 of the review B).
fn within<T>(term: &Term<T>, point: Point) -> Point {
    let top = -(term.grid().history_size() as i32);
    let bottom = term.screen_lines() as i32 - 1;
    let line = Line(point.line.0.clamp(top, bottom));
    let column = Column(point.column.0.min(term.columns().saturating_sub(1)));
    Point::new(line, column)
}

/// The point of the model at a cell of the screen.
pub fn point_at(display_offset: usize, line: usize, column: usize) -> Point {
    viewport_to_point(display_offset, Point::new(line, Column(column)))
}

/// A copy of the screen with what the search found on it.
fn picture(term: &Term<Listener>, shared: &SessionShared) -> Snapshot {
    let mut snapshot = snapshot(term);
    if let Some(search) = lock(&shared.search).as_mut() {
        for (row, from, to) in search.on_the_screen(term) {
            let row = snapshot.rows.get_mut(row);
            for cell in row
                .and_then(|row| row.get_mut(from..to))
                .into_iter()
                .flatten()
            {
                cell.found = true;
            }
        }
        snapshot.found = Some(search.count());
    }
    snapshot.borders = lock(&shared.blocks).borders(term);
    snapshot
}

/// A copy of the screen with the selection resolved.
pub fn snapshot<T: EventListener>(term: &Term<T>) -> Snapshot {
    let lines = term.screen_lines();
    let content = term.renderable_content();
    let selection = content.selection;
    let offset = content.display_offset;
    let mut rows: Vec<Vec<Cell>> = vec![Vec::with_capacity(term.columns()); lines];
    for indexed in content.display_iter {
        let row = usize::try_from(indexed.point.line.0 + offset as i32).ok();
        let Some(row) = row.and_then(|line| rows.get_mut(line)) else {
            continue;
        };
        let cell = indexed.cell;
        row.push(Cell {
            c: cell.c,
            // Never more than [`MARKS_LIMIT`]: a million marks on a letter made every frame half a second
            // (finding 2 of the review B).
            zerowidth: cell
                .zerowidth()
                .map(|marks| marks[..marks.len().min(MARKS_LIMIT)].to_vec()),
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags,
            selected: selection.is_some_and(|range| range.contains(indexed.point)),
            found: false,
        });
    }
    let cursor = content.cursor;
    Snapshot {
        rows,
        cursor: (cursor.point.line.0 + offset as i32, cursor.point.column.0),
        cursor_shape: cursor.shape,
        mode: content.mode,
        colors: *content.colors,
        display_offset: offset,
        history: term.grid().history_size(),
        found: None,
        borders: Vec::new(),
        made: Instant::now(),
    }
}

/// Where a relative path in a line of the grid is looked for: the directory it was written in, then the one of the shell.
fn directories_of<T>(term: &Term<T>, shared: &SessionShared, line: Line) -> Vec<PathBuf> {
    let places = lock(&shared.places);
    let row = usize::try_from(term.grid().history_size() as i32 + line.0).unwrap_or(0);
    let printed = places.rows.iter().find(|(after, _)| *after >= row);
    let printed = printed.map(|(_, directory)| directory.clone());
    let mut directories: Vec<PathBuf> = printed.into_iter().chain(places.shell.clone()).collect();
    directories.dedup();
    directories
}

fn link_in<T>(term: &Term<T>, line: usize, column: usize) -> Option<Link> {
    let offset = term.grid().display_offset();
    let point = point_at(offset, line, column);
    let hyperlink = term.grid()[point].hyperlink();
    if let Some(hyperlink) = hyperlink.filter(|link| !blocks::is_a_number(link)) {
        return Some(osc8(term, &hyperlink, line, column));
    }
    let logical = Logical::of(term, point.line);
    let byte = logical.byte_of(point.line, column)?;
    let mut found = links::find(&logical.text);
    if found.is_empty() {
        // A row of ESLint: the nearest logical line above that is only an absolute path.
        let mut above = logical.first - 1usize;
        for _ in 0..200 {
            if above.0 < -(term.grid().history_size() as i32) {
                break;
            }
            let previous = Logical::of(term, above);
            let trimmed = previous.text.trim();
            if trimmed.is_empty() {
                break;
            }
            if trimmed.starts_with('/') && !trimmed.contains(' ') {
                found.extend(links::eslint_row(&logical.text, trimmed));
                break;
            }
            above = previous.first - 1usize;
        }
    }
    let Found { start, end, target } = found
        .into_iter()
        .find(|found| found.start <= byte && byte < found.end)?;
    let mut cells: Vec<(usize, usize, usize)> = Vec::new();
    for &(grid_line, column) in &logical.map[start..end] {
        let Ok(view_line) = usize::try_from(grid_line.0 + offset as i32) else {
            continue;
        };
        match cells.last_mut() {
            Some(last) if last.0 == view_line => last.2 = column + 1,
            _ => cells.push((view_line, column, column + 1)),
        }
    }
    Some(Link {
        cells,
        target,
        directories: Vec::new(),
    })
}

/// The extent of an OSC 8 link on its row: the neighbours with the same one.
fn osc8<T>(term: &Term<T>, hyperlink: &Hyperlink, line: usize, column: usize) -> Link {
    let offset = term.grid().display_offset();
    let row = &term.grid()[point_at(offset, line, column).line];
    let same = |c: usize| row[Column(c)].hyperlink().as_ref() == Some(hyperlink);
    let start = (0..=column).rev().take_while(|&c| same(c)).last();
    let end = (column..term.columns()).take_while(|&c| same(c)).last();
    Link {
        cells: vec![(line, start.unwrap_or(column), end.unwrap_or(column) + 1)],
        target: links::osc8(hyperlink.uri()),
        directories: Vec::new(),
    }
}

/// A logical line: the rows a long line was wrapped into, as one text, and the cell of each byte.
pub(crate) struct Logical {
    pub(crate) first: Line,
    pub(crate) text: String,
    pub(crate) map: Vec<(Line, usize)>,
}

impl Logical {
    /// The last row of the line.
    pub(crate) fn last(&self) -> Line {
        self.map.last().map_or(self.first, |(line, _)| *line)
    }

    /// At most 50 rows: a longer line is searched in that part only.
    pub(crate) fn of<T>(term: &Term<T>, line: Line) -> Self {
        let grid = term.grid();
        let columns = term.columns();
        let wraps = |l: Line| grid[l][Column(columns - 1)].flags.contains(Flags::WRAPLINE);
        let top = Line(-(grid.history_size() as i32));
        let bottom = Line(term.screen_lines() as i32 - 1);
        let mut first = line;
        while first > top && (first - line).0 > -50 && wraps(first - 1usize) {
            first -= 1usize;
        }
        let mut last = line;
        while last < bottom && (last - line).0 < 50 && wraps(last) {
            last += 1usize;
        }
        let mut text = String::new();
        let mut map = Vec::new();
        let mut current = first;
        while current <= last {
            let row = &grid[current];
            for c in 0..columns {
                let cell = &row[Column(c)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                text.push(cell.c);
                map.extend(std::iter::repeat_n((current, c), cell.c.len_utf8()));
            }
            current += 1usize;
        }
        Self { first, text, map }
    }

    fn byte_of(&self, line: Line, column: usize) -> Option<usize> {
        self.map.iter().position(|&(l, c)| l == line && c >= column)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };

    use webcyclone_plugin_api::{
        BoxFuture,
        processes::{ForegroundGroup, ProcessCommand},
    };

    use super::*;

    /// A process that wrote everything already: its output, what it was given, how often it was killed, and the session
    /// that it shows a new prompt as soon as it has a line.
    struct Written(
        Mutex<VecDeque<ProcessOutput>>,
        Mutex<Vec<u8>>,
        Mutex<usize>,
        OnceLock<Arc<SessionShared>>,
    );

    impl Processes for Written {
        fn start(&self, _: String, _: ProcessCommand) -> BoxFuture<'_, Result<u32, ApiError>> {
            Box::pin(async { Ok(1) })
        }

        fn write(&self, _: u32, data: Vec<u8>) -> Result<(), ApiError> {
            if let Some(quick) = self.3.get() {
                quick.reads.store(true, Ordering::Release);
            }
            lock(&self.1).extend(data);
            Ok(())
        }

        fn close_input(&self, _: u32) -> Result<(), ApiError> {
            Ok(())
        }

        fn read(&self, _: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
            let next = lock(&self.0).pop_front();
            Box::pin(async move { Ok(next.unwrap_or(ProcessOutput::Exited(Some(0)))) })
        }

        fn kill(&self, _: u32) -> Result<(), ApiError> {
            *lock(&self.2) += 1;
            Ok(())
        }

        fn finish_before_leaving(
            &self,
            _: u32,
            _: webcyclone_plugin_api::texts::Message,
        ) -> Result<(), ApiError> {
            Ok(())
        }

        fn resize(&self, _: u32, _: TerminalSize) -> Result<(), ApiError> {
            Ok(())
        }

        fn foreground(&self, _: u32) -> Result<Option<ForegroundGroup>, ApiError> {
            Ok(Some(ForegroundGroup {
                program: "zsh".into(),
                directory: Some("/project/sub".into()),
                leader: true,
            }))
        }
    }

    fn run_to_end(future: impl Future<Output = ()>) {
        let mut future = pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(future.as_mut().poll(&mut cx), Poll::Ready(()));
    }

    fn session(output: &[&[u8]]) -> (Session, Arc<Written>) {
        let parts = output
            .iter()
            .map(|part| ProcessOutput::Standard(part.to_vec()));
        let written = Arc::new(Written(
            Mutex::new(parts.collect()),
            Mutex::default(),
            Mutex::default(),
            OnceLock::new(),
        ));
        let size = GridSize {
            columns: 20,
            lines: 4,
        };
        let session = Session::new(written.clone(), size);
        let (shared, model) = (session.shared().clone(), session.model.clone());
        // Closed: the task ends once its program has, as for a closed tab.
        session.close();
        run_to_end(Session::run(shared, model, Ok(1), None));
        (session, written)
    }

    /// RUN-1, UI-1 (review C of stage 3, finding 3): Clear, Cmd+K of the terminals of macOS, takes the scrollback
    /// and the screen above the line of the cursor, which becomes the first line; the program gets nothing. On
    /// the second screen (`vim`) the screen of the program stays, the scrollback of the main screen goes.
    #[test]
    fn run1_ui1_clear_empties_the_scrollback_and_keeps_the_line_of_the_cursor() {
        let (session, written) = session(&[b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n$ ls"]);
        assert_eq!(
            session.snapshot().unwrap().text(),
            "three\nfour\nfive\n$ ls"
        );
        assert!(session.model.lock().grid().history_size() > 0);
        session.change(Change::Clear);
        assert_eq!(
            session.snapshot().unwrap().text(),
            "$ ls",
            "Clear leaves the line of the cursor as the first one and nothing else"
        );
        assert_eq!(
            session.model.lock().grid().history_size(),
            0,
            "Clear empties the scrollback"
        );
        assert_eq!(session.model.lock().grid().cursor.point.line, Line(0));
        assert!(lock(&written.1).is_empty(), "the program gets nothing");

        let (second, _) =
            self::session(&[b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n\x1b[?1049h\x1b[Hvim"]);
        second.change(Change::Clear);
        assert_eq!(
            second.snapshot().unwrap().text(),
            "vim",
            "the second screen stays"
        );
    }

    /// RUN-1: the output becomes the screen, the program gets its answers at once, and its end is told.
    #[test]
    fn run1_the_output_is_parsed_into_the_screen_and_the_end_is_told() {
        // `ESC [ c`: what is this terminal? `ESC ] 0 ;`: the title.
        let (session, written) =
            session(&[b"hello \x1b[1mworld\x1b[0m\r\n\x1b]0;vim\x07", b"\x1b[c"]);
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.text(), "hello world");
        assert!(snapshot.rows[0][6].flags.contains(Flags::BOLD));
        assert_eq!(snapshot.cursor, (1, 0));
        assert!(!lock(&written.1).is_empty(), "the answer to ESC [ c");
        assert_eq!(
            session.take_told(),
            [Told::Title(Some("vim".into())), Told::Ended(Some(0))]
        );
    }

    /// UI-144: the cells that the search found are marked in the picture of the screen.
    #[test]
    fn u4_ui144_the_picture_has_what_was_found() {
        let (session, _) = session(&[b"one two\r\ntwo"]);
        let query = Some(Query {
            text: "two".into(),
            match_case: false,
        });
        session.change(Change::Find { query, goes: false });
        let snapshot = session.snapshot().unwrap();
        let found = snapshot.rows.iter().map(|row| {
            let found = row.iter().filter(|cell| cell.found);
            found.map(|cell| cell.c).collect::<String>()
        });
        assert_eq!(found.collect::<Vec<_>>(), ["two", "two", "", ""]);
    }

    /// U29, RU-7: the model keeps the number of a command as a link, and for the person it is none.
    #[test]
    fn u29_ru7_the_number_of_a_command_is_no_link() {
        let (session, _) = session(&[b"\x1b]133;A\x07$ ls\r\nhttps://a.io/b"]);
        assert_eq!(session.command_at(0), Some(1));
        assert_eq!(session.link_at(0, 0), None);
        assert!(session.link_at(1, 0).is_some());
    }

    /// LG-126: what is explained is the selection, else the end of what a program has written; a program that draws the whole
    /// screen itself has written nothing. The output of a command is in the tests of `blocks`.
    #[test]
    fn l35_lg126_what_is_explained() {
        let (session, _) = session(&[b"one two\r\nthree\r\n"]);
        let explained = || session.change(Change::Explain(Which::Near));
        assert_eq!(explained().unwrap().trim_end(), "one two\nthree");
        let at = point_at(0, 0, 5);
        session.change(Change::Select(SelectionType::Semantic, at, Side::Left));
        assert_eq!(explained().as_deref(), Some("two"));

        let (second, _) = self::session(&[b"\x1b[?1049h\x1b[Hvim"]);
        assert_eq!(second.change(Change::Explain(Which::Near)), None);
    }

    /// AR-4, LG-126: what was asked for while the task that parses had the model is told after its part, the text to explain
    /// as one for an agent: it is not put on the clipboard.
    #[test]
    fn l35_lg126_what_is_explained_later_is_not_copied() {
        let (session, _) = session(&[b"one two"]);
        session.take_told();
        let held = session.model.lock();
        let at = point_at(0, 0, 0);
        session.change(Change::Select(SelectionType::Semantic, at, Side::Left));
        for change in [Change::Copy, Change::Explain(Which::Near)] {
            assert_eq!(session.change(change), None);
        }
        drop(held);
        apply_queued(&mut session.model.lock(), &session.shared);
        let expected = [Told::Copied("one".into()), Told::Explained("one".into())];
        assert_eq!(session.take_told(), expected);
    }

    /// RUN-1: a selection by words and the copy of its text; the scrollback.
    #[test]
    fn run1_a_selection_is_copied_and_the_scrollback_scrolls() {
        let lines: Vec<String> = (1..=10).map(|n| format!("line {n}\r\n")).collect();
        let parts: Vec<&[u8]> = lines.iter().map(String::as_bytes).collect();
        let (session, _) = session(&parts);
        let at = point_at(0, 2, 1);
        session.change(Change::Select(SelectionType::Semantic, at, Side::Left));
        assert_eq!(session.change(Change::Copy).as_deref(), Some("line"));
        session.change(Change::ClearSelection);
        assert_eq!(session.change(Change::Copy), None);
        session.change(Change::Scroll(3));
        let snapshot = session.snapshot().unwrap();
        assert_eq!(snapshot.display_offset, 3);
        assert!(snapshot.text().starts_with("line 5"), "{}", snapshot.text());
        // To a line of the scrollback, wherever the screen is; the last one is the bottom.
        for (line, first) in [(1, "line 2"), (0, "line 1"), (4, "line 5")] {
            session.change(Change::ScrollTo(line));
            let snapshot = session.snapshot().unwrap();
            assert!(snapshot.text().starts_with(first), "{}", snapshot.text());
        }
        session.change(Change::ScrollToBottom);
        assert_eq!(session.snapshot().unwrap().display_offset, 0);
    }

    /// AR-4: while the task that parses has the model, a change waits for the end of its part and the frame
    /// gets the copy the task made, not the lock.
    #[test]
    fn ar4_the_frame_and_the_changes_never_wait_for_the_model() {
        let (session, _) = session(&[b"text"]);
        let held = session.model.lock();
        assert!(
            session.snapshot().is_none(),
            "the model is busy: no new copy"
        );
        assert_eq!(session.change(Change::Copy), None);
        assert_eq!(lock(&session.shared.changes).len(), 1);
        assert!(session.shared.snapshot_wanted.load(Ordering::Acquire));
        drop(held);
    }

    /// RUN-1: what is typed before the shell started is not lost: the shell gets it when it is there.
    #[test]
    fn run1_typing_before_the_start_reaches_the_program() {
        let written = Arc::new(Written(
            Mutex::default(),
            Mutex::default(),
            Mutex::default(),
            OnceLock::new(),
        ));
        let size = GridSize {
            columns: 20,
            lines: 4,
        };
        let session = Session::new(written.clone(), size);
        let _ = session.write(b"ls\r".to_vec());
        assert!(lock(&written.1).is_empty(), "no process yet");
        let (shared, model) = (session.shared().clone(), session.model.clone());
        // Closed: the task ends once its program has, as for a closed tab.
        session.close();
        run_to_end(Session::run(shared, model, Ok(1), None));
        assert_eq!(lock(&written.1).as_slice(), b"ls\r");
    }

    /// U29, UI-150: a shell that shows its next prompt at once reads a line again, and may be asked for the completions.
    #[test]
    fn u29_ui150_a_quick_shell_reads_the_next_line() {
        let (session, written) = session(&[b"$ "]);
        session.shared.reads.store(true, Ordering::Release);
        session.write(b"true\r".to_vec()).unwrap();
        assert!(!session.reads_a_line(), "it has the line");
        assert!(written.3.set(session.shared().clone()).is_ok());
        session.write(b"true\r".to_vec()).unwrap();
        assert!(session.reads_a_line(), "its prompt was there already");
    }

    /// PL-12: a run that is stopped before its program started ends it as soon as it starts.
    #[test]
    fn pl12_a_stop_before_the_start_ends_the_program_at_its_start() {
        let written = Arc::new(Written(
            Mutex::default(),
            Mutex::default(),
            Mutex::default(),
            OnceLock::new(),
        ));
        let size = GridSize {
            columns: 20,
            lines: 4,
        };
        let session = Session::new(written.clone(), size);
        session.stop();
        let _ = session.write(b"ls\r".to_vec());
        let (shared, model) = (session.shared().clone(), session.model.clone());
        // Closed: the task ends once its program has, as for a closed tab.
        session.close();
        run_to_end(Session::run(shared, model, Ok(1), None));
        assert_eq!(*lock(&written.2), 1, "killed once, at its start");
        assert!(
            lock(&written.1).is_empty(),
            "a stopped program gets nothing typed"
        );
    }

    /// A program that says nothing: its output never comes.
    struct Silent(Mutex<usize>);

    impl Processes for Silent {
        fn start(&self, _: String, _: ProcessCommand) -> BoxFuture<'_, Result<u32, ApiError>> {
            Box::pin(async { Ok(1) })
        }

        fn write(&self, _: u32, _: Vec<u8>) -> Result<(), ApiError> {
            Ok(())
        }

        fn close_input(&self, _: u32) -> Result<(), ApiError> {
            Ok(())
        }

        fn read(&self, _: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
            Box::pin(std::future::pending())
        }

        fn kill(&self, _: u32) -> Result<(), ApiError> {
            *lock(&self.0) += 1;
            Ok(())
        }

        fn finish_before_leaving(
            &self,
            _: u32,
            _: webcyclone_plugin_api::texts::Message,
        ) -> Result<(), ApiError> {
            Ok(())
        }

        fn resize(&self, _: u32, _: TerminalSize) -> Result<(), ApiError> {
            Ok(())
        }

        fn foreground(&self, _: u32) -> Result<Option<ForegroundGroup>, ApiError> {
            Ok(None)
        }
    }

    fn lines_of(session: &Session) -> usize {
        session.model.lock().screen_lines()
    }

    /// REL-1 (finding 1 of the review B): the view has a size the model does not have yet; a cell of it is
    /// no link, not a panic of the main thread.
    #[test]
    fn rel1_a_cell_the_model_does_not_have_is_no_link() {
        let (session, _) = session(&[b"https://example.org\r\n"]);
        let at = GridSize {
            columns: 20,
            lines: 4,
        };
        assert!(session.link_at(0, 3).is_some());
        for (line, column) in [
            (at.lines, 0),
            (0, at.columns),
            (at.lines + 20, at.columns + 99),
        ] {
            assert_eq!(session.link_at(line, column), None, "{line}:{column}");
            assert!(
                !session.is_broken(),
                "the model panicked at a cell it does not have ({line}:{column}): the main thread would end"
            );
        }
    }

    /// REL-1, AR-4 (findings 1 and 11): a new size never reflows the model on the caller's thread; the task of
    /// the tab makes it at once, also while its program says nothing.
    #[test]
    fn rel1_ar4_a_new_size_is_made_by_the_task_without_waiting_for_output() {
        let silent = Arc::new(Silent(Mutex::default()));
        let session = Session::new(
            silent.clone(),
            GridSize {
                columns: 20,
                lines: 4,
            },
        );
        let (shared, model) = (session.shared().clone(), session.model.clone());
        let mut running = pin!(Session::run(shared, model, Ok(1), None));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(running.as_mut().poll(&mut cx), Poll::Pending);
        session.resize(GridSize {
            columns: 30,
            lines: 9,
        });
        assert_eq!(
            lines_of(&session),
            4,
            "the caller's thread reflowed the model"
        );
        assert_eq!(running.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(
            lines_of(&session),
            9,
            "the size waited for output, which a silent program never writes"
        );
        session.close();
    }

    /// REL-1: a panic of the model (here: a wide letter in a grid of one column, which the view never makes)
    /// breaks the tab: it says why, its program is ended, it is not touched again — and nothing leaves.
    #[test]
    fn rel1_a_panic_of_the_model_breaks_the_tab_not_the_application() {
        let written = Arc::new(Written(
            Mutex::new(VecDeque::from([
                ProcessOutput::Standard("中".as_bytes().to_vec()),
                ProcessOutput::Standard(b"more".to_vec()),
            ])),
            Mutex::default(),
            Mutex::default(),
            OnceLock::new(),
        ));
        let session = Session::new(
            written.clone(),
            GridSize {
                columns: 1,
                lines: 2,
            },
        );
        let (shared, model) = (session.shared().clone(), session.model.clone());
        session.close();
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_to_end(Session::run(shared, model, Ok(1), None));
        }));
        assert!(
            ran.is_ok(),
            "a panic of the model left the task of the tab: in the application it ends every project"
        );
        let told = session.take_told();
        assert!(
            matches!(told.first(), Some(Told::Broken(_))),
            "the tab did not say that it broke: {told:?}"
        );
        assert_eq!(*lock(&written.2), 1, "its program was ended");
        assert!(session.is_broken());
        assert!(
            session.snapshot().is_none(),
            "a broken model is not touched"
        );
        assert_eq!(session.link_at(0, 0), None);
    }

    /// RUN-3: the directory where a line was written goes with its links, then the one of the shell.
    #[test]
    fn run3_a_link_knows_the_directory_its_line_was_written_in() {
        let (session, _) = session(&[b"src/app.ts:3:5 error\r\n"]);
        let link = session.link_at(0, 2).unwrap();
        assert_eq!(
            link.target,
            Target::File {
                path: "src/app.ts".into(),
                line: Some(3),
                column: Some(5),
            }
        );
        assert_eq!(link.cells, [(0, 0, 14)]);
        assert_eq!(link.directories, [PathBuf::from("/project/sub")]);
        assert_eq!(session.link_at(0, 16), None, "the word error is not a link");
    }
}
