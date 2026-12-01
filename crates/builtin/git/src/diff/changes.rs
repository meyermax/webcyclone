//! What tells an open difference that a side of it changed: the file on the disk, the open document, HEAD or
//! the index (GIT-3, AR-4). The handlers of the plugin say what changed; a view waits at an `await` and reads
//! its sides again. No GPUI and no thread: a handler stores a number and wakes who waits.
//!
//! Only the files that an open difference watches are counted ([`Changes::watch`]), so a project where
//! thousands of files change keeps no list of them.

use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

/// The news for the open differences. One for the plugin.
#[derive(Default)]
pub struct Changes {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Grows with every change.
    generation: u64,
    /// The last change of everything: HEAD, the repository, the trust.
    everything: u64,
    /// The watched files: how many watch each, and its last change.
    files: HashMap<String, (usize, u64)>,
    wakers: Vec<Waker>,
}

/// Files that a difference watches, as long as it lives.
pub struct Watch {
    changes: Arc<Changes>,
    paths: Vec<String>,
}

impl Changes {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts the changes of these files from now on.
    pub fn watch(self: &Arc<Self>, paths: Vec<String>) -> Watch {
        let mut inner = self.lock();
        for path in &paths {
            inner.files.entry(path.clone()).or_insert((0, 0)).0 += 1;
        }
        drop(inner);
        Watch {
            changes: self.clone(),
            paths,
        }
    }

    /// A file of the project changed: on the disk, or the text of its document.
    pub fn file(&self, path: &str) {
        let mut inner = self.lock();
        let generation = inner.generation + 1;
        let Some((_, changed)) = inner.files.get_mut(path) else {
            return;
        };
        *changed = generation;
        inner.generation = generation;
        wake(inner);
    }

    /// Anything may have changed: HEAD, the repository, the trust, events that were lost.
    pub fn everything(&self) {
        let mut inner = self.lock();
        inner.generation += 1;
        inner.everything = inner.generation;
        wake(inner);
    }
}

fn wake(mut inner: MutexGuard<'_, Inner>) {
    let wakers = std::mem::take(&mut inner.wakers);
    drop(inner);
    for waker in wakers {
        waker.wake();
    }
}

impl Watch {
    /// The last change that concerns the watched files.
    pub fn seen(&self) -> u64 {
        let inner = self.changes.lock();
        self.last(&inner)
    }

    fn last(&self, inner: &Inner) -> u64 {
        let files = self.paths.iter().filter_map(|path| inner.files.get(path));
        files
            .map(|(_, changed)| *changed)
            .fold(inner.everything, u64::max)
    }

    /// Ends with the last change once there is one after `seen`.
    pub fn after(&self, seen: u64) -> After<'_> {
        After { watch: self, seen }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut inner = self.changes.lock();
        for path in &self.paths {
            if let Some((watching, _)) = inner.files.get_mut(path) {
                *watching -= 1;
                if *watching == 0 {
                    inner.files.remove(path);
                }
            }
        }
    }
}

/// See [`Watch::after`].
pub struct After<'a> {
    watch: &'a Watch,
    seen: u64,
}

impl Future for After<'_> {
    type Output = u64;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u64> {
        let mut inner = self.watch.changes.lock();
        let last = self.watch.last(&inner);
        if last > self.seen {
            return Poll::Ready(last);
        }
        inner.wakers.push(cx.waker().clone());
        Poll::Pending
    }
}

/// Which of two futures ended first.
#[derive(Debug, PartialEq, Eq)]
pub enum Either<A, B> {
    First(A),
    Second(B),
}

/// Ends with the future that ends first; the other one is dropped: a comparison that a newer change makes
/// stale is stopped this way (`Watch::after` is the second one).
pub fn first_of<A: Future, B: Future>(first: A, second: B) -> FirstOf<A, B> {
    FirstOf {
        first: Box::pin(first),
        second: Box::pin(second),
    }
}

/// See [`first_of`].
pub struct FirstOf<A, B> {
    first: Pin<Box<A>>,
    second: Pin<Box<B>>,
}

impl<A: Future, B: Future> Future for FirstOf<A, B> {
    type Output = Either<A::Output, B::Output>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if let Poll::Ready(output) = this.first.as_mut().poll(cx) {
            return Poll::Ready(Either::First(output));
        }
        match this.second.as_mut().poll(cx) {
            Poll::Ready(output) => Poll::Ready(Either::Second(output)),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        task::Wake,
    };

    use super::*;

    /// AR-4: of a reading and a newer change, the one that ends first wins; the other is dropped.
    #[test]
    fn ar4_the_first_of_two_futures() {
        let waker = Waker::from(Arc::new(Count(AtomicUsize::new(0))));
        let mut context = Context::from_waker(&waker);
        let mut ready = first_of(std::future::ready(1), std::future::pending::<u8>());
        assert_eq!(
            Pin::new(&mut ready).poll(&mut context),
            Poll::Ready(Either::First(1))
        );
        let mut second = first_of(std::future::pending::<u8>(), std::future::ready(2));
        assert_eq!(
            Pin::new(&mut second).poll(&mut context),
            Poll::Ready(Either::Second(2))
        );
        let mut neither = first_of(std::future::pending::<u8>(), std::future::pending::<u8>());
        assert_eq!(Pin::new(&mut neither).poll(&mut context), Poll::Pending);
    }

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn poll(future: &mut After<'_>, waker: &Waker) -> Poll<u64> {
        Pin::new(future).poll(&mut Context::from_waker(waker))
    }

    /// GIT-3, AR-4: a difference hears of its files and of everything, not of other files; a file nobody
    /// watches is not kept.
    #[test]
    fn git3_a_difference_hears_of_its_own_files() {
        let changes = Changes::new();
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        let watch = changes.watch(vec!["src/a.ts".into()]);
        let seen = watch.seen();
        let mut after = watch.after(seen);
        assert_eq!(poll(&mut after, &waker), Poll::Pending);
        changes.file("src/other.ts");
        assert_eq!(poll(&mut after, &waker), Poll::Pending);
        changes.file("src/a.ts");
        assert!(count.0.load(Ordering::SeqCst) >= 1, "woken");
        let Poll::Ready(now) = poll(&mut after, &waker) else {
            panic!("the change of its file");
        };
        let mut after = watch.after(now);
        assert_eq!(poll(&mut after, &waker), Poll::Pending);
        changes.everything();
        assert!(matches!(poll(&mut after, &waker), Poll::Ready(_)));
        drop(watch);
        assert!(changes.lock().files.is_empty(), "nobody watches");
        changes.file("src/a.ts");
        assert!(changes.lock().files.is_empty());
    }

    /// Two differences of one file: the file is watched until the last one goes.
    #[test]
    fn git3_a_file_is_watched_while_a_difference_has_it() {
        let changes = Changes::new();
        let first = changes.watch(vec!["a".into()]);
        let second = changes.watch(vec!["a".into(), "b".into()]);
        drop(first);
        changes.file("a");
        assert!(second.seen() > 0);
        drop(second);
        assert!(changes.lock().files.is_empty());
    }
}
