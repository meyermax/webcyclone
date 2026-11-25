//! Messages that the user can act on: the service `notifications` of the host and what the interface
//! reads (PL-9).

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        diagnostics::Severity,
        errors::ApiError,
        notifications::{Notification, Notifications},
        texts::{Message, MessageArgument},
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    registry::{Entry, Registry},
    updates::{Subscribers, Updates},
};

/// The notifications that are shown. A clone is the same store.
#[derive(Clone)]
pub struct NotificationStore {
    registry: Registry,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    shown: BTreeMap<ContributionId, Shown>,
    last: u64,
    subscribers: Subscribers<String>,
}

#[derive(PartialEq, Eq)]
struct Shown {
    /// The one that was shown later has the bigger number.
    number: u64,
    arguments: Vec<MessageArgument>,
}

/// A notification to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownNotification {
    pub id: String,
    pub severity: Severity,
    pub text: String,
    pub actions: Vec<ShownAction>,
}

/// A button of a notification. Pressing it runs the command and hides the notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownAction {
    pub title: String,
    pub command: String,
}

impl NotificationStore {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            state: Arc::default(),
        }
    }

    /// What to draw in a language, in the order it was shown. A notification of a plugin that is removed is
    /// not there; the changes of the registry say when that happens.
    pub fn shown(&self, locale: &str) -> Vec<ShownNotification> {
        let state = lock(&self.state);
        let mut shown: Vec<_> = state.shown.iter().collect();
        shown.sort_by_key(|(_, shown)| shown.number);
        let shown = shown.into_iter().filter_map(|(id, shown)| {
            let entry = self.registry.get::<Notification>(*id)?;
            let plugin = entry.plugin.as_str();
            let text = Message {
                key: entry.value.text_key.clone(),
                arguments: shown.arguments.clone(),
            };
            let actions = entry.value.actions.iter().map(|action| ShownAction {
                title: self.registry.text(plugin, &action.title_key, locale),
                command: action.command.clone(),
            });
            Some(ShownNotification {
                id: entry.value.id.clone(),
                severity: entry.value.severity,
                text: self.registry.message(plugin, &text, locale),
                actions: actions.collect(),
            })
        });
        shown.collect()
    }

    /// The ids of the notifications that change from now on.
    pub fn subscribe(&self) -> Updates<String> {
        lock(&self.state).subscribers.add()
    }

    fn entry(&self, notification: &str) -> Result<Arc<Entry<Notification>>, ApiError> {
        let found = self.registry.find::<Notification>(notification);
        found.ok_or_else(|| {
            ErrorCode::NotificationsUnknown.error(
                format!("notification {notification}"),
                "there is no such notification",
                "the id of a registered notification",
                "correct the id or enable the plugin that has the notification",
            )
        })
    }
}

/// The service of the host. The interface hides a notification that the user closed the same way.
impl Notifications for NotificationStore {
    fn show(&self, notification: String, arguments: Vec<MessageArgument>) -> Result<(), ApiError> {
        let entry = self.entry(&notification)?;
        let entries = self.registry.all::<Notification>();
        let mut state = lock(&self.state);
        // Of the notifications that are gone.
        state
            .shown
            .retain(|id, _| entries.iter().any(|entry| entry.id == *id));
        let number = match state.shown.get(&entry.id) {
            Some(shown) if shown.arguments == arguments => return Ok(()),
            // It stays where it is.
            Some(shown) => shown.number,
            None => {
                state.last += 1;
                state.last
            }
        };
        state.shown.insert(entry.id, Shown { number, arguments });
        state.subscribers.notify([notification]);
        Ok(())
    }

    fn hide(&self, notification: String) -> Result<(), ApiError> {
        let entry = self.entry(&notification)?;
        let mut state = lock(&self.state);
        if state.shown.remove(&entry.id).is_some() {
            state.subscribers.notify([notification]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
