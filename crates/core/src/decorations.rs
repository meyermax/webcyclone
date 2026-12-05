//! What plugins mark in the text beyond diagnostics (PL-8): the service `decorations` of the host and what the
//! editor reads (docs/decisions/0075).
//!
//! Like [`DiagnosticsStore`](crate::DiagnosticsStore): what a source set for a file replaces what it set
//! before, an older version than the one set before is ignored, the first [`MAX_OF_A_FILE`] are kept, and
//! what a source set goes away with the source. The ranges belong to the version that was set. The editor
//! moves what it shows with the edits of the user; a publication for a version the user has typed past is
//! moved here through the changes of the document, which the editor tells the store ([`DecorationsStore::heard`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    sync::{Arc, Mutex, Weak},
};

use crate::{
    api::{
        decorations::{Decoration, DecorationKind, DecorationSource, Decorations},
        documents::{DocumentChange, DocumentEvent},
        errors::ApiError,
        positions,
        text::{Position, Range, TextEdit},
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    point::ExtensionPoint,
    project_paths::ProjectPaths,
    registry::{Change, Registry},
    runtime::Runtime,
    updates::{Subscribers, Updates},
};

/// More decorations of one file from one source than this are not kept (REL-1, `decorations.wit`).
pub const MAX_OF_A_FILE: usize = 10_000;

/// Of how many files one source keeps decorations (`decorations.too-many`, docs/decisions/0084).
pub const MAX_FILES_OF_A_SOURCE: usize = 2_000;

/// How many decorations one source keeps in all its files.
pub const MAX_OF_A_SOURCE: usize = 200_000;

/// How many changes of a document are kept to move a late publication; more edits than [`MAX_EDITS`] in
/// them, and the oldest go. A publication older than what is kept waits for the next one.
const MAX_CHANGES: usize = 64;
const MAX_EDITS: usize = 4096;

/// What one source set for one file.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceDecorations {
    /// The id of the decoration source.
    pub source: String,
    /// The plugin of the source: the texts of the tooltips are its own (QA-4).
    pub plugin: String,
    /// The version of the open document the ranges belong to.
    pub version: Option<u32>,
    pub decorations: Arc<[Decoration]>,
    /// Which call of `set` this is, the same after the ranges are moved: what the editor has shown it need
    /// not show again, as the editor moves it itself.
    pub publication: u64,
}

/// The decorations of all files, by the source that set them. A clone is the same store.
///
/// The methods return at once and may be called on the thread that draws (AR-4).
#[derive(Clone)]
pub struct DecorationsStore {
    registry: Registry,
    paths: Arc<ProjectPaths>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    files: BTreeMap<String, BTreeMap<ContributionId, SourceDecorations>>,
    /// The latest changes of the open documents.
    changes: HashMap<String, Changes>,
    publications: u64,
    subscribers: Subscribers<String>,
}

/// The changes of a document from some version to its current one, one after another.
#[derive(Default)]
struct Changes {
    current: u32,
    steps: VecDeque<Step>,
    edits: usize,
}

struct Step {
    from: u32,
    edits: Vec<TextEdit>,
}

impl DecorationsStore {
    /// What a source set goes away with the source: a task on `runtime` sees to it.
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
                    point: ExtensionPoint::DecorationSources,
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

    /// What the sources set for one file, as they set it, in the order the sources were registered.
    pub fn of(&self, path: &str) -> Vec<SourceDecorations> {
        let state = lock(&self.state);
        let of_file = state.files.get(path);
        of_file
            .map(|of_file| of_file.values().cloned().collect())
            .unwrap_or_default()
    }

    /// The same for the text of an open document at `version`: what was set for an earlier version is moved
    /// through the edits since, when the store has them; what it cannot move keeps its version.
    pub fn at(&self, path: &str, version: u32) -> Vec<SourceDecorations> {
        let (sets, steps) = {
            let state = lock(&self.state);
            let sets = state.files.get(path).map(|of_file| {
                let sets = of_file.values().cloned();
                sets.collect::<Vec<_>>()
            });
            let Some(sets) = sets else {
                return Vec::new();
            };
            let changes = state
                .changes
                .get(path)
                .filter(|changes| changes.current == version);
            let steps: Vec<(u32, Vec<TextEdit>)> = changes.map_or_else(Vec::new, |changes| {
                let steps = changes.steps.iter();
                steps.map(|step| (step.from, step.edits.clone())).collect()
            });
            (sets, steps)
        };
        // Not under the lock: ten thousand ranges take a moment.
        sets.into_iter()
            .map(|set| match set.version {
                Some(from) if from != version => moved(set, &steps, version),
                _ => set,
            })
            .collect()
    }

