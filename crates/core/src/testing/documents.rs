//! Documents in memory: the service `documents` of the host for tests, and what the editor does to them.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::{Arc, Mutex},
};

use async_channel::{Receiver, Sender};
use futures_lite::future;

use crate::{
    api::{
        BoxFuture,
        documents::{
            ActiveEditor, Document, DocumentChange, DocumentEdits, DocumentEvent, DocumentText,
            Documents, Indentation,
        },
        errors::ApiError,
        positions,
        project::{ChangeKind, FileChange, ProjectEvent},
        text::{Position, Range, TextEdit},
    },
    call::{Calls, closed},
    error::ErrorCode,
    lock,
    project_paths::ProjectPaths,
    runtime::Runtime,
};

/// The files of a project and the ones that are open. A clone is the same documents.
///
/// It keeps the promises of `documents.wit`, so it is also what the real service is compared with.
#[derive(Clone)]
pub struct MemoryDocuments {
    calls: Calls,
    paths: Arc<ProjectPaths>,
    runtime: Arc<dyn Runtime>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// What is on the disk.
    files: BTreeMap<String, String>,
    open: BTreeMap<String, DocumentText>,
    indentation: BTreeMap<String, Indentation>,
    /// Never the same twice, whatever the path.
    last_version: u32,
    /// The selection and the caret of the active editor.
    active: Option<(String, Range, Position)>,
    is_composing: bool,
    /// Closed when [`Documents::apply`] may change the editors.
    held: Option<Receiver<()>>,
    undo: Vec<Vec<Applied>>,
}

/// What [`Documents::apply`] did to a file.
struct Applied {
    path: String,
    before: String,
    after: String,
}

/// What it is about to do.
struct Planned {
    applied: Applied,
    /// The version of the open document and its edits; absent for a file on the disk.
    open: Option<(u32, Vec<TextEdit>)>,
}

impl MemoryDocuments {
    pub fn new(calls: Calls, paths: Arc<ProjectPaths>, runtime: Arc<dyn Runtime>) -> Self {
        Self {
            calls,
            paths,
            runtime,
            state: Arc::default(),
        }
    }

    /// Puts a file on the disk. No plugin is told.
    pub fn add_file(&self, path: &str, text: &str) {
        let mut state = lock(&self.state);
        state.files.insert(path.to_owned(), text.to_owned());
    }

    /// What is on the disk.
    pub fn file(&self, path: &str) -> Option<String> {
        lock(&self.state).files.get(path).cloned()
    }

    pub(super) fn files(&self) -> Vec<String> {
        lock(&self.state).files.keys().cloned().collect()
    }

    /// Gives a file another name on the disk. If it is open, it is closed and opened with that name.
    pub fn rename_file(&self, from: &str, to: &str) {
        let mut state = lock(&self.state);
        let text = state.files.remove(from).expect("there is the file");
        state.files.insert(to.to_owned(), text);
        self.file_changed(from, ChangeKind::Deleted);
        self.file_changed(to, ChangeKind::Created);
        if let Some(mut open) = state.open.remove(from) {
            self.notify(from, DocumentEvent::Closed(from.to_owned()));
            state.last_version += 1;
            open.version = state.last_version;
            state.open.insert(to.to_owned(), open);
            self.notify(
                to,
                DocumentEvent::Opened(state.document(to, self.calls.registry())),
            );
        }
    }

    /// Removes a file from the disk. If it is open, it stays, with changes that are not saved.
    pub fn delete_file(&self, path: &str) {
        let mut state = lock(&self.state);
        state.files.remove(path).expect("there is the file");
        self.file_changed(path, ChangeKind::Deleted);
    }

    /// Opens a file in an editor, which gets the focus, with the caret at the start.
    pub fn open(&self, path: &str) -> Document {
        let mut state = lock(&self.state);
        let state = &mut *state;
        if let Entry::Vacant(entry) = state.open.entry(path.to_owned()) {
            let text = state.files.get(path);
            let text = text.unwrap_or_else(|| panic!("there is no file {path}"));
            state.last_version += 1;
            entry.insert(DocumentText {
                version: state.last_version,
                text: text.clone(),
            });
            let opened = DocumentEvent::Opened(state.document(path, self.calls.registry()));
            self.notify(path, opened);
        }
        let start = Position::new(0, 0);
        state.active = Some((path.to_owned(), Range::at(start), start));
        state.document(path, self.calls.registry())
    }

