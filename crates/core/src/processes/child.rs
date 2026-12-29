//! One process and its threads.

use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
    thread,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};

use super::{GRACE, Inner, KEPT, MAX_WAITING, PART, PIPE_GRACE, Plan, cannot_start, terminal};
use crate::{
    api::{errors::ApiError, processes::ProcessOutput},
    error::ErrorCode,
    id::ContributionId,
    lock,
};

/// The stack of a thread of a process: they keep their buffers on the heap.
const STACK: usize = 256 * 1024;

/// How long a refused signal waits for the next try.
const KILL_RETRY: Duration = Duration::from_millis(10);

/// How long a process that is not a terminal has after `SIGTERM` before `SIGKILL`: a program that ends at once
/// on it ends (review A, findings 3 and 4; docs/decisions/0062).
pub(super) const TERM_GRACE: Duration = Duration::from_millis(300);

/// The same when the application quits, within the time GPUI gives its end.
pub(super) const QUIT_TERM_GRACE: Duration = Duration::from_millis(30);

/// The same for a process a plugin asked to let finish (`processes.finish-before-leaving`, every write of `git`),
/// also when the application quits: `git` removes its `index.lock` on `SIGTERM`, but on a busy machine (a build,
/// the agents of security) it may not run for hundreds of milliseconds, and `SIGKILL` then left the lock behind
/// (review C of stage 3, the race of `index.lock`; docs/decisions/0064). Nobody waits for this time: the signal
/// goes at once, the user works on; the operation that ran the process is over when the process is. When the
/// application quits before this time, the process finishes alone.
pub(super) const WRITE_TERM_GRACE: Duration = Duration::from_secs(5);

/// The times between the soft signal and the hard one, which a process takes when it is made: the ones above, or
/// others in the tests of the core.
#[derive(Clone, Copy, Debug)]
pub(super) struct Timing {
    pub(super) term_grace: Duration,
    pub(super) quit_term_grace: Duration,
    pub(super) write_term_grace: Duration,
    pub(super) hang_up: Duration,
    pub(super) quit_hang_up: Duration,
}

impl Timing {
    pub(super) const PRODUCT: Self = Self {
        term_grace: TERM_GRACE,
        quit_term_grace: QUIT_TERM_GRACE,
        write_term_grace: WRITE_TERM_GRACE,
        hang_up: terminal::HANG_UP,
        quit_hang_up: terminal::QUIT_HANG_UP,
    };
}

/// How often the end of a process is looked for when nothing else says that it may have come.
const LONGEST_PAUSE: Duration = Duration::from_millis(50);

/// How old a process that has said nothing must be before it gets a signal. A signal that comes while a
/// program replaces itself with another one (`exec`) hangs for 12 s on this kind of machine, and the process
/// cannot be ended until then by anyone (docs/plans/stage-0/report-lsp.md,
/// docs/plans/stage-2a/report-step-1-flaky-tests.md). A program does that when it starts — `/bin/sh` starts
/// the shell of the system, `env` the program it names — and often right after its first words, as a script
/// that prints and runs its last command in its own place. So the signal waits `GRACE` after the first byte of
/// output, or until the process is this old: the age alone was not enough on a busy machine, where a process
/// may not even have run in its first `GRACE`.
const SILENCE: Duration = Duration::from_millis(500);

/// The same when the application quits: shorter than the 200 ms GPUI gives its end, so that a silent program
/// still ends with it.
const QUIT_SILENCE: Duration = Duration::from_millis(150);

pub(super) struct Child {
    pub(super) number: u32,
    pub(super) contribution: ContributionId,
    /// The program as the command wrote it, and the third-party plugin that started it: it runs while a person
    /// allows it (docs/decisions/0084).
    pub(super) program: String,
    pub(super) plugin: Option<String>,
    /// The pseudoterminal of a process that has one (`process-command.terminal`).
    pub(super) terminal: Option<terminal::Terminal>,
    started: Instant,
    timing: Timing,
    shared: Mutex<Shared>,
    /// Wakes the thread that waits for the end: a signal is asked for, an output has ended.
    waiter: Condvar,
    /// Wakes the thread that writes the input.
    writer: Condvar,
    /// Wakes the threads that read the outputs: there is room again.
    readers: Condvar,
    /// Closed when the process is gone; nothing is sent.
    ended: (Sender<()>, Receiver<()>),
}

