//! A wake-up for one waiter: the task that parses tells the view that there is something to draw, the
//! handler tells it that another plugin asked for a run. Many calls of [`Signal::notify`] before the waiter
//! looks are one: the waiter takes everything there is when it wakes.

use std::{
    future::poll_fn,
    sync::{Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

#[derive(Default)]
pub struct Signal(Mutex<State>);

#[derive(Default)]
struct State {
    notified: bool,
    /// No one waits any more: the wait ends at once.
    closed: bool,
    waiter: Option<Waker>,
}

impl Signal {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns at once, from any thread.
    pub fn notify(&self) {
        let waiter = {
            let mut state = self.state();
            state.notified = true;
            state.waiter.take()
        };
        if let Some(waiter) = waiter {
            waiter.wake();
        }
    }

    /// The waits end now and from now on with `false`.
    pub fn close(&self) {
        let waiter = {
            let mut state = self.state();
            state.closed = true;
            state.waiter.take()
        };
        if let Some(waiter) = waiter {
            waiter.wake();
        }
    }

    /// Completes after the next [`Signal::notify`], or at once if there was one since the last wait: `true`;
    /// `false` once the signal is closed.
    pub async fn wait(&self) -> bool {
        poll_fn(|cx| self.poll_wait(cx)).await
    }

    /// [`Signal::wait`] for a task that waits for something else at the same time.
    pub fn poll_wait(&self, cx: &mut Context<'_>) -> Poll<bool> {
        let mut state = self.state();
        if state.notified {
            state.notified = false;
            return Poll::Ready(true);
        }
        if state.closed {
            return Poll::Ready(false);
        }
        state.waiter = Some(cx.waker().clone());
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use std::{
        pin::pin,
        sync::Arc,
        task::{Context, Wake},
    };

    use super::*;

    struct Count(Mutex<usize>);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            *self.0.lock().unwrap() += 1;
        }
    }

    /// AR-4: notifications before the wait are one, and closing ends the wait.
    #[test]
    fn ar4_notifications_are_joined_and_closing_ends_the_wait() {
        let signal = Signal::default();
        let count = Arc::new(Count(Mutex::new(0)));
        let waker = Waker::from(count.clone());
        let mut cx = Context::from_waker(&waker);
        signal.notify();
        signal.notify();
        let mut first = pin!(signal.wait());
        assert_eq!(first.as_mut().poll(&mut cx), Poll::Ready(true));
        let mut second = pin!(signal.wait());
        assert_eq!(second.as_mut().poll(&mut cx), Poll::Pending);
        signal.notify();
        assert_eq!(*count.0.lock().unwrap(), 1);
        assert_eq!(second.as_mut().poll(&mut cx), Poll::Ready(true));
        let mut third = pin!(signal.wait());
        assert_eq!(third.as_mut().poll(&mut cx), Poll::Pending);
        signal.close();
        assert_eq!(third.as_mut().poll(&mut cx), Poll::Ready(false));
    }
}
