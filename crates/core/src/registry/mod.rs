//! The registry of plugins and of what they contribute to the extension points.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        Plugin,
        errors::ApiError,
        manifest::{Contribution, Manifest},
    },
    error::ErrorCode,
    id::{ContributionId, PluginId},
    lock,
    point::{ExtensionPoint, TrustLevel},
    strings::Strings,
};

mod check;
mod plugin;
mod subscription;
mod tables;
#[cfg(test)]
mod tests;

pub(crate) use plugin::PluginRecord;
pub use plugin::{PluginInfo, PluginStats};
pub use subscription::{Change, Changes};
pub use tables::{Contributed, Entry};

use subscription::Subscribers;
use tables::Tables;

/// The plugins of the application and their contributions. A clone is the same registry.
///
/// All methods answer at once and may be called on any thread, on the one that draws too (AR-4).
/// None of them runs code of a plugin.
///
/// The handlers of a plugin hold the services of the host, and those usually hold the registry: it is
/// freed only after its plugins are unregistered.
#[derive(Clone)]
pub struct Registry {
    state: Arc<Mutex<State>>,
    required_trust: fn(ExtensionPoint) -> TrustLevel,
}

#[derive(Default)]
struct State {
    plugins: BTreeMap<PluginId, Arc<PluginRecord>>,
    tables: Tables,
    /// Where each contribution is and whose it is.
    contributions: BTreeMap<ContributionId, (ExtensionPoint, PluginId)>,
    last_contribution: u64,
    subscribers: Subscribers,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    pub fn new() -> Self {
        Self::with_required_trust(ExtensionPoint::required_trust)
    }

    /// A registry whose points are open to other trust levels than [`ExtensionPoint::required_trust`]
    /// says.
    fn with_required_trust(required_trust: fn(ExtensionPoint) -> TrustLevel) -> Self {
        Self {
            state: Arc::default(),
            required_trust,
        }
    }

    /// Adds a plugin with everything its manifest contributes, or nothing: after an error the
    /// registry is the same as before.
    ///
    /// `trust` is what the caller knows about the plugin: the application registers the plugins it was
    /// built with as [`TrustLevel::BuiltIn`], the plugin host registers everything else as
    /// [`TrustLevel::ThirdParty`].
    pub fn register(&self, plugin: Plugin, trust: TrustLevel) -> Result<PluginId, ApiError> {
        let Plugin { manifest, handlers } = plugin;
        let Manifest {
            id,
            version,
            api_version,
            contributions,
            strings,
        } = manifest;
        let record = Arc::new(PluginRecord::new(
            PluginInfo::new(&id, &version, &api_version, trust)?,
            Strings::parse(&strings, &id)?,
            handlers,
        ));
        let plugin = record.info.id.clone();

        let mut state = lock(&self.state);
        if state.plugins.contains_key(&plugin) {
            return Err(ErrorCode::PluginDuplicate.error(
                format!("plugin {id}"),
                "a plugin with this id is already registered",
                "an id that no other plugin has",
                "change the id in the manifest or remove the other plugin",
            ));
        }
        let mut keys = BTreeSet::new();
        for contribution in &contributions {
            self.check(&state, &record, contribution)?;
            check::unique_in_manifest(&mut keys, &plugin, contribution)?;
        }

        state.plugins.insert(plugin.clone(), record);
        state
            .subscribers
            .notify(Change::PluginRegistered(plugin.clone()));
        for contribution in contributions {
            state.add(&plugin, contribution);
        }
        Ok(plugin)
    }

    /// Removes a plugin with all its contributions. Calls of its handlers that are running end on
    /// their own.
    pub fn unregister(&self, plugin: &str) -> Result<(), ApiError> {
        let mut state = lock(&self.state);
        let record = state.record(plugin)?;
        state.remove_all(&record.info.id);
        state.plugins.remove(&record.info.id);
        let id = record.info.id.clone();
        state.subscribers.notify(Change::PluginUnregistered(id));
        drop(state); // before `record`: the handlers may be dropped with it, which is foreign code
        Ok(())
    }

    /// Adds one more contribution of a registered plugin.
    pub fn contribute(
        &self,
        plugin: &str,
        contribution: impl Into<Contribution>,
    ) -> Result<ContributionId, ApiError> {
        let contribution = contribution.into();
        let mut state = lock(&self.state);
        let record = state.record(plugin)?;
        self.check(&state, &record, &contribution)?;
        Ok(state.add(&record.info.id, contribution))
    }

