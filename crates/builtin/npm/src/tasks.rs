//! What the tasks of the plugin wait on: a signal of a change and the first of several futures. The plugin
//! depends on the plugin API alone (AR-3), so these are written here, as in the plugins `search` and `lsp`.

use std::{
    future::{Future, poll_fn},
    pin::Pin,
    sync::{Mutex, MutexGuard, PoisonError},
    task::{Poll, Waker},
};

/// The lock of a state that a panic of another handler does not take away (REL-1).
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A count of changes that tasks wait on.
#[derive(Default)]
pub struct Signal(Mutex<(u64, Vec<Waker>)>);

impl Signal {
    pub fn generation(&self) -> u64 {
        lock(&self.0).0
    }

    pub fn notify(&self) {
        let wakers = {
            let mut state = lock(&self.0);
            state.0 += 1;
            std::mem::take(&mut state.1)
        };
        wakers.into_iter().for_each(Waker::wake);
    }

    /// Completes when something changed after the generation.
    pub async fn changed(&self, generation: u64) {
        poll_fn(|cx| {
            let mut state = lock(&self.0);
            if state.0 != generation {
                return Poll::Ready(());
            }
            if !state.1.iter().any(|waker| waker.will_wake(cx.waker())) {
                state.1.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await;
    }
}

/// What came first of two futures.
pub enum First<A, B> {
    Left(A),
    Right(B),
}

pub async fn first<A, B>(
    left: impl Future<Output = A>,
    right: impl Future<Output = B>,
) -> First<A, B> {
    let (mut left, mut right) = (std::pin::pin!(left), std::pin::pin!(right));
    poll_fn(|cx| {
        if let Poll::Ready(value) = left.as_mut().poll(cx) {
            return Poll::Ready(First::Left(value));
        }
        if let Poll::Ready(value) = right.as_mut().poll(cx) {
            return Poll::Ready(First::Right(value));
        }
        Poll::Pending
    })
    .await
}

/// A future of [`first_of`].
pub type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The key and the output of the first of the futures that completes; `None` when there are none.
pub async fn first_of<K: Copy, T>(mut futures: Vec<(K, Boxed<'_, T>)>) -> Option<(K, T)> {
    if futures.is_empty() {
        return None;
    }
    poll_fn(|cx| {
        for (key, future) in &mut futures {
            if let Poll::Ready(value) = future.as_mut().poll(cx) {
                return Poll::Ready(Some((*key, value)));
            }
        }
        Poll::Pending
    })
    .await
}
