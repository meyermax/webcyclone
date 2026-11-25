//! Documents in memory: the service `documents` of the host for tests, and what the editor does to them.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        BoxFuture,
        documents::{
            ActiveEditor, Document, DocumentChange, DocumentEdits, DocumentEvent, DocumentText,
            Documents,
        },
        errors::ApiError,
        positions,
        project::{ChangeKind, FileChange, ProjectEvent},
        text::{Position, Range, TextEdit},
    },
    call::Calls,
    error::ErrorCode,
    languages::language_of,
    lock,
    project_paths::ProjectPaths,
};

/// The files of a project and the ones that are open. A clone is the same documents.
///
/// It keeps the promises of `documents.wit`, so it is also what the real service is compared with.
#[derive(Clone)]
pub struct MemoryDocuments {
    calls: Calls,
    paths: Arc<ProjectPaths>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// What is on the disk.
    files: BTreeMap<String, String>,
    open: BTreeMap<String, DocumentText>,
    /// Never the same twice, whatever the path.
    last_version: u32,
    active: Option<(String, Range)>,
    /// The texts before each [`Documents::apply`].
    undo: Vec<Vec<(String, String)>>,
}

impl MemoryDocuments {
    pub fn new(calls: Calls, paths: Arc<ProjectPaths>) -> Self {
        Self {
            calls,
            paths,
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
            let opened = DocumentEvent::Opened(state.document(path));
            self.notify(path, opened);
        }
        state.active = Some((path.to_owned(), Range::at(Position::new(0, 0))));
        state.document(path)
    }

    /// Changes an open document, like typing: the ranges are all in its text.
    pub fn edit(&self, path: &str, edits: &[TextEdit]) -> Document {
        let mut state = lock(&self.state);
        self.change(&mut state, path, edits);
        state.document(path)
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

    /// Writes an open document to the disk.
    pub fn save(&self, path: &str) {
        let mut state = lock(&self.state);
        let text = state.open[path].text.clone();
        state.files.insert(path.to_owned(), text);
        self.notify(path, DocumentEvent::Saved(state.document(path)));
    }

    pub fn close(&self, path: &str) {
        let mut state = lock(&self.state);
        state.open.remove(path).expect("the document is open");
        state.active.take_if(|(active, _)| active == path);
        self.notify(path, DocumentEvent::Closed(path.to_owned()));
    }

    /// Selects a range in the active editor; the caret is at the end of it.
    pub fn select(&self, selection: Range) {
        let mut state = lock(&self.state);
        let (_, selected) = state.active.as_mut().expect("an editor is active");
        *selected = selection;
    }

    /// Takes back the last [`Documents::apply`] in all its files.
    pub fn undo(&self) {
        let mut state = lock(&self.state);
        let step = state.undo.pop().expect("there is something to take back");
        for (path, text) in step {
            match state.open.get(&path) {
                Some(open) => {
                    let end = positions::position(&open.text, open.text.len());
                    let whole = Range::new(Position::new(0, 0), end);
                    self.change(&mut state, &path, &[TextEdit::new(whole, text)]);
                }
                None => {
                    state.files.insert(path.clone(), text);
                    self.file_changed(path);
                }
            }
        }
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
        self.calls.document_event(language_of(path), event);
    }

    fn file_changed(&self, path: String) {
        let kind = ChangeKind::Changed;
        let changes = vec![FileChange { path, kind }];
        self.calls
            .project_event(ProjectEvent::FilesChanged(changes));
    }

    fn apply_all(&self, edits: Vec<DocumentEdits>) -> Result<(), ApiError> {
        let mut state = lock(&self.state);
        let mut before = Vec::new();
        for DocumentEdits {
            path,
            version,
            edits,
        } in &edits
        {
            let path = self.paths.name(path)?;
            if before.iter().any(|(earlier, _)| *earlier == path) {
                return Err(overlapping(&path, "the file is listed twice"));
            }
            let open = state.open.get(&path);
            if version.is_some() && *version != open.map(|open| open.version) {
                return Err(ErrorCode::DocumentsStale.error(
                    format!("document {path}"),
                    format!("the edits belong to the version {version:?}"),
                    format!("the version {:?}", open.map(|open| open.version)),
                    "ask for the edits of the current text",
                ));
            }
            let text = match open {
                Some(open) => &open.text,
                None => state.files.get(&path).ok_or_else(|| not_found(&path))?,
            };
            positions::apply(text, edits)
                .map_err(|overlap| overlapping(&path, &overlap.to_string()))?;
            before.push((path, text.clone()));
        }
        // Nothing can go wrong from here on.
        for ((path, text), edits) in before.iter().zip(&edits) {
            if state.open.contains_key(path) {
                self.change(&mut state, path, &edits.edits);
            } else {
                let text = positions::apply(text, &edits.edits).expect("they were applied before");
                state.files.insert(path.clone(), text);
                self.file_changed(path.clone());
            }
        }
        state.undo.push(before);
        Ok(())
    }
}

impl State {
    fn document(&self, path: &str) -> Document {
        Document {
            path: path.to_owned(),
            language: language_of(path).to_owned(),
            version: self.open[path].version,
        }
    }
}

/// The service of the host.
impl Documents for MemoryDocuments {
    fn open_documents(&self) -> Vec<Document> {
        let state = lock(&self.state);
        let open = state.open.keys();
        open.map(|path| state.document(path)).collect()
    }

    fn active(&self) -> Option<ActiveEditor> {
        let state = lock(&self.state);
        let (path, selection) = state.active.clone()?;
        Some(ActiveEditor {
            version: state.open[&path].version,
            path,
            selection,
            caret: selection.end,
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

    fn apply(&self, edits: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.apply_all(edits) })
    }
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
