//! Notifications about changes of settings.

use async_channel::{Receiver, Sender};

use crate::api::values::Value;

/// The current value of a setting changed.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingChange {
    pub key: String,
    /// `None` when there is no such setting any more.
    pub value: Option<Value>,
}

/// The changes since [`SettingsStore::subscribe`](super::SettingsStore::subscribe), in the order they
/// happened. Dropping it ends the subscription.
#[derive(Debug)]
pub struct SettingChanges(Receiver<SettingChange>);

impl SettingChanges {
    /// The next change. `None` when the store is gone.
    pub async fn next(&mut self) -> Option<SettingChange> {
        self.0.recv().await.ok()
    }

    /// The next change if there is one already.
    pub fn try_next(&mut self) -> Option<SettingChange> {
        self.0.try_recv().ok()
    }
}

#[derive(Default)]
pub(super) struct Subscribers(Vec<Sender<SettingChange>>);

impl Subscribers {
    pub(super) fn add(&mut self) -> SettingChanges {
        let (sender, receiver) = async_channel::unbounded();
        // Subscriptions come and go while nothing changes.
        self.0.retain(|subscriber| !subscriber.is_closed());
        self.0.push(sender);
        SettingChanges(receiver)
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn notify(&mut self, change: &SettingChange) {
        self.0
            .retain(|subscriber| subscriber.try_send(change.clone()).is_ok());
    }
}