#[derive(Default)]
struct Shared {
    input: VecDeque<Vec<u8>>,
    /// The bytes in `input` and the ones being written.
    waiting: usize,
    /// `close-input`: the input is closed once the queue is written.
    input_closing: bool,
    /// The input is closed or broken, or the process has ended: nothing more is written.
    input_gone: bool,
    /// The standard output and the error output.
    outputs: [Output; 2],
    /// Which output `read` looks at first: the one it did not give last time.
    error_first: bool,
    /// The code, once the process has ended; absent in it when it was killed.
    exit: Option<Option<i32>>,
    /// Both outputs ended, or a process that holds them did not let them go in time.
    outputs_waited: bool,
    /// `exited` was given to the plugin.
    reported: bool,
    /// When the signal is to be sent.
    kill_at: Option<Instant>,
    /// When the process wrote something or closed an output for the first time ([`SILENCE`]).
    spoke_at: Option<Instant>,
    /// The application quits: the signal does not wait as long ([`QUIT_SILENCE`]).
    is_quitting: bool,
    /// The system accepted the signal.
    killed: bool,
    /// A terminal that was hung up, or another process that got `SIGTERM`: its groups, which get `SIGKILL` at
    /// `kill_at` unless that was sent.
    hung_up: Option<HungUp>,
    /// The one `read` that waits.
    reader: Option<Waker>,
    /// What the plugin said the process does, which is waited for before the project closes or the
    /// application quits (`processes.finish-before-leaving`).
    finishing: Option<crate::api::texts::Message>,
}

struct HungUp {
    groups: Vec<u32>,
    killed: bool,
}

#[derive(Default)]
struct Output {
    kept: VecDeque<u8>,
    ended: bool,
}

impl Shared {
    /// After a kill and after the end nothing of the outputs is kept any more.
    fn discards(&self) -> bool {
        self.kill_at.is_some() || self.reported
    }

    fn wake_reader(&mut self) {
        if let Some(reader) = self.reader.take() {
            reader.wake();
        }
    }
}

impl Child {
    fn new(
        number: u32,
        plan: &Plan,
        terminal: Option<terminal::Terminal>,
        started: Instant,
        timing: Timing,
    ) -> Self {
        Self {
            number,
            contribution: plan.contribution,
            program: plan.written.clone(),
            plugin: plan.third_party.clone(),
            terminal,
            started,
            timing,
            shared: Mutex::default(),
            waiter: Condvar::new(),
            writer: Condvar::new(),
            readers: Condvar::new(),
            ended: async_channel::bounded(1),
        }
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        lock(&self.shared)
    }

    /// How much of an output the core keeps now.
    #[cfg(test)]
    pub(super) fn kept(&self, which: usize) -> usize {
        self.shared().outputs[which].kept.len()
    }

    /// The exit code of a process that has ended; none when it was killed.
    pub(super) fn exit_code(&self) -> Option<i32> {
        self.shared().exit.flatten()
    }

    pub(super) fn has_ended(&self) -> bool {
        self.ended.0.is_closed()
    }

    pub(super) fn ended(&self) -> Receiver<()> {
        self.ended.1.clone()
    }

    /// The process is to finish before the project closes or the application quits; a terminal is not.
    pub(super) fn finish_before_leaving(&self, doing: crate::api::texts::Message) {
        if self.terminal.is_none() {
            self.shared().finishing = Some(doing);
        }
    }

    /// The process is not to finish before leaving after all: the application quits, and it is not a built-in
    /// plugin's.
    pub(super) fn forget_finishing(&self) {
        self.shared().finishing = None;
    }

    /// What the process does, while it runs and is to finish before leaving.
    pub(super) fn finishing(&self) -> Option<crate::api::texts::Message> {
        let doing = self.shared().finishing.clone()?;
        (!self.has_ended()).then_some(doing)
    }

