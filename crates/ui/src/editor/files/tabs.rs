//! The tabs of the files that moved or went to the Trash (RS-13, UI-23, docs/decisions/0147, 0174): a tab stays the same
//! under the new name of its file, with its text, the changes that are not saved and the history of undo; the tabs of
//! what the person deleted close without another question.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use webcyclone_core::api::{
    documents::DocumentEvent,
    project::{ChangeKind, FileChange, ProjectEvent},
};

use super::super::{
    Editor, Link, Tab, close, follow_the_front, kinds::types::language_of_text, language,
    look_at_the_file, splits,
};

/// Whether a document is a file or is in a directory with this name, both from the root.
pub fn is_in(document: &str, name: &str) -> bool {
    moved_name(document, name, "").is_some()
}

/// The new name of a document whose file or directory moved from `from` to `to`; `None` when it did not.
pub fn moved_name(document: &str, from: &str, to: &str) -> Option<String> {
    match document.strip_prefix(from) {
        Some("") => Some(to.to_owned()),
        Some(rest) if rest.starts_with('/') => Some(format!("{to}{rest}")),
        _ => None,
    }
}

/// The ids of the tabs of a file or of the files of a directory.
fn tabs_in(editor: &Editor, name: &str) -> Vec<u64> {
    let tabs = editor.tabs.iter().filter(|tab| is_in(&tab.name, name));
    tabs.map(|tab| tab.id).collect()
}

/// How many documents of a file or of a directory have changes that are not on the disk.
pub(super) fn unsaved_in(editor: &Editor, name: &str) -> usize {
    let tabs = editor.tabs.iter().filter(|tab| is_in(&tab.name, name));
    tabs.filter(|tab| tab.is_modified()).count()
}

/// The file or the directory `from` is `to` now: the same documents under their new names. The plugins hear that each was
/// closed and that one with the new name was opened, as after a rename of the editors of `gpui-final`.
pub(in crate::editor) fn follow_the_move(editor: &mut Editor, from: &str, to: &str) {
    let moved = tabs_in(editor, from);
    editor.history.borrow_mut().moved(from, to);
    let chosen = &mut editor.parts.kinds.chosen;
    chosen.moved(|name| moved_name(name, from, to));
    let mut names = HashMap::new();
    for id in moved {
        let tab = editor
            .tab(id)
            .map(|tab| (tab.name.clone(), tab.snapshot.clone()));
        let Some((name, new, text)) =
            tab.and_then(|(name, text)| moved_name(&name, from, to).map(|new| (name, new, text)))
        else {
            continue;
        };
        editor.parts.kinds.levels.moved(&name, &new);
        let language = language_of_text(editor, &new, &text);
        names.insert(id, (new, language));
    }
    let Some(link) = &editor.link else {
        return;
    };
    let front = editor.front;
    let mut is_front = false;
    for tab in &mut editor.tabs {
        let Some((name, language)) = names.remove(&tab.id) else {
            continue;
        };
        let Ok(file) = link.paths.absolute(&name) else {
            continue;
        };
        is_front |= front == Some(tab.id);
        opens_as(link, tab, name, file, language);
        // What another program did to it at its old place.
        look_at_the_file(link, tab);
    }
    if is_front {
        front_is_another(editor);
    }
    editor.dirty = true;
}

/// The document has another name or another language: for the plugins it closes, and one like it opens.
pub(in crate::editor) fn opens_as(
    link: &Link,
    tab: &mut Tab,
    name: String,
    file: PathBuf,
    language: String,
) {
    link.store.remove(&tab.name);
    // Not through the history: the document is not one that Reopen Closed Tab opens.
    let closed = DocumentEvent::Closed(tab.name.clone());
    link.calls.document_event(&tab.language, closed);
    tab.moved_to(name, file, language, link.store.next_version());
    tab.publish(&link.store);
    let opened = DocumentEvent::Opened(tab.record());
    link.calls.document_event(&tab.language, opened);
}

/// The document in front was one of them.
pub(in crate::editor) fn front_is_another(editor: &mut Editor) {
    // What is at the caret came from the provider of the old name.
    editor.language.close();
    language::tools::close(editor);
    language::problems::mark(editor);
    // What was typed since the last frame is a version under the new name, which `documents.active` gives from now on.
    follow_the_front(editor);
}

/// A file or a directory went to the Trash after the person said so, with the changes of its open documents.
pub(in crate::editor) fn close_the_deleted(editor: &mut Editor, name: &str) {
    for id in tabs_in(editor, name) {
        splits::tabs::close_twins(editor, id);
        close(editor, id);
    }
    editor.history.borrow_mut().deleted(name);
    // What is outside of the project is no news about its files.
    if let (Some(link), false) = (&editor.link, Path::new(name).is_absolute()) {
        // Without waiting for the watch of the disk, which a project may not have.
        let gone = FileChange {
            path: name.to_owned(),
            kind: ChangeKind::Deleted,
        };
        link.calls
            .project_event(ProjectEvent::FilesChanged(vec![gone]));
    }
}

/// Whether the file of a tab is another one than `file`, which a thread of the core worked with: it moved meanwhile.
pub(in crate::editor) fn has_moved(editor: &Editor, id: u64, file: &Path) -> bool {
    editor.tab(id).is_some_and(|tab| tab.file != file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rs13_ui23_a_document_moves_with_its_file_or_its_directory() {
        let moved = |document| moved_name(document, "src/a", "lib/b");
        assert_eq!(moved("src/a").as_deref(), Some("lib/b"));
        assert_eq!(moved("src/a/c.ts").as_deref(), Some("lib/b/c.ts"));
        assert_eq!(moved("src/ab.ts"), None);
        assert_eq!(moved("lib/src/a"), None);
        assert!(is_in("src/a/b.ts", "src/a") && is_in("src/a", "src/a"));
        assert!(!is_in("src/ab", "src/a") && !is_in("src", "src/a"));
    }
}
