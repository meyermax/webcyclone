//! The runtime of the core without GPUI (docs/decisions/0155): the tasks of the plugins, the stores and the services run
//! on a pool of threads of their own, never on the main thread that draws (AR-4); a timer thread wakes the timers.
//! [`ProjectRuntime`] is the runtime of one project: closing the project ends its tasks, also the ones that wait for
//! something that never comes (UI-8, docs/decisions/0038) — the same as in `main`.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    future::Future,
    pin::Pin,
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use webcyclone_core::{Runtime, api::BoxFuture};

/// How many threads the tasks of the core have: the handlers of plugins may block a thread for a while.
const THREADS: usize = 8;

/// The pool of the process: one for every project, as the background executor of GPUI was.
#[derive(Clone)]
pub struct ThreadPool(Arc<Pool>);

struct Pool {
    queue: async_channel::Sender<Arc<Task>>,
}

impl ThreadPool {
    /// The pool of the process, started at the first call.
    pub fn shared() -> Self {
        static POOL: OnceLock<ThreadPool> = OnceLock::new();
        POOL.get_or_init(|| Self::new(THREADS)).clone()
    }

    pub fn new(threads: usize) -> Self {
        let (queue, tasks) = async_channel::unbounded::<Arc<Task>>();
        for number in 0..threads {
            let tasks = tasks.clone();
            let spawned = thread::Builder::new()
                .name(format!("core {number}"))
                .spawn(move || {
                    while let Ok(task) = tasks.recv_blocking() {
                        task.run();
                    }
                });
            // A pool with fewer threads still works; with none, nothing would run.
            if spawned.is_err() && number == 0 {
                panic!("the system gives the core no thread");
            }
        }
        Self(Arc::new(Pool { queue }))
    }
}

impl Runtime for ThreadPool {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        let task = Arc::new(Task {
            state: Mutex::new(TaskState {
                future: Some(task),
                is_queued: false,
                is_running: false,
            }),
            queue: self.0.queue.clone(),
        });
        task.wake();
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let receiver = Timers::shared().add(Instant::now() + duration);
        Box::pin(async move {
            // Closed when the time comes.
            let _ = receiver.recv().await;
        })
    }
}

struct Task {
    state: Mutex<TaskState>,
    queue: async_channel::Sender<Arc<Task>>,
}

struct TaskState {
    future: Option<BoxFuture<'static, ()>>,
    is_queued: bool,
    is_running: bool,
}

impl Task {
    fn state(&self) -> MutexGuard<'_, TaskState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(self: Arc<Self>) {
        let future = {
            let mut state = self.state();
            state.is_queued = false;
            state.is_running = true;
            state.future.take()
        };
        let Some(mut future) = future else {
            return;
        };
        let waker = Waker::from(self.clone());
        // A task that panics ends alone: the thread goes on with the others (REL-1).
        let poll = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            future.as_mut().poll(&mut Context::from_waker(&waker))
        }));
        let mut state = self.state();
        state.is_running = false;
        if let Ok(Poll::Pending) = poll {
            state.future = Some(future);
            if state.is_queued {
                let _ = self.queue.try_send(self.clone());
            }
        }
    }
}

impl Wake for Task {
    fn wake(self: Arc<Self>) {
        let mut state = self.state();
        if state.is_queued {
            return;
        }
        state.is_queued = true;
        // Otherwise it is queued when the thread it runs on lets it go.
        if !state.is_running {
            let _ = self.queue.try_send(self.clone());
        }
    }
}

/// One thread that closes the channel of each timer when its time comes.
struct Timers {
    state: Mutex<TimerState>,
    changed: Condvar,
}

#[derive(Default)]
struct TimerState {
    due: BinaryHeap<Reverse<(Instant, u64)>>,
    channels: HashMap<u64, async_channel::Sender<()>>,
    last: u64,
}