    pub(super) fn write(&self, data: Vec<u8>) -> Result<(), ApiError> {
        let mut shared = self.shared();
        if shared.input_gone || shared.input_closing || shared.kill_at.is_some() {
            return Err(super::not_running(
                self.number,
                "the process has ended or its input is closed",
                "a process that reads its input",
                "read the output until `exited` says that it has ended",
            ));
        }
        if shared.waiting > MAX_WAITING {
            return Err(ErrorCode::ProcessesQueueFull.error(
                format!("process {}", self.number),
                format!("{} bytes wait to be written", shared.waiting),
                "a process that reads its input",
                "kill the process and start it again",
            ));
        }
        shared.waiting += data.len();
        shared.input.push_back(data);
        self.writer.notify_one();
        Ok(())
    }

    pub(super) fn close_input(&self) {
        self.shared().input_closing = true;
        self.writer.notify_one();
    }

    /// Returns at once: the thread that waits for the end sends the signal.
    pub(super) fn kill(&self) {
        self.kill_after(Duration::ZERO);
    }

    /// The contribution is gone: the input is closed, 50 ms later the signal, or later for a process that is
    /// still starting ([`SILENCE`]). A terminal is hung up without the end of its input: Ctrl+D would end a shell
    /// that does not pass `SIGHUP` on to its jobs, and a project that closes would leave them running where a tab
    /// that closes ends them (review C of stage 3; docs/decisions/0064).
    pub(super) fn end(&self) {
        if self.terminal.is_none() {
            self.close_input();
        }
        self.kill_after(GRACE);
    }

    /// The application quits: as [`Child::end`], within the time GPUI gives its end ([`QUIT_SILENCE`]).
    pub(super) fn quit(&self) {
        self.shared().is_quitting = true;
        self.end();
    }

    fn kill_after(&self, delay: Duration) {
        let mut shared = self.shared();
        if shared.exit.is_some() {
            return;
        }
        let at = Instant::now() + delay;
        if shared.kill_at.is_none_or(|planned| at < planned) {
            shared.kill_at = Some(at);
        }
        if delay.is_zero() {
            shared.input_gone = true;
            shared.input.clear();
            shared.waiting = 0;
            for output in &mut shared.outputs {
                output.kept.clear();
            }
            self.writer.notify_one();
            self.readers.notify_all();
        }
        self.waiter.notify_one();
    }

    /// The next part of an output, `exited` after everything, `None` after `exited`.
    pub(super) fn poll_read(&self, cx: &mut Context<'_>) -> Poll<Option<ProcessOutput>> {
        let mut shared = self.shared();
        if shared.reported {
            return Poll::Ready(None);
        }
        let order = if shared.error_first { [1, 0] } else { [0, 1] };
        for which in order {
            let kept = &mut shared.outputs[which].kept;
            if kept.is_empty() {
                continue;
            }
            let part: Vec<u8> = kept.drain(..kept.len().min(PART)).collect();
            shared.error_first = which == 0;
            self.readers.notify_all();
            return Poll::Ready(Some(match which {
                0 => ProcessOutput::Standard(part),
                _ => ProcessOutput::Error(part),
            }));
        }
        if let Some(code) = shared.exit
            && shared.outputs_waited
        {
            shared.reported = true;
            self.readers.notify_all();
            let code = if shared.killed { None } else { code };
            return Poll::Ready(Some(ProcessOutput::Exited(code)));
        }
        shared.reader = Some(cx.waker().clone());
        Poll::Pending
    }

