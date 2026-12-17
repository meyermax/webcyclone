//! The module `views` of the plugin `terminal`: the only one with GPUI (docs/decisions/0052). It sees
//! `webcyclone-view-api`, gpui-kit and the state of its own plugin; nothing of the crates of the core.
//!
//! The window Terminal has tabs; each tab is a [`Session`]: the process of the core and the model of its
//! screen. The first tab opens when the window is shown the first time; a tab whose program ended says so
//! with the code and stays; closing a tab, the window of the project or the application ends its programs
//! (the core hangs them up). The buttons of the tabs are in the view itself (the actions in the title of a
//! tool window are the core's of step 10).

mod grid;
pub mod keys;
mod palette;

use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::Poll,
    time::Duration,
};

use alacritty_terminal::{
    index::{Point as GridPoint, Side},
    selection::SelectionType,
    term::TermMode,
};
use gpui_kit::{
    App, AppContext as _, Bounds, ClipboardItem, Context, EntityInputHandler, FocusHandle,
    Focusable, InteractiveElement as _, IntoElement, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Render, Role, ScrollDelta,
    ScrollEvent, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, UTF16Selection, Window,
    component::{
        ActiveTheme as _, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use webcyclone_plugin_api::{
    Host, commands::Argument, errors::ApiError, processes::ProcessCommand, project::EntryKind,
    texts::Message,
};
use webcyclone_view_api::{NativeView, NativeViews, ThemeRoles, ViewHost, guarded_listener};

pub use grid::FrameTime;
use grid::{Glyphs, Grid, Metrics};
use palette::Palette;

use crate::{
    CLEAR, CLOSE_TAB, COPY, NEW_TAB, NEXT_TAB, PASTE, PREVIOUS_TAB, PROVIDER, Request, SHELL,
    Shared, WINDOW,
    links::{self, Target},
    session::{Change, GridSize, Link, Session, Snapshot, Told, point_at},
    settings::Settings,
    shell,
    signal::Signal,
};

/// The line under the screen ([`TerminalWindow::status_line`]), for the tests.
pub const STATUS_ID: &str = "terminal-status";

/// The size of a tab before the window was laid out once.
const FIRST_SIZE: GridSize = GridSize {
    columns: 80,
    lines: 24,
};

/// How long the core may take to say whether the file of a path exists (AR-4): without an answer it is no
/// link.
const LINK_CHECK: Duration = Duration::from_secs(2);

/// The cursor blinks while the window has the focus.
const BLINK: Duration = Duration::from_millis(500);

/// How often the window looks at what runs in the foreground of its tabs, for the question before the project
/// closes or the application quits (`leaving`, docs/decisions/0073).
pub const LEAVING_INTERVAL: Duration = Duration::from_millis(500);

/// The font of the terminal: the one of the settings (`terminal.font-family`, `terminal.font-size`), else the
/// monospace font of the editor and its size.
pub fn font(settings: &Settings, cx: &App) -> (SharedString, Pixels) {
    let theme = cx.theme();
    let family = settings.font_family.clone().map(SharedString::from);
    let size = settings.font_size.map(px);
    (
        family.unwrap_or_else(|| theme.mono_font_family.clone()),
        size.unwrap_or(theme.mono_font_size),
    )
}

/// The factory of the window.
pub fn views(shared: Arc<Shared>, host: Host) -> NativeViews {
    let mut views = NativeViews::new();
    NativeViews::add(&mut views, WINDOW, move |_, view_host, _, cx| {
        let (shared, host, view_host) = (shared.clone(), host.clone(), view_host.clone());
        let terminal = cx.new(|cx| TerminalWindow::new(shared, host, view_host, cx));
        NativeView::new(&terminal, cx)
            .command(NEW_TAB, &terminal, |view, _, _, cx| {
                view.new_tab(cx);
                Ok(())
            })
            .command(CLOSE_TAB, &terminal, |view, _, _, cx| {
                view.close_tab(view.active, cx);
                Ok(())
            })
            .command(NEXT_TAB, &terminal, |view, _, _, cx| {
                view.step(1, cx);
                Ok(())
            })
            .command(PREVIOUS_TAB, &terminal, |view, _, _, cx| {
                view.step(-1, cx);
                Ok(())
            })
            .command(COPY, &terminal, |view, _, _, cx| {
                view.copy(cx);
                Ok(())
            })
            .command(PASTE, &terminal, |view, _, _, cx| {
                view.paste(cx);
                Ok(())
            })
            .command(CLEAR, &terminal, |view, _, _, cx| {
                view.clear(cx);
                Ok(())
            })
            .keys(&terminal, TerminalWindow::key)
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
pub struct Tab {
    pub id: usize,
    pub session: Arc<Session>,
    /// "Local", "Local (2)", or the title another plugin gave its run.
    pub name: SharedString,
    /// The title the program set (OSC 0/2).
    pub title: Option<String>,
    /// The run of another plugin (`terminals.run`).
    pub run: Option<u32>,
    pub ended: Option<Ended>,
    /// The last copy of the screen, drawn while the model is busy.
    last: Rc<Snapshot>,
    /// What a frame finds under the pointer with Cmd: the cells to underline.
    hovered: Option<Vec<(usize, usize, usize)>>,
    /// What the link under the pointer opens, shown under the screen: the text of a link of OSC 8 need not be
    /// its address (finding 16 of the review B).
    pub target: Option<String>,
    /// The tab of a project that is not trusted, made when the window came back by itself at the start: its
    /// shell waits for a key or a click of the user (finding 14 of the review B).
    pub waiting: bool,
    /// The task that starts the program and parses its output, and the one that wakes the view. Closing the
    /// tab lets the first one read the end of the program, so that the core forgets it (finding 4).
    tasks: Option<[Task<()>; 2]>,
}

impl Tab {
    /// The title of the tab: the one of the program, else its name.
    pub fn title(&self) -> SharedString {
        match &self.title {
            Some(title) if !title.trim().is_empty() => title.clone().into(),
            _ => self.name.clone(),
        }
    }
}

/// What a frame draws of the active tab.
struct Frame {
    marked: Option<String>,
    snapshot: Rc<Snapshot>,
    palette: Palette,
    cursor_on: bool,
    focused: bool,
    link: Option<Vec<(usize, usize, usize)>>,
    glyphs: Rc<RefCell<Glyphs>>,
    is_stale: bool,
    /// How old the copy is when the model was busy.
    age: Duration,
}

/// The window Terminal.
pub struct TerminalWindow {
    focus: FocusHandle,
    host: Host,
    view_host: Rc<dyn ViewHost>,
    shared: Arc<Shared>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    next_id: usize,
    /// How many shells were opened: "Local (n)".
    shells: usize,
    /// The grid of the window, the same for all tabs.
    pub size: GridSize,
    origin: gpui_kit::Point<Pixels>,
    cell: (Pixels, Pixels),
    palette: Option<Palette>,
    glyphs: Rc<RefCell<Glyphs>>,
    cursor_on: bool,
    focused: bool,
    selecting: bool,
    /// The root of the project, for the paths of the links (RUN-3).
    root: Option<PathBuf>,
    /// The last link the core was asked about, and the file it found.
    checked: Option<(Target, Vec<PathBuf>, Option<String>)>,
    /// The frames of the last seconds, for the measures (AR-4).
    pub frames: Vec<FrameTime>,
    /// What the input method composes now: a dead key, a syllable of an IME. It goes to the program when it
    /// is done (`replace_text_in_range`).
    pub marked: Option<String>,
    /// The tab whose close waits for the user: a program runs in it (finding 13 of the review B).
    pub confirming: Option<usize>,
    /// What the window tells the user until the next key, such as a paste the program did not take.
    pub notice: Option<SharedString>,
    /// The code of the view panicked: its programs were ended and it shows why (REL-1).
    pub failed: bool,
    /// How many times the window looked at what runs in its tabs, and how many times its blinking woke: for the
    /// tests of the quiet (review B, finding 5).
    pub looks: usize,
    pub blink_wakes: usize,
    /// A reason to look at what runs: a key, an output, a tab or a run that came or went.
    look: Arc<Signal>,
    /// The focus came: the cursor blinks again.
    focus_came: Arc<Signal>,
    /// The tasks of the window: the requests of other plugins, the root, the blinking.
    _tasks: Vec<Task<()>>,
}

impl TerminalWindow {
    fn new(
        shared: Arc<Shared>,
        host: Host,
        view_host: Rc<dyn ViewHost>,
        cx: &mut Context<Self>,
    ) -> Self {
        // The settings as they are now, before the first tab.
        shared.read_settings(&host);
        let requests = shared.clone();
        let listening = cx.spawn(async move |this, cx| {
            while requests.signal.wait().await {
                if this.update(cx, |view, cx| view.take_requests(cx)).is_err() {
                    return;
                }
            }
        });
        let project = host.project.clone();
        let rooting = cx.spawn(async move |this, cx| {
            let root = project.root().await;
            let _ = this.update(cx, |view, _| view.root = Some(PathBuf::from(root)));
        });
        let focus_came = Arc::new(Signal::default());
        let focus_comes = focus_came.clone();
        let blinking = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let focused = this.update(cx, |view, cx| {
                    view.blink_wakes += 1;
                    if view.focused {
                        view.cursor_on = !view.cursor_on;
                        cx.notify();
                    }
                    view.focused
                });
                match focused {
                    Err(_) => return,
                    // Without the focus — another window in front, the window hidden — the cursor stays and
                    // nothing wakes for it until a frame with the focus (review B, finding 5).
                    Ok(false) => {
                        if !focus_comes.wait().await {
                            return;
                        }
                    }
                    Ok(true) => {}
                }
            }
        });
        let look = Arc::new(Signal::default());
        let leaving = Self::follow_what_runs(&host, look.clone(), cx);
        let mut view = Self {
            focus: cx.focus_handle(),
            host,
            view_host,
            shared,
            tabs: Vec::new(),
            active: 0,
            next_id: 0,
            shells: 0,
            size: FIRST_SIZE,
            origin: gpui_kit::Point::default(),
            cell: (px(8.), px(16.)),
            palette: None,
            glyphs: Rc::default(),
            cursor_on: true,
            focused: false,
            selecting: false,
            root: None,
            checked: None,
            frames: Vec::new(),
            marked: None,
            confirming: None,
            notice: None,
            failed: false,
            looks: 0,
            blink_wakes: 0,
            look,
            focus_came,
            _tasks: vec![listening, rooting, blinking, leaving],
        };
        // The runs that other plugins asked for before the window was shown, then the shell. The user shows
        // the window (its command, its button: `Request::Shown`); a window that came back by itself at the
        // start of a project that is not trusted waits for the user before it runs anything (finding 14).
        let asked = view.take_requests(cx);
        if view.tabs.is_empty() {
            match asked || view.host.project.is_trusted() {
                true => view.new_tab(cx),
                false => view.waiting_tab(cx),
            }
        }
        view
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// How many clusters the glyph cache of the window keeps (finding 10 of the review B).
    pub fn cached_clusters(&self) -> usize {
        self.glyphs.borrow().len()
    }

    /// A new tab with the shell of the user.
    pub fn new_tab(&mut self, cx: &mut Context<Self>) {
        let name = self.shell_name();
        let command = shell::command(&self.shared.settings(), self.size.terminal());
        self.open(name, command, None, cx);
    }

    /// The name of the next shell: "Local", "Local (2)"…
    fn shell_name(&mut self) -> SharedString {
        self.shells += 1;
        match self.shells {
            1 => self.view_host.text("tab.local"),
            number => {
                let message = Message::new("tab.local_numbered").with("number", number.to_string());
                self.view_host.message(&message)
            }
        }
    }

    /// A tab of the shell that waits for the user (finding 14): no program until a key or a click.
    fn waiting_tab(&mut self, cx: &mut Context<Self>) {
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
            hovered: None,
            target: None,
            waiting: true,
            tasks: None,
        });
        self.active = self.tabs.len() - 1;
        cx.notify();
    }

    /// The user acted in a waiting tab: its shell starts now.
    fn start_waiting(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index).filter(|tab| tab.waiting) else {
            return;
        };
        let id = tab.id;
        let command = shell::command(&self.shared.settings(), self.size.terminal());
        let (session, tasks) = self.start_session(id, command, None, cx);
        let tab = &mut self.tabs[index];
        tab.session = session;
        tab.tasks = Some(tasks);
        tab.waiting = false;
        cx.notify();
    }

    /// Opens a tab and starts its program; it becomes the active one.
    fn open(
        &mut self,
        name: SharedString,
        command: ProcessCommand,
        run: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        let (session, tasks) = self.start_session(id, command, run, cx);
        self.tabs.push(Tab {
            id,
            session,
            name,
            title: None,
            run,
            ended: None,
            last: grid::empty(self.size),
            hovered: None,
            target: None,
            waiting: false,
            tasks: Some(tasks),
        });
        self.active = self.tabs.len() - 1;
        self.cursor_on = true;
        self.look_again();
        cx.notify();
    }

    /// The session of a tab and its two tasks: the program and its parsing, and the wake-ups of the view.
    fn start_session(
        &mut self,
        id: usize,
        command: ProcessCommand,
        run: Option<u32>,
        cx: &mut Context<Self>,
    ) -> (Arc<Session>, [Task<()>; 2]) {
        let session = Arc::new(Session::new(self.host.processes.clone(), self.size));
        if let Some(palette) = &self.palette {
            session.set_palette(palette.table());
        }
        let processes = self.host.processes.clone();
        let terminals = run.map(|run| (self.host.terminals.clone(), run));
        let (shared, model) = (session.shared().clone(), session.model.clone());
        let parsing = cx.background_spawn(async move {
            let started = processes.start(SHELL.into(), command).await;
            Session::run(shared, model, started, terminals).await;
        });
        let signal = session.shared().clone();
        let hearing = cx.spawn(async move |this, cx| {
            while signal.signal.wait().await {
                if this.update(cx, |view, cx| view.heard(id, cx)).is_err() {
                    return;
                }
            }
        });
        (session, [parsing, hearing])
    }

    /// Ends the program of a tab and closes it. The last tab hides the window: the next show opens a shell
    /// (`Request::Shown`). A tab where a program runs (not the shell waiting for a command) asks first; the
    /// same command again, Enter or the button Close answers yes (finding 13 of the review B).
    pub fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let id = tab.id;
        let asked = self.confirming == Some(id);
        if !asked && let Some(program) = self.running_program(tab) {
            self.select(index, cx);
            self.confirming = Some(id);
            self.notice = Some(
                self.view_host
                    .message(&Message::new("window.close_running").with("program", program)),
            );
            cx.notify();
            return;
        }
        self.confirming = None;
        self.notice = None;
        let tab = self.tabs.remove(index);
        close(&self.host, tab);
        self.look_again();
        if self.active > index || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        if self.tabs.is_empty() {
            let _ = self.host.tool_windows.toggle(WINDOW.into());
        }
        cx.notify();
    }

    /// The question of a close is answered no.
    pub fn keep_tab(&mut self, cx: &mut Context<Self>) {
        if self.confirming.take().is_some() {
            self.notice = None;
            cx.notify();
        }
    }

    /// Marks that closing the project or quitting would end a program (`leaving`, question 51 of 0050): the core
    /// asks the user then, with the documents, and calls no plugin. In the quiet the window does nothing: it looks
    /// when there is a reason — a key, an output, a tab or a run that came or went ([`Self::look_again`]) — now and
    /// once more [`LEAVING_INTERVAL`] later, since a program the shell starts comes a moment after its key; and
    /// every interval while a program other than the shell runs, to see it end (review B, finding 5). What runs is
    /// asked of the core on a thread that may wait, the mark changes when what runs does.
    fn follow_what_runs(host: &Host, reasons: Arc<Signal>, cx: &mut Context<Self>) -> Task<()> {
        let (processes, leaving) = (host.processes.clone(), host.leaving.clone());
        cx.spawn(async move |this, cx| {
            let mut marked: Vec<String> = Vec::new();
            let mut again = false;
            loop {
                match (marked.is_empty(), again) {
                    (true, false) => {
                        if !reasons.wait().await {
                            return;
                        }
                        again = true;
                    }
                    (true, true) => {
                        cx.background_executor().timer(LEAVING_INTERVAL).await;
                        again = false;
                    }
                    (false, _) => cx.background_executor().timer(LEAVING_INTERVAL).await,
                }
                let Ok(watched) = this.update(cx, |view, _| {
                    view.looks += 1;
                    view.watched()
                }) else {
                    return;
                };
                let processes = processes.clone();
                let running: Vec<String> = cx
                    .background_spawn(async move {
                        let running = watched.into_iter().map(|(run, process)| match run {
                            Some(name) => Some(name),
                            None => {
                                let foreground = processes.foreground(process?).ok()??;
                                (!foreground.leader).then_some(foreground.program)
                            }
                        });
                        running.flatten().collect()
                    })
                    .await;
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
        })
    }

    /// Something happened that may change what runs: the window looks (`follow_what_runs`).
    fn look_again(&self) {
        self.look.notify();
    }

    /// For each tab where a program may run: the name of the run of another plugin, else the number of its
    /// process.
    fn watched(&self) -> Vec<(Option<String>, Option<u32>)> {
        let tabs = self
            .tabs
            .iter()
            .filter(|tab| tab.ended.is_none() && !tab.waiting);
        let watched =
            tabs.map(|tab| (tab.run.map(|_| tab.name.to_string()), tab.session.process()));
        watched.collect()
    }

    /// What runs in a tab that closing it would end: the program in the foreground, when it is not the shell
    /// waiting for a command, or the run of another plugin. Asked of the core once, at the close.
    fn running_program(&self, tab: &Tab) -> Option<String> {
        if tab.ended.is_some() || tab.waiting {
            return None;
        }
        let process = tab.session.process()?;
        if tab.run.is_some() {
            return Some(tab.name.to_string());
        }
        let foreground = self.host.processes.foreground(process).ok()??;
        (!foreground.leader).then_some(foreground.program)
    }

    /// The next (`1`) or the previous (`-1`) tab, round.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.tabs.len();
        if count < 2 {
            return;
        }
        self.keep_tab(cx);
        let at = self.active as isize + by;
        self.active = at.rem_euclid(count as isize) as usize;
        self.cursor_on = true;
        cx.notify();
    }

    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.tabs.len() && index != self.active {
            self.keep_tab(cx);
            self.active = index;
            cx.notify();
        }
    }

    /// Clears the screen and the scrollback of the active tab, as Cmd+K does in the terminals of macOS; the line
    /// of the cursor stays as the first one (review C of stage 3, finding 3).
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        tab.session.change(Change::Clear);
        cx.notify();
    }

    /// The selection of the active tab to the clipboard; while the model is busy, after its part.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(text) = tab.session.change(Change::Copy) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The text of the clipboard into the active tab, as the program asked for it: a bracketed paste cannot
    /// run a line before the user presses Enter.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        if let Some(text) = text
            && tab.ended.is_none()
        {
            let written = tab.session.write(keys::paste(&text, tab.last.mode));
            tab.session.change(Change::ScrollToBottom);
            // The core keeps 16 MiB for a program that does not read: a paste over that is not sent, and the
            // user hears it (finding 17 of the review B).
            if let Err(error) = written {
                self.refused_paste(text.len(), &error, cx);
            }
        }
    }

    fn refused_paste(&mut self, bytes: usize, error: &ApiError, cx: &mut Context<Self>) {
        let size = format!("{:.1} MB", bytes as f64 / 1_000_000.);
        let message = Message::new("window.paste_refused")
            .with("size", size)
            .with("reason", error.message.clone());
        self.notice = Some(self.view_host.message(&message));
        cx.notify();
    }

    /// What the other plugins asked for: a run in a new tab, the end of one. Whether the user showed the
    /// window (`Request::Shown`) or another plugin ran something.
    fn take_requests(&mut self, cx: &mut Context<Self>) -> bool {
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
                    // By its name through the shell of the user, with its PATH (docs/decisions/0060); by its
                    // absolute path, as every program of a third-party plugin comes, as it is (docs/decisions/0090).
                    let settings = self.shared.settings();
                    let not_found = Message::new("tab.not_found")
                        .with("program", command.program.clone())
                        .with("shell", shell::program(&settings));
                    let not_found = self.view_host.message(&not_found);
                    let size = self.size.terminal();
                    let command = shell::run_command(&settings, command, size, &not_found);
                    self.open(title.into(), command, Some(run), cx);
                }
                // The window is shown again after its last tab was closed: a new shell. Shown by the user, a
                // waiting tab starts.
                Request::Shown => {
                    if self.failed {
                        self.failed = false;
                        self.notice = None;
                    }
                    if self.tabs.is_empty() {
                        self.new_tab(cx);
                    } else if self.active_tab().is_some_and(|tab| tab.waiting) {
                        self.start_waiting(self.active, cx);
                    }
                }
                Request::Stop(run) => {
                    if let Some(tab) = self.tabs.iter().find(|tab| tab.run == Some(run)) {
                        tab.session.stop();
                    }
                }
                // The font is read by the next frame, the keys and the shell when they are needed.
                Request::Settings => cx.notify(),
                // Open in Terminal of the window Project (UI-23): the shell of a tab, in the directory; the root is
                // the empty one.
                Request::ShellIn(directory) => {
                    let name = self.shell_name();
                    let mut command = shell::command(&self.shared.settings(), self.size.terminal());
                    command.directory = (!directory.is_empty()).then_some(directory);
                    self.open(name, command, None, cx);
                }
            }
        }
        asked
    }

    /// Whether programs may put a text on the clipboard of the user (OSC 52): off unless the setting says so
    /// (finding 3 of the review B). Reading the clipboard is never allowed (`session::Listener`).
    fn programs_write_the_clipboard(&self) -> bool {
        self.shared.settings().programs_write_the_clipboard
    }

    /// The session of a tab has something: what the model told, a new screen.
    fn heard(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        // The output of a program, its end: what runs may have changed.
        self.look_again();
        let told = self.tabs[index].session.take_told();
        // A tab behind the one in front draws nothing: only what it told shows (its title, its end).
        let is_seen = index == self.active || !told.is_empty();
        for told in told {
            match told {
                Told::Title(title) => self.tabs[index].title = title,
                Told::Clipboard(text) => {
                    if self.programs_write_the_clipboard() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
                Told::Copied(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                Told::Failed(reason) => self.tabs[index].ended = Some(Ended::Failed(reason)),
                Told::Broken(reason) => self.tabs[index].ended = Some(Ended::Broken(reason)),
                Told::Ended(code) => {
                    let tab = &mut self.tabs[index];
                    if tab.ended.is_none() {
                        tab.ended = Some(Ended::Code(code));
                    }
                }
            }
        }
        if is_seen {
            cx.notify();
        }
    }

    /// The size follows the panel: the model and the pseudoterminals of every tab get it.
    fn lay_out(&mut self, bounds: Bounds<Pixels>, metrics: Metrics, _: &mut Context<Self>) {
        self.origin = bounds.origin;
        self.cell = metrics.cell;
        let size = metrics.grid(bounds);
        if size == self.size {
            return;
        }
        self.size = size;
        for tab in &self.tabs {
            // The reflow of the scrollback is the task's, off the frame (finding 11 of the review B).
            tab.session.resize(size);
            if let Some(process) = tab.session.process()
                && tab.ended.is_none()
            {
                let _ = self.host.processes.resize(process, size.terminal());
            }
        }
        let (width, height) = (f32::from(metrics.cell.0), f32::from(metrics.cell.1));
        for tab in &self.tabs {
            tab.session.set_cell(width as u16, height as u16);
        }
    }

    /// What the frame draws: the copy of the screen of the active tab, never waiting for the model.
    fn frame(&mut self, window: &Window, cx: &mut Context<Self>) -> Frame {
        let palette = Palette::of(&ThemeRoles::global(cx).terminal);
        if self.palette.as_ref() != Some(&palette) {
            for tab in &self.tabs {
                tab.session.set_palette(palette.table());
            }
            self.palette = Some(palette.clone());
        }
        // The focus of a window that is not in front — another application is — does not blink either.
        let focused = self.focus.contains_focused(window, cx) && window.is_window_active();
        if focused && !self.focused {
            self.focus_came.notify();
        }
        self.focused = focused;
        let size = self.size;
        let (snapshot, is_stale, link) = match self.tabs.get_mut(self.active) {
            Some(tab) => {
                let fresh = tab.session.snapshot();
                let is_stale = fresh.is_none();
                if let Some(fresh) = fresh {
                    tab.last = Rc::new(fresh);
                }
                (tab.last.clone(), is_stale, tab.hovered.clone())
            }
            None => (grid::empty(size), false, None),
        };
        let age = match is_stale {
            true => snapshot.made.elapsed(),
            false => Duration::ZERO,
        };
        Frame {
            age,
            marked: self.marked.clone(),
            snapshot,
            palette,
            cursor_on: self.cursor_on || !self.focused,
            focused: self.focused,
            link,
            glyphs: self.glyphs.clone(),
            is_stale,
        }
    }

    fn painted(&mut self, time: FrameTime) {
        if self.frames.len() >= 1000 {
            self.frames.remove(0);
        }
        self.frames.push(time);
    }

    /// Code of the view that a callback of GPUI runs: a panic in it ends the programs of the window and shows
    /// why, instead of ending the application with every project (REL-1, finding 1 of the review B). GPUI calls
    /// the view from functions that may not unwind: the panic is stopped here, inside the update of the view.
    fn guarded<R>(
        &mut self,
        default: R,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
    ) -> R {
        if self.failed {
            return default;
        }
        match catch_unwind(AssertUnwindSafe(|| work(self, cx))) {
            Ok(value) => value,
            Err(_) => {
                self.fail(cx);
                default
            }
        }
    }

    /// The view failed: its programs end, the window says so.
    fn fail(&mut self, cx: &mut Context<Self>) {
        self.failed = true;
        for tab in self.tabs.drain(..) {
            close(&self.host, tab);
        }
        cx.notify();
    }

    /// Every keystroke the core gives the window while it has the focus: as the bytes of xterm into the
    /// program of the active tab. Shift with Page Up, Page Down, Home and End scrolls back on the main screen.
    /// While a close asks, Enter closes and any other key keeps the tab; a waiting tab starts on any key.
    pub fn key(&mut self, keystroke: &Keystroke, _: &mut Window, cx: &mut Context<Self>) -> bool {
        self.guarded(false, cx, |view, cx| view.take_key(keystroke, cx))
    }

    fn take_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if let Some(confirming) = self.confirming {
            let is_plain = !keystroke.modifiers.modified();
            if is_plain && keystroke.key == "enter" {
                let index = self.tabs.iter().position(|tab| tab.id == confirming);
                if let Some(index) = index {
                    self.close_tab(index, cx);
                }
                return true;
            }
            self.keep_tab(cx);
            if is_plain && keystroke.key == "escape" {
                return true;
            }
        } else if self.notice.take().is_some() {
            cx.notify();
        }
        if self.active_tab().is_some_and(|tab| tab.waiting) {
            self.start_waiting(self.active, cx);
            return true;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if tab.ended.is_some() {
            return false;
        }
        let mode = tab.last.mode;
        let modifiers = keystroke.modifiers;
        let on_the_main_screen = !mode.contains(TermMode::ALT_SCREEN);
        if modifiers.shift && !modifiers.control && !modifiers.alt && on_the_main_screen {
            let scrolled = match keystroke.key.as_str() {
                "pageup" => Some(Change::Page(true)),
                "pagedown" => Some(Change::Page(false)),
                "home" => Some(Change::End(true)),
                "end" => Some(Change::End(false)),
                _ => None,
            };
            if let Some(change) = scrolled {
                tab.session.change(change);
                cx.notify();
                return true;
            }
        }
        let option_as_meta = self.shared.settings().is_option_meta();
        let Some(bytes) = keys::to_bytes(keystroke, mode, option_as_meta) else {
            return false;
        };
        tab.session.change(Change::ScrollToBottom);
        tab.session.change(Change::ClearSelection);
        // A program that does not read loses what is typed over 16 MiB; nobody types that much.
        let _ = tab.session.write(bytes);
        tab.hovered = None;
        tab.target = None;
        self.cursor_on = true;
        self.look_again();
        cx.notify();
        true
    }

    /// The cell under a point of the window: the point of the model, the side of the cell, the column and the
    /// line of the screen.
    fn cell_at(&self, position: gpui_kit::Point<Pixels>) -> (GridPoint, Side, usize, usize) {
        let x = (position.x - self.origin.x).max(px(0.));
        let y = (position.y - self.origin.y).max(px(0.));
        let column = ((x / self.cell.0) as usize).min(self.size.columns.saturating_sub(1));
        let line = ((y / self.cell.1) as usize).min(self.size.lines.saturating_sub(1));
        let fraction = (x / self.cell.0) - column as f32;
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
        (mode.intersects(TermMode::MOUSE_MODE) && !shift).then_some(mode)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.guarded((), cx, |view, cx| view.mouse_down(event, window, cx));
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.guarded((), cx, |view, cx| view.mouse_move(event, cx));
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.guarded((), cx, |view, cx| view.mouse_up(event, cx));
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.guarded((), cx, |view, cx| view.scroll(event, cx));
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if event.button == MouseButton::Left && self.active_tab().is_some_and(|tab| tab.waiting) {
            self.start_waiting(self.active, cx);
            return;
        }
        let (point, side, column, line) = self.cell_at(event.position);
        if let Some(mode) = self.mouse_mode(event.modifiers.shift) {
            let button = match event.button {
                MouseButton::Left => keys::MouseButton::Left,
                MouseButton::Middle => keys::MouseButton::Middle,
                _ => keys::MouseButton::Right,
            };
            let report =
                keys::mouse_report(button, true, false, column, line, &event.modifiers, mode);
            if let (Some(bytes), Some(tab)) = (report, self.active_tab()) {
                let _ = tab.session.write(bytes);
            }
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        if event.modifiers.platform {
            self.open_link_at(line, column, cx);
            return;
        }
        let kind = match (event.click_count, event.modifiers.alt) {
            (2, _) => SelectionType::Semantic,
            (3, _) => SelectionType::Lines,
            // A rectangle, as the model gives it.
            (_, true) => SelectionType::Block,
            _ => SelectionType::Simple,
        };
        if let Some(tab) = self.active_tab() {
            tab.session.change(Change::Select(kind, point, side));
        }
        self.selecting = true;
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (point, side, column, line) = self.cell_at(event.position);
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            if let Some(tab) = self.active_tab() {
                tab.session.change(Change::ExtendSelection(point, side));
            }
            cx.notify();
            return;
        }
        if let Some(mode) = self.mouse_mode(event.modifiers.shift)
            && event.pressed_button.is_some()
            && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
        {
            let report = keys::mouse_report(
                keys::MouseButton::Left,
                true,
                true,
                column,
                line,
                &event.modifiers,
                mode,
            );
            if let (Some(bytes), Some(tab)) = (report, self.active_tab()) {
                let _ = tab.session.write(bytes);
            }
        }
        let link = match event.modifiers.platform {
            true => self
                .active_tab()
                .and_then(|tab| tab.session.link_at(line, column)),
            false => None,
        };
        self.hover(link, cx);
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let (_, _, column, line) = self.cell_at(event.position);
        if let Some(mode) = self.mouse_mode(event.modifiers.shift) {
            let report = keys::mouse_report(
                keys::MouseButton::Left,
                false,
                false,
                column,
                line,
                &event.modifiers,
                mode,
            );
            if let (Some(bytes), Some(tab)) = (report, self.active_tab()) {
                let _ = tab.session.write(bytes);
            }
        }
        self.selecting = false;
        cx.notify();
    }

    /// The wheel: to the program that asked for the mouse, as arrows on the second screen (less, vim without
    /// the mouse), else through the scrollback.
    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y.round() as i32,
            ScrollDelta::Pixels(delta) => (delta.y / self.cell.1).round() as i32,
        };
        let (_, _, column, line) = self.cell_at(event.position);
        let Some(tab) = self.active_tab() else {
            return;
        };
        if lines == 0 {
            return;
        }
        let mode = tab.last.mode;
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            let button = match lines > 0 {
                true => keys::MouseButton::WheelUp,
                false => keys::MouseButton::WheelDown,
            };
            for _ in 0..lines.unsigned_abs() {
                let report =
                    keys::mouse_report(button, true, false, column, line, &event.modifiers, mode);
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
            cx.notify();
        }
    }

    /// Underlines the link under the pointer: a URL at once, a path after the core said that its file is in
    /// the project.
    fn hover(&mut self, link: Option<Link>, cx: &mut Context<Self>) {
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
                    self.check(target, directories, Some(cells), cx);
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
            cx.notify();
        }
    }

    /// Asks the core in the background which file of the project a path names, with a limit (AR-4); then
    /// underlines it, if the pointer is still there, or opens it.
    fn check(
        &mut self,
        target: Target,
        directories: Vec<PathBuf>,
        underline: Option<Vec<(usize, usize, usize)>>,
        cx: &mut Context<Self>,
    ) {
        let Target::File { path, line, column } = target.clone() else {
            return;
        };
        let Some(root) = self.root.clone() else {
            return;
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = links::candidates(&path, &directories, &root, home.as_deref());
        let project = self.host.project.clone();
        let finding = async move {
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
        };
        let limit = cx.background_executor().timer(LINK_CHECK);
        cx.spawn(async move |this, cx| {
            let found = first(finding, limit).await.flatten();
            let _ = this.update(cx, |view, cx| {
                view.checked = Some((target.clone(), directories, found.clone()));
                let Some(file) = found else {
                    return;
                };
                match underline {
                    Some(cells) => {
                        let shown = place_text(&file, &target);
                        if let Some(tab) = view.tabs.get_mut(view.active) {
                            tab.hovered = Some(cells);
                            tab.target = Some(shown);
                            cx.notify();
                        }
                    }
                    None => view.open_file(file, line, column),
                }
            });
        })
        .detach();
    }

    /// The pointer with Cmd over a cell of the screen (line and column): the link there is underlined, a path
    /// once the core said that its file is in the project.
    pub fn point_with_cmd(&mut self, line: usize, column: usize, cx: &mut Context<Self>) {
        let link = self
            .active_tab()
            .and_then(|tab| tab.session.link_at(line, column));
        self.hover(link, cx);
    }

    /// For the tests and the pictures: the point of the window in the middle of a cell of the screen (line and
    /// column), as it was drawn last, for the events of the mouse there.
    pub fn point_of_cell(&self, line: usize, column: usize) -> gpui_kit::Point<Pixels> {
        gpui_kit::point(
            self.origin.x + self.cell.0 * (column as f32 + 0.5),
            self.origin.y + self.cell.1 * (line as f32 + 0.5),
        )
    }

    /// The cells of the link that is underlined now: line, first column, column after the last.
    pub fn underlined(&self) -> Option<&[(usize, usize, usize)]> {
        self.active_tab()?.hovered.as_deref()
    }

    /// Cmd+click: a URL with the system, a file of the project in the editor at its place.
    pub fn open_link_at(&mut self, line: usize, column: usize, cx: &mut Context<Self>) {
        let Some(link) = self
            .active_tab()
            .and_then(|tab| tab.session.link_at(line, column))
        else {
            return;
        };
        match link.target {
            Target::Url(url) => {
                if !links::is_opened_by_the_system(&url) {
                    return;
                }
                let system = self.host.system.clone();
                // The system takes its time; a link it refuses was not one.
                cx.background_spawn(async move {
                    let _ = system.open_url(url).await;
                })
                .detach();
            }
            Target::File { line, column, .. } => {
                let known = self.checked.as_ref().filter(|(checked, from, _)| {
                    *checked == link.target && *from == link.directories
                });
                match known {
                    Some((_, _, Some(file))) => self.open_file(file.clone(), line, column),
                    Some((_, _, None)) => {}
                    None => self.check(link.target.clone(), link.directories, None, cx),
                }
            }
        }
    }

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
    fn ended_text(&self, ended: &Ended) -> SharedString {
        let message = match ended {
            Ended::Code(Some(code)) => Message::new("tab.ended").with("code", code.to_string()),
            Ended::Code(None) => Message::new("tab.killed"),
            Ended::Failed(reason) => Message::new("tab.failed").with("reason", reason.clone()),
            Ended::Broken(reason) => Message::new("tab.broken").with("reason", reason.clone()),
        };
        self.view_host.message(&message)
    }

    /// The line under the screen: the question of a close or another notice, the address of the link under
    /// the pointer, a tab that waits for the user, the end of the program.
    pub fn status_line(&self) -> Option<SharedString> {
        if self.failed {
            return Some(self.view_host.text("window.failed"));
        }
        if let Some(notice) = &self.notice {
            return Some(notice.clone());
        }
        let tab = self.active_tab()?;
        if let Some(target) = &tab.target {
            let message = Message::new("window.link").with("target", target.clone());
            return Some(self.view_host.message(&message));
        }
        if tab.waiting {
            return Some(self.view_host.text("tab.waiting"));
        }
        tab.ended.as_ref().map(|ended| self.ended_text(ended))
    }

    /// Selects the cells from one to another (line and column of the screen), as a drag of the mouse does:
    /// for what has no layout to drag in, such as the tests without frames.
    pub fn select_cells(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let offset = tab.last.display_offset;
        let start = point_at(offset, from.0, from.1);
        tab.session
            .change(Change::Select(SelectionType::Simple, start, Side::Left));
        let end = point_at(offset, to.0, to.1);
        tab.session
            .change(Change::ExtendSelection(end, Side::Right));
        cx.notify();
    }

    /// For the tests and the measures: the titles of the tabs, the active one, the text of its screen.
    pub fn describe(&self) -> String {
        let tabs: Vec<String> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let active = if index == self.active { "*" } else { "" };
                let ended = match &tab.ended {
                    Some(Ended::Code(code)) => format!(" ended {code:?}"),
                    Some(Ended::Failed(reason)) => format!(" failed {reason}"),
                    Some(Ended::Broken(reason)) => format!(" broken {reason}"),
                    None if tab.waiting => " waiting".to_owned(),
                    None => String::new(),
                };
                format!("[{}{active}{ended}]", tab.title())
            })
            .collect();
        let screen = self
            .active_tab()
            .map(|tab| tab.last.text())
            .unwrap_or_default();
        format!("{}\n{screen}", tabs.join(" "))
    }

    fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (active_bg, border, muted) = (theme.tab_active, theme.border, theme.muted_foreground);
        let tabs = self.tabs.iter().enumerate().map(|(index, tab)| {
            let is_active = index == self.active;
            let title = tab.title();
            let close = Button::new(("close-tab", tab.id))
                .icon(IconName::Close)
                .xsmall()
                .ghost()
                .tab_stop(false)
                .tooltip(self.view_host.text("window.close_tab"))
                .on_click(guarded_listener(
                    cx,
                    "views/mod.rs listener",
                    move |view, _, window, cx| {
                        cx.stop_propagation();
                        view.select(index, cx);
                        window.focus(&view.focus, cx);
                        view.view_host.run(CLOSE_TAB, window, cx);
                    },
                ));
            h_flex()
                .id(("tab", tab.id))
                .role(Role::Tab)
                .aria_label(title.clone())
                .aria_selected(is_active)
                .gap_1()
                .pl_2()
                .h_full()
                .border_r_1()
                .border_color(border)
                .when(is_active, |tab| tab.bg(active_bg))
                .when(tab.ended.is_some(), |tab| tab.text_color(muted))
                .on_click(guarded_listener(
                    cx,
                    "views/mod.rs listener",
                    move |view, _, window, cx| {
                        view.select(index, cx);
                        window.focus(&view.focus, cx);
                    },
                ))
                .child(
                    div()
                        .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                        .child(title),
                )
                .child(close)
        });
        let new_tab = Button::new("new-tab")
            .icon(IconName::Plus)
            .xsmall()
            .ghost()
            .tab_stop(false)
            .tooltip(self.view_host.text("window.new_tab"))
            .on_click(guarded_listener(
                cx,
                "views/mod.rs listener",
                |view, _, window, cx| {
                    window.focus(&view.focus, cx);
                    view.view_host.run(NEW_TAB, window, cx);
                },
            ));
        h_flex()
            .id("terminal-tabs")
            .role(Role::TabList)
            .aria_label(self.view_host.text("window.tabs"))
            .h(px(26.))
            .flex_none()
            .border_b_1()
            .border_color(border)
            .children(tabs)
            .child(div().px_1().child(new_tab))
    }
}

