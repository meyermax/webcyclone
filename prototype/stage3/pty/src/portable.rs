//! Candidate 1: `portable-pty` 0.9.0 of wezterm. The crate opens the terminal and starts the program; the
//! signals to the groups are `rustix`, as in [`crate::native`], because the crate signals one process only.
//!
//! What the crate does not let safe code do: wait for the master in `poll` (it gives a raw descriptor, not
//! `AsFd`), so the reading thread is a plain blocking `read` that only the end of the slave side ends.
//! Its writer sends `\n` and VEOF to the terminal when it is dropped.

use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use rustix::process::Signal;

use crate::{GRACE, KEPT_PARTS, Output, PART, Spawn, Terminal, Threads, process};

/// When the writer of the crate is dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriterDrop {
    /// When the tab is closed, with the signals: what one writes first.
    AtClose,
    /// Only after the shell is waited for.
    AfterTheEnd,
}

pub struct PortableTerminal {
    pid: u32,
    /// `MasterPty` is `Send`, not `Sync`.
    master: Mutex<Box<dyn MasterPty + Send>>,
    shared: Arc<Shared>,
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
    reaped: bool,
    /// The group in the foreground when the tab was closed: the waiting thread has no master.
    foreground: Option<u32>,
    /// Drop the writer now (a test of what its `Drop` does).
    drop_writer: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PortableTerminal {
    pub fn spawn(spawn: &Spawn, writer_drop: WriterDrop) -> io::Result<Self> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: spawn.lines,
                cols: spawn.columns,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)?;
        let mut command = if spawn.login {
            // The only way to a dash in argv[0]: the "default program" is $SHELL of the builder's
            // environment as a login shell. Arguments cannot be added to it (`arg` panics).
            let mut command = CommandBuilder::new_default_prog();
            command.env("SHELL", &spawn.program);
            command
        } else {
            // argv[0] is the program's name as given: it is searched in PATH too.
            let mut command = CommandBuilder::new(&spawn.program);
            command.args(&spawn.arguments);
            command
        };
        command.cwd(&spawn.directory);
        for name in &spawn.remove {
            command.env_remove(name);
        }
        for (name, value) in &spawn.set {
            command.env(name, value);
        }
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        // The parent must not keep the slave side, or the reading never ends.
        drop(pair.slave);
        let pid = child.process_id().unwrap_or_default();
        let reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let shared = Arc::new(Shared::default());
        let threads = Threads::default();

        let (send, output) = async_channel::bounded(KEPT_PARTS);
        let state = shared.clone();
        threads.spawn("pty-read", move || read_output(reader, &send, &state))?;
        let state = shared.clone();
        threads.spawn("pty-write", move || {
            write_input(writer, &state, writer_drop)
        })?;
        let (ended, exit) = async_channel::bounded(1);
        let state = shared.clone();
        let master = Mutex::new(pair.master);
        threads.spawn("pty-wait", move || wait_for_end(child, pid, &state, &ended))?;
        Ok(Self {
            pid,
            master,
            shared,
            output,
            exit,
            threads,
        })
    }

    /// Drops the writer of the crate now, with nothing else (what its `Drop` sends).
    pub fn drop_writer(&self) {
        self.shared.lock().drop_writer = true;
        self.shared.changed.notify_all();
    }

    fn master(&self) -> MutexGuard<'_, Box<dyn MasterPty + Send>> {
        self.master.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Terminal for PortableTerminal {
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
        self.master()
            .resize(PtySize {
                rows: lines,
                cols: columns,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)
    }

    fn foreground(&self) -> Option<u32> {
        self.master()
            .process_group_leader()
            .and_then(|group| u32::try_from(group).ok())
    }

    fn close(&self) {
        let foreground = self.foreground();
        let mut state = self.shared.lock();
        if state.close_asked.is_none() {
            state.close_asked = Some(Instant::now());
            state.foreground = foreground;
        }
        state.input.clear();
        drop(state);
        self.shared.changed.notify_all();
        self.output.close();
    }

    fn threads(&self) -> usize {
        self.threads.running()
    }
}

impl Drop for PortableTerminal {
    fn drop(&mut self) {
        self.close();
    }
}

fn read_output(mut reader: Box<dyn Read + Send>, send: &Sender<Output>, shared: &Shared) {
    let mut buffer = vec![0; PART];
    let mut drop_it = false;
    loop {
        // The crate turns EIO into the end.
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if !drop_it
                    && send
                        .send_blocking(Output::Bytes(buffer[..read].to_vec()))
                        .is_err()
                {
                    drop_it = true;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    shared.lock().output_ended = true;
    shared.changed.notify_all();
    let _ = send.send_blocking(Output::Closed);
}

fn write_input(mut writer: Box<dyn Write + Send>, shared: &Shared, writer_drop: WriterDrop) {
    loop {
        let data = {
            let mut state = shared.lock();
            loop {
                if state.drop_writer {
                    drop(state);
                    drop(writer);
                    return;
                }
                if state.close_asked.is_some()
                    && (writer_drop == WriterDrop::AtClose || state.reaped)
                {
                    drop(state);
                    drop(writer);
                    return;
                }
                if state.close_asked.is_none()
                    && let Some(data) = state.input.pop_front()
                {
                    break data;
                }
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        // Blocking: nothing wakes this while the program reads nothing.
        if writer.write_all(&data).is_err() {
            return;
        }
    }
}

fn wait_for_end(
    mut child: Box<dyn Child + Send + Sync>,
    shell: u32,
    shared: &Shared,
    ended: &Sender<String>,
) {
    let mut reaped = false;
    let mut groups: Vec<u32> = Vec::new();
    let (mut hung_up, mut killed) = (false, false);
    let mut pause = Duration::from_millis(1);
    loop {
        if !reaped && let Ok(Some(status)) = child.try_wait() {
            reaped = true;
            shared.lock().reaped = true;
            shared.changed.notify_all();
            let _ = ended.try_send(format!("{status}"));
        }
        let state = shared.lock();
        let Some(asked) = state.close_asked else {
            let (_state, waited) = shared
                .changed
                .wait_timeout(state, pause)
                .unwrap_or_else(PoisonError::into_inner);
            pause = next_pause(pause, waited.timed_out());
            continue;
        };
        let (output_ended, foreground) = (state.output_ended, state.foreground);
        drop(state);
        if !hung_up {
            hung_up = true;
            groups = foreground.into_iter().collect();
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
    if !reaped {
        let _ = child.wait();
        shared.lock().reaped = true;
        shared.changed.notify_all();
    }
}

fn next_pause(pause: Duration, timed_out: bool) -> Duration {
    match timed_out {
        true => (pause * 2).min(Duration::from_millis(50)),
        false => Duration::from_millis(1),
    }
}