    /// The input, written by a thread of its own. A pseudoterminal is not closed by the end of the input:
    /// its program gets `end_of_input` instead, as when the user presses Ctrl+D.
    fn write_input(&self, mut pipe: impl Write, end_of_input: Option<u8>) {
        loop {
            let data = {
                let mut shared = self.shared();
                loop {
                    if shared.input_gone {
                        return;
                    }
                    if let Some(data) = shared.input.pop_front() {
                        break data;
                    }
                    if shared.input_closing {
                        shared.input_gone = true;
                        drop(shared);
                        if let Some(end) = end_of_input {
                            let _ = pipe.write_all(&[end]).and_then(|()| pipe.flush());
                        }
                        // Dropping the pipe closes it.
                        return;
                    }
                    shared = wait(&self.writer, shared);
                }
            };
            let written = pipe.write_all(&data).and_then(|()| pipe.flush());
            let mut shared = self.shared();
            shared.waiting = shared.waiting.saturating_sub(data.len());
            if written.is_err() {
                // The process does not read any more: it has ended or closed its input.
                shared.input_gone = true;
                shared.input.clear();
                shared.waiting = 0;
                return;
            }
        }
    }

    /// An output, read by a thread of its own. While the plugin does not take what is kept, nothing more
    /// is read, and the process waits.
    fn read_output(&self, which: usize, mut pipe: impl Read) {
        let mut part = vec![0; PART];
        loop {
            let room = {
                let mut shared = self.shared();
                loop {
                    if shared.discards() {
                        break PART;
                    }
                    let kept = shared.outputs[which].kept.len();
                    if kept < KEPT {
                        break (KEPT - kept).min(PART);
                    }
                    shared = wait(&self.readers, shared);
                }
            };
            let read = match pipe.read(&mut part[..room]) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let mut shared = self.shared();
            if shared.spoke_at.is_none() {
                shared.spoke_at = Some(Instant::now());
                // A signal that waits for this has another time now.
                self.waiter.notify_one();
            }
            if !shared.discards() {
                shared.outputs[which].kept.extend(&part[..read]);
                shared.wake_reader();
            }
        }
        let mut shared = self.shared();
        shared.outputs[which].ended = true;
        shared.spoke_at.get_or_insert_with(Instant::now);
        shared.wake_reader();
        self.waiter.notify_one();
    }

    /// Waits for the end of the process and sends it the signal when it is asked for. The thread that does
    /// this is the only one that calls `kill`: the call may hang for seconds (AR-4).
    fn wait_for_end(&self, process: &mut std::process::Child) {
        let mut pause = Duration::from_millis(1);
        let code = loop {
            if self.has_exited(process) {
                // What a process that got `SIGTERM` started cleans up too, such as the `git merge` of a
                // `git pull` that removes its `index.lock`: the rest of the grace, while the group is there.
                self.wait_for_the_group();
                // The groups of a terminal that was hung up get the rest before its number is free: a job that
                // ignores `SIGHUP` does not outlive it.
                self.finish_hang_up(process);
                match process.try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => {}
                    // It cannot be waited for: whatever it does, it is not ours any more.
                    Err(_) => break None,
                }
            }
            let shared = self.shared();
            let now = Instant::now();
            let mut until = now + pause;
            if let Some(at) = shared.kill_at
                && !shared.killed
            {
                let silence = match shared.is_quitting {
                    true => QUIT_SILENCE,
                    false => SILENCE,
                };
                let due = signal_at(at, self.started, shared.spoke_at, silence);
                if now >= due {
                    drop(shared);
                    if self.terminal.is_some() {
                        self.hang_up();
                        continue;
                    }
                    self.terminate(process);
                    continue;
                }
                until = until.min(due);
            } else if let Some(at) = shared.kill_at
                && shared
                    .hung_up
                    .as_ref()
                    .is_some_and(|hung_up| !hung_up.killed)
            {
                // The second signal: `SIGKILL` after `SIGHUP` of a terminal or `SIGTERM` of another process.
                if now >= at {
                    drop(shared);
                    self.finish_hang_up(process);
                    continue;
                }
                until = until.min(at);
            }
            let timeout = until.saturating_duration_since(now);
            let (_shared, waited) = self
                .waiter
                .wait_timeout(shared, timeout)
                .unwrap_or_else(PoisonError::into_inner);
            // Something happened: look at once, then less and less often.
            pause = match waited.timed_out() {
                true => (pause * 2).min(LONGEST_PAUSE),
                false => Duration::from_millis(1),
            };
        };
        {
            let mut shared = self.shared();
            shared.exit = Some(code);
            shared.input_gone = true;
            shared.input.clear();
            shared.waiting = 0;
            self.writer.notify_one();
            // A process it started may still hold the outputs.
            let deadline = Instant::now() + PIPE_GRACE;
            while !shared.outputs.iter().all(|output| output.ended) {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                shared = self
                    .waiter
                    .wait_timeout(shared, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
            shared.outputs_waited = true;
            shared.wake_reader();
        }
        self.ended.0.close();
    }
}

impl Child {
    /// Whether the process has ended. A terminal, and a process that got `SIGTERM`, is not waited for here: its
    /// number and the number of its group stay its own until the groups got their signals
    /// ([`terminal::has_exited`]).
    fn has_exited(&self, process: &mut std::process::Child) -> bool {
        #[cfg(unix)]
        if self.terminal.is_some() || self.shared().hung_up.is_some() {
            return terminal::has_exited(process);
        }
        !matches!(process.try_wait(), Ok(None))
    }

