//! Searches in the sources of plugins: the service `search` of the host and what the interface asks
//! (PL-10, NAV-6, NAV-7).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use async_channel::{Receiver, Sender};

use crate::{
    api::{
        errors::ApiError,
        search::{Search, SearchKind, SearchOptions, SearchQuery, SearchResult, SearchSource},
    },
    call::{Calls, Cancel},
    error::ErrorCode,
    labels, lock,
    project_paths::ProjectPaths,
    registry::Found,
    runtime::Runtime,
};

/// More results than this do not come at once: they are copied while the plugin waits.
const MAX_AT_ONCE: usize = 1000;

/// Starts searches and collects their results. A clone is the same service.
///
/// The methods return at once and may be called on the thread that draws (AR-4).
#[derive(Clone)]
pub struct SearchResults {
    calls: Calls,
    runtime: Arc<dyn Runtime>,
    paths: Arc<ProjectPaths>,
    runs: Arc<Mutex<Runs>>,
}

#[derive(Default)]
struct Runs {
    last: u32,
    running: HashMap<u32, Run>,
}

/// A search in one source.
struct Run {
    source: String,
    /// How many results are still needed.
    left: usize,
    updates: Sender<SearchUpdate>,
}

/// A search that was started. Dropping it cancels it.
pub struct SearchRun {
    updates: Receiver<SearchUpdate>,
    numbers: Vec<u32>,
    runs: Arc<Mutex<Runs>>,
    _cancel: Vec<Cancel>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SearchUpdate {
    /// In the order the source added them.
    Results {
        source: String,
        results: Vec<SearchResult>,
    },
    /// There are no more from this source. The error says why it did not find everything.
    Ended {
        source: String,
        result: Result<(), ApiError>,
    },
}

impl SearchResults {
    pub fn new(calls: Calls, runtime: Arc<dyn Runtime>, paths: Arc<ProjectPaths>) -> Self {
        Self {
            calls,
            runtime,
            paths,
            runs: Arc::default(),
        }
    }

    /// Asks all sources of this kind at the same time. `limit` is for each of them. The error says that the
    /// directory in the options is not a path.
    pub fn start(
        &self,
        kind: SearchKind,
        text: &str,
        limit: u32,
        options: &SearchOptions,
    ) -> Result<SearchRun, ApiError> {
        let mut options = options.clone();
        if let Some(directory) = &mut options.directory {
            *directory = self.paths.name(directory)?;
        }
        // The root of the project is all of it.
        options.directory.take_if(|directory| directory.is_empty());
        // What nobody types is nothing to look for. Two spaces in a text are something.
        let is_nothing = match kind {
            SearchKind::Text => text.is_empty(),
            SearchKind::Files | SearchKind::Symbols | SearchKind::Actions => text.trim().is_empty(),
        };
        let sources = match is_nothing {
            true => Vec::new(),
            false => self.calls.registry().look_up_all::<SearchSource>(),
        };
        let (sender, updates) = async_channel::unbounded();
        let mut run = SearchRun {
            updates,
            numbers: Vec::new(),
            runs: self.runs.clone(),
            _cancel: Vec::new(),
        };
        for source in sources {
            if source.entry.value.kind == kind {
                let query = SearchQuery {
                    run: 0, // it gets one
                    text: text.to_owned(),
                    limit,
                    options: options.clone(),
                };
                self.start_one(source, query, &sender, &mut run, None);
            }
        }
        Ok(run)
    }

    /// Asks one source the way [`SearchResults::start`] asks each source of its kind: the same query, the same limit
    /// and the same cut of long labels; what a search of all the sources of the kind would have of it. The control
    /// API reads the source of a plugin so (docs/decisions/0107). The search ends at `within` at the latest, by the
    /// limit of its call — `call.timeout` then —, so the caller needs no timer. `None` when no source has the id.
    pub fn start_source(
        &self,
        source: &str,
        text: &str,
        limit: u32,
        options: &SearchOptions,
        within: std::time::Duration,
    ) -> Result<Option<SearchRun>, ApiError> {
        let mut options = options.clone();
        if let Some(directory) = &mut options.directory {
            *directory = self.paths.name(directory)?;
        }
        options.directory.take_if(|directory| directory.is_empty());
        let Some(found) = self.calls.registry().look_up::<SearchSource>(source) else {
            return Ok(None);
        };
        let (sender, updates) = async_channel::unbounded();
        let mut run = SearchRun {
            updates,
            numbers: Vec::new(),
            runs: self.runs.clone(),
            _cancel: Vec::new(),
        };
        let query = SearchQuery {
            run: 0, // it gets one
            text: text.to_owned(),
            limit,
            options,
        };
        self.start_one(found, query, &sender, &mut run, Some(within));
        Ok(Some(run))
    }

