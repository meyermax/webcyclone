//! One terminal: the model of alacritty_terminal and the program in its pseudo-terminal, in one of the two
//! variants of the question 3 of the task.
//!
//! - A: `alacritty_terminal::tty` starts the program, its `EventLoop` thread reads, parses and writes.
//! - B: [`crate::pty::CorePty`] stands for the service of the core; a thread of the plugin parses the bytes.

use std::{
    borrow::Cow,
    ffi::OsString,
    os::fd::AsRawFd,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::Dimensions,
    sync::FairMutex,
    term::{Config, Term},
    tty,
    vte::ansi::{self, StdSyncHandler},
};

use crate::pty::{self, CorePty, Output, Spawn};

/// A copy of the screen: rows of cells, the cursor (line of the viewport, column), its shape.
pub type Seen = (
    Vec<Vec<crate::view::Snap>>,
    (i32, usize),
    alacritty_terminal::vte::ansi::CursorShape,
);

/// The most the thread that parses takes under one lock.
pub const BATCH: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    A,
    B,
}

/// The size of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub columns: usize,
    pub lines: usize,
}

impl Dimensions for Size {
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

/// Writes bytes into the terminal.
#[derive(Clone)]
pub struct Writer(Arc<dyn Fn(Vec<u8>) + Send + Sync>);

impl Writer {
    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            (self.0)(bytes);
        }
    }
}

/// What the model tells the view. Wakeups are folded: one waits until the view takes it.
#[derive(Clone)]
pub struct Listener {
    events: async_channel::Sender<Event>,
    wakeup: Arc<AtomicBool>,
    writer: Arc<OnceLock<Writer>>,
    first_output: Arc<OnceLock<Instant>>,
    /// When the program ended, and how.
    exit: Arc<OnceLock<(Instant, String)>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => {
                self.first_output.get_or_init(Instant::now);
                if !self.wakeup.swap(true, Ordering::AcqRel) {
                    let _ = self.events.try_send(Event::Wakeup);
                }
            }
            // Answers to the questions of the program (DA, cursor position): back at once, from the thread
            // that parses, without the view.
            Event::PtyWrite(text) => {
                if let Some(writer) = self.writer.get() {
                    writer.write(text.into_bytes());
                }
            }
            // Variant A: the loop of alacritty_terminal saw the end of the program.
            Event::ChildExit(status) => {
                let _ = self.exit.set((Instant::now(), format!("{status}")));
                self.send_event(Event::Wakeup);
            }
            Event::Exit => {
                let _ = self.exit.set((Instant::now(), "the terminal ended".into()));
                self.send_event(Event::Wakeup);
                let _ = self.events.try_send(Event::Exit);
            }
            other => {
                let _ = self.events.try_send(other);
            }
        }
    }
}

pub struct Start {
    pub variant: Variant,
    pub program: PathBuf,
    pub arguments: Vec<String>,
    /// Variant B only: argv[0] (`-zsh` for a login shell).
    pub arg0: Option<String>,
    pub directory: PathBuf,
    pub environment: Vec<(String, String)>,
    pub size: Size,
    pub scrollback: usize,
}

pub struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    pub writer: Writer,
    pub events: async_channel::Receiver<Event>,
    pub wakeup: Arc<AtomicBool>,
    pub pid: u32,
    pub master_fd: i32,
    pub variant: Variant,
    pub started: Instant,
    pub first_output: Arc<OnceLock<Instant>>,
    /// Bytes parsed: variant B only.
    pub parsed: Arc<AtomicU64>,
    /// When the program ended, and how: `None` while it runs.
    pub exit: Arc<OnceLock<(Instant, String)>>,
    /// A frame found the model busy: the thread that parses leaves a copy here after its part (B).
    pub snapshot_wanted: Arc<AtomicBool>,
    pub snapshot: Arc<std::sync::Mutex<Option<(Instant, Seen)>>>,
    control: Control,
}

enum Control {
    A(EventLoopSender),
    B(Arc<CorePty>),
}

