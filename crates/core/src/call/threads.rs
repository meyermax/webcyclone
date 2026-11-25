//! The threads a plugin may take (REL-1).

use std::{
    pin::Pin,
    task::{Context, Poll},
};

use async_channel::{Receiver, Sender};

use crate::api::BoxFuture;

/// How many threads the handlers of one plugin may take at the same time. A handler takes one while its
/// code runs and gives it back at every `await`, so any number of handlers may wait for something.
pub(crate) struct Threads {
    /// As many signals as there are free threads.
    free: Receiver<()>,
    back: Sender<()>,
}

/// Taken. Dropping it gives the thread back.
struct Thread(Sender<()>);

impl Threads {
    pub(super) fn new(count: usize) -> Self {
        let (back, free) = async_channel::bounded(count.max(1));
        for _ in 0..count.max(1) {
            let _ = back.try_send(()); // never full
        }
        Self { free, back }
    }

    pub(super) fn are_taken(&self) -> bool {
        self.free.is_empty()
    }

    fn take(&self) -> BoxFuture<'static, Thread> {
        let (free, back) = (self.free.clone(), self.back.clone());
        Box::pin(async move {
            let _ = free.recv().await; // `back` keeps the channel open
            Thread(back)
        })
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        let _ = self.0.try_send(()); // never full
    }
}

/// A future that is polled, and dropped with [`OnThread::discard`], only with a thread of the plugin.
pub(super) struct OnThread<'a, F> {
    future: F,
    threads: &'a Threads,
    waiting: Option<BoxFuture<'static, Thread>>,
}

impl<'a, F> OnThread<'a, F> {
    pub(super) fn new(future: F, threads: &'a Threads) -> Self {
        Self {
            future,
            threads,
            waiting: None,
        }
    }

    pub(super) async fn discard(self) {
        let thread = match self.waiting {
            Some(waiting) => waiting.await,
            None => self.threads.take().await,
        };
        drop(self.future);
        drop(thread);
    }
}

impl<F: Future + Unpin> Future for OnThread<'_, F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let this = &mut *self;
        let waiting = this.waiting.get_or_insert_with(|| this.threads.take());
        let Poll::Ready(_thread) = waiting.as_mut().poll(cx) else {
            return Poll::Pending;
        };
        this.waiting = None;
        Pin::new(&mut this.future).poll(cx)
    }
}
