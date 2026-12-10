//! Executors and clocks that a test controls.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use crate::{api::BoxFuture, runtime::Runtime};

/// `condition` becomes true soon.
pub fn eventually(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "the condition did not become true"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

/// The result of a future that runs elsewhere. Instead of hanging, the test says that there is none.
pub fn wait<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(thread::Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut context) {
            return result;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "neither a result nor an error");
        thread::park_timeout(left);
    }
}

/// Closed by the test: what waits for it on a thread goes on.
#[derive(Clone)]
pub struct Gate(async_channel::Sender<()>, async_channel::Receiver<()>);

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

impl Gate {
    pub fn new() -> Self {
        let (sender, receiver) = async_channel::bounded(1);
        Self(sender, receiver)
    }

    pub fn open(&self) {
        self.0.close();
    }

    /// Takes the thread.
    pub fn block(&self) {
        let _ = self.1.recv_blocking();
    }
}

/// A fixed number of threads, like the executor of GPUI on Linux.
pub struct Pool(async_channel::Sender<Arc<PoolTask>>);

struct PoolTask {
    state: Mutex<PoolTaskState>,
    queue: async_channel::Sender<Arc<PoolTask>>,
}

struct PoolTaskState {
    future: Option<BoxFuture<'static, ()>>,
    is_queued: bool,
    is_running: bool,
}

impl Pool {
    pub fn new(threads: usize) -> Arc<Self> {
        let (queue, tasks) = async_channel::unbounded::<Arc<PoolTask>>();
        for _ in 0..threads {
            let tasks = tasks.clone();
            thread::spawn(move || {
                while let Ok(task) = tasks.recv_blocking() {
                    task.run();
                }
            });
        }
        Arc::new(Self(queue))
    }
}

impl Runtime for Pool {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        let task = Arc::new(PoolTask {
            state: Mutex::new(PoolTaskState {
                future: Some(task),
                is_queued: false,
                is_running: false,
            }),
            queue: self.0.clone(),
        });
        task.wake();
    }

    /// Like the one of GPUI: without a free thread it does not complete.
    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (sender, receiver) = async_channel::bounded::<()>(1);
        self.spawn(Box::pin(async move {
            ThreadRuntime.timer(duration).await;
            sender.close();
        }));
        Box::pin(async move {
            let _ = receiver.recv().await;
        })
    }
}

impl PoolTask {
    fn run(self: Arc<Self>) {
        let future = {
            let mut state = self.state.lock().unwrap();
            state.is_queued = false;
            state.is_running = true;
            state.future.take()
        };
        let Some(mut future) = future else {
            return;
        };
        let waker = Waker::from(self.clone());
        let poll = future.as_mut().poll(&mut Context::from_waker(&waker));
        let mut state = self.state.lock().unwrap();
        state.is_running = false;
        if poll.is_pending() {
            state.future = Some(future);
            if state.is_queued {
                let _ = self.queue.try_send(self.clone());
            }
        }
    }
}

impl Wake for PoolTask {
    fn wake(self: Arc<Self>) {
        let mut state = self.state.lock().unwrap();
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

/// A thread per task.
pub struct ThreadRuntime;

impl Runtime for ThreadRuntime {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        thread::spawn(move || futures_lite::future::block_on(task));
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (sender, receiver) = async_channel::bounded::<()>(1);
        thread::spawn(move || {
            thread::sleep(duration);
            sender.close();
        });
        Box::pin(async move {
            let _ = receiver.recv().await;
        })
    }
}

/// Tasks run on the thread of the test when it says so, and time moves when it says so.
pub struct ManualRuntime {
    tasks: TaskQueue,
    now: Mutex<Instant>,
    /// When a timer is over, and the channel that is closed then.
    timers: Mutex<Vec<(Instant, async_channel::Sender<()>)>>,
}

type TaskQueue = Arc<Mutex<VecDeque<Arc<ManualTask>>>>;

struct ManualTask {
    future: Mutex<Option<BoxFuture<'static, ()>>>,
    queue: TaskQueue,
}

impl ManualRuntime {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            tasks: TaskQueue::default(),
            now: Mutex::new(Instant::now()),
            timers: Mutex::default(),
        })
    }

    /// Runs the tasks until each one has ended or waits for something.
    pub fn run(&self) {
        loop {
            let Some(task) = self.tasks.lock().unwrap().pop_front() else {
                return;
            };
            let waker = Waker::from(task.clone());
            let mut future = task.future.lock().unwrap();
            if let Some(running) = future.as_mut()
                && running
                    .as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_ready()
            {
                *future = None;
            }
        }
    }

    /// Runs the tasks until nothing happens for this long.
    pub fn advance(&self, duration: Duration) {
        self.run();
        let end = *self.now.lock().unwrap() + duration;
        loop {
            let mut timers = self.timers.lock().unwrap();
            let due = timers.iter().enumerate();
            let due = due.filter(|(_, (time, _))| *time <= end);
            let Some((index, _)) = due.min_by_key(|(_, (time, _))| *time) else {
                break;
            };
            let (time, timer) = timers.remove(index);
            drop(timers);
            *self.now.lock().unwrap() = time;
            timer.close();
            self.run();
        }
        *self.now.lock().unwrap() = end;
    }

    /// How many timers wait: none in a process that does nothing (AR-4).
    pub fn timers(&self) -> usize {
        self.timers
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, timer)| timer.receiver_count() > 0)
            .count()
    }

    /// The result of a future if it is there already.
    pub fn result<T>(&self, future: &mut (impl Future<Output = T> + Unpin)) -> Option<T> {
        self.run();
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::Pin::new(future).poll(&mut context) {
            Poll::Ready(result) => Some(result),
            Poll::Pending => None,
        }
    }
}

impl Runtime for ManualRuntime {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        let task = Arc::new(ManualTask {
            future: Mutex::new(Some(task)),
            queue: self.tasks.clone(),
        });
        task.wake();
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (sender, receiver) = async_channel::bounded::<()>(1);
        let time = self.now() + duration;
        self.timers.lock().unwrap().push((time, sender));
        Box::pin(async move {
            let _ = receiver.recv().await;
        })
    }

    fn now(&self) -> Instant {
        *self.now.lock().unwrap()
    }

    fn is_real_time(&self) -> bool {
        false
    }
}

impl Wake for ManualTask {
    fn wake(self: Arc<Self>) {
        let queue = self.queue.clone();
        queue.lock().unwrap().push_back(self);
    }
}
