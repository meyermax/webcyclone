//! The results of the query that was typed last, as they come from the sources (`SearchResults`).
//!
//! The results of the previous query stay on the screen until the new ones are there: until every source
//! has ended or [`KEEP`] has passed. Typing does not make the list blink empty on every key.

use std::{cmp::Reverse, time::Duration};

use gpui_kit::{Context, Task};
use webcyclone_core::{
    SearchRun, SearchUpdate,
    api::{
        errors::ApiError,
        search::{SearchKind, SearchResult},
    },
};

/// How long the results of the previous query stay when the new ones are slow.
pub(crate) const KEEP: Duration = Duration::from_millis(80);

/// What an entity with live results gives them.
pub(crate) trait Searching: 'static + Sized {
    fn live(&mut self) -> &mut Live;

    /// What is shown changed.
    fn shown_changed(&mut self, cx: &mut Context<Self>);
}

/// The results of some kinds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Found {
    kinds: Vec<KindFound>,
}

#[derive(Clone, Debug, PartialEq)]
struct KindFound {
    kind: SearchKind,
    /// The bigger rank first; of equal ones, the one that came first.
    results: Vec<SearchResult>,
    /// The search of this kind has ended.
    ended: bool,
    /// Why a source did not find everything.
    errors: Vec<ApiError>,
}

impl Found {
    fn new(kinds: &[SearchKind]) -> Self {
        let kinds = kinds.iter().map(|&kind| KindFound {
            kind,
            results: Vec::new(),
            ended: false,
            errors: Vec::new(),
        });
        Self {
            kinds: kinds.collect(),
        }
    }

    fn of(&self, kind: SearchKind) -> Option<&KindFound> {
        self.kinds.iter().find(|found| found.kind == kind)
    }

    pub(crate) fn results(&self, kind: SearchKind) -> &[SearchResult] {
        self.of(kind).map_or(&[], |found| &found.results)
    }

    pub(crate) fn errors(&self, kind: SearchKind) -> &[ApiError] {
        self.of(kind).map_or(&[], |found| &found.errors)
    }

    fn all_ended(&self) -> bool {
        self.kinds.iter().all(|found| found.ended)
    }

    fn add(&mut self, kind: SearchKind, update: SearchUpdate) {
        let Some(found) = self.kinds.iter_mut().find(|found| found.kind == kind) else {
            return;
        };
        match update {
            SearchUpdate::Results { results, .. } => {
                found.results.extend(results);
                // Stable: of equal ranks the earlier one stays first.
                found.results.sort_by_key(|result| Reverse(result.rank));
            }
            SearchUpdate::Ended { result, .. } => {
                if let Err(error) = result {
                    found.errors.push(error);
                }
            }
        }
    }
}

/// The searches of the last query and what is shown.
#[derive(Default)]
pub(crate) struct Live {
    generation: u64,
    shown: Found,
    /// The results of the last query until they are shown.
    coming: Option<Found>,
    /// Reading the runs; dropping them cancels the searches.
    _tasks: Vec<Task<()>>,
}

impl Live {
    pub(crate) fn shown(&self) -> &Found {
        &self.shown
    }

    /// Whether the results on the screen are the ones of the last query.
    pub(crate) fn shows_last(&self) -> bool {
        self.coming.is_none()
    }

    /// Whether every search of the last query has ended.
    pub(crate) fn has_ended(&self) -> bool {
        self.coming.is_none() && self.shown.all_ended()
    }

    /// Searches anew; the searches of the previous query are cancelled. A run that could not start is an
    /// error of its kind.
    pub(crate) fn start<T: Searching>(
        &mut self,
        runs: Vec<(SearchKind, Result<SearchRun, ApiError>)>,
        cx: &mut Context<T>,
    ) {
        self.generation += 1;
        let generation = self.generation;
        let kinds: Vec<SearchKind> = runs.iter().map(|(kind, _)| *kind).collect();
        let mut coming = Found::new(&kinds);
        let mut tasks = Vec::new();
        for (kind, run) in runs {
            match run {
                Ok(run) => tasks.push(read(run, kind, generation, cx)),
                Err(error) => {
                    let found = coming.kinds.iter_mut().find(|found| found.kind == kind);
                    if let Some(found) = found {
                        found.errors.push(error);
                        found.ended = true;
                    }
                }
            }
        }
        tasks.push(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(KEEP).await;
            let _ = this.update(cx, |this, cx| {
                if this.live().show(generation) {
                    this.shown_changed(cx);
                }
            });
        }));
        self._tasks = tasks;
        self.coming = Some(coming);
        // Nothing to wait for, or nothing to keep.
        let is_empty = self
            .shown
            .kinds
            .iter()
            .all(|found| found.results.is_empty());
        if self.coming.as_ref().is_some_and(Found::all_ended) || is_empty {
            self.show(generation);
        }
    }

    /// Stops the searches and shows nothing.
    pub(crate) fn clear(&mut self) {
        self.generation += 1;
        self._tasks.clear();
        self.coming = None;
        self.shown = Found::default();
    }

    /// Shows the results of the last query. Whether it changed anything.
    fn show(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        match self.coming.take() {
            Some(coming) => {
                self.shown = coming;
                true
            }
            None => false,
        }
    }

    fn add(&mut self, generation: u64, kind: SearchKind, updates: Vec<SearchUpdate>) -> bool {
        if generation != self.generation {
            return false; // of a query that is gone
        }
        let found = self.coming.as_mut().unwrap_or(&mut self.shown);
        for update in updates {
            found.add(kind, update);
        }
        if self.coming.is_none() {
            return true;
        }
        if self.coming.as_ref().is_some_and(Found::all_ended) {
            self.show(generation);
            return true;
        }
        false
    }

    fn end(&mut self, generation: u64, kind: SearchKind) -> bool {
        if generation != self.generation {
            return false;
        }
        let found = self.coming.as_mut().unwrap_or(&mut self.shown);
        if let Some(found) = found.kinds.iter_mut().find(|found| found.kind == kind) {
            found.ended = true;
        }
        match self.coming.as_ref().is_some_and(Found::all_ended) {
            true => self.show(generation),
            false => self.coming.is_none(),
        }
    }
}

/// Reads a run until its sources end. What came at once is taken at once: one update of the window.
fn read<T: Searching>(
    mut run: SearchRun,
    kind: SearchKind,
    generation: u64,
    cx: &mut Context<T>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        while let Some(update) = run.next().await {
            let mut updates = vec![update];
            while let Some(update) = run.try_next() {
                updates.push(update);
            }
            let added = this.update(cx, |this, cx| {
                if this.live().add(generation, kind, updates) {
                    this.shown_changed(cx);
                }
            });
            if added.is_err() {
                return; // the palette is closed
            }
        }
        let _ = this.update(cx, |this, cx| {
            if this.live().end(generation, kind) {
                this.shown_changed(cx);
            }
        });
    })
}
