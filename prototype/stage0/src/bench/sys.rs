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
#[cfg(target_os = "macos")]
pub fn footprint() -> Option<Footprint> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the buffer is a properly sized and aligned `rusage_info_v4`,
    // which is what the RUSAGE_INFO_V4 flavor writes.
    let status = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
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
pub fn footprint() -> Option<Footprint> {
    None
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
        assert!(footprint.lifetime_max >= footprint.current, "{footprint:?}");
    }
}