    /// Changes an open document, like typing: the ranges are all in its text.
    pub fn edit(&self, path: &str, edits: &[TextEdit]) -> Document {
        let mut state = lock(&self.state);
        self.change(&mut state, path, edits);
        state.document(path, self.calls.registry())
    }

    /// Types a text where `marker` is, which must be there once: after it.
    pub fn type_after(&self, path: &str, marker: &str, text: &str) -> Document {
        let at = {
            let state = lock(&self.state);
            position_after(&state.open[path].text, marker)
        };
        self.edit(path, &[TextEdit::new(Range::at(at), text)])
    }

    /// The position after `marker` in an open document, where it must be once.
    pub fn after(&self, path: &str, marker: &str) -> Position {
        position_after(&lock(&self.state).open[path].text, marker)
    }

    /// Says how a file is indented, as `.editorconfig` and the settings do. Without it: four spaces.
    pub fn set_indentation(&self, path: &str, indentation: Indentation) {
        let mut state = lock(&self.state);
        state.indentation.insert(path.to_owned(), indentation);
        if state.open.contains_key(path) {
            let changed =
                DocumentEvent::IndentationChanged(state.document(path, self.calls.registry()));
            self.notify(path, changed);
        }
    }

    /// Whether the user is composing a character with an input method.
    pub fn set_composing(&self, is_composing: bool) {
        lock(&self.state).is_composing = is_composing;
    }

    /// Writes an open document to the disk.
    pub fn save(&self, path: &str) {
        let mut state = lock(&self.state);
        let text = state.open[path].text.clone();
        state.files.insert(path.to_owned(), text);
        self.notify(
            path,
            DocumentEvent::Saved(state.document(path, self.calls.registry())),
        );
    }

    pub fn close(&self, path: &str) {
        let mut state = lock(&self.state);
        state.open.remove(path).expect("the document is open");
        state.active.take_if(|(active, ..)| active == path);
        self.notify(path, DocumentEvent::Closed(path.to_owned()));
    }

    /// Selects a range in the active editor; the caret is at the end of it, as when the user selects.
    pub fn select(&self, selection: Range) {
        self.select_with_caret(selection, selection.end);
    }

    /// Selects a range in the active editor with the caret at its start, as `editor.open-file` does
    /// (`commands.wit`).
    pub fn select_place(&self, selection: Range) {
        self.select_with_caret(selection, selection.start);
    }

    /// The listeners that asked are told (`document-event.selection-changed`, PL-6).
    fn select_with_caret(&self, selection: Range, at: Position) {
        let mut state = lock(&self.state);
        let (path, selected, caret) = state.active.as_mut().expect("an editor is active");
        *selected = selection;
        *caret = at;
        let path = path.clone();
        let editor = ActiveEditor {
            version: state.open[&path].version,
            path: path.clone(),
            selection,
            caret: at,
        };
        self.notify(&path, DocumentEvent::SelectionChanged(editor));
    }

    /// From now on [`Documents::apply`] waits before it changes the editors, with the files on the disk
    /// changed already, until the sender is dropped.
    #[must_use = "nothing is held when it is dropped"]
    pub fn hold_apply(&self) -> Sender<()> {
        let (hold, held) = async_channel::bounded(1);
        lock(&self.state).held = Some(held);
        hold
    }

    /// The user takes back, in one file, what [`Documents::apply`] did last. The other files go with it if
    /// their text is still the one it left. Returns the ones that stay as they are.
    pub fn undo(&self, path: &str) -> Vec<String> {
        let mut state = lock(&self.state);
        let step = state.undo.pop().expect("there is something to take back");
        let is_untouched = |state: &State, applied: &Applied| {
            let open = state.open.get(&applied.path).map(|open| &open.text);
            let text = open.or_else(|| state.files.get(&applied.path));
            text == Some(&applied.after)
        };
        let own = step.iter().find(|applied| applied.path == path);
        let own = own.expect("the change was in this file too");
        assert!(is_untouched(&state, own), "the last change of {path}");
        let mut left = Vec::new();
        for applied in step {
            if !is_untouched(&state, &applied) {
                left.push(applied.path);
                continue;
            }
            match state.open.get(&applied.path) {
                Some(open) => {
                    let end = positions::position(&open.text, open.text.len());
                    let whole = Range::new(Position::new(0, 0), end);
                    let back = TextEdit::new(whole, applied.before);
                    self.change(&mut state, &applied.path, &[back]);
                }
                None => {
                    state.files.insert(applied.path.clone(), applied.before);
                    self.file_changed(&applied.path, ChangeKind::Changed);
                }
            }
        }
        left
    }

