//! The time the code of a plugin runs (AG-17, docs/decisions/0124, decision 6, and 0128): each poll of the task of
//! an instance adds how long it took ([`crate::runtime::Busy`]) — a wait for a service is a poll that returned
//! `Pending`, so it is not in it. Two numbers come of it:
//!
//! - the time of every poll together since the plugin was registered in the project, which only shows what its code
//!   cost: it grows with every hour the project is open;
//! - its busiest [`WINDOW`]: the most of that time within ten seconds, the measure the threshold of a suggested port
//!   is compared with. It says that the code of the plugin keeps a person waiting or a processor busy now and then —
//!   one long look at the files of a project, many events each slow — whatever the time the project has been open.
//!
//! The window is ten slots of a second: the slot of the last poll and the nine before it, so the sum is of at most
//! ten seconds and never says more than ran within them. The busiest sum only grows, so a mark made of it does not
//! come and go from one call to the next; a poll is counted in the slot it ended in.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use crate::lock;

/// The length of the window of the busiest time of the code of a plugin.
pub const WINDOW: Duration = Duration::from_secs(10);
/// The window in slots of [`SLOT`].
const SLOTS: u64 = 10;
const SLOT: Duration = Duration::from_secs(1);

/// What a level that nobody waits for is.
pub(crate) const NO_LEVEL: u64 = u64::MAX;

/// The time of the code of one plugin in a project, every version of its code together.
pub(crate) struct CodeTime {
    /// When the slots are counted from.
    began: Instant,
    /// Nanoseconds, every poll.
    total: AtomicU64,
    window: Mutex<Window>,
    /// The busiest window, in nanoseconds, that `passed` is told of once it is reached; [`NO_LEVEL`]: none.
    level: Arc<AtomicU64>,
    passed: Box<dyn Fn() + Send + Sync>,
}

/// The nanoseconds of the last [`SLOTS`] slots.
#[derive(Default)]
struct Window {
    slots: [u64; SLOTS as usize],
    /// The number of the slot of the last poll, counted from `began`.
    last: u64,
    /// Of the slots.
    sum: u64,
    busiest: u64,
}

impl Window {
    /// Adds what ran in a poll that ended in the slot `slot`: the busiest sum before and after.
    fn add(&mut self, slot: u64, nanoseconds: u64) -> (u64, u64) {
        if slot > self.last {
            // The slots after the last one are new: what they held is older than the window.
            for step in 1..=(slot - self.last).min(SLOTS) {
                let old = &mut self.slots[((self.last + step) % SLOTS) as usize];
                self.sum = self.sum.saturating_sub(*old);
                *old = 0;
            }
            self.last = slot;
        }
        // A poll of another thread that took the lock later than a poll that ended after it is counted in the slot of
        // that one.
        let slot = &mut self.slots[(self.last % SLOTS) as usize];
        *slot = slot.saturating_add(nanoseconds);
        self.sum = self.sum.saturating_add(nanoseconds);
        let before = self.busiest;
        self.busiest = self.busiest.max(self.sum);
        (before, self.busiest)
    }
}

