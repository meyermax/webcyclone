//! The runtime of the core on the background executor of GPUI.

use std::time::{Duration, Instant};

use gpui_kit::BackgroundExecutor;
use webcyclone_core::{Runtime, api::BoxFuture};

/// Handlers of plugins run on the threads of GPUI's background executor, never on the main one (AR-4).
pub struct GpuiRuntime(BackgroundExecutor);

impl GpuiRuntime {
    pub fn new(executor: BackgroundExecutor) -> Self {
        Self(executor)
    }
}

impl Runtime for GpuiRuntime {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.0.spawn(task).detach();
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(self.0.timer(duration))
    }

    fn now(&self) -> Instant {
        self.0.now()
    }

    fn is_real_time(&self) -> bool {
        !self.0.is_test()
    }
}