    fn change(&self, state: &mut State, path: &str, edits: &[TextEdit]) {
        state.last_version += 1;
        let version = state.last_version;
        let open = state.open.get_mut(path).expect("the document is open");
        let sequence = positions::in_sequence(&open.text, edits).expect("the edits do not overlap");
        let changed = DocumentChange {
            path: path.to_owned(),
            previous_version: open.version,
            version,
            edits: Some(sequence.clone()),
        };
        *open = DocumentText {
            version,
            text: positions::apply_in_sequence(&open.text, &sequence),
        };
        // The text is there before anybody hears of it. The events are in the order of the changes
        // because the state is locked.
        self.notify(path, DocumentEvent::Changed(changed));
    }

    fn notify(&self, path: &str, event: DocumentEvent) {
        self.calls
            .document_event(&self.calls.registry().language_of(path), event);
    }

    fn file_changed(&self, path: &str, kind: ChangeKind) {
        let path = path.to_owned();
        let changes = vec![FileChange { path, kind }];
        self.calls
            .project_event(ProjectEvent::FilesChanged(changes));
    }

    /// The order is the one that can be taken back: the disk, then the editors, all at once.
    async fn apply_all(&self, edits: Vec<DocumentEdits>) -> Result<(), ApiError> {
        let planned = self.plan(edits)?;
        let mut written = Vec::new();
        for Planned { applied, open } in &planned {
            if open.is_some() {
                continue;
            }
            let is_changed = lock(&self.state).replace(applied, &applied.before, &applied.after);
            if !is_changed {
                self.take_back(&written);
                return Err(stale(&applied.path, "it was changed on the disk"));
            }
            written.push(applied);
            // The disk takes time, and the user goes on.
            future::yield_now().await;
        }
        let held = lock(&self.state).held.take();
        if let Some(held) = held {
            closed(held).await;
        }

        let mut state = lock(&self.state);
        if let Err(error) = state.check_editors(&planned) {
            drop(state);
            self.take_back(&written);
            return Err(error);
        }
        for Planned { applied, open } in &planned {
            match open {
                Some((_, edits)) => self.change(&mut state, &applied.path, edits),
                None => self.file_changed(&applied.path, ChangeKind::Changed),
            }
        }
        let step = planned.into_iter().map(|planned| planned.applied);
        state.undo.push(step.collect());
        Ok(())
    }

    fn plan(&self, edits: Vec<DocumentEdits>) -> Result<Vec<Planned>, ApiError> {
        let state = lock(&self.state);
        let mut planned = Vec::<Planned>::new();
        for DocumentEdits {
            path,
            version,
            mut edits,
        } in edits
        {
            let path = self.paths.name(&path)?;
            if planned.iter().any(|earlier| earlier.applied.path == path) {
                return Err(overlapping(&path, "the file is listed twice"));
            }
            let open = state.open.get(&path);
            let on_disk = state.files.get(&path);
            match (version, open) {
                (Some(version), Some(open)) if version == open.version => {}
                (Some(_), Some(_)) => return Err(stale(&path, "its text is another one")),
                (Some(_), None) => return Err(stale(&path, "it is not open any more")),
                (None, Some(open)) if Some(&open.text) != on_disk => {
                    return Err(stale(
                        &path,
                        "it is open and has changes that are not saved",
                    ));
                }
                (None, _) => {}
            }
            let before = open.map(|open| &open.text).or(on_disk);
            let before = before.ok_or_else(|| not_found(&path))?.clone();
            let line_break = positions::line_break(&before);
            for edit in &mut edits {
                edit.new_text = positions::with_line_breaks(&edit.new_text, line_break);
            }
            let after = positions::apply(&before, &edits)
                .map_err(|overlap| overlapping(&path, &overlap.to_string()))?;
            planned.push(Planned {
                open: open.map(|open| (open.version, edits)),
                applied: Applied {
                    path,
                    before,
                    after,
                },
            });
        }
        Ok(planned)
    }

    fn take_back(&self, written: &[&Applied]) {
        let mut state = lock(&self.state);
        for applied in written {
            state.replace(applied, &applied.after, &applied.before);
        }
    }
}

