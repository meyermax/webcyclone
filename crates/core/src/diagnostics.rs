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
    error::ErrorCode,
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

/// How long a message of a diagnostic is at most, in characters, and how many places explain it: a popup shows them
/// whole (docs/decisions/0216).
const MAX_MESSAGE: usize = 10_000;
const MAX_RELATED: usize = 100;

/// Of how many files one provider keeps diagnostics: a provider that publishes about more is refused
/// (`diagnostics.too-many`, docs/decisions/0084) — its diagnostics do not take the memory of the process.
pub const MAX_FILES_OF_A_PROVIDER: usize = 5_000;

/// How many bytes of text — messages, codes, sources, explanations — the diagnostics of one provider keep at most.
pub const MAX_TEXT_OF_A_PROVIDER: usize = 32 * 1024 * 1024;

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
        for diagnostic in &mut diagnostics {
            crate::shown::cut(&mut diagnostic.message, MAX_MESSAGE);
            diagnostic.related.truncate(MAX_RELATED);
            for related in &mut diagnostic.related {
                crate::shown::cut(&mut related.message, MAX_MESSAGE);
            }
        }
        let found = self.registry.find::<LanguageProvider>(&provider);
        let id = found.ok_or_else(|| unknown_provider(&provider))?.id;
        let published = Published {
            provider,
            version,
            diagnostics: diagnostics.into(),
        };
        let mut state = lock(&self.state);
        state.check_room(&path, id, &published)?;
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

/// The bytes of text of diagnostics.
fn text_of(diagnostics: &[Diagnostic]) -> usize {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let related = diagnostic.related.iter();
            diagnostic.message.len()
                + diagnostic.code.as_ref().map_or(0, String::len)
                + diagnostic.source.as_ref().map_or(0, String::len)
                + related
                    .map(|related| related.message.len() + related.location.path.len())
                    .sum::<usize>()
        })
        .sum()
}

impl State {
    /// What the provider keeps with this publication is within [`MAX_FILES_OF_A_PROVIDER`] and
    /// [`MAX_TEXT_OF_A_PROVIDER`].
    fn check_room(
        &self,
        path: &str,
        id: ContributionId,
        published: &Published,
    ) -> Result<(), ApiError> {
        if published.diagnostics.is_empty() {
            return Ok(());
        }
        let others = self
            .files
            .iter()
            .filter(|(file, _)| file.as_str() != path)
            .filter_map(|(_, of_file)| of_file.get(&id));
        let (files, text) = others.fold(
            (1, text_of(&published.diagnostics)),
            |(files, text), other| (files + 1, text + text_of(&other.diagnostics)),
        );
        if files <= MAX_FILES_OF_A_PROVIDER && text <= MAX_TEXT_OF_A_PROVIDER {
            return Ok(());
        }
        Err(ErrorCode::DiagnosticsTooMany.error(
            format!("language provider {}, file {path}", published.provider),
            format!("the provider would keep diagnostics of {files} files with {text} bytes of text"),
            format!(
                "diagnostics of at most {MAX_FILES_OF_A_PROVIDER} files with at most {MAX_TEXT_OF_A_PROVIDER} \
                 bytes of text"
            ),
            "publish about the files a person works with, and take back what is not needed with an empty list",
        ))
    }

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
