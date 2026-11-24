//! Notifications about changes of the registry.

use async_channel::{Receiver, Sender};

use crate::{
    id::{ContributionId, PluginId},
    point::ExtensionPoint,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Comes before the contributions of the plugin.
    PluginRegistered(PluginId),
    /// Comes after the contributions of the plugin.
    PluginUnregistered(PluginId),
    Added {
        point: ExtensionPoint,
        id: ContributionId,
        plugin: PluginId,
    },
    Removed {
        point: ExtensionPoint,
        id: ContributionId,
        plugin: PluginId,
    },
}

/// The changes since [`Registry::subscribe`](super::Registry::subscribe), in the order they happened.
/// Dropping it ends the subscription.
///
/// A change says what to look at; by the time it is read the registry may have changed again.
#[derive(Debug)]
pub struct Changes(Receiver<Change>);

impl Changes {
    /// The next change. `None` when the registry is gone.
    pub async fn next(&mut self) -> Option<Change> {
        self.0.recv().await.ok()
    }

    /// The next change if there is one already.
    pub fn try_next(&mut self) -> Option<Change> {
        self.0.try_recv().ok()
    }
}

#[derive(Default)]
pub(super) struct Subscribers(Vec<Sender<Change>>);

impl Subscribers {
    pub(super) fn add(&mut self) -> Changes {
        let (sender, receiver) = async_channel::unbounded();
        // Subscriptions come and go while nothing changes.
        self.0.retain(|subscriber| !subscriber.is_closed());
        self.0.push(sender);
        Changes(receiver)
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn notify(&mut self, change: Change) {
        self.0
            .retain(|subscriber| subscriber.try_send(change.clone()).is_ok());
    }
}
