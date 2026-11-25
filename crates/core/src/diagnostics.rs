//! What is wrong with the code: the service `diagnostics` of the host and what the interface reads.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};

use crate::{
    api::{
        diagnostics::{Diagnostic, Diagnostics},
        errors::ApiError,
        languages::LanguageProvider,
    },
    call::unknown_provider,
    id::ContributionId,
    lock,
    point::ExtensionPoint,
    project_paths::ProjectPaths,
    registry::{Change, Registry},
    runtime::Runtime,
    updates::{Subscribers, Updates},
};

/// More diagnostics of one file than this are not kept (REL-1).
const MAX_OF_A_FILE: usize = 10_000;

/// The diagnostics of all files, by the provider that published them. A clone is the same store.
///
/// The methods return at once and may be called on the thread that draws (AR-4).
#[derive(Clone)]
pub struct DiagnosticsStore {
    registry: Registry,
    paths: Arc<ProjectPaths>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    files: BTreeMap<String, BTreeMap<ContributionId, Published>>,
    subscribers: Subscribers<String>,
}

/// What one provider published about one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    pub provider: String,
    /// The version of the open document the ranges belong to.
    pub version: Option<u32>,
    pub diagnostics: Arc<[Diagnostic]>,
}

impl DiagnosticsStore {
    /// What a provider published goes away with the provider: a task on `runtime` sees to it.
    pub fn new(registry: Registry, paths: Arc<ProjectPaths>, runtime: &dyn Runtime) -> Self {
        let mut changes = registry.subscribe();
        let state = Arc::<Mutex<State>>::default();
        let watched: Weak<Mutex<State>> = Arc::downgrade(&state);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(state) = watched.upgrade() else {
                    return;
                };
                if let Change::Removed {
                    point: ExtensionPoint::LanguageProviders,
                    id,
                    ..
                } = change
                {
                    lock(&state).forget(id);
                }
            }
        }));
        Self {
            registry,
            paths,
            state,
        }
    }

    /// Everything about one file, in the order the providers were registered. A provider that found
    /// nothing in this version is there too.
    pub fn of(&self, path: &str) -> Vec<Published> {
        let state = lock(&self.state);
        let published = state.files.get(path);
        published
            .map(|published| published.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Everything about the files that have diagnostics, by their paths.
    pub fn files(&self) -> BTreeMap<String, Vec<Published>> {
        let state = lock(&self.state);
        let files = state.files.iter().map(|(path, published)| {
            let published = published.values();
            let published = published.filter(|published| !published.diagnostics.is_empty());
            (path.clone(), published.cloned().collect::<Vec<_>>())
        });
        files
            .filter(|(_, published)| !published.is_empty())
            .collect()
    }

    /// The paths of the files whose diagnostics change from now on.
    pub fn subscribe(&self) -> Updates<String> {
        lock(&self.state).subscribers.add()
    }
}

/// The service of the host.
impl Diagnostics for DiagnosticsStore {
    fn publish(
        &self,
        provider: String,
        path: String,
        version: Option<u32>,
        mut diagnostics: Vec<Diagnostic>,
    ) -> Result<(), ApiError> {
        let path = self.paths.name(&path)?;
        diagnostics.truncate(MAX_OF_A_FILE);
        let found = self.registry.find::<LanguageProvider>(&provider);
        let id = found.ok_or_else(|| unknown_provider(&provider))?.id;
        let published = Published {
            provider,
            version,
            diagnostics: diagnostics.into(),
        };
        let mut state = lock(&self.state);
        let replaced = state.replace(path, id, published);
        // It may have been removed since it was found, and nobody would take back what it published.
        if self.registry.get::<LanguageProvider>(id).is_none() {
            state.forget(id);
        }
        drop(state);
        drop(replaced); // may be big: not under the lock
        Ok(())
    }
}

impl State {
    fn replace(
        &mut self,
        path: String,
        id: ContributionId,
        published: Published,
    ) -> Option<Published> {
        let of_file = self.files.entry(path.clone()).or_default();
        let earlier = of_file.get(&id);
        let is_outdated = earlier.is_some_and(|earlier| {
            matches!((earlier.version, published.version), (Some(earlier), Some(version)) if version < earlier)
        });
        if is_outdated {
            return Some(published);
        }
        let replaced = if published.diagnostics.is_empty() && published.version.is_none() {
            of_file.remove(&id)
        } else {
            of_file.insert(id, published)
        };
        if of_file.is_empty() {
            self.files.remove(&path);
        }
        self.subscribers.notify([path]);
        replaced
    }

    fn forget(&mut self, provider: ContributionId) {
        let mut changed = Vec::new();
        self.files.retain(|path, published| {
            if published.remove(&provider).is_some() {
                changed.push(path.clone());
            }
            !published.is_empty()
        });
        self.subscribers.notify(changed);
    }
}

#[cfg(test)]
mod tests;
