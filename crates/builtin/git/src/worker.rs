//! Threads of the plugin for the work that blocks: `gix` reads the repository for 1 ms to 0.5 s and does not
//! know `await` (`crates/plugin_api/GUIDE.md`, "Блокирующая работа"; docs/decisions/0051, 0053).
//!
//! A [`Worker`] is one named thread with a queue of jobs, started with its first job: a project without a
//! repository never starts one. A handler waits for the result at an `await` ([`Pending`]) and holds no
//! thread of the plugin meanwhile. Dropping the [`Pending`] sets the flag of the job: `gix` looks at it and
//! stops, and a result nobody waits for is thrown away. A job that panics ends its thread; the waiting
//! handler gets [`Gone`], and the thread goes on with the next one. The thread calls no service of the core.

use std::{
    future::Future,
    panic::AssertUnwindSafe,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    task::{Context, Poll, Waker},
};

/// A job for the thread, with its result and its flag inside.
type Job = Box<dyn FnOnce() + Send>;

/// One thread of the plugin and its queue.
pub(crate) struct Worker {
    name: &'static str,
    queue: Mutex<Option<mpsc::Sender<Job>>>,
}

/// The job panicked or its thread could not start: there is no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Gone;

impl Worker {
    /// `name` is the name of the thread, with the id of the plugin: `git.status`.
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            name,
            queue: Mutex::new(None),
        }
    }

    /// Queues `job`. It runs after the jobs before it, unless the result is not wanted by then. It gets the
    /// flag that says that the result is not wanted any more, for `gix` to look at.
    pub(crate) fn run<T, F>(&self, job: F) -> Pending<T>
    where
        T: Send + 'static,
        F: FnOnce(&Arc<AtomicBool>) -> T + Send + 'static,
    {
        let slot = Arc::new(Slot::default());
        let stop = Arc::new(AtomicBool::new(false));
        let sender = Sender(slot.clone());
        let flag = stop.clone();
        let job: Job = Box::new(move || {
            if flag.load(Ordering::SeqCst) {
                return; // dropping the sender says that there is nothing
            }
            let result = job(&flag);
            sender.send(result);
        });
        if self.queue_job(job).is_err() {
            lock(&slot.state).end();
        }
        Pending { slot, stop }
    }

    fn queue_job(&self, job: Job) -> Result<(), Gone> {
        let mut queue = lock(&self.queue);
        // The first job starts the thread; one that is gone left a closed queue.
        let job = match queue.as_ref() {
            Some(sender) => match sender.send(job) {
                Ok(()) => return Ok(()),
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        let (sender, receiver) = mpsc::channel::<Job>();
        let spawned = std::thread::Builder::new()
            .name(self.name.to_owned())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    // A panic ends the job, not the thread: its sender is dropped while unwinding.
                    let _ = std::panic::catch_unwind(AssertUnwindSafe(job));
                }
            });
        if spawned.is_err() {
            return Err(Gone);
        }
        let sent = sender.send(job).map_err(|_| Gone);
        *queue = Some(sender);
        sent
    }
}

/// The result of a job, at an `await`. Dropping it tells the job to stop.
pub(crate) struct Pending<T> {
    slot: Arc<Slot<T>>,
    stop: Arc<AtomicBool>,
}

impl<T> Pending<T> {
    /// The flag the job looks at: set when nobody waits for the result. A newer status sets it too.
    pub(crate) fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }
}

impl<T> Future for Pending<T> {
    type Output = Result<T, Gone>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = lock(&self.slot.state);
        match std::mem::replace(&mut *state, State::Taken) {
            State::Done(value) => Poll::Ready(Ok(value)),
            State::Gone => Poll::Ready(Err(Gone)),
            State::Waiting(_) => {
                *state = State::Waiting(Some(cx.waker().clone()));
                Poll::Pending
            }
            State::Taken => Poll::Ready(Err(Gone)),
        }
    }
}

impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

struct Slot<T> {
    state: Mutex<State<T>>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(State::Waiting(None)),
        }
    }
}

enum State<T> {
    Waiting(Option<Waker>),
    Done(T),
    Gone,
    Taken,
}

impl<T> State<T> {
    /// No result comes, if none came yet: wakes whoever waits.
    fn end(&mut self) {
        if let State::Waiting(waker) = self {
            let waker = waker.take();
            *self = State::Gone;
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }
}

/// The side of the thread. Dropped without a result, after a panic too, it says that there is none.
struct Sender<T>(Arc<Slot<T>>);

impl<T> Sender<T> {
    fn send(self, value: T) {
        let mut state = lock(&self.0.state);
        if let State::Waiting(waker) = std::mem::replace(&mut *state, State::Done(value)) {
            drop(state);
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        lock(&self.0.state).end();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::AtomicUsize,
        task::Wake,
        time::{Duration, Instant},
    };

    use super::*;

    /// Polls a future on this thread until it is ready.
    fn wait<T>(future: impl Future<Output = T>) -> T {
        struct Unpark(std::thread::Thread);
        impl Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut context = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
                return value;
            }
            assert!(Instant::now() < deadline, "no result");
            std::thread::park_timeout(Duration::from_millis(10));
        }
    }

    /// AR-4: the job runs on the thread of the plugin, named after it, and the result comes at an `await`.
    #[test]
    fn ar4_a_job_runs_on_a_thread_of_the_plugin() {
        let worker = Worker::new("git.test");
        let name = wait(worker.run(|_| std::thread::current().name().map(str::to_owned)));
        assert_eq!(name, Ok(Some("git.test".to_owned())));
        assert_eq!(wait(worker.run(|_| 2 + 2)), Ok(4), "the same thread again");
    }

    /// AR-4: dropping the result tells the job to stop; a job nobody waits for does not start.
    #[test]
    fn ar4_a_dropped_result_stops_the_job() {
        let worker = Worker::new("git.test");
        let started = Arc::new(AtomicUsize::new(0));
        let stopped = Arc::new(AtomicUsize::new(0));
        let (begun, wait_begun) = mpsc::channel();
        let job = {
            let (started, stopped) = (started.clone(), stopped.clone());
            move |stop: &Arc<AtomicBool>| {
                started.fetch_add(1, Ordering::SeqCst);
                let _ = begun.send(());
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                stopped.fetch_add(1, Ordering::SeqCst);
            }
        };
        let first = worker.run(job);
        let second = worker.run({
            let started = started.clone();
            move |_: &Arc<AtomicBool>| {
                started.fetch_add(1, Ordering::SeqCst);
            }
        });
        wait_begun.recv_timeout(Duration::from_secs(10)).unwrap();
        drop(second);
        drop(first);
        let deadline = Instant::now() + Duration::from_secs(10);
        while stopped.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < deadline, "the job did not stop");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(wait(worker.run(|_| ())), Ok(()));
        assert_eq!(
            started.load(Ordering::SeqCst),
            1,
            "the second job was not wanted"
        );
    }

    /// REL-1: a job that panics gives no result, and the thread goes on with the next job.
    #[test]
    fn rel1_a_job_that_panics_gives_no_result() {
        let worker = Worker::new("git.test");
        let panicked = worker.run(|_| -> u32 { panic!("on purpose") });
        assert_eq!(wait(panicked), Err(Gone));
        assert_eq!(wait(worker.run(|_| 7)), Ok(7));
    }
}