    fn start_one(
        &self,
        source: Found<SearchSource>,
        mut query: SearchQuery,
        updates: &Sender<SearchUpdate>,
        run: &mut SearchRun,
        within: Option<std::time::Duration>,
    ) {
        let id = source.entry.value.id.clone();
        let number = {
            let mut runs = lock(&self.runs);
            runs.last = runs.last.wrapping_add(1);
            let number = runs.last;
            let running = Run {
                source: id.clone(),
                left: query.limit as usize,
                updates: updates.clone(),
            };
            runs.running.insert(number, running);
            number
        };
        query.run = number;
        run.numbers.push(number);
        let (request, cancel) = match within {
            Some(within) => self.calls.search_within(source, query, within),
            None => self.calls.search(source, query),
        };
        run._cancel.push(cancel);
        let (updates, runs) = (updates.clone(), self.runs.clone());
        self.runtime.spawn(Box::pin(async move {
            let result = request.await;
            lock(&runs).running.remove(&number);
            let _ = updates.try_send(SearchUpdate::Ended { source: id, result });
        }));
    }
}

impl SearchRun {
    /// What the sources found since. `None` when all of them ended.
    pub async fn next(&mut self) -> Option<SearchUpdate> {
        self.updates.recv().await.ok()
    }

    /// The same if there is something already.
    pub fn try_next(&mut self) -> Option<SearchUpdate> {
        self.updates.try_recv().ok()
    }
}

impl Drop for SearchRun {
    fn drop(&mut self) {
        let mut runs = lock(&self.runs);
        for number in &self.numbers {
            runs.running.remove(number);
        }
    }
}

/// The service as one plugin calls it: a run it adds results to is one of its own sources (PL-14,
/// docs/decisions/0078).
pub struct PluginSearch {
    results: SearchResults,
    plugin: String,
}

impl SearchResults {
    /// The service as `plugin` calls it: `Registry::host_of` gives it to the plugin.
    pub fn of(&self, plugin: &str) -> PluginSearch {
        PluginSearch {
            results: self.clone(),
            plugin: plugin.to_owned(),
        }
    }
}

impl Search for PluginSearch {
    fn add(&self, run: u32, results: Vec<SearchResult>) -> Result<bool, ApiError> {
        let source = lock(&self.results.runs)
            .running
            .get(&run)
            .map(|running| running.source.clone());
        let registry = self.results.calls.registry();
        let owner = source.and_then(|source| registry.find::<SearchSource>(&source));
        if let Some(owner) = owner
            && owner.plugin.as_str() != self.plugin
        {
            return Err(crate::callers::foreign(
                &self.plugin,
                "search.add",
                &format!("run {run}"),
                &format!(
                    "the number was given to the search source {} of the plugin {}",
                    owner.value.id, owner.plugin
                ),
                "the number of a run that a search source of its own got",
            ));
        }
        self.results.add(run, results)
    }
}

/// The service of the host.
impl Search for SearchResults {
    fn add(&self, run: u32, mut results: Vec<SearchResult>) -> Result<bool, ApiError> {
        if results.len() > MAX_AT_ONCE {
            return Err(ErrorCode::SearchTooManyResults.error(
                format!("search {run}"),
                format!("{} results are added at once", results.len()),
                format!("at most {MAX_AT_ONCE} results at once"),
                "add the results in parts",
            ));
        }
        // On the thread of the plugin and without the lock: a label may have megabytes.
        for result in &mut results {
            labels::bound(&mut result.label, &mut result.matches);
            if let Some(detail) = &mut result.detail {
                labels::bound(detail, &mut Vec::new());
            }
        }
        let mut runs = lock(&self.runs);
        let Some(running) = runs.running.get_mut(&run) else {
            return Ok(false);
        };
        results.truncate(running.left);
        running.left -= results.len();
        if !results.is_empty() {
            let source = running.source.clone();
            let _ = running
                .updates
                .try_send(SearchUpdate::Results { source, results });
        }
        Ok(running.left > 0)
    }
}

#[cfg(test)]
mod tests;
