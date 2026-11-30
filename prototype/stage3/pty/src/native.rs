//! Candidate 2 and the sketch of `crates/core/src/processes/terminal.rs`. `pty-process` opens the terminal
//! (`posix_openpt`, `grantpt`, `unlockpt`, `ptsname` through rustix) and starts the program with
//! `std::process::Command`; its `pre_exec` — `setsid` and `TIOCSCTTY`, both async-signal-safe — is the only
//! unsafe code on the way, and it is the crate's. Everything else is safe `rustix`.
//!
//! Threads, as a process of `processes` has now: one reads, one writes, one waits for the end and is the only
//! one that signals the shell's group (its number is free once it is waited for). The master is non-blocking:
//! both I/O threads wait in `poll` together with the read end of a pipe, so closing wakes them wherever they
//! are — in a write to a terminal whose program reads nothing, or in a read while a `nohup` job holds the
//! terminal.

use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    os::fd::OwnedFd,
    process::Child,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use pty_process::{
    Size,
    blocking::{Command, Pty},
};
use rustix::{
    event::{PollFd, PollFlags, poll},
    process::Signal,
    termios,
};

use crate::{GRACE, KEPT_PARTS, Output, PART, Spawn, Terminal, Threads, process};

pub struct NativeTerminal {
    pid: u32,
    master: Arc<Pty>,
    shared: Arc<Shared>,
    /// A copy of the write end of the waking pipe, for [`NativeTerminal::wake_io`].
    wake: OwnedFd,
    output: Receiver<Output>,
    exit: Receiver<String>,
    threads: Threads,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    input: VecDeque<Vec<u8>>,
    close_asked: Option<Instant>,
    output_ended: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl NativeTerminal {
    pub fn spawn(spawn: &Spawn) -> io::Result<Self> {
        let (master, slave) = pty_process::blocking::open().map_err(io_error)?;
        master
            .resize(Size::new(spawn.lines, spawn.columns))
            .map_err(io_error)?;
        if let Ok(mut modes) = termios::tcgetattr(&master) {
            // UTF-8 for the line editing of the kernel (backspace over a Cyrillic letter).
            modes.input_modes.set(termios::InputModes::IUTF8, true);
            let _ = termios::tcsetattr(&master, termios::OptionalActions::Now, &modes);
        }
        let mut command = Command::new(&spawn.program)
            .args(&spawn.arguments)
            .current_dir(&spawn.directory);
        for name in &spawn.remove {
            command = command.env_remove(name);
        }
        command = command.envs(spawn.set.iter().map(|(name, value)| (name, value)));
        if spawn.login {
            let name = spawn.program.file_name().unwrap_or_default();
            let mut arg0 = std::ffi::OsString::from("-");
            arg0.push(name);
            command = command.arg0(arg0);
        }
        // The slave side is moved in and closed after the start: the parent keeps no descriptor of it.
        let child = command.spawn(slave).map_err(io_error)?;
        let pid = child.id();
        // For the measure of item 5 only: `PROBE_READ=blocking` reads without `poll` (and cannot be woken).
        let blocking = std::env::var_os("PROBE_READ").is_some_and(|v| v == "blocking");
        rustix::io::ioctl_fionbio(&master, !blocking)?;
        let master = Arc::new(master);
        let (waker, wake) = rustix::pipe::pipe()?;
        let waker = Arc::new(waker);
        let shared = Arc::new(Shared::default());
        let threads = Threads::default();

        let (send, output) = async_channel::bounded(KEPT_PARTS);
        let (from, wakes, state) = (master.clone(), waker.clone(), shared.clone());
        threads.spawn("pty-read", move || {
            read_output(&from, &wakes, &send, &state)
        })?;
        let (to, wakes, state) = (master.clone(), waker, shared.clone());
        threads.spawn("pty-write", move || write_input(&to, &wakes, &state))?;
        let (ended, exit) = async_channel::bounded(1);
        let (of, state) = (master.clone(), shared.clone());
        // The write end of the pipe that wakes the I/O threads for good.
        let wake_copy = wake.try_clone()?;
        threads.spawn("pty-wait", move || {
            wait_for_end(child, &of, &wake, &state, &ended);
        })?;
        Ok(Self {
            pid,
            master,
            shared,
            wake: wake_copy,
            output,
            exit,
            threads,
        })
    }
}

impl NativeTerminal {
    /// Wakes the reading and the writing threads for good and nothing else: what ends them on Linux, where the
    /// end of the shell does not revoke the terminal from a job that still holds it.
    pub fn wake_io(&self) {
        let _ = rustix::io::write(&self.wake, b"x");
    }
}

impl Terminal for NativeTerminal {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn output(&self) -> &Receiver<Output> {
        &self.output
    }

    fn exit(&self) -> &Receiver<String> {
        &self.exit
    }

    fn write(&self, bytes: Vec<u8>) {
        let mut state = self.shared.lock();
        if state.close_asked.is_none() {
            state.input.push_back(bytes);
            self.shared.changed.notify_all();
        }
    }

    fn resize(&self, columns: u16, lines: u16) -> io::Result<()> {
        self.master
            .resize(Size::new(lines, columns))
            .map_err(io_error)
    }

    fn foreground(&self) -> Option<u32> {
        foreground_group(&self.master)
    }

    fn close(&self) {
        let mut state = self.shared.lock();
        state.close_asked.get_or_insert_with(Instant::now);
        state.input.clear();
        self.shared.changed.notify_all();
        drop(state);
        // Whoever reads the output does not have to: the reading thread drops the rest.
        self.output.close();
    }

