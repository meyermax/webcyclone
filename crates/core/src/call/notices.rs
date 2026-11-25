//! What happened to documents and to the project, as it waits for a plugin to hear it (AR-4).
//!
//! Typing makes events faster than some plugin handles them. The ones that wait are joined: the plugin
//! hears later, but everything (docs/decisions/0021).

use crate::api::{
    documents::{Document, DocumentChange, DocumentEvent},
    project::{FileChange, ProjectEvent},
    text::TextEdit,
};

/// More edits than this, or more text, are not listed: the plugin takes the whole text.
const MAX_EDITS: usize = 1000;
const MAX_TEXT: usize = 1024 * 1024;

/// More changes of files than this are not listed: the plugin looks at the project again.
const MAX_FILES: usize = 1000;

#[derive(Debug, PartialEq)]
pub(crate) enum Notice {
    Document(DocumentEvent),
    Project(ProjectEvent),
}

impl Notice {
    pub(super) fn document(mut event: DocumentEvent) -> Self {
        if let DocumentEvent::Changed(change) = &mut event {
            bound_edits(&mut change.edits);
        }
        Self::Document(event)
    }

    pub(super) fn project(event: ProjectEvent) -> Self {
        Self::Project(match event {
            ProjectEvent::FilesChanged(files) if files.len() > MAX_FILES => ProjectEvent::Rescan,
            event => event,
        })
    }

    /// Whether this says now what the later one does too. What the later one has is taken then.
    pub(super) fn join(&mut self, later: &mut Self) -> bool {
        match (self, later) {
            (Self::Document(earlier), Self::Document(later)) => join_documents(earlier, later),
            (Self::Project(earlier), Self::Project(later)) => join_projects(earlier, later),
            (Self::Document(_), Self::Project(_)) | (Self::Project(_), Self::Document(_)) => false,
        }
    }

    /// What says that this one is lost.
    pub(super) fn loss(&self) -> Option<Self> {
        match self {
            Self::Document(DocumentEvent::Lost) | Self::Project(ProjectEvent::Rescan) => None,
            Self::Document(_) => Some(Self::Document(DocumentEvent::Lost)),
            Self::Project(_) => Some(Self::Project(ProjectEvent::Rescan)),
        }
    }

    /// For the place of an error: `document event, changed src/a.ts`.
    pub(super) fn describe(&self) -> String {
        match self {
            Self::Document(event) => {
                let what = match event {
                    DocumentEvent::Opened(Document { path, .. }) => format!("opened {path}"),
                    DocumentEvent::Changed(DocumentChange { path, .. }) => {
                        format!("changed {path}")
                    }
                    DocumentEvent::Saved(Document { path, .. }) => format!("saved {path}"),
                    DocumentEvent::Closed(path) => format!("closed {path}"),
                    DocumentEvent::Lost => "lost".to_owned(),
                };
                format!("document event, {what}")
            }
            Self::Project(event) => {
                let what = match event {
                    ProjectEvent::TrustChanged(trusted) => format!("trusted: {trusted}"),
                    ProjectEvent::FilesChanged(files) => format!("{} files changed", files.len()),
                    ProjectEvent::Rescan => "rescan".to_owned(),
                };
                format!("project event, {what}")
            }
        }
    }
}

fn join_documents(earlier: &mut DocumentEvent, later: &mut DocumentEvent) -> bool {
    match (earlier, later) {
        // Whoever hears that takes everything anew.
        (DocumentEvent::Lost, _) => true,
        (DocumentEvent::Changed(earlier), DocumentEvent::Changed(later))
            if earlier.path == later.path =>
        {
            let is_next = earlier.version == later.previous_version;
            earlier.edits = match (earlier.edits.take(), later.edits.take()) {
                (Some(mut edits), Some(more)) if is_next => {
                    edits.extend(more);
                    Some(edits)
                }
                _ => None,
            };
            bound_edits(&mut earlier.edits);
            earlier.version = later.version;
            true
        }
        _ => false,
    }
}

fn join_projects(earlier: &mut ProjectEvent, later: &mut ProjectEvent) -> bool {
    match (earlier, later) {
        (ProjectEvent::TrustChanged(earlier), ProjectEvent::TrustChanged(later)) => {
            *earlier = *later;
            true
        }
        (ProjectEvent::Rescan, ProjectEvent::FilesChanged(_) | ProjectEvent::Rescan) => true,
        (earlier @ ProjectEvent::FilesChanged(_), ProjectEvent::Rescan) => {
            *earlier = ProjectEvent::Rescan;
            true
        }
        (earlier, ProjectEvent::FilesChanged(more)) => {
            let ProjectEvent::FilesChanged(files) = earlier else {
                return false;
            };
            join_files(files, std::mem::take(more));
            if files.len() > MAX_FILES {
                *earlier = ProjectEvent::Rescan;
            }
            true
        }
        (_, ProjectEvent::TrustChanged(_) | ProjectEvent::Rescan) => false,
    }
}

/// A file that is saved again and again is one change.
fn join_files(files: &mut Vec<FileChange>, more: Vec<FileChange>) {
    for change in more {
        if files.last() != Some(&change) {
            files.push(change);
        }
    }
}

