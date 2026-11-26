//! What any thread may know about the open documents: the snapshots of their texts, their versions, where
//! the user is. The editor changes it in the main thread before it tells the plugins (`docs/decisions/0021`).

use std::{
    collections::BTreeMap,
    ops::Range as Offsets,
    sync::{Arc, Mutex},
};

use crate::{
    api::{
        documents::{ActiveEditor, Document},
        text::{Position, Range},
    },
    lock,
};

/// A text as it was at one version. Taking one costs nothing; copying it out costs what the text weighs,
/// so it is done only when somebody asks.
pub trait TextSnapshot: Send + Sync {
    /// The whole text.
    fn text(&self) -> String;

    /// The position of a byte offset (`text.wit`).
    fn position(&self, offset: usize) -> Position;
}

/// An open document as plugins see it.
#[derive(Clone)]
pub struct OpenDocument {
    pub document: Document,
    pub text: Arc<dyn TextSnapshot>,
    /// Whether it has changes that are not on the disk, or its file is gone.
    pub is_modified: bool,
}

/// See the module. A clone is the same store.
#[derive(Clone, Default)]
pub struct DocumentStore(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    open: BTreeMap<String, OpenDocument>,
    active: Option<Active>,
    /// Never the same twice, whatever the path.
    last_version: u32,
}

struct Active {
    path: String,
    /// Byte offsets of `text`.
    selection: Offsets<usize>,
    /// Whether the caret is at the start.
    reversed: bool,
    text: Arc<dyn TextSnapshot>,
}

impl DocumentStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// A version that no document had: one counter for the whole application.
    pub fn next_version(&self) -> u32 {
        let mut state = lock(&self.0);
        state.last_version += 1;
        state.last_version
    }

    /// A document that is opened or changed.
    pub fn put(&self, open: OpenDocument) {
        let path = open.document.path.clone();
        lock(&self.0).open.insert(path, open);
    }

    pub fn remove(&self, path: &str) -> Option<OpenDocument> {
        let mut state = lock(&self.0);
        state.active.take_if(|active| active.path == path);
        state.open.remove(path)
    }

    pub fn get(&self, path: &str) -> Option<OpenDocument> {
        lock(&self.0).open.get(path).cloned()
    }

    pub fn documents(&self) -> Vec<Document> {
        let state = lock(&self.0);
        state
            .open
            .values()
            .map(|open| open.document.clone())
            .collect()
    }

    /// Where the user is: the editor with the focus, or the last one that had it. `selection` is in
    /// bytes of `text`.
    pub fn set_active(
        &self,
        path: &str,
        selection: Offsets<usize>,
        reversed: bool,
        text: Arc<dyn TextSnapshot>,
    ) {
        lock(&self.0).active = Some(Active {
            path: path.to_owned(),
            selection,
            reversed,
            text,
        });
    }

    /// For `documents.active`.
    pub fn active(&self) -> Option<ActiveEditor> {
        let (path, selection, reversed, text, version) = {
            let state = lock(&self.0);
            let active = state.active.as_ref()?;
            let version = state.open.get(&active.path)?.document.version;
            let Active {
                path,
                selection,
                reversed,
                text,
            } = active;
            (
                path.clone(),
                selection.clone(),
                *reversed,
                text.clone(),
                version,
            )
        };
        // Not under the lock: a long text takes a moment.
        let selection = Range::new(text.position(selection.start), text.position(selection.end));
        let caret = match reversed {
            true => selection.start,
            false => selection.end,
        };
        Some(ActiveEditor {
            path,
            version,
            selection,
            caret,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::{documents::Indentation, positions};

    /// A snapshot of a text in a string, for tests.
    pub(crate) struct Text(pub String);

    impl TextSnapshot for Text {
        fn text(&self) -> String {
            self.0.clone()
        }

        fn position(&self, offset: usize) -> Position {
            positions::position(&self.0, offset)
        }
    }

    pub(crate) fn open(path: &str, version: u32, text: &str) -> OpenDocument {
        OpenDocument {
            document: Document {
                path: path.into(),
                language: crate::language_of(path).into(),
                version,
                indentation: Indentation {
                    size: 4,
                    tabs: false,
                },
            },
            text: Arc::new(Text(text.into())),
            is_modified: false,
        }
    }

    #[test]
    fn pl7_versions_are_never_the_same_twice() {
        let store = DocumentStore::new();
        let versions: Vec<_> = (0..3).map(|_| store.next_version()).collect();
        assert_eq!(versions, [1, 2, 3]);
        assert_eq!(store.clone().next_version(), 4, "a clone is the same store");
    }

    #[test]
    fn pl7_the_active_editor_is_told_in_positions_with_the_caret_where_it_moves() {
        let store = DocumentStore::new();
        assert_eq!(store.active(), None);
        let text = "👋 мир\r\nвторая";
        store.put(open("a.ts", 7, text));
        let snapshot: Arc<dyn TextSnapshot> = Arc::new(Text(text.into()));
        let second = text.find("вт").unwrap();
        let selection = "👋 ".len()..second + "вт".len();
        store.set_active("a.ts", selection.clone(), true, snapshot.clone());
        let active = store.active().unwrap();
        assert_eq!(active.version, 7);
        assert_eq!(
            active.selection,
            Range::new(Position::new(0, 3), Position::new(1, 2))
        );
        assert_eq!(active.caret, Position::new(0, 3));
        store.set_active("a.ts", selection, false, snapshot);
        assert_eq!(store.active().unwrap().caret, Position::new(1, 2));

        store.remove("a.ts");
        assert_eq!(store.active(), None, "a closed document is not active");
    }
}