impl State {
    /// The language is the one the registry gives the name now: a language of a plugin too (PL-11).
    fn document(&self, path: &str, registry: &crate::registry::Registry) -> Document {
        let indentation = self.indentation.get(path).copied();
        Document {
            path: path.to_owned(),
            language: registry.language_of(path),
            version: self.open[path].version,
            indentation: indentation.unwrap_or(Indentation {
                size: 4,
                tabs: false,
            }),
        }
    }

    /// Changes a file on the disk if it is what it should be.
    fn replace(&mut self, applied: &Applied, from: &str, to: &str) -> bool {
        match self.files.get_mut(&applied.path) {
            Some(text) if text == from => {
                *text = to.to_owned();
                true
            }
            _ => false,
        }
    }

    fn check_editors(&self, planned: &[Planned]) -> Result<(), ApiError> {
        let open = planned
            .iter()
            .filter_map(|planned| Some((&planned.applied.path, planned.open.as_ref()?)));
        for (path, (version, _)) in open {
            if self.open.get(path).map(|open| open.version) != Some(*version) {
                return Err(stale(path, "its text is another one"));
            }
            if self.is_composing {
                return Err(ErrorCode::DocumentsBusy.error(
                    format!("document {path}"),
                    "the user is composing a character with an input method",
                    "an editor that can be changed",
                    "repeat the call when the user is ready",
                ));
            }
        }
        Ok(())
    }
}

/// The service of the host.
impl Documents for MemoryDocuments {
    fn open_documents(&self) -> Vec<Document> {
        let state = lock(&self.state);
        let open = state.open.keys();
        open.map(|path| state.document(path, self.calls.registry()))
            .collect()
    }

    fn language_of(&self, path: String) -> String {
        self.calls.registry().language_of(&path)
    }

    fn active(&self) -> Option<ActiveEditor> {
        let state = lock(&self.state);
        let (path, selection, caret) = state.active.clone()?;
        Some(ActiveEditor {
            version: state.open[&path].version,
            path,
            selection,
            caret,
        })
    }

    fn text(&self, path: String) -> Option<DocumentText> {
        let path = self.paths.name(&path).ok()?;
        lock(&self.state).open.get(&path).cloned()
    }

    fn read(&self, path: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(async move {
            let path = self.paths.name(&path)?;
            let state = lock(&self.state);
            let open = state.open.get(&path).map(|open| &open.text);
            let text = open.or_else(|| state.files.get(&path));
            text.cloned().ok_or_else(|| not_found(&path))
        })
    }

    /// A task of its own, so that it goes on when the call is dropped.
    fn apply(&self, edits: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        let (result, receiver) = async_channel::bounded(1);
        let documents = self.clone();
        self.runtime.spawn(Box::pin(async move {
            let applied = documents.apply_all(edits).await;
            // Nobody may be waiting.
            let _ = result.try_send(applied);
        }));
        Box::pin(async move { receiver.recv().await.expect("the task ends") })
    }

    /// Writes the open documents of the paths whose texts are not the ones of their files.
    fn save(&self, paths: Vec<String>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            for path in paths {
                let path = self.paths.name(&path)?;
                let modified = {
                    let state = lock(&self.state);
                    let open = state.open.get(&path).map(|open| &open.text);
                    open.is_some_and(|text| state.files.get(&path) != Some(text))
                };
                if modified {
                    self.save(&path);
                }
            }
            Ok(())
        })
    }
}

fn stale(path: &str, message: &str) -> ApiError {
    ErrorCode::DocumentsStale.error(
        format!("document {path}"),
        message,
        "the text the edits were made for",
        "ask for the edits of the current text",
    )
}

fn overlapping(path: &str, message: &str) -> ApiError {
    ErrorCode::DocumentsOverlappingEdits.error(
        format!("document {path}"),
        message,
        "edits of different parts of the text, in one list",
        "join the edits",
    )
}

fn not_found(path: &str) -> ApiError {
    ErrorCode::DocumentsNotFound.error(
        format!("document {path}"),
        "there is no such file",
        "the path of a file that exists",
        "read the directory again: the file was removed or renamed",
    )
}

fn position_after(text: &str, marker: &str) -> Position {
    let mut found = text.match_indices(marker);
    let (offset, _) = found
        .next()
        .unwrap_or_else(|| panic!("no `{marker}` in {text:?}"));
    assert!(found.next().is_none(), "`{marker}` twice in {text:?}");
    positions::position(text, offset + marker.len())
}