    /// After the end of a process that is not a terminal and got `SIGTERM`: waits until its group is gone or
    /// its `SIGKILL` is due, so that the rest of the group cleans up too.
    fn wait_for_the_group(&self) {
        #[cfg(unix)]
        {
            if self.terminal.is_some() {
                return;
            }
            let (groups, due) = {
                let shared = self.shared();
                match (&shared.hung_up, shared.kill_at) {
                    (Some(hung_up), Some(due)) if !hung_up.killed => (hung_up.groups.clone(), due),
                    _ => return,
                }
            };
            let is_there = |group: u32| {
                i32::try_from(group)
                    .ok()
                    .and_then(rustix::process::Pid::from_raw)
                    .is_some_and(|group| rustix::process::test_kill_process_group(group).is_ok())
            };
            while Instant::now() < due && groups.iter().any(|group| is_there(*group)) {
                thread::sleep(Duration::from_millis(2));
            }
        }
    }

    /// The end of a process that is not a terminal: `SIGTERM` to its group now, so that a program such as `git`
    /// removes its locks and ends; `SIGKILL` to the group [`TERM_GRACE`] later ([`WRITE_TERM_GRACE`] for a process to
    /// finish before leaving), or when the process has ended,
    /// so that nothing it started outlives it (review A, findings 3 and 4).
    fn terminate(&self, process: &mut std::process::Child) {
        #[cfg(unix)]
        {
            let groups = vec![process.id()];
            let sent = terminal::signal_groups(&groups, rustix::process::Signal::TERM);
            let mut shared = self.shared();
            if sent.is_err() {
                // Refused: another try soon.
                shared.kill_at = Some(Instant::now() + KILL_RETRY);
                return;
            }
            shared.killed = true;
            let grace = match (shared.finishing.is_some(), shared.is_quitting) {
                (true, _) => self.timing.write_term_grace,
                (false, true) => self.timing.quit_term_grace,
                (false, false) => self.timing.term_grace,
            };
            shared.kill_at = Some(Instant::now() + grace);
            shared.hung_up = Some(HungUp {
                groups,
                killed: false,
            });
        }
        #[cfg(not(unix))]
        {
            let sent = kill_group(process);
            let mut shared = self.shared();
            match sent {
                Ok(()) => shared.killed = true,
                Err(_) => shared.kill_at = Some(Instant::now() + KILL_RETRY),
            }
        }
    }

    /// The end of a terminal: `SIGHUP` to its groups now, `SIGKILL` to the same [`terminal::HANG_UP`] later.
    fn hang_up(&self) {
        let Some(terminal) = &self.terminal else {
            return;
        };
        #[cfg(unix)]
        {
            let groups = terminal.groups();
            // A group that refuses it gets `SIGKILL` with the others: the second signal comes anyway.
            let _ = terminal::signal_groups(&groups, rustix::process::Signal::HUP);
            let mut shared = self.shared();
            shared.killed = true;
            let grace = match shared.is_quitting {
                true => self.timing.quit_hang_up,
                false => self.timing.hang_up,
            };
            shared.kill_at = Some(Instant::now() + grace);
            shared.hung_up = Some(HungUp {
                groups,
                killed: false,
            });
        }
        #[cfg(not(unix))]
        let _ = terminal;
    }