    /// Removes one contribution.
    pub fn withdraw(&self, contribution: ContributionId) -> Result<(), ApiError> {
        if lock(&self.state).remove(contribution) {
            return Ok(());
        }
        Err(ErrorCode::ContributionUnknown.error(
            "registry",
            "there is no such contribution",
            "an id of a contribution that was not removed yet",
            "do not withdraw a contribution twice or after its plugin was removed",
        ))
    }

    /// Removes all contributions of a plugin. The plugin stays registered and may contribute again.
    pub fn withdraw_all(&self, plugin: &str) -> Result<(), ApiError> {
        let mut state = lock(&self.state);
        let record = state.record(plugin)?;
        state.remove_all(&record.info.id);
        drop(state);
        Ok(())
    }

    /// The contribution to a point by its own id: `find::<Command>("themes.toggle")`, for a setting
    /// by its key. Key bindings have no ids.
    pub fn find<T: Contributed>(&self, id: &str) -> Option<Arc<Entry<T>>> {
        T::table(&lock(&self.state).tables).find(id)
    }

    /// The contribution to a point by the id the registry gave it.
    pub fn get<T: Contributed>(&self, id: ContributionId) -> Option<Arc<Entry<T>>> {
        T::table(&lock(&self.state).tables).get(id)
    }

    /// Everything contributed to a point, in the order it was added: `all::<Command>()`.
    pub fn all<T: Contributed>(&self) -> Vec<Arc<Entry<T>>> {
        T::table(&lock(&self.state).tables).all()
    }

    /// Everything a plugin contributes, in the order it was added.
    pub fn contributions(&self, plugin: &str) -> Vec<(ContributionId, ExtensionPoint)> {
        let state = lock(&self.state);
        let contributions = state.contributions.iter();
        contributions
            .filter(|(_, (_, owner))| owner.as_str() == plugin)
            .map(|(&id, &(point, _))| (id, point))
            .collect()
    }

    /// The registered plugins by id.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        let state = lock(&self.state);
        let records = state.plugins.values();
        records.map(|record| record.info.clone()).collect()
    }

    pub fn plugin(&self, plugin: &str) -> Option<PluginInfo> {
        Some(self.record(plugin).ok()?.info.clone())
    }

    /// What the calls of the handlers of a plugin cost so far (PL-18).
    pub fn stats(&self, plugin: &str) -> Option<PluginStats> {
        Some(self.record(plugin).ok()?.stats())
    }

    /// A text of a plugin in a language, else in English, else the key itself (QA-4).
    pub fn text(&self, plugin: &str, key: &str, locale: &str) -> String {
        let record = self.record(plugin);
        let text = record
            .as_ref()
            .ok()
            .and_then(|record| record.strings.text(key, locale));
        text.unwrap_or(key).to_owned()
    }

    /// The changes from now on.
    pub fn subscribe(&self) -> Changes {
        lock(&self.state).subscribers.add()
    }

    pub(crate) fn record(&self, plugin: &str) -> Result<Arc<PluginRecord>, ApiError> {
        lock(&self.state).record(plugin)
    }

    /// Whether the contribution may be added. Duplicates are looked for among what is in the registry.
    fn check(
        &self,
        state: &State,
        record: &PluginRecord,
        contribution: &Contribution,
    ) -> Result<(), ApiError> {
        check::trust(record, contribution, self.required_trust)?;
        check::content(record, contribution)?;
        check::unique(&state.tables, record, contribution)
    }
}

impl State {
    fn record(&self, plugin: &str) -> Result<Arc<PluginRecord>, ApiError> {
        let record = self.plugins.get(&PluginId::new(plugin));
        record.cloned().ok_or_else(|| {
            ErrorCode::PluginUnknown.error(
                format!("plugin {plugin}"),
                "there is no such plugin",
                "the id of a registered plugin",
                "register the plugin first",
            )
        })
    }

    fn add(&mut self, plugin: &PluginId, contribution: Contribution) -> ContributionId {
        self.last_contribution += 1;
        let id = ContributionId(self.last_contribution);
        let point = ExtensionPoint::of(&contribution);
        self.tables.insert(id, plugin, contribution);
        self.contributions.insert(id, (point, plugin.clone()));
        self.subscribers.notify(Change::Added {
            point,
            id,
            plugin: plugin.clone(),
        });
        id
    }

    fn remove(&mut self, id: ContributionId) -> bool {
        let Some((point, plugin)) = self.contributions.remove(&id) else {
            return false;
        };
        self.tables.remove(point, id);
        self.subscribers
            .notify(Change::Removed { point, id, plugin });
        true
    }

    fn remove_all(&mut self, plugin: &PluginId) {
        let contributions = self.contributions.iter();
        let ids: Vec<_> = contributions
            .filter(|(_, (_, owner))| owner == plugin)
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            self.remove(id);
        }
    }
}
