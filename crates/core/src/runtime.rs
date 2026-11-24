//! Where the core runs its tasks.

use std::time::{Duration, Instant};

use crate::api::BoxFuture;

/// An executor. The core has none of its own: the application gives it the one of GPUI, tests give it
/// one they control.
pub trait Runtime: Send + Sync + 'static {
    /// Runs a task to its end. Not on the thread that handles input and draws (AR-4).
    fn spawn(&self, task: BoxFuture<'static, ()>);

    /// Completes after `duration`.
    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()>;

    /// The clock that agrees with [`Runtime::timer`].
    fn now(&self) -> Instant {
        Instant::now()
    }
}
