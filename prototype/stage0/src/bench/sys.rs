//! Operating-system facts the bench mode needs: a clock shared with the
//! launching script and the memory footprint of this process.

use std::time::{Duration, Instant};

/// Name of the environment variable in which `scripts/bench.sh` passes the
/// moment just before it started the process: nanoseconds of
/// `CLOCK_UPTIME_RAW`.
pub const T0_ENV: &str = "WEBCYCLONE_BENCH_T0_NS";

/// Nanoseconds of `CLOCK_UPTIME_RAW`, the clock the launching script reads.
#[cfg(target_os = "macos")]
pub fn uptime_ns() -> Option<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid, writable timespec for the duration of the call.
    let status = unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut time) };
    (status == 0).then(|| time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64)
}

#[cfg(not(target_os = "macos"))]
pub fn uptime_ns() -> Option<u64> {
    None
}

/// One reading of the script's clock taken together with an [`Instant`], so
/// any later `Instant` can be placed on the script's clock.
#[derive(Debug, Clone, Copy)]
pub struct ProcessClock {
    instant: Instant,
    uptime_ns: Option<u64>,
}

impl ProcessClock {
    /// Call first thing in `main`: the reading doubles as the "main entered"
    /// mark of the startup measurement.
    pub fn capture() -> Self {
        Self {
            instant: Instant::now(),
            uptime_ns: uptime_ns(),
        }
    }

    /// The moment `main` was entered.
    pub fn main_entered(&self) -> Instant {
        self.instant
    }

    /// Time from the script's mark `t0_ns` to `at`. `None` when the platform
    /// clock is unavailable or `at` lies before the mark.
    pub fn since_t0(&self, t0_ns: u64, at: Instant) -> Option<Duration> {
        elapsed_since_t0(self.uptime_ns?, self.instant, t0_ns, at)
    }
}

fn elapsed_since_t0(
    captured_ns: u64,
    captured_at: Instant,
    t0_ns: u64,
    at: Instant,
) -> Option<Duration> {
    let main_since_t0 = captured_ns.checked_sub(t0_ns)?;
    Some(Duration::from_nanos(main_since_t0) + at.checked_duration_since(captured_at)?)
}

/// Parses the script's start mark from the value of [`T0_ENV`].
pub fn parse_t0(value: Option<&str>) -> Option<u64> {
    value?.trim().parse().ok()
}

/// Memory of this process as Activity Monitor counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footprint {
    /// `phys_footprint` right now, in bytes.
    pub current: u64,
    /// The highest `phys_footprint` over the life of the process, in bytes.
    pub lifetime_max: u64,
}

/// Reads `phys_footprint` of this process. It is the same ledger value that
/// `task_info(TASK_VM_INFO)` returns; `proc_pid_rusage` is used because the
/// `libc` crate has its struct.
pub fn footprint() -> Option<Footprint> {
    footprint_of(std::process::id())
}

