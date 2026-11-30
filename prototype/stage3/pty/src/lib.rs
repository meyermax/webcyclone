//! Throwaway probe of stage 3, step 1: can the core hold the pseudo-terminal (variant B of
//! `docs/plans/stage-3/report-step-1-terminal.md`) with no unsafe code of ours?
//!
//! Two candidates behind one shape, [`Terminal`]:
//! - [`native`]: `pty-process` opens the terminal and starts the program in a session of its own; `rustix`
//!   does everything around it. This is the sketch of the module of the core.
//! - [`portable`]: `portable-pty` of wezterm, with `rustix` for what the crate does not do.
//!
//! Neither has a line of `unsafe`: the crate forbids it.
#![forbid(unsafe_code)]

pub mod native;
pub mod portable;
pub mod process;

use std::{
    ffi::OsString,
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

/// The biggest part of the output one message carries, as `processes.read`.
pub const PART: usize = 64 * 1024;
/// Parts that wait for the reader before the reading stops: 4 × 64 KiB, the 256 KiB the core keeps now.
pub const KEPT_PARTS: usize = 4;
/// From SIGHUP to SIGKILL when a tab is closed (docs/decisions/0050).
pub const GRACE: Duration = Duration::from_millis(500);

/// What to start in a new pseudo-terminal.
#[derive(Clone, Debug)]
pub struct Spawn {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    /// The program is the user's shell as a login shell: argv[0] is `-<name>`.
    pub login: bool,
    pub directory: PathBuf,
    /// Added to the environment of the application.
    pub set: Vec<(OsString, OsString)>,
    /// Taken out of it.
    pub remove: Vec<OsString>,
    pub columns: u16,
    pub lines: u16,
}

pub enum Output {
    Bytes(Vec<u8>),
    /// Nothing more comes: the side of the programs is closed, or the terminal was closed.
    Closed,
}

/// One pseudo-terminal with its program, as the service `processes` would hold it.
pub trait Terminal: Send + Sync {
    /// The program; the leader of its session and of its group.
    fn pid(&self) -> u32;
    fn output(&self) -> &async_channel::Receiver<Output>;
    /// How the program ended, once.
    fn exit(&self) -> &async_channel::Receiver<String>;
    /// Queues the input and returns at once.
    fn write(&self, bytes: Vec<u8>);
    fn resize(&self, columns: u16, lines: u16) -> io::Result<()>;
    /// The group in the foreground of the terminal.
    fn foreground(&self) -> Option<u32>;
    /// The tab is closed: SIGHUP to the groups, SIGKILL after [`GRACE`], the master closed. Returns at once.
    fn close(&self);
    /// The threads of this terminal that still run.
    fn threads(&self) -> usize;
}

/// Counts the threads of one terminal that still run.
#[derive(Clone, Default)]
pub struct Threads(Arc<AtomicUsize>);

struct Running(Arc<AtomicUsize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Threads {
    pub fn spawn(&self, name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let running = Running(self.0.clone());
        thread::Builder::new()
            .name(name.into())
            .stack_size(256 * 1024)
            .spawn(move || {
                let _running = running;
                work();
            })
            .map(drop)
    }

    pub fn running(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// The shell of the user. `$SHELL`; without it `/bin/sh` here. The entry of the user database needs
/// `getpwuid` — unsafe in `libc`, safe in `nix::unistd::User` or `portable_pty::CommandBuilder::get_shell`.
pub fn user_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .filter(|shell| !shell.is_empty())
        .map_or_else(|| PathBuf::from("/bin/sh"), PathBuf::from)
}
