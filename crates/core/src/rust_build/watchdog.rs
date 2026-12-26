//! The watchdog of a build (docs/decisions/0124, decision 7; 0127, 0135): the command runs in a process group of its
//! own, and the whole group — `cargo`, `rustc`, the linkers — is stopped when it used more of the processor than the
//! time of the limits, when it ran longer on the clock than their wall time, when the resident memory of the group
//! together is more than their memory, when a person stops it, or when the application quits. The time is the one of
//! the processor, not of the clock: a build of a few seconds on a computer busy with other work takes minutes on the
//! clock and the same seconds of the processor, and a constant whose evaluation never ends burns the processor all
//! the while (docs/decisions/0135). A source can keep the compiler going without end (a constant whose evaluation loops) or make it
//! eat the memory of the machine (a recursion of macros: 10 GiB in 12 s); neither the flags nor the sandbox stop that.
//!
//! The memory and the time of the processor are what `/bin/ps` says of each process of the group, ten times a second:
//! without the rights of an administrator, the program of the system at its path. Shared pages of libraries count once
//! for each process, so the sum is the most it can be. The time of a process that ended is the last one seen of it.
//!
//! An application that is killed looks at nothing any more, so the group is led by a guard, a shell of the system that
//! ends the group when the application is gone ([`Guard`]).

use std::{
    collections::BTreeMap,
    io::Read,
    os::unix::process::CommandExt as _,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crate::lock;

/// What a build may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The time of the processor of the whole group, every process of it together.
    pub time: Duration,
    /// The time on the clock: what a build that gets no processor — the computer busy, a process that waits — may
    /// take at most.
    pub wall: Duration,
    /// Bytes of resident memory of the whole group.
    pub memory: u64,
}

/// The limits the owner chose (docs/decisions/0124): 60 s and 1 GiB for the whole group — the 60 s of the processor
/// (docs/decisions/0135) —, and 10 minutes on the clock.
pub const LIMITS: Limits = Limits {
    time: Duration::from_secs(60),
    wall: Duration::from_secs(600),
    memory: 1024 * 1024 * 1024,
};

/// How often the group is looked at.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// How long the end of a group stopped by a signal is waited for.
const GONE_WITHIN: Duration = Duration::from_secs(5);

/// What one stream of a build may keep: more is not read into memory.
const MOST_OUTPUT: usize = 32 * 1024 * 1024;

/// Why a build was stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// It used more of the processor than its limit: the limit.
    Time(Duration),
    /// It ran longer on the clock than its wall time, whatever it used of the processor: the limit.
    Wall(Duration),
    /// Its group took more memory than its limit: what the group had when it was stopped, in bytes.
    Memory(u64),
    /// A person stopped it.
    Person,
    /// The application quit.
    Quit,
}

/// What stops a build from outside: the button of its operation, the end of the application. A clone is the same.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<StopInner>);

#[derive(Debug, Default)]
struct StopInner {
    stopped: AtomicBool,
    by_person: AtomicBool,
    /// The group, once it runs; 0 before.
    group: AtomicU64,
}

/// What ends a build when the application cannot: `SIGKILL`, a crash. The shell leads the group and waits for the end of
/// its input, which the system closes together with the application. The application has a group of its own, so whoever
/// ends that one does not end the guard.
struct Guard<'a> {
    shell: Child,
    stop: &'a Stop,
}

/// Its name is what a person sees in the list of the processes.
const GUARD: [&str; 3] = [
    "-c",
    r#"trap "" HUP INT TERM; read -r line; kill -KILL 0"#,
    "webcyclone-build-guard",
];

impl<'a> Guard<'a> {
    fn start(stop: &'a Stop) -> std::io::Result<Self> {
        let mut command = Command::new("/bin/sh");
        command
            .args(GUARD)
            .env_clear()
            .current_dir("/")
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let shell = command.spawn()?;
        Ok(Self { shell, stop })
    }

    fn group(&self) -> u32 {
        self.shell.id()
    }
}