/// Reads `phys_footprint` of another process of the same user: the language
/// server the application started.
#[cfg(target_os = "macos")]
pub fn footprint_of(pid: u32) -> Option<Footprint> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the buffer is a properly sized and aligned `rusage_info_v4`,
    // which is what the RUSAGE_INFO_V4 flavor writes.
    let status = unsafe {
        libc::proc_pid_rusage(
            libc::pid_t::try_from(pid).ok()?,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr().cast(),
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: the call succeeded, so the kernel filled the struct.
    let info = unsafe { info.assume_init() };
    Some(Footprint {
        current: info.ri_phys_footprint,
        lifetime_max: info.ri_lifetime_max_phys_footprint,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn footprint_of(_pid: u32) -> Option<Footprint> {
    None
}

/// What the kernel says a process is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    /// Runnable or sleeping: a live process that is not suspended.
    Alive,
    /// Suspended by `SIGSTOP` (`kill -STOP`).
    Stopped,
    /// No such process, or one that has exited: the kernel answers nothing
    /// about a process that only waits to be collected by its parent.
    Gone,
}

impl ProcessState {
    pub fn name(self) -> &'static str {
        match self {
            ProcessState::Alive => "alive",
            ProcessState::Stopped => "stopped",
            ProcessState::Gone => "gone",
        }
    }
}

/// Reads the state of a process from the kernel (`proc_pidinfo`), the same
/// field `ps -o state` shows as `T` for a stopped process.
#[cfg(target_os = "macos")]
pub fn process_state(pid: u32) -> ProcessState {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return ProcessState::Gone;
    };
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the buffer is a properly sized and aligned `proc_bsdinfo`,
    // which is what the PROC_PIDTBSDINFO flavor writes.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    if written != size {
        return ProcessState::Gone;
    }
    // SAFETY: the call reported a full struct.
    let info = unsafe { info.assume_init() };
    match info.pbi_status {
        libc::SSTOP => ProcessState::Stopped,
        libc::SZOMB => ProcessState::Gone,
        _ => ProcessState::Alive,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn process_state(_pid: u32) -> ProcessState {
    ProcessState::Gone
}

/// The signals the bench mode sends to the language server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// `kill -STOP`: the server keeps its pipes but does not run.
    Stop,
    /// `kill -CONT`: undoes [`Signal::Stop`].
    Continue,
}

/// `kill(pid, signal)`. Call it off the main thread: on this machine a
/// `kill` was seen blocking for seconds (docs/plans/stage-0/report-lsp.md).
#[cfg(unix)]
pub fn send_signal(pid: u32, signal: Signal) -> std::io::Result<()> {
    let pid = libc::pid_t::try_from(pid)
        .ok()
        .filter(|pid| *pid > 0)
        .ok_or_else(|| std::io::Error::other("not a valid pid"))?;
    let signal = match signal {
        Signal::Stop => libc::SIGSTOP,
        Signal::Continue => libc::SIGCONT,
    };
    // SAFETY: `kill` has no memory-safety preconditions; the pid is positive,
    // so the signal goes to one process and never to a process group.
    if unsafe { libc::kill(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(unix))]
pub fn send_signal(_pid: u32, _signal: Signal) -> std::io::Result<()> {
    Err(std::io::Error::other("signals are not implemented here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa_1_bench_t0_mark_is_parsed_from_the_environment_value() {
        assert_eq!(parse_t0(Some("123456789")), Some(123_456_789));
        assert_eq!(parse_t0(Some(" 42\n")), Some(42));
        assert_eq!(parse_t0(Some("soon")), None);
        assert_eq!(parse_t0(None), None);
    }

    #[test]
    fn qa_1_bench_startup_time_is_measured_from_the_script_mark() {
        let captured_at = Instant::now();
        let first_frame = captured_at + Duration::from_millis(180);

        // The script marked t0 20 ms before `main` was entered.
        assert_eq!(
            elapsed_since_t0(5_020_000_000, captured_at, 5_000_000_000, first_frame),
            Some(Duration::from_millis(200))
        );
        // A mark from the future (another boot, a typo) gives no number.
        assert_eq!(
            elapsed_since_t0(5_000_000_000, captured_at, 6_000_000_000, first_frame),
            None
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn qa_1_bench_process_clock_and_footprint_read_real_values() {
        let clock = ProcessClock::capture();
        let now_ns = uptime_ns().expect("CLOCK_UPTIME_RAW is readable");
        let later = clock.main_entered() + Duration::from_millis(5);
        // A mark taken one second ago puts `later` a bit over a second away.
        let elapsed = clock
            .since_t0(now_ns - 1_000_000_000, later)
            .expect("both clocks are available");
        assert!(
            (Duration::from_millis(1000)..Duration::from_millis(1100)).contains(&elapsed),
            "{elapsed:?}"
        );

        let footprint = footprint().expect("the process can read its own footprint");
        assert!(footprint.current > 1024 * 1024, "{footprint:?}");
        // The kernel refreshes the peak lazily: while other tests allocate,
        // `current` was seen up to 180 KB above `lifetime_max` (10 of 30 runs
        // of the merged test suite). So the peak is only checked to be a
        // real reading of the same size, not an upper bound.
        assert!(
            footprint.lifetime_max >= footprint.current / 2,
            "{footprint:?}"
        );
    }

    /// AR-4 bench: the state and memory of a child process are read from the
    /// kernel, and `kill -STOP` / `kill -CONT` are seen in that state.
    #[cfg(target_os = "macos")]
    #[test]
    fn ar_4_bench_a_child_process_is_seen_stopped_resumed_and_gone() {
        fn wait_for(pid: u32, wanted: ProcessState) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while process_state(pid) != wanted {
                assert!(
                    Instant::now() < deadline,
                    "pid {pid} is {:?}, expected {wanted:?}",
                    process_state(pid)
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        let mut child = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .expect("spawn /bin/sleep");
        let pid = child.id();
        // A process signalled in its first milliseconds was seen to block
        // `kill` for seconds on this machine (report-lsp.md).
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(process_state(pid), ProcessState::Alive);
        let footprint = footprint_of(pid).expect("the footprint of a child is readable");
        assert!(footprint.current > 0, "{footprint:?}");

        send_signal(pid, Signal::Stop).unwrap();
        wait_for(pid, ProcessState::Stopped);
        send_signal(pid, Signal::Continue).unwrap();
        wait_for(pid, ProcessState::Alive);

        // Killed but not collected yet: already gone for the kernel call.
        child.kill().unwrap();
        wait_for(pid, ProcessState::Gone);
        child.wait().unwrap();
        assert_eq!(process_state(pid), ProcessState::Gone);
        assert_eq!(footprint_of(pid), None);
        assert!(send_signal(pid, Signal::Stop).is_err());
        assert!(send_signal(0, Signal::Stop).is_err());
    }
}
