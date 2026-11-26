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

/// The readings of the settings files since
/// [`SettingsStore::subscribe_files`](super::SettingsStore::subscribe_files): what is wrong with them may
/// be another thing now. Dropping it ends the subscription.
#[derive(Debug)]
pub struct FileChanges(Receiver<()>);

impl FileChanges {
    /// Waits until the files were read after the last call. `None` when the store is gone.
    pub async fn next(&mut self) -> Option<()> {
        self.0.recv().await.ok()
    }

    /// Whether the files were read since the last call.
    pub fn try_next(&mut self) -> Option<()> {
        self.0.try_recv().ok()
    }
}

/// The subscribers of [`FileChanges`].
#[derive(Default)]
pub(super) struct FileSubscribers(Vec<Sender<()>>);

impl FileSubscribers {
    pub(super) fn add(&mut self) -> FileChanges {
        // One is enough: it says that something happened since the last look.
        let (sender, receiver) = async_channel::bounded(1);
        self.0.retain(|subscriber| !subscriber.is_closed());
        self.0.push(sender);
        FileChanges(receiver)
    }

    pub(super) fn notify(&mut self) {
        self.0.retain(|subscriber| {
            !matches!(
                subscriber.try_send(()),
                Err(async_channel::TrySendError::Closed(()))
            )
        });
    }
}