impl Drop for Guard<'_> {
    /// The number of the group is nobody else's until its leader is waited for.
    fn drop(&mut self) {
        self.stop.0.group.store(0, Ordering::SeqCst);
        kill_group(u64::from(self.group()));
        let _ = self.shell.wait();
    }
}

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// A person stops the build: its group is ended now.
    pub fn by_person(&self) {
        self.0.by_person.store(true, Ordering::SeqCst);
        self.stop();
    }

    fn stop(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        kill_group(self.0.group.load(Ordering::SeqCst));
    }

    fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    /// Why a build that has not started its command yet is to end, if it is: a person stopped it, or the application
    /// quits.
    pub(super) fn stopped(&self) -> Option<Stopped> {
        if lock(&RUNNING).quitting {
            return Some(Stopped::Quit);
        }
        self.is_stopped().then(|| self.why())
    }

    fn why(&self) -> Stopped {
        match self.0.by_person.load(Ordering::SeqCst) {
            true => Stopped::Person,
            false => Stopped::Quit,
        }
    }
}

/// The builds that run in the process, by number, and whether it quits: what [`quit`] stops.
#[derive(Default)]
struct Running {
    builds: BTreeMap<u64, Stop>,
    next: u64,
    quitting: bool,
}

static RUNNING: LazyLock<Mutex<Running>> = LazyLock::new(Mutex::default);

/// The application quits: every build that runs is stopped now — its group gets `SIGKILL` on this thread, nobody waits
/// —, and none starts from now on.
pub fn quit() {
    let builds: Vec<Stop> = {
        let mut running = lock(&RUNNING);
        running.quitting = true;
        running.builds.values().cloned().collect()
    };
    for build in builds {
        build.stop();
    }
}

/// The application starts: builds may run (tests start and quit the application several times in a process).
pub fn begin() {
    lock(&RUNNING).quitting = false;
}

/// The builds that run now.
pub fn running() -> usize {
    lock(&RUNNING).builds.len()
}

/// How a command under the watchdog ended.
#[derive(Debug)]
pub(super) struct Watched {
    /// `None` when it was stopped: then `stopped` says why.
    pub(super) status: Option<ExitStatus>,
    pub(super) stopped: Option<Stopped>,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) took: Duration,
    /// The time of the processor the group used, every process of it together.
    pub(super) processor: Duration,
    /// The most resident memory of the group at a look, in bytes.
    pub(super) peak_memory: u64,
    /// The most processes of the group at a look.
    pub(super) most_processes: usize,
    /// The processes of the group after its end, without the guard: none expected.
    pub(super) left: usize,
}

/// Runs `command` in the process group of a [`Guard`] until it ends or is stopped; reads its output on threads of its
/// own. Blocks: for a thread that may wait.
pub(super) fn watch(mut command: Command, limits: Limits, stop: &Stop) -> std::io::Result<Watched> {
    let number = {
        let mut running = lock(&RUNNING);
        if running.quitting {
            return Err(std::io::Error::other("the application is quitting"));
        }
        running.next += 1;
        let number = running.next;
        running.builds.insert(number, stop.clone());
        number
    };
    let _registered = Unregister(number);
    let guard = Guard::start(stop)?;
    let group = guard.group();
    command
        .process_group(i32::try_from(group).map_err(std::io::Error::other)?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn()?;
    stop.0.group.store(u64::from(group), Ordering::SeqCst);
    // Stopped before the group was known: it is ended now.
    if stop.is_stopped() {
        kill_group(u64::from(group));
    }
    let stdout = reader(child.stdout.take());
    let stderr = reader(child.stderr.take());
    let (mut peak_memory, mut most_processes) = (0, 0);
    // The time of each process of the group, the last seen: a process that ended keeps what it used.
    let mut used: BTreeMap<u32, Duration> = BTreeMap::new();
    let mut stopped = None;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if stop.is_stopped() {
            stopped = Some(stop.why());
        }
        let look = group_look(group);
        peak_memory = peak_memory.max(look.memory);
        most_processes = most_processes.max(look.processes);
        for (pid, time) in look.times {
            let seen = used.entry(pid).or_default();
            *seen = (*seen).max(time);
        }
        let memory = look.memory;
        if stopped.is_none() && used.values().sum::<Duration>() > limits.time {
            stopped = Some(Stopped::Time(limits.time));
        }
        if stopped.is_none() && started.elapsed() > limits.wall {
            stopped = Some(Stopped::Wall(limits.wall));
        }
        if stopped.is_none() && memory > limits.memory {
            stopped = Some(Stopped::Memory(memory));
        }
        if stopped.is_some() {
            kill_group(u64::from(group));
            let _ = child.wait();
            break None;
        }
        thread::sleep(LOOK_EVERY);
    };
    // Stopped from outside: its group got `SIGKILL` at once, and the command may have ended of it before the loop saw
    // the stop.
    let (status, stopped) = match stopped {
        None if stop.is_stopped() => (None, Some(stop.why())),
        stopped => (status, stopped),
    };
    let took = started.elapsed();
    // What the command left in its group goes with it.
    kill_group(u64::from(group));
    let left = wait_gone(&mut child, group);
    Ok(Watched {
        status,
        stopped,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
        took,
        processor: used.values().sum(),
        peak_memory,
        most_processes,
        left,
    })
}