/// The input method of the system (IME, dead keys, Option on macOS): GPUI gives the view the keys it does not
/// compose, and the text it composed here (docs/decisions/0055). The terminal has no text of its own to edit:
/// what is composed is shown at the cursor and goes to the program when it is done.
impl EntityInputHandler for TerminalWindow {
    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        adjusted: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let marked: Vec<u16> = self.marked.as_deref()?.encode_utf16().collect();
        let range = range.start.min(marked.len())..range.end.min(marked.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&marked[range]))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self
            .marked
            .as_deref()
            .map_or(0, |text| text.encode_utf16().count());
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        let marked = self.marked.as_deref()?;
        Some(0..marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The system calls it from a function that may not unwind (review C of stage 3, finding 12).
        self.guarded((), cx, |view, cx| {
            view.marked = None;
            if let Some(tab) = view.tabs.get(view.active)
                && tab.ended.is_none()
                && !text.is_empty()
            {
                tab.session.change(Change::ScrollToBottom);
                tab.session.change(Change::ClearSelection);
                let _ = tab.session.write(text.as_bytes().to_vec());
                view.cursor_on = true;
            }
            cx.notify();
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: Option<std::ops::Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = (!text.is_empty()).then(|| text.to_owned());
        cx.notify();
    }

    /// The cell of the cursor: where the system puts the window of the candidates.
    fn bounds_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, column) = self.active_tab()?.last.cursor;
        let line = usize::try_from(line).ok()?;
        let origin = gpui_kit::point(
            self.origin.x + self.cell.0 * column as f32,
            self.origin.y + self.cell.1 * line as f32,
        );
        Some(Bounds::new(
            origin,
            gpui_kit::size(self.cell.0, self.cell.1),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui_kit::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.active_tab().is_some_and(|tab| tab.ended.is_none())
    }
}

/// The end of a tab: its program is hung up by the core, also one that is still starting; a run of another
/// plugin is said to have ended, so that nobody waits for it. The task that parses goes on alone until it has
/// read the end of the program: the core forgets a process once its end is read, and a tab that dropped the
/// task kept a pseudoterminal and its descriptor until the project closed (finding 4 of the review B).
fn close(host: &Host, tab: Tab) {
    tab.session.stop();
    tab.session.close();
    if let Some(run) = tab.run
        && tab.ended.is_none()
    {
        let _ = host.terminals.ended(PROVIDER.into(), run, None);
    }
    if let Some([parsing, _hearing]) = tab.tasks {
        parsing.detach();
    }
}

/// The window of the project closes, or the plugin goes: the programs of the tabs go with it.
impl Drop for TerminalWindow {
    fn drop(&mut self) {
        for tab in self.tabs.drain(..) {
            close(&self.host, tab);
        }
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

impl Focusable for TerminalWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = Palette::of(&ThemeRoles::global(cx).terminal).background;
        let muted = cx.theme().muted_foreground;
        let status = self.status_line();
        let label = self.active_tab().map(|tab| {
            let message = Message::new("window.screen").with("title", tab.title().to_string());
            self.view_host.message(&message)
        });
        let screen = div()
            .id("terminal-screen")
            .role(Role::Terminal)
            .when_some(label, |screen, label| screen.aria_label(label))
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(background)
            .on_mouse_down(
                MouseButton::Left,
                guarded_listener(cx, "views/mod.rs listener", Self::on_mouse_down),
            )
            .on_mouse_down(
                MouseButton::Middle,
                guarded_listener(cx, "views/mod.rs listener", Self::on_mouse_down),
            )
            .on_mouse_down(
                MouseButton::Right,
                guarded_listener(cx, "views/mod.rs listener", Self::on_mouse_down),
            )
            .on_mouse_move(guarded_listener(
                cx,
                "views/mod.rs listener",
                Self::on_mouse_move,
            ))
            .on_mouse_up(
                MouseButton::Left,
                guarded_listener(cx, "views/mod.rs listener", Self::on_mouse_up),
            )
            .on_scroll(guarded_listener(
                cx,
                "views/mod.rs listener",
                Self::on_scroll,
            ))
            .child(Grid { view: cx.entity() });
        v_flex()
            .id("terminal")
            .track_focus(&self.focus)
            .size_full()
            .bg(background)
            .child(self.tab_strip(cx))
            .child(screen)
            .when_some(status, |window, status| {
                window.child(
                    div()
                        .id(STATUS_ID)
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .test_support()
                        .px_2()
                        .py_1()
                        .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
                        .text_color(muted)
                        .truncate()
                        .child(status),
                )
            })
    }
}

/// The first of two futures to end, `None` when it is the second: a question to the core with its limit.
async fn first<T>(work: impl Future<Output = T>, limit: impl Future<Output = ()>) -> Option<T> {
    let mut work = pin!(work);
    let mut limit = pin!(limit);
    poll_fn(|cx| {
        if let Poll::Ready(value) = work.as_mut().poll(cx) {
            return Poll::Ready(Some(value));
        }
        match limit.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}
