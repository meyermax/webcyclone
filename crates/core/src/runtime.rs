//! Where the core runs its tasks.

use std::time::{Duration, Instant};

use crate::{api::BoxFuture, watchdog};

/// An executor. The core has none of its own: the application gives it the one of GPUI, tests give it
/// one they control.
///
/// The core wakes tasks and spawns them while it holds its locks: both must only put the task into a
/// queue, as executors do, and must not call the core or panic.
pub trait Runtime: Send + Sync + 'static {
    /// Runs a task to its end. Not on the thread that handles input and draws (AR-4).
    fn spawn(&self, task: BoxFuture<'static, ()>);

    /// Completes after `duration`.
    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()>;

    /// The clock that agrees with [`Runtime::timer`].
    fn now(&self) -> Instant {
        Instant::now()
    }

    /// Whether the clock is the real one. A clock that a test moves is not.
    ///
    /// The limits of calls are watched by a thread of the core itself, because handlers that block may
    /// have taken every thread of [`Runtime::spawn`] (AR-4). That thread knows only the real time; with
    /// another clock the limits are watched by [`Runtime::timer`].
    fn is_real_time(&self) -> bool {
        true
    }
}

/// Runs `action` after `duration`, with the real clock also when no thread of the runtime is free.
/// `action` is code of the core that only sends and wakes.
pub(crate) fn alarm(
    runtime: &dyn Runtime,
    duration: Duration,
    action: impl FnOnce() + Send + 'static,
) {
    let mut action: watchdog::Action = Box::new(action);
    if runtime.is_real_time() {
        match watchdog::alarm(duration, action) {
            Ok(()) => return,
            Err(refused) => action = refused,
        }
    }
    let timer = runtime.timer(duration);
    runtime.spawn(Box::pin(async move {
        timer.await;
        action();
    }));
}

/// Completes after `duration`, with the real clock also when no thread of the runtime is free.
pub(crate) fn sleep(
    runtime: &dyn Runtime,
    duration: Duration,
) -> impl Future<Output = ()> + Send + use<> {
    let (sender, receiver) = async_channel::bounded::<()>(1);
    alarm(runtime, duration, move || drop(sender));
    async move {
        let _ = receiver.recv().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Gate, ManualRuntime, Pool, wait};

    #[test]
    fn ar4_the_real_time_passes_without_a_free_thread() {
        let pool = Pool::new(1);
        let gate = Gate::new();
        let blocking = gate.clone();
        pool.spawn(Box::pin(async move { blocking.block() }));
        wait(sleep(&*pool, Duration::from_millis(5)));
        gate.open();
    }

    #[test]
    fn ar4_a_clock_that_a_test_moves_is_the_one_that_counts() {
        let runtime = ManualRuntime::new();
        let mut sleeps = Box::pin(sleep(&*runtime, Duration::from_secs(3600)));
        runtime.advance(Duration::from_secs(3599));
        assert_eq!(runtime.result(&mut sleeps), None);
        runtime.advance(Duration::from_secs(1));
        assert_eq!(runtime.result(&mut sleeps), Some(()));
    }
}