impl Session {
    pub fn start(start: Start) -> std::io::Result<Self> {
        let (send, events) = async_channel::unbounded();
        let wakeup = Arc::new(AtomicBool::new(false));
        let writer_slot = Arc::new(OnceLock::new());
        let first_output = Arc::new(OnceLock::new());
        let exit = Arc::new(OnceLock::new());
        let listener = Listener {
            exit: exit.clone(),
            events: send.clone(),
            wakeup: wakeup.clone(),
            writer: writer_slot.clone(),
            first_output: first_output.clone(),
        };
        let config = Config {
            scrolling_history: start.scrollback,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(
            config,
            &start.size,
            listener.clone(),
        )));
        let window_size = WindowSize {
            num_lines: start.size.lines as u16,
            num_cols: start.size.columns as u16,
            cell_width: 8,
            cell_height: 16,
        };
        let parsed = Arc::new(AtomicU64::new(0));
        let snapshot_wanted = Arc::new(AtomicBool::new(false));
        let snapshot: Arc<std::sync::Mutex<Option<(Instant, Seen)>>> = Arc::default();
        let started = Instant::now();
        let (writer, pid, master_fd, control) = match start.variant {
            Variant::A => {
                let options = tty::Options {
                    shell: Some(tty::Shell::new(
                        start.program.to_string_lossy().into_owned(),
                        start.arguments.clone(),
                    )),
                    working_directory: Some(start.directory.clone()),
                    drain_on_exit: true,
                    env: start.environment.iter().cloned().collect(),
                };
                let pty = tty::new(&options, window_size, 0)?;
                let pid = pty.child().id();
                let master_fd = pty.file().as_raw_fd();
                let event_loop = EventLoop::new(term.clone(), listener.clone(), pty, true, false)?;
                let sender = event_loop.channel();
                // The thread returns the loop, and with it the `Pty`, whose `Drop` waits for the shell.
                event_loop.spawn();
                let to_loop = sender.clone();
                let writer = Writer(Arc::new(move |bytes: Vec<u8>| {
                    let _ = to_loop.send(Msg::Input(Cow::Owned(bytes)));
                }));
                (writer, pid, master_fd, Control::A(sender))
            }
            Variant::B => {
                let core = Arc::new(CorePty::spawn(Spawn {
                    program: start.program.clone(),
                    arguments: start.arguments.iter().map(OsString::from).collect(),
                    arg0: start.arg0.as_ref().map(OsString::from),
                    directory: start.directory.clone(),
                    environment: start
                        .environment
                        .iter()
                        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
                        .collect(),
                    columns: start.size.columns as u16,
                    lines: start.size.lines as u16,
                })?);
                let pid = core.pid();
                let master_fd = core.master_fd();
                let to_core = core.clone();
                let writer = Writer(Arc::new(move |bytes: Vec<u8>| to_core.write(bytes)));
                // The plugin's side: bytes in, the model under its lock, a wakeup for the view.
                let (model, counter, from_core, ended) =
                    (term.clone(), parsed.clone(), core.clone(), exit.clone());
                let (wake, events_out) = (listener.clone(), send.clone());
                let (wanted, copy) = (snapshot_wanted.clone(), snapshot.clone());
                thread::Builder::new()
                    .name("terminal-parse".into())
                    .spawn(move || {
                        let mut parser: ansi::Processor<StdSyncHandler> = ansi::Processor::new();
                        let mut closed = false;
                        while !closed {
                            let Ok(Output::Bytes(mut bytes)) = from_core.output.recv_blocking()
                            else {
                                break;
                            };
                            // What came meanwhile goes in with it: one lock for many reads of the terminal
                            // (macOS gives at most 1 KiB per read).
                            while bytes.len() < BATCH {
                                match from_core.output.try_recv() {
                                    Ok(Output::Bytes(more)) => bytes.extend_from_slice(&more),
                                    Ok(Output::Closed) => {
                                        closed = true;
                                        break;
                                    }
                                    Err(_) => break,
                                }
                            }
                            let mut term = model.lock();
                            if parser
                                .sync_timeout()
                                .sync_timeout()
                                .is_some_and(|at| at <= Instant::now())
                            {
                                parser.stop_sync(&mut *term);
                            }
                            parser.advance(&mut *term, &bytes);
                            if wanted.swap(false, Ordering::AcqRel) {
                                let seen = crate::view::snapshot(&*term);
                                *copy.lock().expect("the copy") = Some((Instant::now(), seen));
                            }
                            drop(term);
                            counter.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                            if parser.sync_bytes_count() < bytes.len() {
                                wake.send_event(Event::Wakeup);
                            }
                        }
                        let status = from_core.exit.recv_blocking();
                        let text = match status {
                            Ok(status) => format!("{status}"),
                            Err(_) => "unknown".to_owned(),
                        };
                        let _ = ended.set((Instant::now(), text));
                        wake.send_event(Event::Wakeup);
                        let _ = events_out.try_send(Event::Exit);
                    })?;
                (writer, pid, master_fd, Control::B(core))
            }
        };
        let _ = writer_slot.set(writer.clone());
        Ok(Self {
            term,
            writer,
            events,
            wakeup,
            pid,
            master_fd,
            variant: start.variant,
            started,
            first_output,
            parsed,
            exit,
            snapshot_wanted,
            snapshot,
            control,
        })
    }

    /// The model and the pseudo-terminal get the new size; the kernel tells the program (SIGWINCH).
    pub fn resize(&self, size: Size, cell_width: f32, cell_height: f32) {
        self.term.lock().resize(size);
        match &self.control {
            Control::A(sender) => {
                let _ = sender.send(Msg::Resize(WindowSize {
                    num_lines: size.lines as u16,
                    num_cols: size.columns as u16,
                    cell_width: cell_width as u16,
                    cell_height: cell_height as u16,
                }));
            }
            Control::B(core) => {
                let _ = core.resize(size.columns as u16, size.lines as u16);
            }
        }
    }

    /// The group in the foreground and its current directory.
    pub fn foreground_directory(&self) -> (Option<u32>, Option<PathBuf>) {
        let group = pty::foreground_group(self.master_fd);
        let directory = group.and_then(pty::current_directory);
        (group, directory)
    }

    /// The tab is closed.
    pub fn close(&self) {
        match &self.control {
            Control::A(sender) => {
                let _ = sender.send(Msg::Shutdown);
            }
            Control::B(core) => core.hang_up(Duration::from_millis(500)),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}
