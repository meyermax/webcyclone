//! What the plugin waits with. It has no executor and no crate for futures (AR-3, docs/decisions/0016),
//! so the few pieces it needs are here.

use std::{
    collections::VecDeque,
    future::{Future, poll_fn},
    pin::Pin,
    sync::{Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

use webcyclone_plugin_api::BoxFuture;

/// A lock that a panic of another thread does not make unusable: no critical section of the plugin leaves a
/// value half-changed.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the thread back once. Long work calls it now and then: the core takes a thread of the plugin away
/// at an `await` only, and a search that is not needed any more is dropped there (`search-handler`).
pub(crate) fn yield_now() -> impl Future<Output = ()> {
    let mut yielded = false;
    poll_fn(move |cx| {
        if yielded {
            return Poll::Ready(());
        }
        yielded = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
}

/// Says that something changed: the searches that wait for more files learn it.
#[derive(Default)]
pub(crate) struct Signal(Mutex<SignalState>);

#[derive(Default)]
struct SignalState {
    generation: u64,
    waiting: Vec<Waker>,
}

impl Signal {
    /// What [`Signal::changed`] compares with. Read it together with what it is about, under one lock.
    pub(crate) fn generation(&self) -> u64 {
        lock(&self.0).generation
    }

    pub(crate) fn notify(&self) {
        let waiting = {
            let mut state = lock(&self.0);
            state.generation += 1;
            std::mem::take(&mut state.waiting)
        };
        // Not under the lock: a waker may run code of the executor.
        waiting.into_iter().for_each(Waker::wake);
    }

    /// Completes when it was notified after `generation`.
    pub(crate) fn changed(&self, generation: u64) -> impl Future<Output = ()> + '_ {
        poll_fn(move |cx| {
            let mut state = lock(&self.0);
            if state.generation != generation {
                return Poll::Ready(());
            }
            if !state
                .waiting
                .iter()
                .any(|waker| waker.will_wake(cx.waker()))
            {
                state.waiting.push(cx.waker().clone());
            }
            Poll::Pending
        })
    }
}

/// Several calls that wait for the disk at the same time, with the answers in the order of the calls: a slow
/// directory does not hold the others back, and the order of the results stays the same.
pub(crate) struct InOrder<'a, T> {
    slots: VecDeque<Slot<'a, T>>,
}

enum Slot<'a, T> {
    Running(BoxFuture<'a, T>),
    Done(T),
}

impl<'a, T> InOrder<'a, T> {
    pub(crate) fn new() -> Self {
        Self {
            slots: VecDeque::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn push(&mut self, future: BoxFuture<'a, T>) {
        self.slots.push_back(Slot::Running(future));
    }

    /// The answer of the first call. `None` when there is none.
    pub(crate) async fn next(&mut self) -> Option<T> {
        poll_fn(|cx| self.poll_first(cx)).await
    }

    /// The same as a poll: whoever calls it learns that the answer is not there yet.
    pub(crate) fn poll_first(&mut self, cx: &mut Context<'_>) -> Poll<Option<T>> {
        for slot in &mut self.slots {
            if let Slot::Running(future) = slot
                && let Poll::Ready(answer) = Pin::new(future).poll(cx)
            {
                *slot = Slot::Done(answer);
            }
        }
        match self.slots.front() {
            None => Poll::Ready(None),
            Some(Slot::Running(_)) => Poll::Pending,
            Some(Slot::Done(_)) => match self.slots.pop_front() {
                Some(Slot::Done(answer)) => Poll::Ready(Some(answer)),
                _ => unreachable!("the front slot is done"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        task::Wake,
    };

    use super::*;

    struct Counted(AtomicUsize);

    impl Wake for Counted {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn poll<F: Future + Unpin>(future: &mut F, waker: &Arc<Counted>) -> Poll<F::Output> {
        let waker = Waker::from(waker.clone());
        Pin::new(future).poll(&mut Context::from_waker(&waker))
    }

    /// AR-4: long work is cancelled between its parts.
    #[test]
    fn ar4_yielding_gives_the_thread_back_once() {
        let waker = Arc::new(Counted(AtomicUsize::new(0)));
        let mut yielding = Box::pin(yield_now());
        assert_eq!(poll(&mut yielding, &waker), Poll::Pending);
        assert_eq!(waker.0.load(Ordering::Relaxed), 1, "it is polled again");
        assert_eq!(poll(&mut yielding, &waker), Poll::Ready(()));
    }

    #[test]
    fn nav6_a_signal_wakes_whoever_waits_for_a_change() {
        let signal = Signal::default();
        let waker = Arc::new(Counted(AtomicUsize::new(0)));
        let before = signal.generation();
        let mut changed = Box::pin(signal.changed(before));
        assert_eq!(poll(&mut changed, &waker), Poll::Pending);
        assert_eq!(poll(&mut changed, &waker), Poll::Pending);
        signal.notify();
        assert_eq!(waker.0.load(Ordering::Relaxed), 1, "one waker, woken once");
        assert_eq!(poll(&mut changed, &waker), Poll::Ready(()));
        // A change before the wait is not missed.
        let mut late = Box::pin(signal.changed(before));
        assert_eq!(poll(&mut late, &waker), Poll::Ready(()));
    }

    #[test]
    fn nav7_answers_come_in_the_order_of_the_calls() {
        let waker = Arc::new(Counted(AtomicUsize::new(0)));
        let gates: Vec<Arc<Mutex<bool>>> = (0..3).map(|_| Arc::default()).collect();
        let mut calls = InOrder::new();
        for (number, gate) in gates.iter().enumerate() {
            let gate = gate.clone();
            calls.push(Box::pin(poll_fn(move |_| match *lock(&gate) {
                true => Poll::Ready(number),
                false => Poll::Pending,
            })));
        }
        assert_eq!(calls.len(), 3);
        let mut next = Box::pin(async {
            let mut answers = Vec::new();
            while let Some(answer) = calls.next().await {
                answers.push(answer);
            }
            answers
        });
        *lock(&gates[2]) = true;
        assert!(
            poll(&mut next, &waker).is_pending(),
            "the first one is not there"
        );
        *lock(&gates[0]) = true;
        assert!(poll(&mut next, &waker).is_pending());
        *lock(&gates[1]) = true;
        assert_eq!(poll(&mut next, &waker), Poll::Ready(vec![0, 1, 2]));
    }
}
