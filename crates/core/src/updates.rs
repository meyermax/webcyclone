//! Notifications about changes of what the core keeps for the interface.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};

use async_channel::{Receiver, Sender};

use crate::lock;

/// What changed since the last look, each thing once. Dropping it ends the subscription.
///
/// A reader that is slow gets more at once, the memory it takes does not grow.
#[derive(Debug)]
pub struct Updates<K> {
    changed: Arc<Mutex<BTreeSet<K>>>,
    signals: Receiver<()>,
}

impl<K: Ord> Updates<K> {
    /// What changed; waits until something does. `None` when nothing will.
    pub async fn next(&mut self) -> Option<BTreeSet<K>> {
        loop {
            self.signals.recv().await.ok()?;
            // Empty if somebody looked between the change and its signal.
            let changed = self.try_next();
            if !changed.is_empty() {
                return Some(changed);
            }
        }
    }

    /// What changed, possibly nothing.
    pub fn try_next(&mut self) -> BTreeSet<K> {
        std::mem::take(&mut lock(&self.changed))
    }
}

/// The other side of [`Updates`].
pub(crate) struct Subscribers<K>(Vec<Subscriber<K>>);

struct Subscriber<K> {
    changed: Arc<Mutex<BTreeSet<K>>>,
    /// Holds one signal at most.
    signal: Sender<()>,
}

impl<K> Default for Subscribers<K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: Clone + Ord> Subscribers<K> {
    pub(crate) fn add(&mut self) -> Updates<K> {
        let (signal, signals) = async_channel::bounded(1);
        let changed = Arc::<Mutex<BTreeSet<K>>>::default();
        // Subscriptions come and go while nothing changes.
        self.0.retain(|subscriber| !subscriber.signal.is_closed());
        self.0.push(Subscriber {
            changed: changed.clone(),
            signal,
        });
        Updates { changed, signals }
    }

    pub(crate) fn notify(&mut self, changed: impl IntoIterator<Item = K>) {
        let changed: BTreeSet<_> = changed.into_iter().collect();
        if changed.is_empty() {
            return;
        }
        self.0.retain(|subscriber| {
            lock(&subscriber.changed).extend(changed.iter().cloned());
            // The channel is full when a signal is there already.
            let _ = subscriber.signal.try_send(());
            !subscriber.signal.is_closed()
        });
    }
}

#[cfg(test)]
mod tests {
    use futures_lite::future::{block_on, poll_once};

    use super::*;

    #[test]
    fn ar4_a_slow_reader_gets_everything_that_changed_once() {
        let mut subscribers = Subscribers::default();
        let mut updates = subscribers.add();
        for changed in [["a", "b"], ["b", "c"], ["a", "c"]] {
            subscribers.notify(changed);
        }
        assert_eq!(
            block_on(updates.next()),
            Some(BTreeSet::from(["a", "b", "c"]))
        );
        assert_eq!(block_on(poll_once(updates.next())), None);
        subscribers.notify(["d"]);
        assert_eq!(updates.try_next(), BTreeSet::from(["d"]));
        assert_eq!(
            block_on(poll_once(updates.next())),
            None,
            "a signal whose change is taken already is nothing new"
        );
        subscribers.notify([]);
        subscribers.notify(["e"]);
        assert_eq!(block_on(updates.next()), Some(BTreeSet::from(["e"])));
        drop(subscribers);
        assert_eq!(block_on(updates.next()), None);
    }

    #[test]
    fn rel1_a_subscription_nobody_reads_is_forgotten() {
        let mut subscribers = Subscribers::<u8>::default();
        drop(subscribers.add());
        let _kept = subscribers.add();
        assert_eq!(subscribers.0.len(), 1);
        drop(subscribers.add());
        subscribers.notify([1]);
        assert_eq!(subscribers.0.len(), 1);
    }
}
