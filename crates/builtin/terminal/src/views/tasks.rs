//! The work of the view off the main thread (AR-4). In `main` the executors of GPUI ran it; on Rune the view has threads
//! of its own: the program of a tab and the parsing of its output, what wakes the view, the answers of the core. A
//! thread never touches the state of the view: it puts what happened into the [`Inbox`] and wakes the window, whose
//! `poll` gives it to the view on the main thread (docs/decisions/0160).

use std::{
    collections::VecDeque,
    future::Future,
    pin::pin,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Wake as TaskWake},
    thread::{self, Thread},
    time::{Duration, Instant},
};

/// Runs a future of the core to its end on this thread: the futures of the core and of the session need no runtime,
/// what they wait for wakes them from the threads of the core.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(Thread);
    impl TaskWake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

/// Starts a thread of the view with a name the profiles show.
pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    // A thread that cannot start leaves its work undone; the view goes on without it.
    let _ = thread::Builder::new()
        .name(format!("terminal {name}"))
        .spawn(work);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the threads tell the view, the oldest first, and the waker of its window (`NativeView::connect`).
pub struct Inbox<E> {
    events: Mutex<VecDeque<E>>,
    waker: Mutex<Option<rune::Waker>>,
}

impl<E> Inbox<E> {
    pub fn new() -> Self {
        Self {
            events: Mutex::default(),
            waker: Mutex::default(),
        }
    }

    /// The window that hosts the view gave it its waker: from now on what the threads tell wakes it.
    pub fn connect(&self, waker: rune::Waker) {
        *lock(&self.waker) = Some(waker);
    }

    fn wake(&self) {
        let waker = lock(&self.waker).clone();
        if let Some(waker) = waker {
            waker();
        }
    }

    /// From any thread: the view hears it at the next poll of its window, which this wakes.
    pub fn tell(&self, event: E) {
        lock(&self.events).push_back(event);
        self.wake();
    }

    /// Wakes the window without telling anything: the view changed on the main thread outside of a frame.
    pub fn ring(&self) {
        self.wake();
    }

    /// On the main thread: what was told since the last time.
    pub fn take(&self) -> Vec<E> {
        lock(&self.events).drain(..).collect()
    }
}

/// A gate a thread waits at, with a limit: opened by [`Gate::open`] from any thread, closed for good by
/// [`Gate::close`] (the view is gone).
#[derive(Default)]
pub struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    open: bool,
    closed: bool,
}

/// How a wait at a [`Gate`] ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passed {
    Opened,
    TimedOut,
    Closed,
}

impl Gate {
    /// Lets the waiter through once (or the next one, when nobody waits now).
    pub fn open(&self) {
        lock(&self.state).open = true;
        self.changed.notify_all();
    }

    /// Ends every wait from now on.
    pub fn close(&self) {
        lock(&self.state).closed = true;
        self.changed.notify_all();
    }

    /// Waits until the gate opens, closes, or `limit` passes (`None`: no limit).
    pub fn wait(&self, limit: Option<Duration>) -> Passed {
        let deadline = limit.map(|limit| Instant::now() + limit);
        let mut state = lock(&self.state);
        loop {
            if state.closed {
                return Passed::Closed;
            }
            if std::mem::take(&mut state.open) {
                return Passed::Opened;
            }
            match deadline {
                None => {
                    state = self
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Passed::TimedOut;
                    }
                    state = self
                        .changed
                        .wait_timeout(state, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
        }
    }
}

/// The answer of `work` on a thread of its own, or `None` after `limit`: a question to the core with its limit.
pub fn within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, answer) = std::sync::mpsc::channel();
    spawn("question", move || {
        let _ = sender.send(work());
    });
    answer.recv_timeout(limit).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AR-4, RU-7: a gate lets one waiter through per opening, a limit ends a wait, a closed gate ends every wait; a
    /// question with a limit gives its answer or nothing.
    #[test]
    fn ar4_ru7_gates_and_limits() {
        let gate = Arc::new(Gate::default());
        assert_eq!(gate.wait(Some(Duration::from_millis(10))), Passed::TimedOut);
        gate.open();
        assert_eq!(gate.wait(Some(Duration::from_secs(5))), Passed::Opened);
        assert_eq!(gate.wait(Some(Duration::from_millis(10))), Passed::TimedOut);
        let opener = gate.clone();
        spawn("test", move || opener.open());
        assert_eq!(gate.wait(None), Passed::Opened);
        gate.close();
        assert_eq!(gate.wait(None), Passed::Closed);
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
        let slow = within(Duration::from_millis(10), || {
            thread::sleep(Duration::from_millis(200));
            7
        });
        assert_eq!(slow, None);
        assert_eq!(block_on(async { 3 }), 3);
        let inbox = Inbox::new();
        inbox.tell(1);
        let rings = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = rings.clone();
        inbox.connect(Arc::new(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        inbox.tell(2);
        inbox.ring();
        assert_eq!(inbox.take(), [1, 2]);
        assert!(inbox.take().is_empty());
        assert_eq!(
            rings.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "after the window connected"
        );
    }
}