impl CodeTime {
    /// Counts from now. `passed` is called — on the thread of the poll, so it only sends a signal — each time the
    /// busiest window reaches the level that `level` holds then.
    pub(crate) fn new(level: Arc<AtomicU64>, passed: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            began: Instant::now(),
            total: AtomicU64::new(0),
            window: Mutex::default(),
            level,
            passed: Box::new(passed),
        }
    }

    /// A poll that ended at `ended` ran for `ran`.
    pub(crate) fn add(&self, ended: Instant, ran: Duration) {
        let nanoseconds = u64::try_from(ran.as_nanos()).unwrap_or(u64::MAX);
        self.total.fetch_add(nanoseconds, Ordering::SeqCst);
        let since = ended.saturating_duration_since(self.began).as_nanos() / SLOT.as_nanos();
        let slot = u64::try_from(since).unwrap_or(u64::MAX);
        let (before, after) = lock(&self.window).add(slot, nanoseconds);
        let level = self.level.load(Ordering::SeqCst);
        if before < level && after >= level {
            (self.passed)();
        }
    }

    /// Of every poll since it was made.
    pub(crate) fn total(&self) -> Duration {
        Duration::from_nanos(self.total.load(Ordering::SeqCst))
    }

    /// The most that ran within one [`WINDOW`] since it was made.
    pub(crate) fn busiest(&self) -> Duration {
        Duration::from_nanos(lock(&self.window).busiest)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    const MS: u64 = 1_000_000;

    fn code(level: u64) -> (CodeTime, Arc<AtomicUsize>) {
        let told = Arc::new(AtomicUsize::new(0));
        let counting = told.clone();
        let code = CodeTime::new(Arc::new(AtomicU64::new(level)), move || {
            counting.fetch_add(1, Ordering::SeqCst);
        });
        (code, told)
    }

    /// `ms` milliseconds of code in a poll that ended `at` milliseconds after the plugin was registered.
    fn ran(code: &CodeTime, at: u64, ms: u64) {
        let ended = code.began + Duration::from_millis(at);
        code.add(ended, Duration::from_millis(ms));
    }

    /// AG-17: the busiest window is the most that ran within ten seconds — polls a second apart add up, a poll more
    /// than ten seconds after another one is alone — and the total has every poll.
    #[test]
    fn ag17_the_busiest_window_is_the_most_within_ten_seconds() {
        let (code, _) = code(NO_LEVEL);
        ran(&code, 100, 200);
        ran(&code, 1_100, 200);
        ran(&code, 9_900, 200);
        assert_eq!(
            code.busiest(),
            Duration::from_millis(600),
            "three polls within ten seconds"
        );
        // The slot of the first one is gone: 0.1 s and 10.1 s are more than nine slots apart.
        ran(&code, 10_100, 50);
        assert_eq!(code.busiest(), Duration::from_millis(600));
        assert_eq!(
            code.window.lock().unwrap().sum,
            450 * MS,
            "the polls of 1.1 s, 9.9 s and 10.1 s"
        );
        // Long after: alone, and the busiest stays.
        ran(&code, 60_000, 100);
        assert_eq!(code.window.lock().unwrap().sum, 100 * MS);
        assert_eq!(code.busiest(), Duration::from_millis(600));
        assert_eq!(code.total(), Duration::from_millis(750));
    }

    /// AG-17: a window never says more than ran within ten seconds: polls 9.5 s apart in slots ten apart are not
    /// added, also when the ones between them are many.
    #[test]
    fn ag17_a_window_is_never_longer_than_ten_seconds() {
        let (code, _) = code(NO_LEVEL);
        ran(&code, 500, 300);
        for at in (1_500..10_000).step_by(1_000) {
            ran(&code, at, 1);
        }
        ran(&code, 10_000, 400);
        assert_eq!(
            code.busiest(),
            Duration::from_millis(409),
            "the slot of 0.5 s is out of the window of 10 s"
        );
    }

    /// AG-17: the mark made of the busiest window does not come and go — after the most busy ten seconds the window
    /// gets quiet, the busiest stays — and the one who waits for a level is told once, when it is reached.
    #[test]
    fn ag17_the_busiest_window_only_grows_and_tells_once_when_it_reaches_the_level() {
        let (code, told) = code(500 * MS);
        ran(&code, 0, 300);
        assert_eq!(told.load(Ordering::SeqCst), 0, "below the level");
        ran(&code, 2_000, 199);
        assert_eq!(told.load(Ordering::SeqCst), 0, "1 ms below");
        ran(&code, 3_000, 1);
        assert_eq!(told.load(Ordering::SeqCst), 1, "the level is reached");
        // Quiet: the windows of these calls are far below the level, the busiest one stays.
        for at in (13_000..40_000).step_by(700) {
            ran(&code, at, 10);
            assert_eq!(code.busiest(), Duration::from_millis(500), "at {at} ms");
        }
        ran(&code, 50_000, 600);
        assert_eq!(
            told.load(Ordering::SeqCst),
            1,
            "it was past the level already"
        );
        assert_eq!(code.busiest(), Duration::from_millis(600));
        // A new level is reached again only when the busiest window grows to it.
        code.level.store(1_000 * MS, Ordering::SeqCst);
        ran(&code, 50_500, 399);
        assert_eq!(told.load(Ordering::SeqCst), 1);
        ran(&code, 50_600, 1);
        assert_eq!(told.load(Ordering::SeqCst), 2);
    }

    /// What a poll of a plugin costs the account: the two readings of the clock of `Busy` and one `add`. Printed for
    /// the report of step 8 of stage 6 (`--ignored --nocapture`); no threshold of time in a test.
    #[test]
    #[ignore = "a measure, printed"]
    fn measure_the_cost_of_a_poll() {
        let (code, _) = code(500 * MS);
        let polls = 2_000_000_u32;
        let began = Instant::now();
        for _ in 0..polls {
            let start = Instant::now();
            let ended = Instant::now();
            code.add(ended, ended.saturating_duration_since(start));
        }
        let each = began.elapsed() / polls;
        let clocks = Instant::now();
        for _ in 0..polls {
            let start = Instant::now();
            std::hint::black_box(Instant::now().saturating_duration_since(start));
        }
        let clock = clocks.elapsed() / polls;
        let reads = Instant::now();
        for _ in 0..polls {
            std::hint::black_box(code.busiest());
        }
        let read = reads.elapsed() / polls;
        println!(
            "a poll with its account: {each:?}; the two readings of the clock alone: {clock:?}; a reading of the \
             busiest window: {read:?}"
        );
    }
}
