//! What a view waits for without threads of its own (docs/decisions/0167): the source of a view gives futures — a part of
//! the log, the details of a commit, the news of the plugin — whose work runs on the threads of the plugin, and the view
//! polls them on the main thread in the frame after one of them woke it. A future that is dropped stops what it waits
//! for, so an older reading never writes over a newer one.

use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake},
};

use rune::Waker;

/// What the futures of a view wake: it remembers that it rang and wakes the window, which asks the view in the frame that
/// follows (`NativeView::poll`).
#[derive(Default)]
pub(super) struct Alarm {
    rang: AtomicBool,
    window: Mutex<Option<Waker>>,
}

impl Alarm {
    pub(super) fn new() -> Arc<Self> {
        Arc::default()
    }

    /// What wakes the window: it rings at once, for what the view has to look at first.
    pub(super) fn connect(&self, window: Waker) {
        *self.window.lock().unwrap_or_else(PoisonError::into_inner) = Some(window);
        self.ring();
    }

    pub(super) fn ring(&self) {
        self.rang.store(true, Ordering::SeqCst);
        let window = self.window.lock();
        let window = window.unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(window) = window {
            window();
        }
    }

    /// Whether it rang since the last call.
    pub(super) fn take(&self) -> bool {
        self.rang.swap(false, Ordering::SeqCst)
    }

    /// Looks whether a future has its answer; without one it rings when there is.
    pub(super) fn look<F: Future + ?Sized>(
        self: &Arc<Self>,
        future: Pin<&mut F>,
    ) -> Option<F::Output> {
        let waker = std::task::Waker::from(self.clone());
        match future.poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(answer) => Some(answer),
            Poll::Pending => None,
        }
    }
}

impl Wake for Alarm {
    fn wake(self: Arc<Self>) {
        self.ring();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.ring();
    }
}

#[cfg(test)]
mod tests {
    use std::{pin::pin, sync::atomic::AtomicUsize};

    use super::*;
    use crate::log::{Fed, Feed, Reading};

    /// AR-4: the alarm rings when what a future waits for comes, once for the view, and wakes the window.
    #[test]
    fn rs5_ar4_the_alarm_rings_when_a_part_comes() {
        let woken = Arc::new(AtomicUsize::new(0));
        let alarm = Alarm::new();
        let counted = woken.clone();
        alarm.connect(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(alarm.take(), "the first look needs no news");
        assert!(!alarm.take());
        let feed = Arc::new(Feed::default());
        let reading = Reading::new(feed.clone(), Box::new(()));
        assert!(alarm.look(pin!(reading.next())).is_none());
        assert!(!alarm.take(), "nothing came yet");
        let before = woken.load(Ordering::SeqCst);
        feed.send(Fed::NoRepository);
        assert!(alarm.take());
        assert_eq!(woken.load(Ordering::SeqCst), before + 1);
        assert!(matches!(
            alarm.look(pin!(reading.next())),
            Some(Some(Fed::NoRepository))
        ));
    }
}