    /// The paths of the files whose decorations change from now on.
    pub fn subscribe(&self) -> Updates<String> {
        lock(&self.state).subscribers.add()
    }

    /// What happened to an open document, so that a late publication is moved to the text of now. The editor
    /// tells it before the plugins hear it.
    pub fn heard(&self, event: &DocumentEvent) {
        let mut state = lock(&self.state);
        match event {
            DocumentEvent::Opened(document) => {
                let changes = Changes {
                    current: document.version,
                    ..Changes::default()
                };
                state.changes.insert(document.path.clone(), changes);
            }
            DocumentEvent::Changed(change) => {
                let changes = state.changes.entry(change.path.clone()).or_default();
                changes.add(change);
            }
            DocumentEvent::Closed(path) => {
                state.changes.remove(path);
            }
            DocumentEvent::IndentationChanged(_)
            | DocumentEvent::Saved(_)
            | DocumentEvent::Lost
            | DocumentEvent::SelectionChanged(_) => {}
        }
    }
}

impl Changes {
    fn add(&mut self, change: &DocumentChange) {
        let follows = self.current == change.previous_version;
        self.current = change.version;
        let Some(edits) = change.edits.as_ref().filter(|_| follows) else {
            // Too many edits, or a change that was not heard: nothing before it can be moved.
            self.steps.clear();
            self.edits = 0;
            return;
        };
        self.edits += edits.len();
        self.steps.push_back(Step {
            from: change.previous_version,
            edits: edits.clone(),
        });
        while self.steps.len() > MAX_CHANGES || self.edits > MAX_EDITS {
            let Some(oldest) = self.steps.pop_front() else {
                break;
            };
            self.edits -= oldest.edits.len();
        }
    }
}

/// What was set for an earlier version, moved through the steps from it on; as it was when the steps do
/// not start there.
fn moved(
    set: SourceDecorations,
    steps: &[(u32, Vec<TextEdit>)],
    version: u32,
) -> SourceDecorations {
    let Some(from) = set.version else {
        return set;
    };
    let Some(first) = steps.iter().position(|(start, _)| *start == from) else {
        return set;
    };
    let edits: Vec<&TextEdit> = steps[first..].iter().flat_map(|(_, edits)| edits).collect();
    let decorations = set.decorations.iter().map(|decoration| Decoration {
        range: moved_range(decoration.range, edits.iter().copied()),
        kind: decoration.kind.clone(),
    });
    SourceDecorations {
        version: Some(version),
        decorations: decorations.collect(),
        ..set
    }
}

/// A range moved through edits made one after another (`documents.document-change`), as the editor moves its
/// decorations: text inserted at either end does not widen it, text inserted inside does, an edit that
/// replaces a part of it cuts it there, and one that replaces all of it leaves it empty where its text was.
pub fn moved_range<'a>(range: Range, edits: impl IntoIterator<Item = &'a TextEdit>) -> Range {
    let mut range = range;
    for edit in edits {
        let replaced = edit.range;
        let end_of_new = end_of(replaced.start, &edit.new_text);
        let shift = |position: Position| -> Position {
            match position.line == replaced.end.line {
                true => Position::new(
                    end_of_new.line,
                    end_of_new.character + (position.character - replaced.end.character),
                ),
                false => Position::new(
                    position.line - replaced.end.line + end_of_new.line,
                    position.character,
                ),
            }
        };
        let is_insertion = replaced.start == replaced.end;
        let start =
            if range.start < replaced.start || (!is_insertion && range.start == replaced.start) {
                range.start
            } else if range.start >= replaced.end {
                shift(range.start)
            } else {
                replaced.start
            };
        let end = if range.end <= replaced.start {
            range.end
        } else if range.end >= replaced.end {
            shift(range.end)
        } else {
            end_of_new
        };
        range = Range::new(start, end.max(start));
    }
    range
}

