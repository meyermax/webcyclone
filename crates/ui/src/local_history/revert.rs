//! Files get back what they were (U18, UI-159). An open document changes as by typing, so it is a step of undo, and is
//! saved; a file that is not there is made, one that was not there goes to the Trash. What the files are before that is in
//! the history as every change, so a revert can be reverted.

use std::{collections::HashSet, sync::Arc};

use webcyclone_core::{
    Calls, ProjectPaths,
    api::{
        Host,
        documents::DocumentEdits,
        errors::ApiError,
        project::{ChangeKind, FileChange, ProjectEvent},
        text::{Range, TextEdit},
    },
    documents::{DocumentStore, text_file},
    local_history::{
        LocalHistory,
        store::{TextId, Was},
    },
};

use crate::editor::{
    files::{Found, several::make_files, to_the_trash},
    text::{line_edits, position},
};

/// A file and what it is to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub path: String,
    pub to: Was,
    /// What the change left: a file that is something else by now is left alone. `None`: whatever it is.
    pub from: Option<Was>,
}

/// What is to be done; nothing is done yet.
#[derive(Debug, Default)]
pub struct Plan {
    /// Open documents and files on the disk that change.
    edits: Vec<DocumentEdits>,
    made: Vec<(String, Vec<u8>)>,
    trashed: Vec<Found>,
    /// Files that stay as they are: they changed since, or their text is not kept.
    pub skipped: Vec<String>,
}

impl Plan {
    /// The files that change, whatever happens to them.
    pub fn count(&self) -> usize {
        let edited = self.edits.iter().map(|edits| edits.path.as_str());
        let made = self.made.iter().map(|(path, _)| path.as_str());
        let trashed = self.trashed.iter().map(|found| found.name.as_str());
        let all: HashSet<&str> = edited.chain(made).chain(trashed).collect();
        all.len()
    }

    /// How many files go and do not come back with another text.
    pub fn gone(&self) -> usize {
        let is_made = |found: &&Found| self.made.iter().any(|(path, _)| *path == found.name);
        self.trashed.len() - self.trashed.iter().filter(is_made).count()
    }

    /// Whether the person need not be asked: the text of one file changes, and undo takes it back.
    pub fn is_simple(&self) -> bool {
        self.edits.len() <= 1 && self.made.is_empty() && self.trashed.is_empty()
    }
}

/// What the plugin needs for it.
pub struct Files<'a> {
    pub host: &'a Host,
    pub calls: &'a Calls,
    pub paths: &'a Arc<ProjectPaths>,
    pub store: &'a DocumentStore,
    pub history: &'a LocalHistory,
}

impl Files<'_> {
    /// What the files are to become, by what they are now. Reads the disk.
    pub fn plan(&self, steps: Vec<Step>) -> Result<Plan, ApiError> {
        let mut plan = Plan::default();
        for step in steps {
            let file = self.paths.resolve(&step.path)?;
            let open = self.store.get(&step.path);
            let on_disk = match file.symlink_metadata() {
                Ok(metadata) if metadata.is_file() => match std::fs::read(&file) {
                    Ok(bytes) => Some(bytes),
                    // Nobody knows what would be lost.
                    Err(_) => {
                        plan.skipped.push(step.path);
                        continue;
                    }
                },
                // A directory or a link has taken its place.
                Ok(_) => {
                    plan.skipped.push(step.path);
                    continue;
                }
                Err(_) => None,
            };
            let is_modified = open.as_ref().is_some_and(|open| open.is_modified);
            let now = on_disk
                .as_deref()
                .map_or(Was::Absent, |bytes| Was::Text(TextId::of(bytes)));
            if now == step.to && !is_modified {
                continue;
            }
            let is_another = step.from.is_some_and(|from| from != now || is_modified);
            if is_another || step.to == Was::NotKept {
                plan.skipped.push(step.path);
                continue;
            }
            let found = |name: String| Found {
                name,
                file: file.clone(),
                is_directory: false,
            };
            let Some(id) = step.to.text() else {
                plan.trashed.push(found(step.path));
                continue;
            };
            let Ok(bytes) = self.history.text(id) else {
                plan.skipped.push(step.path);
                continue;
            };
            let Some(on_disk) = on_disk else {
                plan.made.push((step.path, bytes));
                continue;
            };
            let encoding = self.paths.encoding_of(&step.path);
            let decoded = |bytes: &[u8]| {
                let read = text_file::decode_wanted(bytes, encoding);
                read.ok().map(|file| file.text)
            };
            let current = match &open {
                Some(open) => Some(open.text.text()),
                None => decoded(&on_disk),
            };
            let wanted = decoded(&bytes);
            let (Some(current), Some(wanted)) = (current, wanted) else {
                // Not a text on one side: the file of now goes to the Trash, and the old one is made.
                plan.trashed.push(found(step.path.clone()));
                plan.made.push((step.path, bytes));
                continue;
            };
            let edits = line_edits(&current, &wanted).into_iter();
            let edits: Vec<TextEdit> = edits
                .map(|(range, new_text)| TextEdit {
                    range: Range {
                        start: position(&current, range.start),
                        end: position(&current, range.end),
                    },
                    new_text,
                })
                .collect();
            if !edits.is_empty() || is_modified {
                plan.edits.push(DocumentEdits {
                    path: step.path,
                    version: open.map(|open| open.document.version),
                    edits,
                });
            }
        }
        Ok(plan)
    }

    /// Does it. What is most likely to be refused — an open document in the middle of an input — is first, so then
    /// nothing is done.
    pub async fn make(&self, command: &str, plan: Plan) -> Result<(), ApiError> {
        let documents = &self.host.documents;
        let changed: Vec<String> = plan.edits.iter().map(|edits| edits.path.clone()).collect();
        // A document that has the text already, but not on the disk, is only saved.
        let edits = plan.edits.into_iter();
        let edits: Vec<DocumentEdits> = edits.filter(|edits| !edits.edits.is_empty()).collect();
        if !edits.is_empty() {
            documents.apply(edits).await?;
        }
        if !changed.is_empty() {
            documents.save(changed).await?;
        }
        for found in &plan.trashed {
            match to_the_trash(self.paths.clone(), found).await {
                Ok(()) => {}
                Err(Some(error)) => return Err(error),
                // The window says so already.
                Err(None) => return Ok(()),
            }
            let went = FileChange {
                path: found.name.clone(),
                kind: ChangeKind::Deleted,
            };
            self.calls
                .project_event(ProjectEvent::FilesChanged(vec![went]));
        }
        make_files(self.paths, self.calls, command, plan.made).await?;
        Ok(())
    }
}
