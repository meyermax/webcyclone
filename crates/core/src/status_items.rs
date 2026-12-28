//! What plugins show in the status bar: the service `status-bar` of the host and what the interface reads
//! (PL-9, UI-7).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        errors::ApiError,
        icons::Icon,
        status_bar::{ProgressReport, Side, Status, StatusBar, StatusItem, StatusLevel},
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    registry::Registry,
    updates::{Subscribers, Updates},
};

/// The status items that have something to show. A clone is the same store.
#[derive(Clone)]
pub struct StatusItems {
    registry: Registry,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// What the plugin last said of an item: `None` that it shows nothing. An item it has not spoken of yet
    /// shows its `initial` status, data of the manifest: a third-party plugin is not woken at the start (PL-3).
    shown: HashMap<ContributionId, Option<Status>>,
    subscribers: Subscribers<String>,
}

/// An item to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownStatusItem {
    pub id: String,
    pub side: Side,
    pub order: i32,
    pub text: String,
    pub tooltip: Option<String>,
    pub level: StatusLevel,
    pub command: Option<String>,
    /// Shown before the text (0.3, UI-7): the branch of the repository.
    pub icon: Option<Icon>,
}

/// The longest text of an item of a third-party plugin, in characters: the tooltip says the rest.
pub const LONGEST_LABEL: usize = 60;

impl StatusItems {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            state: Arc::default(),
        }
    }

    /// The items to draw in a language: the ones of one side from the edge of the window. An item of a
    /// plugin that is removed is not there; the changes of the registry say when that happens.
    pub fn items(&self, locale: &str) -> Vec<ShownStatusItem> {
        let entries = self.registry.all::<StatusItem>();
        let state = lock(&self.state);
        let shown = entries.iter().filter_map(|entry| {
            let status = match state.shown.get(&entry.id) {
                Some(status) => status.as_ref()?,
                None => entry.value.initial.as_ref()?,
            };
            let plugin = entry.plugin.as_str();
            let text = |message| self.registry.message(plugin, message, locale);
            let mut label = text(&status.text);
            // The bar is of everybody: the item of a third-party plugin is a word or two (docs/decisions/0216).
            let info = self.registry.plugin(plugin);
            if info.is_some_and(|info| info.trust == crate::point::TrustLevel::ThirdParty) {
                crate::shown::cut(&mut label, LONGEST_LABEL);
            }
            Some(ShownStatusItem {
                id: entry.value.id.clone(),
                side: entry.value.side,
                order: entry.value.order,
                text: label,
                tooltip: status.tooltip.as_ref().map(text),
                level: status.level,
                command: status.command.clone(),
                icon: status.icon.clone(),
            })
        });
        let mut shown: Vec<_> = shown.collect();
        shown.sort_by_key(|item| (item.side, item.order));
        shown
    }

    /// The ids of the items that change from now on.
    pub fn subscribe(&self) -> Updates<String> {
        lock(&self.state).subscribers.add()
    }
}

/// The service of the host.
impl StatusBar for StatusItems {
    fn update(&self, item: String, mut status: Option<Status>) -> Result<(), ApiError> {
        let entry = self.registry.find::<StatusItem>(&item).ok_or_else(|| {
            ErrorCode::StatusBarUnknown.error(
                format!("status item {item}"),
                "there is no such status item",
                "the id of a registered status item",
                "correct the id or enable the plugin that has the item",
            )
        })?;
        let place = format!("plugin {}, status item {item}", entry.plugin);
        for message in status.iter().flat_map(|status| {
            let tooltip = status.tooltip.iter();
            std::iter::once(&status.text).chain(tooltip)
        }) {
            let plugin = entry.plugin.as_str();
            self.registry.check_message(plugin, message, &place)?;
        }
        if let Some(status) = &mut status {
            let plugin = entry.plugin.as_str();
            for message in std::iter::once(&mut status.text).chain(&mut status.tooltip) {
                self.registry
                    .bound_arguments(plugin, &mut message.arguments);
            }
        }
        let entries = self.registry.all::<StatusItem>();
        let mut state = lock(&self.state);
        // Of the items that are gone.
        state
            .shown
            .retain(|id, _| entries.iter().any(|entry| entry.id == *id));
        let before = match state.shown.get(&entry.id) {
            Some(status) => status.as_ref(),
            None => entry.value.initial.as_ref(),
        };
        let changed = before != status.as_ref();
        state.shown.insert(entry.id, status);
        if changed {
            state.subscribers.notify([item]);
        }
        Ok(())
    }

    /// For the call whose code runs on this thread, as the host of third-party plugins named it or as the handler of a
    /// built-in plugin runs; outside such a call nothing (UI-10, docs/decisions/0115).
    fn progress(&self, report: Option<ProgressReport>) -> Result<(), ApiError> {
        match crate::operations::call::reporting() {
            Some(operation) => operation.report(report),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