impl Timers {
    fn shared() -> &'static Timers {
        static TIMERS: OnceLock<&'static Timers> = OnceLock::new();
        TIMERS.get_or_init(|| {
            let timers: &'static Timers = Box::leak(Box::new(Timers {
                state: Mutex::default(),
                changed: Condvar::new(),
            }));
            thread::Builder::new()
                .name("core timers".into())
                .spawn(move || timers.serve())
                .expect("the system gives the timers a thread");
            timers
        })
    }

    fn add(&self, at: Instant) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.last += 1;
        let number = state.last;
        state.due.push(Reverse((at, number)));
        state.channels.insert(number, sender);
        drop(state);
        self.changed.notify_one();
        receiver
    }

    fn serve(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let now = Instant::now();
            while let Some(Reverse((at, number))) = state.due.peek().copied() {
                if at > now {
                    break;
                }
                state.due.pop();
                if let Some(channel) = state.channels.remove(&number) {
                    channel.close();
                }
            }
            let wait = state
                .due
                .peek()
                .map(|Reverse((at, _))| at.saturating_duration_since(now));
            state = match wait {
                Some(wait) => {
                    self.changed
                        .wait_timeout(state, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self
                    .changed
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
    }
}

/// The runtime of one project. A clone is the same runtime.
#[derive(Clone)]
pub struct ProjectRuntime(Arc<Inner>);

struct Inner {
    runtime: Arc<dyn Runtime>,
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
    pub fn new(runtime: Arc<dyn Runtime>) -> Self {
        Self(Arc::new(Inner {
            runtime,
            state: Mutex::default(),
        }))
    }

    /// Ends every task at its next poll, and the waiting ones are polled at once. A task spawned later ends before
    /// its first poll. What a task holds is dropped by a thread of the pool.
    pub fn close(&self) {
        let waiting = {
            let mut state = self.0.state();
            state.is_closed = true;
            std::mem::take(&mut state.waiting)
        };
        for waker in waiting.into_values() {
            waker.wake();
        }
    }

    /// The tasks that have not ended.
    pub fn waiting(&self) -> usize {
        self.0.state().waiting.len()
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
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

    use webcyclone_core::testing::eventually;

    use super::*;

    struct SetOnDrop(Arc<AtomicBool>);

    impl Drop for SetOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// UI-8: a task that waits for a channel nobody sends to ends when the project is closed, and what it holds is
    /// dropped; a task spawned after that never runs.
    #[test]
    fn ru2_ui8_closing_the_runtime_of_a_project_ends_its_waiting_tasks() {
        let runtime = ProjectRuntime::new(Arc::new(ThreadPool::new(2)));
        let dropped = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = async_channel::bounded::<()>(1);
        let held = SetOnDrop(dropped.clone());
        runtime.spawn(Box::pin(async move {
            let _held = held;
            let _ = receiver.recv().await;
        }));
        eventually(|| runtime.waiting() == 1);
        assert!(!dropped.load(Ordering::SeqCst));

        runtime.close();
        eventually(|| dropped.load(Ordering::SeqCst));
        assert_eq!(runtime.waiting(), 0);
        drop(sender);

        let ran = Arc::new(AtomicBool::new(false));
        let later = ran.clone();
        runtime.spawn(Box::pin(async move { later.store(true, Ordering::SeqCst) }));
        thread::sleep(Duration::from_millis(50));
        assert!(!ran.load(Ordering::SeqCst), "nothing runs after the close");
    }

    /// AR-4: the tasks run on the threads of the pool, and a timer ends after its time, not before.
    #[test]
    fn ru2_ar4_tasks_run_off_the_main_thread_and_timers_wait_their_time() {
        let pool = ThreadPool::new(2);
        let (done, finished) = async_channel::bounded::<(bool, Duration)>(1);
        let main = thread::current().id();
        let started = Instant::now();
        let timer = pool.timer(Duration::from_millis(30));
        pool.spawn(Box::pin(async move {
            timer.await;
            let _ = done
                .send((thread::current().id() != main, started.elapsed()))
                .await;
        }));
        let (elsewhere, waited) = finished.recv_blocking().expect("the task ends");
        assert!(elsewhere, "not on the thread of the test");
        assert!(waited >= Duration::from_millis(30), "{waited:?}");
    }
}