struct Unregister(u64);

impl Drop for Unregister {
    fn drop(&mut self) {
        lock(&RUNNING).builds.remove(&self.0);
    }
}

fn reader(stream: Option<impl Read + Send + 'static>) -> thread::JoinHandle<Vec<u8>> {
    thread::Builder::new()
        .name("build output".into())
        .spawn(move || {
            let mut kept = Vec::new();
            let Some(mut stream) = stream else {
                return kept;
            };
            let mut buffer = vec![0; 64 * 1024];
            while let Ok(read) = stream.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                // Read to the end, so the command never waits for a full pipe; kept up to the limit.
                let room = MOST_OUTPUT.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..read.min(room)]);
            }
            kept
        })
        .unwrap_or_else(|_| thread::spawn(Vec::new))
}

/// `SIGKILL` to the group; nothing when it is gone or not known yet.
fn kill_group(group: u64) {
    let Ok(group) = i32::try_from(group) else {
        return;
    };
    if let Some(group) = rustix::process::Pid::from_raw(group) {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
}

/// Waits a little until no process of the group is left; returns how many are.
fn wait_gone(child: &mut Child, group: u32) -> usize {
    let _ = child.wait();
    let until = Instant::now() + GONE_WITHIN;
    loop {
        let (left, _) = group_memory(group);
        if left == 0 || Instant::now() >= until {
            return left;
        }
        kill_group(u64::from(group));
        thread::sleep(Duration::from_millis(20));
    }
}

/// The processes of the group and their resident memory together, in bytes, as `/bin/ps` says.
pub(super) fn group_memory(group: u32) -> (usize, u64) {
    let look = group_look(group);
    (look.processes, look.memory)
}

/// What a look at the group finds.
#[derive(Debug, Default)]
pub(super) struct Look {
    pub(super) processes: usize,
    /// Resident, together, in bytes.
    pub(super) memory: u64,
    /// The time of the processor each process used so far, by its pid.
    pub(super) times: Vec<(u32, Duration)>,
}

/// The processes of the group, their memory and the time of the processor of each, as `/bin/ps` says. Its leader is the
/// guard, not the build.
pub(super) fn group_look(group: u32) -> Look {
    let Ok(listed) = Command::new("/bin/ps")
        .args(["-axo", "pid=,pgid=,rss=,stat=,time="])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Look::default();
    };
    let mut look = Look::default();
    let mut kib = 0_u64;
    for line in String::from_utf8_lossy(&listed.stdout).lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [pid, pgid, rss, stat, time, ..] = parts.as_slice() else {
            continue;
        };
        // A zombie has ended: it waits only for its parent to read its end.
        if pgid.parse() != Ok(group) || pid.parse() == Ok(group) || stat.starts_with('Z') {
            continue;
        }
        look.processes += 1;
        kib += rss.parse::<u64>().unwrap_or(0);
        if let (Ok(pid), Some(time)) = (pid.parse(), processor_time(time)) {
            look.times.push((pid, time));
        }
    }
    look.memory = kib * 1024;
    look
}

/// The time of the processor as `ps` writes it: `[[days-]hours:]minutes:seconds.hundredths`.
pub(super) fn processor_time(text: &str) -> Option<Duration> {
    let (days, rest) = match text.split_once('-') {
        Some((days, rest)) => (days.parse::<u64>().ok()?, rest),
        None => (0, text),
    };
    let mut seconds = 0.0_f64;
    for part in rest.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    let seconds = seconds + (days * 86_400) as f64;
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}