    /// `SIGKILL` to the groups of a terminal that was hung up, once: to the ones that are still in its
    /// session (`terminal::Terminal::session_groups`: a number that ended may belong to another session by now,
    /// finding 15 of the review B); to the group of another process that got `SIGTERM`.
    ///
    /// A shell that left by itself passed `SIGHUP` on to its jobs, except the ones the user let go of
    /// (docs/decisions/0063). One that did not leave in time — busy, a trap that takes long, the short time of the
    /// quit — may not have: then the other groups of its session get `SIGHUP` from the core, so that its plain jobs
    /// end with the tab whatever the shell did; a job of `disown` or `&!` gets it too then, one of `nohup` ignores
    /// it (review C of stage 3, the race of the hang-up; docs/decisions/0064).
    fn finish_hang_up(&self, process: &std::process::Child) {
        let mut shared = self.shared();
        let Some(hung_up) = shared.hung_up.as_mut() else {
            return;
        };
        if hung_up.killed {
            return;
        }
        hung_up.killed = true;
        let groups = hung_up.groups.clone();
        drop(shared);
        #[cfg(unix)]
        let _ = match &self.terminal {
            Some(terminal) => {
                let present = terminal.session_groups();
                if !terminal::has_exited(process) {
                    let others: Vec<u32> = present
                        .iter()
                        .copied()
                        .filter(|group| !groups.contains(group))
                        .collect();
                    let _ = terminal::signal_groups(&others, rustix::process::Signal::HUP);
                }
                let groups = terminal::kept(&present, &groups);
                terminal::signal_groups(&groups, rustix::process::Signal::KILL)
            }
            // A process that is not a terminal got `SIGTERM` for its own group, which it leads (review A).
            None => terminal::signal_groups(&groups, rustix::process::Signal::KILL),
        };
        #[cfg(not(unix))]
        let _ = (groups, process);
    }
}

/// Kills the process where there are no groups: the systems of Unix end the group with [`Child::terminate`].
#[cfg(not(unix))]
fn kill_group(process: &mut std::process::Child) -> io::Result<()> {
    process.kill()
}

/// When a signal that is asked for at `asked` goes to a process that started at `started` and first spoke at
/// `spoke_at`: when it is `GRACE` old at the earliest, and `GRACE` after its first words or when it is
/// `silence` old, whichever comes first ([`SILENCE`]).
fn signal_at(
    asked: Instant,
    started: Instant,
    spoke_at: Option<Instant>,
    silence: Duration,
) -> Instant {
    let silent = started + silence;
    let settled = spoke_at.map_or(silent, |spoke| (spoke + GRACE).min(silent));
    asked.max(started + GRACE).max(settled)
}

fn wait<'a>(condvar: &Condvar, guard: MutexGuard<'a, Shared>) -> MutexGuard<'a, Shared> {
    condvar.wait(guard).unwrap_or_else(PoisonError::into_inner)
}

/// Where the thread that starts the process puts the result for `start`.
#[derive(Clone, Default)]
pub(super) struct Slot(Arc<Mutex<SlotState>>);

#[derive(Default)]
struct SlotState {
    result: Option<Result<u32, ApiError>>,
    /// The call was dropped: a process that starts now is killed.
    abandoned: bool,
    waker: Option<Waker>,
}

impl Slot {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// What `start` waits for; dropping it before the result abandons the process.
    pub(super) fn taken_on_drop(&self, inner: Arc<Inner>) -> Taken {
        Taken {
            slot: self.clone(),
            inner,
            is_taken: false,
        }
    }

    fn deliver(&self, inner: &Inner, result: Result<u32, ApiError>) {
        let mut state = lock(&self.0);
        if state.abandoned {
            drop(state);
            if let Ok(number) = result {
                abandon(inner, number);
            }
            return;
        }
        state.result = Some(result);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }
}