/// Where a text inserted at `start` ends.
fn end_of(start: Position, text: &str) -> Position {
    let inside = positions::position(text, text.len());
    match inside.line {
        0 => Position::new(start.line, start.character + inside.character),
        lines => Position::new(start.line + lines, inside.character),
    }
}

/// The service of the host.
impl Decorations for DecorationsStore {
    fn set(
        &self,
        source: String,
        path: String,
        version: Option<u32>,
        mut decorations: Vec<Decoration>,
    ) -> Result<(), ApiError> {
        let path = self.paths.name(&path)?;
        let found = self.registry.find::<DecorationSource>(&source);
        let found = found.ok_or_else(|| unknown_source(&source))?;
        decorations.truncate(MAX_OF_A_FILE);
        // QA-4: what the pointer over an icon shows is a text of the plugin, checked once for each key.
        let place = format!("plugin {}, decoration source {source}", found.plugin);
        let mut checked = BTreeSet::new();
        for decoration in &decorations {
            if let DecorationKind::GutterIcon(icon) = &decoration.kind
                && let Some(tooltip) = &icon.tooltip
                && checked.insert(tooltip.key.as_str())
            {
                self.registry
                    .check_message(found.plugin.as_str(), tooltip, &place)?;
            }
        }
        let mut state = lock(&self.state);
        if !decorations.is_empty() {
            let others = state
                .files
                .iter()
                .filter(|(file, _)| file.as_str() != path)
                .filter_map(|(_, of_file)| of_file.get(&found.id));
            let (files, count) = others.fold((1, decorations.len()), |(files, count), other| {
                (files + 1, count + other.decorations.len())
            });
            if files > MAX_FILES_OF_A_SOURCE || count > MAX_OF_A_SOURCE {
                return Err(ErrorCode::DecorationsTooMany.error(
                    format!("plugin {}, decoration source {source}, file {path}", found.plugin),
                    format!("the source would keep {count} decorations of {files} files"),
                    format!(
                        "decorations of at most {MAX_FILES_OF_A_SOURCE} files, {MAX_OF_A_SOURCE} in all"
                    ),
                    "decorate the files a person works with, and take back what is not needed with an empty list",
                ));
            }
        }
        state.publications += 1;
        let set = SourceDecorations {
            source,
            plugin: found.plugin.as_str().to_owned(),
            version,
            decorations: decorations.into(),
            publication: state.publications,
        };
        let replaced = state.replace(path, found.id, set);
        // It may have been removed since it was found, and nobody would take back what it set.
        if self.registry.get::<DecorationSource>(found.id).is_none() {
            state.forget(found.id);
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
        set: SourceDecorations,
    ) -> Option<SourceDecorations> {
        let of_file = self.files.entry(path.clone()).or_default();
        let earlier = of_file.get(&id);
        let is_outdated = earlier.is_some_and(|earlier| {
            matches!((earlier.version, set.version), (Some(earlier), Some(version)) if version < earlier)
        });
        if is_outdated {
            return Some(set);
        }
        // An empty list for a version stays: an older publication that comes later is not taken.
        let replaced = if set.decorations.is_empty() && set.version.is_none() {
            of_file.remove(&id)
        } else {
            of_file.insert(id, set)
        };
        if of_file.is_empty() {
            self.files.remove(&path);
        }
        self.subscribers.notify([path]);
        replaced
    }

    fn forget(&mut self, source: ContributionId) {
        let mut changed = Vec::new();
        self.files.retain(|path, of_file| {
            if of_file.remove(&source).is_some() {
                changed.push(path.clone());
            }
            !of_file.is_empty()
        });
        self.subscribers.notify(changed);
    }
}

fn unknown_source(source: &str) -> ApiError {
    ErrorCode::ContributionUnknown.error(
        format!("decoration source {source}"),
        "there is no such decoration source",
        "the id of a `decoration-source` of the plugin",
        "correct the id or contribute the decoration source",
    )
}

#[cfg(test)]
mod tests;
