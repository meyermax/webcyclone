//! The search of Find in Files as it runs (NAV-7, docs/decisions/0145, 0182): the sources of the kind `text` answer in
//! parts, on the threads of the core, and [`Live::drain`] takes what came since the last frame. The lines of the last
//! query stay until there are new ones, so that the list does not blink on every key; a new query and a closed window
//! cancel the search. The window keeps it, and the tool window Find takes it over with Open in Find Window.

use std::{cmp::Reverse, collections::BTreeSet};

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    SearchRun, SearchUpdate,
    api::{
        BoxFuture,
        errors::ApiError,
        languages::Location,
        search::{SearchKind, SearchOptions, SearchResult, SearchSource, SearchTarget},
    },
};

use crate::{
    bell::{Bell, Inbox, forward},
    palettes::search::KEEP,
    project::Project,
};

/// What is looked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub query: String,
    pub options: SearchOptions,
}

/// What a search found so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// One result for each line, in the order the files came.
    pub lines: Vec<SearchResult>,
    pub has_ended: bool,
    /// Why a source did not find everything.
    pub error: Option<ApiError>,
    /// The search stopped at its limit: there may be more.
    pub is_cut: bool,
}

impl Found {
    /// How many matches there are and in how many files. A line has one at least.
    pub fn counts(&self) -> (usize, usize) {
        let matches = self.lines.iter().map(|line| line.matches.len().max(1));
        let files: BTreeSet<&str> = self.lines.iter().filter_map(path_of).collect();
        (matches.sum(), files.len())
    }
}

/// The place of a line.
pub fn place_of(line: &SearchResult) -> Option<&Location> {
    match &line.target {
        SearchTarget::Location(place) => Some(place),
        SearchTarget::File(_) | SearchTarget::Command(_) => None,
    }
}

fn path_of(line: &SearchResult) -> Option<&str> {
    place_of(line).map(|place| place.path.as_str())
}

/// The search of the last query and what is shown.
#[derive(Default)]
pub struct Live {
    /// The query whose lines are shown or awaited; `None`: nothing is looked for.
    asked: Option<Asked>,
    limit: u32,
    shown: Found,
    /// What the last query found until it is shown.
    coming: Option<Found>,
    /// When the window first looked after the last query was asked, on its clock.
    asked_at: Option<f64>,
    /// What the search says; `None` is its end.
    run: Option<Run>,
}

/// A search that goes on. Dropping it cancels the search.
struct Run {
    updates: Inbox<Option<SearchUpdate>>,
    /// Closes the channel that the task of the search listens to.
    _kept: Sender<()>,
}

impl Live {
    pub fn asked(&self) -> Option<&Asked> {
        self.asked.as_ref()
    }

    pub fn shown(&self) -> &Found {
        &self.shown
    }

    /// Whether the lines that are shown are the ones of the last query.
    pub fn shows_last(&self) -> bool {
        self.coming.is_none()
    }

    /// Whether the last query was looked for to the end, and what it found is shown.
    pub fn has_ended(&self) -> bool {
        self.coming.is_none() && (self.shown.has_ended || self.asked.is_none())
    }

    /// When the lines of the last query go, whatever came: the window has to look then.
    pub fn waits_until(&self) -> Option<f64> {
        self.coming.as_ref()?;
        self.asked_at.map(|asked_at| asked_at + KEEP)
    }

    /// Looks for something else, `limit` lines of each source at most; the search before is cancelled.
    pub fn start(&mut self, asked: Asked, limit: u32, project: &Project, bell: &Bell) {
        let mut coming = Found::default();
        self.run = None;
        let search = &project.services.search;
        match search.start(SearchKind::Text, &asked.query, limit, &asked.options) {
            Ok(run) => {
                let (kept, dropped) = async_channel::bounded(1);
                let running = Running {
                    run,
                    has_ended: false,
                    dropped,
                };
                self.run = Some(Run {
                    updates: forward(&*project.runtime, bell, running, next),
                    _kept: kept,
                });
            }
            Err(error) => {
                coming.error = Some(error);
                coming.has_ended = true;
            }
        }
        self.asked = Some(asked);
        self.limit = limit;
        self.asked_at = None;
        let is_over = coming.has_ended;
        self.coming = Some(coming);
        // Nothing to wait for, or nothing to keep.
        if is_over || self.shown.lines.is_empty() {
            self.turn();
        }
    }