/// A process that nobody got the number of.
fn abandon(inner: &Inner, number: u32) {
    if let Ok(child) = inner.child(number) {
        child.kill();
    }
    inner.forget(number);
}

pub(super) struct Taken {
    slot: Slot,
    inner: Arc<Inner>,
    is_taken: bool,
}

impl Taken {
    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Result<u32, ApiError>> {
        let mut state = lock(&self.slot.0);
        match state.result.take() {
            Some(result) => {
                self.is_taken = true;
                Poll::Ready(result)
            }
            None => {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        if self.is_taken {
            return;
        }
        let mut state = lock(&self.slot.0);
        state.abandoned = true;
        let started = state.result.take();
        drop(state);
        if let Some(Ok(number)) = started {
            abandon(&self.inner, number);
        }
    }
}

/// Starts the thread that starts the process.
pub(super) fn start(inner: Arc<Inner>, plan: Plan, slot: Slot) -> io::Result<()> {
    thread::Builder::new()
        .name("process".into())
        .stack_size(STACK)
        .spawn(move || run(&inner, plan, &slot))
        .map(drop)
}

fn run(inner: &Arc<Inner>, plan: Plan, slot: &Slot) {
    let mut plan = plan;
    inner.give_user_path(&mut plan);
    let program = match inner.find(&plan) {
        Ok(program) => program,
        Err(error) => return slot.deliver(inner, Err(error)),
    };
    if !plan.directory.is_dir() {
        let message = format!("there is no directory {}", plan.directory.display());
        return slot.deliver(inner, Err(cannot_start(&plan.place, message)));
    }
    if let Some(size) = plan.terminal {
        return run_in_terminal(inner, plan, slot, &program, size);
    }
    let mut command = Command::new(&program);
    command
        .args(&plan.arguments)
        .current_dir(&plan.directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in &plan.environment {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // A group of its own: the signal of `kill` reaches what the program started too
        // (docs/decisions/0051).
        command.process_group(0);
        if let Some(argv0) = &plan.argv0 {
            command.arg0(argv0);
        }
    }
    let mut process = match command.spawn() {
        Ok(process) => process,
        Err(error) => return slot.deliver(inner, Err(spawn_error(&plan.place, &program, &error))),
    };
    let started = Instant::now();
    let pipes = (
        process.stdin.take(),
        process.stdout.take(),
        process.stderr.take(),
    );
    let timing = inner.timing();
    let child = inner.register(|number| Arc::new(Child::new(number, &plan, None, started, timing)));
    let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
        child.kill();
        let message = "the process has no pipes".to_owned();
        slot.deliver(inner, Err(cannot_start(&plan.place, message)));
        inner.forget(child.number);
        return child.wait_for_end(&mut process);
    };
    let threads = [
        spawn_with(&child, "process-stdin", move |child| {
            child.write_input(stdin, None);
        }),
        spawn_with(&child, "process-stdout", move |child| {
            child.read_output(0, stdout);
        }),
        spawn_with(&child, "process-stderr", move |child| {
            child.read_output(1, stderr);
        }),
    ];
    if let Some(Err(error)) = threads.into_iter().find(Result::is_err) {
        child.kill();
        let message = format!("no thread for it: {error}");
        slot.deliver(inner, Err(cannot_start(&plan.place, message)));
        inner.forget(child.number);
        return child.wait_for_end(&mut process);
    }
    slot.deliver(inner, Ok(child.number));
    child.wait_for_end(&mut process);
    // Its turn is free before the plugin hears that the program is gone: it may start the next one at once.
    drop(plan);
    inner.tell_end(&child);
}

/// A program in a pseudoterminal: one output, the input is typing, the end is a hang-up.
#[cfg(unix)]
fn run_in_terminal(
    inner: &Arc<Inner>,
    plan: Plan,
    slot: &Slot,
    program: &Path,
    size: crate::api::processes::TerminalSize,
) {
    let spawned = terminal::spawn(
        program,
        &plan.arguments,
        &plan.directory,
        &plan.environment,
        plan.argv0.as_deref(),
        size,
    );
    let (terminal, ends, mut process) = match spawned {
        Ok(spawned) => spawned,
        Err(error) => return slot.deliver(inner, Err(spawn_error(&plan.place, program, &error))),
    };
    let started = Instant::now();
    let end_of_input = terminal.end_of_input();
    let child = inner.register(|number| {
        let timing = inner.timing();
        Arc::new(Child::new(number, &plan, Some(terminal), started, timing))
    });
    // Both outputs of the program are on the screen: the error output of the service is never used.
    child.shared().outputs[1].ended = true;
    let terminal::Ends { reading, writing } = ends;
    let threads = [
        spawn_with(&child, "process-pty-write", move |child| {
            child.write_input(&*writing, Some(end_of_input));
        }),
        spawn_with(&child, "process-pty-read", move |child| {
            child.read_output(0, &*reading);
        }),
    ];
    if let Some(Err(error)) = threads.into_iter().find(Result::is_err) {
        child.kill();
        let message = format!("no thread for it: {error}");
        slot.deliver(inner, Err(cannot_start(&plan.place, message)));
        inner.forget(child.number);
        return child.wait_for_end(&mut process);
    }
    slot.deliver(inner, Ok(child.number));
    child.wait_for_end(&mut process);
    // Its turn is free before the plugin hears that the program is gone: it may start the next one at once.
    drop(plan);
    inner.tell_end(&child);
}

/// Windows: the pseudoterminal of the system (ConPTY) is not there yet (docs/decisions/0050).
#[cfg(not(unix))]
fn run_in_terminal(
    inner: &Arc<Inner>,
    plan: Plan,
    slot: &Slot,
    _program: &Path,
    _size: crate::api::processes::TerminalSize,
) {
    let message =
        "this build has no pseudoterminals on this system: a terminal needs macOS or Linux";
    slot.deliver(inner, Err(cannot_start(&plan.place, message.to_owned())));
}

fn spawn_with(
    child: &Arc<Child>,
    name: &str,
    work: impl FnOnce(&Child) + Send + 'static,
) -> io::Result<()> {
    let child = child.clone();
    thread::Builder::new()
        .name(name.into())
        .stack_size(STACK)
        .spawn(move || work(&child))
        .map(drop)
}

fn spawn_error(place: &str, program: &Path, error: &io::Error) -> ApiError {
    let message = match error.kind() {
        io::ErrorKind::NotFound => format!("there is no program {}", program.display()),
        io::ErrorKind::PermissionDenied => {
            format!("the system does not let {} run: {error}", program.display())
        }
        _ => format!("the system cannot start {}: {error}", program.display()),
    };
    cannot_start(place, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REL-1: the signal waits `GRACE` after the first words of a process, and for a silent one until it is
    /// `SILENCE` old, `QUIT_SILENCE` when the application quits; never longer, and a signal asked for later goes
    /// then. The old rule, `GRACE` for every process, signalled programs that were still starting on a busy
    /// machine (the 12 s of `kill`).
    #[test]
    fn rel1_a_process_gets_its_signal_once_it_is_past_its_start() {
        let started = Instant::now();
        let after = |millis| started + Duration::from_millis(millis);
        let at = |spoke_at| signal_at(started, started, spoke_at, SILENCE);
        assert_eq!(at(None), started + SILENCE, "silent");
        assert_eq!(at(Some(after(10))), after(10) + GRACE);
        assert_eq!(at(Some(after(0))), started + GRACE);
        assert_eq!(
            at(Some(after(490))),
            started + SILENCE,
            "late words do not delay it more"
        );
        let quitting = signal_at(started, started, None, QUIT_SILENCE);
        assert_eq!(quitting, started + QUIT_SILENCE);
        let later = after(1000);
        assert_eq!(signal_at(later, started, None, SILENCE), later);
        assert_eq!(signal_at(later, started, Some(after(10)), SILENCE), later);
        assert!(GRACE < QUIT_SILENCE && QUIT_SILENCE < SILENCE);
        // The end of the application: GPUI waits 200 ms for the programs to end.
        assert!(QUIT_SILENCE < Duration::from_millis(200));
    }
}
