//! The search of Find in Files as it runs (NAV-7, docs/decisions/0145, 0182): the sources of the kind `text` answer in
//! parts, on the threads of the core, and [`Live::drain`] takes what came since the last frame. The lines of the last
//! query stay until there are new ones, so that the list does not blink on every key; a new query and a closed window
//! cancel the search. The window keeps it, and the tool window Find takes it over with Open in Find Window.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, VecDeque},
};

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    SearchResults, SearchRun, SearchUpdate,
    api::{
        BoxFuture,
        errors::ApiError,
        languages::Location,
        search::{SearchKind, SearchOptions, SearchResult, SearchSource, SearchTarget},
    },
};

use super::{
    rewrite::Files,
    within::{Filter, Plan, Within, module_of},
};
use crate::{
    bell::{Bell, Inbox, forward},
    code_preview::Shift,
    palettes::search::KEEP,
    project::Project,
};

/// What is looked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub query: String,
    pub options: SearchOptions,
    /// What the sources do not know of (N35).
    pub within: Within,
}

impl Asked {
    /// What the options say, anywhere in the text.
    pub fn of(query: String, options: SearchOptions) -> Self {
        let within = Within::default();
        Self {
            query,
            options,
            within,
        }
    }
}

/// So many lines a source is asked for when some of them do not count: it does not know which.
const MANY: u32 = 100_000;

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

/// What the search says.
enum Said {
    Lines(Vec<SearchResult>),
    /// Why a source did not find everything.
    Failed(ApiError),
    /// There may be more: not everything was looked at.
    Cut,
    Ended,
}

/// A search that goes on. Dropping it cancels the search.
struct Run {
    updates: Inbox<Said>,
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

    /// Looks for something else, `limit` lines of each source at most, as the plan says; the search before is cancelled.
    pub fn start(
        &mut self,
        asked: Asked,
        mut plan: Plan,
        limit: u32,
        project: &Project,
        bell: &Bell,
    ) {
        let (kept, dropped) = async_channel::bounded(1);
        let files = Files::of(project);
        let running = Running {
            search: project.services.search.clone(),
            query: asked.query.clone(),
            limit: limit as usize,
            filter: plan.filter(files.clone()),
            questions: plan.questions,
            module_of: plan.module_of.map(|file| (files, file)),
            run: None,
            looked_at: 0,
            found: 0,
            is_cut: false,
            has_ended: false,
            dropped,
        };
        // The search before is dropped with its lines that are on the way.
        self.run = Some(Run {
            updates: forward(&*project.runtime, bell, running, next),
            _kept: kept,
        });
        self.asked = Some(asked);
        self.limit = limit;
        self.asked_at = None;
        self.coming = Some(Found::default());
        // Nothing to keep.
        if self.shown.lines.is_empty() {
            self.turn();
        }
    }

    /// The line of a place was replaced (N11): it goes out of the list, and the ones after it in its file move with the
    /// text, which has `added` lines more.
    pub fn remove(&mut self, place: &Location, added: i64) {
        let lines = &mut self.shown.lines;
        lines.retain(|line| place_of(line) != Some(place));
        self.follow(&Shift {
            path: place.path.clone(),
            line: place.range.start.line,
            added,
        });
    }

    /// The lines of a file moved: the places after them too.
    pub fn follow(&mut self, shift: &Shift) {
        for line in &mut self.shown.lines {
            if let SearchTarget::Location(place) = &mut line.target {
                shift.moves(place);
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
    fn add(&mut self, said: Said, limit: usize) {
        match said {
            Said::Lines(lines) => {
                self.lines.extend(lines);
                // Stable: of equal ranks the earlier one stays first.
                self.lines.sort_by_key(|line| Reverse(line.rank));
                self.is_cut |= self.lines.len() >= limit;
            }
            Said::Failed(error) => {
                self.error.get_or_insert(error);
            }
            Said::Cut => self.is_cut = true,
            Said::Ended => self.has_ended = true,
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
    search: SearchResults,
    query: String,
    limit: usize,
    /// The ones that are not asked yet.
    questions: VecDeque<SearchOptions>,
    /// They are about the package of this file.
    module_of: Option<(Files, String)>,
    filter: Option<Filter>,
    /// The answer to the question before the ones that wait.
    run: Option<SearchRun>,
    /// How many lines of this answer came, and how many of all of them count.
    looked_at: usize,
    found: usize,
    /// A source stopped before its end, whatever counts of what it gave.
    is_cut: bool,
    has_ended: bool,
    /// Closed when nobody waits for the search any more.
    dropped: Receiver<()>,
}

impl Running {
    /// How many lines a source is asked for.
    fn at_most(&self) -> u32 {
        let limit = u32::try_from(self.limit).unwrap_or(u32::MAX);
        match &self.filter {
            Some(_) => limit.max(MANY),
            None => limit,
        }
    }

    /// What comes next; `None` after the end.
    async fn next(&mut self) -> Option<Said> {
        while !self.has_ended {
            let Some(run) = &mut self.run else {
                match self.ask_next() {
                    Some(Ok(run)) => self.run = Some(run),
                    Some(Err(error)) => return Some(Said::Failed(error)),
                    None if std::mem::take(&mut self.is_cut) => return Some(Said::Cut),
                    None => {
                        let failed = self.filter.as_mut().and_then(|it| it.failed.take());
                        if let Some(error) = failed {
                            return Some(Said::Failed(error));
                        }
                        self.has_ended = true;
                        return Some(Said::Ended);
                    }
                }
                continue;
            };
            match run.next().await {
                None => self.run = None,
                Some(SearchUpdate::Ended { result, .. }) => {
                    if let Err(error) = result {
                        return Some(Said::Failed(error));
                    }
                }
                Some(SearchUpdate::Results { mut results, .. }) => {
                    self.looked_at += results.len();
                    results.retain(|line| place_of(line).is_some());
                    let is_full = self.looked_at >= self.at_most() as usize;
                    if let Some(filter) = &mut self.filter {
                        self.is_cut |= is_full;
                        results = filter.admitted(results).await;
                        // The sources would go on: they do not know how many lines count.
                        if self.found + results.len() >= self.limit {
                            self.run = None;
                            self.questions.clear();
                        }
                    }
                    self.found += results.len();
                    if !results.is_empty() {
                        return Some(Said::Lines(results));
                    }
                }
            }
        }
        None
    }

    /// Asks the next question; `None` without one, or when there are enough lines.
    fn ask_next(&mut self) -> Option<Result<SearchRun, ApiError>> {
        if let Some((files, file)) = self.module_of.take()
            && let Some(directory) = module_of(&files, &file)
        {
            for question in &mut self.questions {
                question.directory = Some(directory.clone());
            }
        }
        if self.found >= self.limit {
            return None;
        }
        let options = self.questions.pop_front()?;
        self.looked_at = 0;
        let (search, limit) = (&self.search, self.at_most());
        Some(search.start(SearchKind::Text, &self.query, limit, &options))
    }
}

/// What a search says next, and `None` once after its end. The task ends as soon as the search is dropped, and the calls
/// of the sources with it: a source that finds nothing would search through a whole project first.
fn next(running: &mut Running) -> BoxFuture<'_, Option<Said>> {
    Box::pin(async move {
        let dropped = running.dropped.clone();
        let gone = async {
            let _ = dropped.recv().await;
            None
        };
        futures_lite::future::or(gone, running.next()).await
    })
}