fn bound_edits(edits: &mut Option<Vec<TextEdit>>) {
    let is_too_much = |edits: &Vec<TextEdit>| {
        let text = edits.iter().map(|edit| edit.new_text.len()).sum::<usize>();
        edits.len() > MAX_EDITS || text > MAX_TEXT
    };
    if edits.as_ref().is_some_and(is_too_much) {
        *edits = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{
        project::ChangeKind,
        text::{Position, Range},
    };

    fn change(path: &str, previous_version: u32, version: u32, texts: &[&str]) -> Notice {
        let edits = texts.iter().map(|text| {
            let at = Range::at(Position::new(version, 0));
            TextEdit::new(at, *text)
        });
        Notice::document(DocumentEvent::Changed(DocumentChange {
            path: path.into(),
            previous_version,
            version,
            edits: Some(edits.collect()),
        }))
    }

    fn files(paths: &[&str]) -> Notice {
        let changes = paths.iter().map(|path| FileChange {
            path: (*path).into(),
            kind: ChangeKind::Changed,
        });
        Notice::project(ProjectEvent::FilesChanged(changes.collect()))
    }

    fn joined(mut earlier: Notice, mut later: Notice) -> Option<Notice> {
        earlier.join(&mut later).then_some(earlier)
    }

    fn edits(notice: &Notice) -> Option<usize> {
        let Notice::Document(DocumentEvent::Changed(change)) = notice else {
            panic!("a change");
        };
        change.edits.as_ref().map(Vec::len)
    }

    #[test]
    fn pl6_changes_of_one_document_are_joined_in_order() {
        let both = joined(change("a", 1, 2, &["x"]), change("a", 2, 4, &["y", "z"])).unwrap();
        let Notice::Document(DocumentEvent::Changed(change)) = both else {
            panic!("a change");
        };
        assert_eq!((change.previous_version, change.version), (1, 4));
        let texts = change.edits.unwrap().into_iter().map(|edit| edit.new_text);
        assert_eq!(texts.collect::<Vec<_>>(), ["x", "y", "z"]);
    }

    #[test]
    fn pl6_changes_of_different_documents_are_not_joined() {
        assert_eq!(
            joined(change("a", 1, 2, &["x"]), change("b", 2, 3, &["y"])),
            None
        );
        let closed = || Notice::document(DocumentEvent::Closed("a".into()));
        assert_eq!(joined(change("a", 1, 2, &["x"]), closed()), None);
        assert_eq!(joined(closed(), change("a", 2, 3, &["x"])), None);
        assert_eq!(joined(change("a", 1, 2, &["x"]), files(&["a"])), None);
        assert_eq!(joined(files(&["a"]), change("a", 1, 2, &["x"])), None);
    }

    /// The edits between would be missing.
    #[test]
    fn pl6_changes_that_do_not_follow_each_other_have_no_edits() {
        let both = joined(change("a", 1, 2, &["x"]), change("a", 3, 4, &["y"])).unwrap();
        assert_eq!(edits(&both), None);
        let next = joined(both, change("a", 4, 5, &["z"])).unwrap();
        assert_eq!(edits(&next), None);
    }

    #[test]
    fn ar4_too_many_edits_are_replaced_with_the_whole_text() {
        let many = ["x"; MAX_EDITS];
        let big = "й".repeat(MAX_TEXT / 2 + 1);
        assert_eq!(edits(&change("a", 1, 2, &many)), Some(MAX_EDITS));
        assert_eq!(edits(&change("a", 1, 2, &[&big])), None);
        let both = joined(change("a", 1, 2, &many), change("a", 2, 3, &["y"])).unwrap();
        assert_eq!(edits(&both), None);
    }

    #[test]
    fn rel1_whoever_lost_events_needs_no_more_of_them() {
        let lost = || Notice::document(DocumentEvent::Lost);
        assert_eq!(joined(lost(), change("a", 1, 2, &["x"])), Some(lost()));
        assert_eq!(joined(lost(), lost()), Some(lost()));
        let rescan = || Notice::project(ProjectEvent::Rescan);
        assert_eq!(joined(rescan(), files(&["a"])), Some(rescan()));
        assert_eq!(joined(files(&["a"]), rescan()), Some(rescan()));
        assert_eq!(joined(rescan(), rescan()), Some(rescan()));
        assert_eq!(joined(rescan(), lost()), None);
        let trusted = Notice::project(ProjectEvent::TrustChanged(true));
        assert_eq!(joined(rescan(), trusted), None, "nothing else says so");
    }

    #[test]
    fn pl6_changes_of_files_are_joined_up_to_the_limit() {
        let both = joined(files(&["a", "b"]), files(&["b", "c"])).unwrap();
        assert_eq!(both, files(&["a", "b", "c"]));
        let many = vec!["a"; MAX_FILES];
        assert_ne!(files(&many), Notice::project(ProjectEvent::Rescan));
        let both = joined(files(&many), files(&["b"])).unwrap();
        assert_eq!(both, Notice::project(ProjectEvent::Rescan));
        let many = vec!["a"; MAX_FILES + 1];
        assert_eq!(files(&many), Notice::project(ProjectEvent::Rescan));
    }

    #[test]
    fn sec2_the_last_word_about_trust_counts() {
        let trust = |trusted| Notice::project(ProjectEvent::TrustChanged(trusted));
        assert_eq!(joined(trust(true), trust(false)), Some(trust(false)));
        assert_eq!(joined(trust(true), files(&["a"])), None);
        assert_eq!(joined(files(&["a"]), trust(true)), None);
    }

    #[test]
    fn rel1_a_lost_event_leaves_one_mark_of_its_kind() {
        let lost = Notice::document(DocumentEvent::Lost);
        assert_eq!(change("a", 1, 2, &["x"]).loss(), Some(lost));
        let rescan = Notice::project(ProjectEvent::Rescan);
        assert_eq!(files(&["a"]).loss(), Some(rescan));
        assert_eq!(Notice::document(DocumentEvent::Lost).loss(), None);
        assert_eq!(Notice::project(ProjectEvent::Rescan).loss(), None);
    }
}