    /// The line of a place was replaced (N11): it goes out of the list, and the ones after it in its file move with the
    /// text, which has `added` lines more.
    pub fn remove(&mut self, place: &Location, added: i64) {
        let lines = &mut self.shown.lines;
        lines.retain(|line| place_of(line) != Some(place));
        for line in lines {
            let SearchTarget::Location(at) = &mut line.target else {
                continue;
            };
            if at.path == place.path && at.range.start.line > place.range.start.line {
                for end in [&mut at.range.start, &mut at.range.end] {
                    let line = i64::from(end.line) + added;
                    end.line = u32::try_from(line).unwrap_or_default();
                }
            }
        }
    }

    /// Nothing is looked for any more, and nothing is shown.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Shows what the last query found.
    fn turn(&mut self) -> bool {
        match self.coming.take() {
            Some(coming) => {
                self.shown = coming;
                true
            }
            None => false,
        }
    }

    /// The tests put what they want to see.
    #[cfg(test)]
    pub(super) fn show_for_test(&mut self, found: Found) {
        self.coming = None;
        self.shown = found;
    }

    /// Takes what the search said; whether what is shown changed.
    pub fn drain(&mut self, now: f64) -> bool {
        let Some(run) = &self.run else {
            return false;
        };
        let asked_at = *self.asked_at.get_or_insert(now);
        let updates = run.updates.drain();
        let mut changed = false;
        if !updates.is_empty() {
            let limit = self.limit as usize;
            let found = self.coming.as_mut().unwrap_or(&mut self.shown);
            for update in updates {
                found.add(update, limit);
            }
            if found.has_ended {
                self.run = None;
            }
            changed = self.coming.is_none();
        }
        let has_ended = self.coming.as_ref().is_some_and(|coming| coming.has_ended);
        if has_ended || self.coming.is_some() && now >= asked_at + KEEP {
            changed |= self.turn();
        }
        changed
    }
}

impl Found {
    fn add(&mut self, update: Option<SearchUpdate>, limit: usize) {
        match update {
            Some(SearchUpdate::Results { results, .. }) => {
                let results = results.into_iter().filter(|line| place_of(line).is_some());
                self.lines.extend(results);
                // Stable: of equal ranks the earlier one stays first.
                self.lines.sort_by_key(|line| Reverse(line.rank));
                self.is_cut |= self.lines.len() >= limit;
            }
            Some(SearchUpdate::Ended { result, .. }) => {
                if let Err(error) = result {
                    self.error.get_or_insert(error);
                }
            }
            None => self.has_ended = true,
        }
    }
}

/// Whether no agent reads what the search shows: a source of a plugin that reads the secrets or the clipboard may have
/// put them there (SEC-1).
pub fn is_private(project: &Project) -> bool {
    let sources = project.registry.all::<SearchSource>();
    let mut texts = sources
        .iter()
        .filter(|source| source.value.kind == SearchKind::Text);
    texts.any(|source| project.registry.may_show_private(source.plugin.as_str()))
}

/// A search as the task that forwards it has it.
struct Running {
    run: SearchRun,
    has_ended: bool,
    /// Closed when nobody waits for the search any more.
    dropped: Receiver<()>,
}

/// The next update of a run, and `None` once at its end. The task ends as soon as the search is dropped, and the calls
/// of the sources with it: a source that finds nothing would search through a whole project first.
fn next(running: &mut Running) -> BoxFuture<'_, Option<Option<SearchUpdate>>> {
    Box::pin(async move {
        if running.has_ended {
            return None;
        }
        let (run, dropped) = (&mut running.run, &running.dropped);
        let gone = async {
            let _ = dropped.recv().await;
            None
        };
        let update = futures_lite::future::or(gone, async { Some(run.next().await) }).await?;
        running.has_ended = update.is_none();
        Some(update)
    })
}
