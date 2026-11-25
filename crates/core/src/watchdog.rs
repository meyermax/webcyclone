//! The thread that says that time is up, whatever the threads of the runtime are doing (AR-4).

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Condvar, LazyLock, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use crate::lock;

pub(crate) type Action = Box<dyn FnOnce() + Send>;

/// One for the process, started with the first alarm. While there are no alarms it sleeps.
static WATCHDOG: LazyLock<Option<Arc<Watchdog>>> = LazyLock::new(|| {
    let watchdog = Arc::new(Watchdog::default());
    let thread = thread::Builder::new().name("watchdog".into()).spawn({
        let watchdog = watchdog.clone();
        move || watchdog.run()
    });
    thread.is_ok().then_some(watchdog)
});

/// Runs `action` after `duration`. Gives it back if the system has no thread for the watchdog.
pub(crate) fn alarm(duration: Duration, action: Action) -> Result<(), Action> {
    let Some(watchdog) = &*WATCHDOG else {
        return Err(action);
    };
    watchdog.add(Instant::now() + duration, action);
    Ok(())
}

#[derive(Default)]
struct Watchdog {
    alarms: Mutex<Alarms>,
    changed: Condvar,
}

#[derive(Default)]
struct Alarms {
    /// The earliest one is on top.
    queue: BinaryHeap<Reverse<Alarm>>,
    last: u64,
}

struct Alarm {
    time: Instant,
    /// Alarms for the same time go off in the order they were set.
    number: u64,
    action: Action,
}

impl Watchdog {
    fn add(&self, time: Instant, action: Action) {
        let mut alarms = lock(&self.alarms);
        alarms.last += 1;
        let number = alarms.last;
        let next = alarms.queue.peek().map(|Reverse(alarm)| alarm.time);
        alarms.queue.push(Reverse(Alarm {
            time,
            number,
            action,
        }));
        if next.is_none_or(|next| time < next) {
            self.changed.notify_one();
        }
    }

    fn run(&self) {
        let mut alarms = lock(&self.alarms);
        loop {
            let now = Instant::now();
            let next = alarms.queue.peek().map(|Reverse(alarm)| alarm.time);
            alarms = match next {
                Some(time) if time <= now => {
                    let alarm = alarms.queue.pop();
                    drop(alarms);
                    if let Some(Reverse(alarm)) = alarm {
                        // A defect in one action must not stop the thread: there is no other one.
                        let _ = catch_unwind(AssertUnwindSafe(alarm.action));
                    }
                    lock(&self.alarms)
                }
                Some(time) => {
                    let waited = self.changed.wait_timeout(alarms, time - now);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let waited = self.changed.wait(alarms);
                    waited.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }
}

impl Ord for Alarm {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.time, self.number).cmp(&(other.time, other.number))
    }
}

impl PartialOrd for Alarm {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Alarm {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Alarm {}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Enough on a busy machine.
    const LONG: Duration = Duration::from_secs(10);

    #[test]
    fn ar4_alarms_go_off_in_the_order_of_their_times_and_not_earlier() {
        let (sender, receiver) = mpsc::channel();
        let watchdog = Arc::new(Watchdog::default());
        let began = Instant::now();
        for (number, milliseconds) in [60, 20, 40, 20].into_iter().enumerate() {
            let sender = sender.clone();
            let time = began + Duration::from_millis(milliseconds);
            let action = move || sender.send((number, Instant::now() >= time)).unwrap();
            watchdog.add(time, Box::new(action));
        }
        thread::spawn(move || watchdog.run());
        for number in [1, 3, 2, 0] {
            assert_eq!(receiver.recv_timeout(LONG), Ok((number, true)));
        }
    }

    /// A watchdog of its own: the one of the process is woken by the other tests.
    fn watchdog() -> Arc<Watchdog> {
        let watchdog = Arc::new(Watchdog::default());
        let running = watchdog.clone();
        thread::spawn(move || running.run());
        watchdog
    }

    /// The thread waits for a later alarm when an earlier one is set.
    #[test]
    fn ar4_an_earlier_alarm_does_not_wait_for_a_later_one() {
        let (sender, receiver) = mpsc::channel();
        let watchdog = watchdog();
        let now = Instant::now();
        watchdog.add(now + Duration::from_secs(3600), Box::new(|| ()));
        thread::sleep(Duration::from_millis(50));
        let action = move || sender.send(()).unwrap();
        watchdog.add(now, Box::new(action));
        receiver.recv_timeout(LONG).unwrap();
    }

    #[test]
    fn rel1_an_action_that_panics_does_not_stop_the_next_ones() {
        let (sender, receiver) = mpsc::channel();
        let watchdog = watchdog();
        let now = Instant::now();
        watchdog.add(now, Box::new(|| panic!("an action")));
        let action = move || sender.send(()).unwrap();
        watchdog.add(now + Duration::from_millis(5), Box::new(action));
        receiver.recv_timeout(LONG).unwrap();
    }

    #[test]
    fn ar4_the_watchdog_of_the_process_runs() {
        let (sender, receiver) = mpsc::channel();
        let action = move || sender.send(()).unwrap();
        assert!(alarm(Duration::from_millis(5), Box::new(action)).is_ok());
        receiver.recv_timeout(LONG).unwrap();
    }
}
