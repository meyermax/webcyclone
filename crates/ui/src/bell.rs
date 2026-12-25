//! How what happens in the core reaches the window (docs/decisions/0155). Rune calls `poll` of the window on the main
//! thread at the start of each frame, and a window at rest draws no frames; the core tells of changes on its own threads
//! (`Updates`, channels). A task of the project waits for the next change of a source, puts it into an [`Inbox`] and
//! rings the [`Bell`]: Rune's waker, which calls `poll` once. `poll` drains the inboxes and returns whether the window
//! changed. So a window at rest stays at rest, and nothing of the core waits on the main thread (AR-4).

use std::sync::{Arc, Mutex, PoisonError};

use webcyclone_core::{Runtime, api::BoxFuture};

use crate::project::Project;

/// Rune's waker of the window, once the window has one (`AppSpec::setup`). A clone rings the same window.
#[derive(Clone, Default)]
pub struct Bell(Arc<Mutex<Option<rune::Waker>>>);

impl Bell {
    /// The window has started: from now on a ring calls its `poll`.
    pub fn connect(&self, waker: rune::Waker) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker);
    }

    /// Calls `poll` of the window soon, from any thread. Nothing before the window has started: its first frame polls.
    pub fn ring(&self) {
        let waker = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(waker) = waker {
            waker();
        }
    }
}

/// What a source of the core said since the window looked last.
pub struct Inbox<T>(async_channel::Receiver<T>);

impl<T> Inbox<T> {
    /// Nothing comes any more, what came and was not taken included.
    pub fn close(&self) {
        self.0.close();
        self.drain();
    }

    /// Everything that came, the oldest first; empty when nothing did.
    pub fn drain(&self) -> Vec<T> {
        std::iter::from_fn(|| self.0.try_recv().ok()).collect()
    }
}

/// Forwards what `source` says to an inbox of the window and rings the bell after each item, on a task of `runtime`:
/// the task ends with the source (`next` gives `None`) or with the project. `next` takes the next item of the source,
/// such as `|changes| Box::pin(changes.next())`.
pub fn forward<S, T>(
    runtime: &dyn Runtime,
    bell: &Bell,
    mut source: S,
    next: for<'a> fn(&'a mut S) -> BoxFuture<'a, Option<T>>,
) -> Inbox<T>
where
    S: Send + 'static,
    T: Send + 'static,
{
    let (sender, receiver) = async_channel::unbounded();
    let bell = bell.clone();
    runtime.spawn(Box::pin(async move {
        while let Some(item) = next(&mut source).await {
            if sender.send(item).await.is_err() {
                return; // the window is gone
            }
            bell.ring();
        }
    }));
    Inbox(receiver)
}

/// The one answer of `work`, which runs on a task of the project. The work goes on when nobody waits for it any more.
pub fn answer_of<T: Send + 'static>(
    project: &Project,
    bell: &Bell,
    work: impl Future<Output = T> + Send + 'static,
) -> Inbox<T> {
    let (sender, receiver) = async_channel::bounded(1);
    let bell = bell.clone();
    project.runtime.spawn(Box::pin(async move {
        if sender.send(work.await).await.is_ok() {
            bell.ring();
        }
    }));
    Inbox(receiver)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use webcyclone_core::testing::{ThreadRuntime, eventually};

    use super::*;

    /// RU-2: what a source of the core says reaches the inbox of the window, and each item rings the window once; a
    /// window at rest is not rung.
    #[test]
    fn ru2_a_change_of_the_core_rings_the_window_and_waits_in_its_inbox() {
        let bell = Bell::default();
        let rings = Arc::new(AtomicUsize::new(0));
        let counted = rings.clone();
        bell.connect(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        let (sender, receiver) = async_channel::unbounded::<u32>();
        let inbox = forward(&ThreadRuntime, &bell, receiver, |receiver| {
            Box::pin(async move { receiver.recv().await.ok() })
        });
        assert!(inbox.drain().is_empty());
        assert_eq!(
            rings.load(Ordering::SeqCst),
            0,
            "nothing happened, nothing rang"
        );
        sender.try_send(1).unwrap();
        sender.try_send(2).unwrap();
        eventually(|| rings.load(Ordering::SeqCst) == 2);
        assert_eq!(inbox.drain(), [1, 2]);
        assert!(inbox.drain().is_empty(), "each item once");
    }
}
