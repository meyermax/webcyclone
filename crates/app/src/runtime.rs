//! The runtime of the core for one project (UI-8, docs/decisions/0038): the tasks of its plugins, stores and
//! services run on the background executor of GPUI, as with [`GpuiRuntime`]; closing the project ends them,
//! also the ones that wait for something that never comes, such as a subscription of a store they hold
//! themselves.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

use webcyclone_core::{Runtime, api::BoxFuture};
use webcyclone_ui::GpuiRuntime;

/// A clone is the same runtime.
#[derive(Clone)]
pub(crate) struct ProjectRuntime(Arc<Inner>);

struct Inner {
    runtime: GpuiRuntime,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    is_closed: bool,
    /// The tasks that wait, by their numbers: woken when the project is closed.
    waiting: HashMap<u64, Waker>,
    last: u64,
}

impl ProjectRuntime {
    pub(crate) fn new(runtime: GpuiRuntime) -> Self {
        Self(Arc::new(Inner {
            runtime,
            state: Mutex::default(),
        }))
    }

    /// Ends every task at its next poll, and the waiting ones are polled at once. A task spawned later
    /// ends before its first poll. What a task holds is dropped by a thread of the executor.
    pub(crate) fn close(&self) {
        let waiting = {
            let mut state = self.0.state();
            state.is_closed = true;
            std::mem::take(&mut state.waiting)
        };
        for waker in waiting.into_values() {
            waker.wake();
        }
    }

    /// The tasks that have not ended: for the tests of the application.
    #[cfg(test)]
    fn waiting(&self) -> usize {
        self.0.state().waiting.len()
    }
}

impl Inner {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Runtime for ProjectRuntime {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        let number = {
            let mut state = self.0.state();
            state.last += 1;
            state.last
        };
        let ending = Ending {
            number,
            inner: self.0.clone(),
            task,
        };
        self.0.runtime.spawn(Box::pin(ending));
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.0.runtime.timer(duration)
    }

    fn now(&self) -> Instant {
        self.0.runtime.now()
    }

    fn is_real_time(&self) -> bool {
        self.0.runtime.is_real_time()
    }
}

/// A task that ends when its project is closed.
struct Ending {
    number: u64,
    inner: Arc<Inner>,
    task: BoxFuture<'static, ()>,
}

impl Future for Ending {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        {
            let mut state = self.inner.state();
            if state.is_closed {
                state.waiting.remove(&self.number);
                return Poll::Ready(());
            }
            // Before the poll: a close meanwhile wakes it.
            let known = state.waiting.get(&self.number);
            if !known.is_some_and(|waker| waker.will_wake(cx.waker())) {
                state.waiting.insert(self.number, cx.waker().clone());
            }
        }
        match self.task.as_mut().poll(cx) {
            Poll::Ready(()) => {
                self.inner.state().waiting.remove(&self.number);
                Poll::Ready(())
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
    use gpui_kit::TestAppContext;

    use super::*;

    struct SetOnDrop(Arc<AtomicBool>);

    impl Drop for SetOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// UI-8: a task that waits for a channel nobody sends to ends when the project is closed, and what it
    /// holds is dropped; a task spawned after that never runs.
    #[gpui_kit::test]
    fn ui8_closing_the_runtime_of_a_project_ends_its_waiting_tasks(cx: &mut TestAppContext) {
        let runtime = ProjectRuntime::new(GpuiRuntime::new(cx.executor()));
        let dropped = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = async_channel::bounded::<()>(1);
        let held = SetOnDrop(dropped.clone());
        runtime.spawn(Box::pin(async move {
            let _held = held;
            let _ = receiver.recv().await;
        }));
        cx.run_until_parked();
        assert_eq!(runtime.waiting(), 1, "the task waits");
        assert!(!dropped.load(Ordering::SeqCst));

        runtime.close();
        cx.run_until_parked();
        assert!(dropped.load(Ordering::SeqCst), "the task ended");
        assert_eq!(runtime.waiting(), 0);
        drop(sender);

        let ran = Arc::new(AtomicBool::new(false));
        let later = ran.clone();
        runtime.spawn(Box::pin(async move { later.store(true, Ordering::SeqCst) }));
        cx.run_until_parked();
        assert!(!ran.load(Ordering::SeqCst), "nothing runs after the close");
    }

    /// The tasks of an open project run as on the runtime of GPUI and leave nothing behind.
    #[gpui_kit::test]
    fn ui8_the_tasks_of_an_open_project_run_to_their_end(cx: &mut TestAppContext) {
        let runtime = ProjectRuntime::new(GpuiRuntime::new(cx.executor()));
        let (sender, receiver) = async_channel::bounded::<u32>(1);
        let (done, finished) = async_channel::bounded::<u32>(1);
        runtime.spawn(Box::pin(async move {
            let got = receiver.recv().await.unwrap_or_default();
            let _ = done.send(got + 1).await;
        }));
        cx.run_until_parked();
        sender.try_send(41).unwrap();
        cx.run_until_parked();
        assert_eq!(finished.try_recv(), Ok(42));
        assert_eq!(runtime.waiting(), 0);
    }
}
