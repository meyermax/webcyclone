//! What the threads of a view and the main thread share: the threads read and change the data and ring the window, the
//! view looks in the frame that follows (`webcyclone_view_api::NativeView::poll`).

use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll, Wake},
    thread,
    time::Duration,
};

use rune::Waker;

/// The data of a view that its threads write.
pub(super) struct Shared<D> {
    data: Mutex<D>,
    /// Grows with every change of the data.
    generation: AtomicU64,
    wake: Mutex<Option<Waker>>,
    /// The view is there: its threads end when it goes.
    alive: AtomicBool,
}

impl<D> Shared<D> {
    pub(super) fn new(data: D) -> Arc<Self> {
        Arc::new(Self {
            data: Mutex::new(data),
            generation: AtomicU64::new(0),
            wake: Mutex::new(None),
            alive: AtomicBool::new(true),
        })
    }

    pub(super) fn data(&self) -> MutexGuard<'_, D> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the data and rings the window.
    pub(super) fn change(&self, change: impl FnOnce(&mut D)) {
        change(&mut self.data());
        self.generation.fetch_add(1, Ordering::SeqCst);
        let wake = self.wake.lock();
        let wake = wake.unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(wake) = wake {
            wake();
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// What wakes the window: before the threads start.
    pub(super) fn connect(&self, wake: Waker) {
        *self.wake.lock().unwrap_or_else(PoisonError::into_inner) = Some(wake);
    }

    pub(super) fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// The view is gone.
    pub(super) fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
    }

    /// Runs a future on the calling thread while the view is there; `None` once it is gone.
    pub(super) fn wait_while<F: Future>(&self, future: F) -> Option<F::Output> {
        wait_while(&|| self.alive(), future)
    }
}

/// Runs a future on the calling thread while `alive` holds; `None` once it does not. The thread looks every half
/// second.
pub(super) fn wait_while<F: Future>(alive: &dyn Fn() -> bool, future: F) -> Option<F::Output> {
    struct Unpark(thread::Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = std::task::Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return Some(output);
        }
        if !alive() {
            return None;
        }
        thread::park_timeout(Duration::from_millis(500));
    }
}