    fn threads(&self) -> usize {
        self.threads.running()
    }
}

impl Drop for NativeTerminal {
    fn drop(&mut self) {
        self.close();
    }
}

fn foreground_group(master: &Pty) -> Option<u32> {
    termios::tcgetpgrp(master)
        .ok()
        .and_then(|group| u32::try_from(group.as_raw_pid()).ok())
}

fn io_error(error: pty_process::Error) -> io::Error {
    match error {
        pty_process::Error::Io(error) => error,
        pty_process::Error::Rustix(errno) => errno.into(),
    }
}

/// Waits until the master can be read, or until the pipe says the terminal is closed.
fn ready(master: &Pty, waker: &OwnedFd, flags: PollFlags) -> io::Result<bool> {
    loop {
        let mut fds = [
            PollFd::new(master, flags),
            PollFd::new(waker, PollFlags::IN),
        ];
        match poll(&mut fds, None) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
        if !fds[1].revents().is_empty() {
            return Ok(false);
        }
        return Ok(true);
    }
}

fn read_output(master: &Pty, waker: &OwnedFd, send: &Sender<Output>, shared: &Shared) {
    let mut buffer = vec![0; PART];
    // The reader went away (the tab is closing): the output is still read, so that no program blocks on a
    // full terminal before its signal, and dropped.
    let mut drop_it = false;
    let blocking = std::env::var_os("PROBE_READ").is_some_and(|v| v == "blocking");
    loop {
        if !blocking {
            match ready(master, waker, PollFlags::IN) {
                Ok(true) => {}
                Ok(false) | Err(_) => break,
            }
        }
        // macOS gives at most 1 KiB a read: everything there is now goes into one part, up to `PART`, with one
        // `poll` and one message for all of it.
        let mut filled = 0;
        let mut ended = false;
        while filled < buffer.len() {
            match (&*master).read(&mut buffer[filled..]) {
                Ok(0) => {
                    ended = true;
                    break;
                }
                Ok(read) => {
                    filled += read;
                    if blocking {
                        break;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                // EIO: the last program on the slave side closed it.
                Err(_) => {
                    ended = true;
                    break;
                }
            }
        }
        if filled > 0
            && !drop_it
            && send
                .send_blocking(Output::Bytes(buffer[..filled].to_vec()))
                .is_err()
        {
            drop_it = true;
        }
        if ended {
            break;
        }
    }
    shared.lock().output_ended = true;
    shared.changed.notify_all();
    let _ = send.send_blocking(Output::Closed);
}

fn write_input(master: &Pty, waker: &OwnedFd, shared: &Shared) {
    loop {
        let data = {
            let mut state = shared.lock();
            loop {
                if state.close_asked.is_some() {
                    return;
                }
                if let Some(data) = state.input.pop_front() {
                    break data;
                }
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let mut written = 0;
        while written < data.len() {
            match ready(master, waker, PollFlags::OUT) {
                Ok(true) => {}
                Ok(false) | Err(_) => return,
            }
            match (&*master).write(&data[written..]) {
                Ok(count) => written += count,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return,
            }
        }
    }
}

/// Waits for the end of the shell and, once the tab is closed, signals: SIGHUP to the shell's group and to the
/// group in the foreground, SIGKILL to the same after [`GRACE`] unless all of it has ended; then wakes the I/O
/// threads, which close the master.
fn wait_for_end(
    mut child: Child,
    master: &Pty,
    wake: &OwnedFd,
    shared: &Shared,
    ended: &Sender<String>,
) {
    let shell = child.id();
    let mut reaped = false;
    let mut groups: Vec<u32> = Vec::new();
    let mut hung_up = false;
    let mut killed = false;
    let mut pause = Duration::from_millis(1);
    loop {
        if !reaped && let Ok(Some(status)) = child.try_wait() {
            reaped = true;
            let _ = ended.try_send(format!("{status}"));
        }
        let state = shared.lock();
        let Some(asked) = state.close_asked else {
            if reaped {
                // Ended by itself: nothing to look at until the tab is closed.
                drop(shared.changed.wait(state));
                continue;
            }
            let (_state, waited) = shared
                .changed
                .wait_timeout(state, pause)
                .unwrap_or_else(PoisonError::into_inner);
            pause = next_pause(pause, waited.timed_out());
            continue;
        };
        let output_ended = state.output_ended;
        drop(state);
        if !hung_up {
            hung_up = true;
            // The group in the foreground is a job of its own when the shell has job control.
            groups = foreground_group(master).into_iter().collect();
            if !reaped && !groups.contains(&shell) {
                groups.push(shell);
            }
            for &group in &groups {
                let _ = process::signal_group(group, Signal::HUP);
            }
            continue;
        }
        if reaped && output_ended {
            break;
        }
        if !killed && asked.elapsed() >= GRACE {
            killed = true;
            for &group in &groups {
                // The shell's number is free once it is waited for: its group gets nothing after that.
                if group != shell || !reaped {
                    let _ = process::signal_group(group, Signal::KILL);
                }
            }
        }
        if killed && reaped {
            break;
        }
        let state = shared.lock();
        let (_state, waited) = shared
            .changed
            .wait_timeout(state, pause)
            .unwrap_or_else(PoisonError::into_inner);
        pause = next_pause(pause, waited.timed_out());
    }
    // A job that ignores SIGHUP and is in a group of its own (`nohup … &`) may still hold the terminal: the
    // reading ends here anyway, and the master is closed under it, as in any terminal.
    let _ = rustix::io::write(wake, b"x");
    if !reaped {
        let _ = child.wait();
    }
}

fn next_pause(pause: Duration, timed_out: bool) -> Duration {
    match timed_out {
        true => (pause * 2).min(Duration::from_millis(50)),
        false => Duration::from_millis(1),
    }
}
