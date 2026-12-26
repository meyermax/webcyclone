//! The service `documents` of the host (PL-7): what is open, the texts, the edits of several files at once.
//! The editors are behind [`Editors`]: they live in the main thread, which this code never waits in.

use std::{
    collections::BTreeSet,
    ops::Range as Offsets,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    disk::{self, place},
    store::{DocumentStore, OpenDocument},
    text_file,
};
use crate::{
    api::{
        BoxFuture,
        documents::{ActiveEditor, Document, DocumentEdits, DocumentText, Documents},
        errors::ApiError,
        positions,
        project::{ChangeKind, FileChange, ProjectEvent},
        text::TextEdit,
    },
    call::Calls,
    error::ErrorCode,
    project_paths::ProjectPaths,
    runtime::Runtime,
};

/// The side of the documents that is in the editor.
pub trait Editors: Send + Sync + 'static {
    /// Edits open documents in one update of the main thread: all of them, or none if one of them has
    /// another version by now (`documents.stale`), is closed or an input method composes text in it
    /// (`documents.busy`). The change is one step of undo, also for the files on the disk that it changed.
    ///
    /// The future does not have to be polled for the edits to be made.
    fn edit(
        &self,
        edits: Vec<EditorEdits>,
        on_disk: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>>;

    /// Saves open documents by their names as Save does, formatted first when the user wants it; ends when
    /// they are written. A document that is not written is [`not_saved`]; the others are written anyway.
    ///
    /// The future does not have to be polled for the documents to be saved.
    fn save(&self, names: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>>;
}

/// The edits of one open document.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorEdits {
    pub path: String,
    pub version: u32,
    /// Byte ranges of the text of that version, which do not overlap, and the new texts, with `\n` for
    /// every line break.
    pub edits: Vec<(Offsets<usize>, String)>,
    /// The same edits one after another, as the event `changed` tells them.
    pub in_sequence: Vec<TextEdit>,
}

/// What a change did to a file that is not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskChange {
    pub path: String,
    pub file: PathBuf,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

/// See the module. A clone is the same service.
#[derive(Clone)]
pub struct DocumentService(Arc<Shared>);

struct Shared {
    store: DocumentStore,
    paths: Arc<ProjectPaths>,
    calls: Calls,
    runtime: Arc<dyn Runtime>,
    editors: Arc<dyn Editors>,
}

impl DocumentService {
    pub fn new(
        store: DocumentStore,
        paths: Arc<ProjectPaths>,
        calls: Calls,
        runtime: Arc<dyn Runtime>,
        editors: Arc<dyn Editors>,
    ) -> Self {
        Self(Arc::new(Shared {
            store,
            paths,
            calls,
            runtime,
            editors,
        }))
    }

    pub fn store(&self) -> &DocumentStore {
        &self.0.store
    }

    /// Runs `work` in a task of its own, which goes on when the call is dropped.
    fn in_task<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, ApiError>> {
        let (result, receiver) = async_channel::bounded(1);
        self.0.runtime.spawn(Box::pin(async move {
            // Nobody may be waiting.
            let _ = result.try_send(work.await);
        }));
        Box::pin(async move {
            receiver.recv().await.unwrap_or_else(|_| {
                Err(ErrorCode::CallCancelled.error(
                    "service documents",
                    "the work was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat the call; nothing to do if the application is quitting",
                ))
            })
        })
    }
}

impl Documents for DocumentService {
    // The plugins do not know of the documents that are opened on their own (`Calls::keep_alone`).

    fn open_documents(&self) -> Vec<Document> {
        let mut open = self.0.store.documents();
        open.retain(|document| !self.0.calls.is_alone(&document.path));
        open
    }

    fn active(&self) -> Option<ActiveEditor> {
        let active = self.0.store.active()?;
        (!self.0.calls.is_alone(&active.path)).then_some(active)
    }

    fn language_of(&self, path: String) -> String {
        self.0.calls.registry().language_of(&path)
    }

    fn text(&self, path: String) -> Option<DocumentText> {
        let path = self.0.paths.name(&path).ok()?;
        let open = self.0.store.get(&path)?;
        Some(DocumentText {
            version: open.document.version,
            text: open.text.text(),
        })
    }

    fn read(&self, path: String) -> BoxFuture<'_, Result<String, ApiError>> {
        let shared = self.0.clone();
        let reading = async move {
            let name = shared.paths.name(&path)?;
            if let Some(open) = shared.store.get(&name) {
                return Ok(open.text.text());
            }
            let file = shared.paths.absolute(&name)?;
            let wanted = shared.paths.encoding_of(&name);
            Ok(disk::read(&file, &name, wanted)?.file.text)
        };
        // The disk is read in a task of the runtime, not where the plugin waits.
        self.in_task(reading)
    }

    fn apply(&self, edits: Vec<DocumentEdits>) -> BoxFuture<'_, Result<(), ApiError>> {
        let shared = self.0.clone();
        self.in_task(async move { shared.apply(edits).await })
    }

    fn save(&self, paths: Vec<String>) -> BoxFuture<'_, Result<(), ApiError>> {
        let shared = self.0.clone();
        self.in_task(async move { shared.save(paths).await })
    }
}

impl Shared {
    /// Everything is checked before the first write. The disk comes first: unlike an editor, where the
    /// user may type right after, it can be taken back.
    async fn apply(&self, edits: Vec<DocumentEdits>) -> Result<(), ApiError> {
        let mut listed = BTreeSet::new();
        let mut in_editors = Vec::new();
        let mut on_disk = Vec::new();
        for DocumentEdits {
            path,
            version,
            edits,
        } in edits
        {
            let name = self.paths.name(&path)?;
            if !listed.insert(name.clone()) {
                return Err(overlapping(&name, "the file is listed twice"));
            }
            match (version, self.store.get(&name)) {
                (Some(version), Some(open)) if version == open.document.version => {
                    in_editors.push(in_editor(&open, edits)?);
                }
                (Some(_), Some(_)) => return Err(stale(&name, "its text is another one")),
                (Some(_), None) => return Err(stale(&name, "it is not open any more")),
                (None, Some(open)) if open.is_modified => {
                    return Err(stale(
                        &name,
                        "it is open and has changes that are not saved",
                    ));
                }
                (None, Some(open)) => in_editors.push(in_editor(&open, edits)?),
                (None, None) => on_disk.push(self.on_disk(name, edits)?),
            }
        }

        let mut written = Vec::new();
        for change in &on_disk {
            // Looked at again right before the file is replaced: it was read when the edits were checked.
            let still = |file: &Path| disk::has_bytes(file, &change.path, &change.before);
            let failed = match disk::write_if(&change.file, &change.after, &change.path, still) {
                Ok(Ok(_)) => None,
                Ok(Err(disk::NotThose)) => Some(stale(&change.path, "it was changed on the disk")),
                Err(error) => Some(error),
            };
            if let Some(error) = failed {
                self.take_back(&written);
                return Err(error);
            }
            written.push(change);
        }
        if !in_editors.is_empty()
            && let Err(error) = self.editors.edit(in_editors, on_disk.clone()).await
        {
            self.take_back(&written);
            return Err(error);
        }
        if !on_disk.is_empty() {
            let changes = on_disk.into_iter().map(|change| FileChange {
                path: change.path,
                kind: ChangeKind::Changed,
            });
            let changes = ProjectEvent::FilesChanged(changes.collect());
            self.calls.project_event(changes);
        }
        Ok(())
    }

    /// The names are checked first; only the open documents with changes go to the editors (step 6 of stage 3,
    /// a commit reads the files with git).
    async fn save(&self, paths: Vec<String>) -> Result<(), ApiError> {
        let mut names: Vec<String> = Vec::new();
        for path in paths {
            let name = self.paths.name(&path)?;
            let modified = self.store.get(&name).is_some_and(|open| open.is_modified);
            if modified && !names.contains(&name) {
                names.push(name);
            }
        }
        if names.is_empty() {
            return Ok(());
        }
        self.editors.save(names).await
    }

    fn on_disk(&self, name: String, edits: Vec<TextEdit>) -> Result<DiskChange, ApiError> {
        let file = self.paths.absolute(&name)?;
        let (before, _) = disk::read_bytes(&file, &name)?;
        let read = text_file::decode_as_is(&before, self.paths.encoding_of(&name));
        let (text, encoding) = read.map_err(|why| disk::not_text(&name, why))?;
        // The rest of the file stays as it is, mixed line breaks too.
        let line_break = positions::line_break(&text);
        let edits = edits.into_iter().map(|edit| TextEdit {
            new_text: positions::with_line_breaks(&edit.new_text, line_break),
            range: edit.range,
        });
        let edits: Vec<_> = edits.collect();
        let text = positions::apply(&text, &edits)
            .map_err(|overlap| overlapping(&name, &overlap.to_string()))?;
        let after = text_file::encode_as_is(&text, encoding)
            .map_err(|missing| disk::no_letter(&name, encoding, &text, missing))?;
        Ok(DiskChange {
            path: name,
            file,
            before,
            after,
        })
    }

    /// Writes back what was there, unless somebody changed it since.
    fn take_back(&self, written: &[&DiskChange]) {
        for change in written {
            let is_ours = |file: &Path| disk::has_bytes(file, &change.path, &change.after);
            // Nothing else to do if it fails: the error of the call says what went wrong first.
            let _ = disk::write_if(&change.file, &change.before, &change.path, is_ours);
        }
    }
}

/// The edits of an open document in bytes of its text of the version it has.
fn in_editor(open: &OpenDocument, edits: Vec<TextEdit>) -> Result<EditorEdits, ApiError> {
    let path = &open.document.path;
    let text = open.text.text();
    let edits = with_line_feeds(edits);
    let overlap = |overlap: positions::Overlap| overlapping(path, &overlap.to_string());
    positions::apply(&text, &edits).map_err(overlap)?;
    let in_sequence = positions::in_sequence(&text, &edits).map_err(overlap)?;
    let lines = positions::Lines::new(&text);
    let edits = edits.into_iter().map(|edit| {
        let offsets = lines.offsets(&text, edit.range);
        (offsets, edit.new_text)
    });
    Ok(EditorEdits {
        path: path.clone(),
        version: open.document.version,
        edits: edits.collect(),
        in_sequence,
    })
}

/// A document has `\n` for every line break, whatever the file has.
fn with_line_feeds(edits: Vec<TextEdit>) -> Vec<TextEdit> {
    let edits = edits.into_iter().map(|edit| TextEdit {
        new_text: positions::with_line_breaks(&edit.new_text, "\n"),
        range: edit.range,
    });
    edits.collect()
}

pub(crate) fn stale(path: &str, message: &str) -> ApiError {
    ErrorCode::DocumentsStale.error(
        place(path),
        message,
        "the text the edits were made for",
        "ask for the edits of the current text",
    )
}

fn overlapping(path: &str, message: &str) -> ApiError {
    ErrorCode::DocumentsOverlappingEdits.error(
        place(path),
        message,
        "edits of different parts of the text, in one list",
        "join the edits",
    )
}

/// While the user composes a character with an input method.
pub fn busy(path: &str) -> ApiError {
    ErrorCode::DocumentsBusy.error(
        place(path),
        "the user is composing a character with an input method",
        "an editor that can be changed",
        "repeat the call when the user is ready",
    )
}

/// A document that `documents.save` did not write: `why` says what the disk did.
pub fn not_saved(path: &str, why: &str) -> ApiError {
    ErrorCode::DocumentsNotSaved.error(
        place(path),
        format!("the document is not saved: {why}"),
        "a file that can be written with the text of its document",
        "save the document in the editor and see what it says",
    )
}

/// The document is not open any more or has another version.
pub fn changed_meanwhile(path: &str) -> ApiError {
    stale(path, "its text changed while the edits were being made")
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Mutex};

    use super::*;
    use crate::{
        api::text::{Position, Range},
        documents::store::tests::{Text, open},
        lock,
        registry::Registry,
        testing::{ManualRuntime, ThreadRuntime, wait},
    };

    /// Editors whose texts are in the store, and which refuse when a test says so.
    #[derive(Default)]
    struct FakeEditors {
        store: DocumentStore,
        refusal: Mutex<Option<ApiError>>,
        /// What another program does while the editors are asked.
        meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        done: Mutex<Vec<(Vec<EditorEdits>, Vec<DiskChange>)>>,
        /// The names the editors were asked to save.
        saved: Mutex<Vec<Vec<String>>>,
    }

    impl Editors for FakeEditors {
        fn edit(
            &self,
            edits: Vec<EditorEdits>,
            on_disk: Vec<DiskChange>,
        ) -> BoxFuture<'static, Result<(), ApiError>> {
            if let Some(meanwhile) = lock(&self.meanwhile).take() {
                meanwhile();
            }
            if let Some(refusal) = lock(&self.refusal).take() {
                return Box::pin(std::future::ready(Err(refusal)));
            }
            for edit in &edits {
                let open = self.store.get(&edit.path).unwrap();
                assert_eq!(open.document.version, edit.version);
                let text = positions::apply_in_sequence(&open.text.text(), &edit.in_sequence);
                let mut changed = open.clone();
                changed.document.version = self.store.next_version();
                changed.text = Arc::new(Text(text));
                changed.is_modified = true;
                self.store.put(changed);
            }
            lock(&self.done).push((edits, on_disk));
            Box::pin(std::future::ready(Ok(())))
        }

        fn save(&self, names: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
            lock(&self.saved).push(names.clone());
            if let Some(refusal) = lock(&self.refusal).take() {
                return Box::pin(std::future::ready(Err(refusal)));
            }
            for name in names {
                let mut saved = self.store.get(&name).unwrap();
                saved.is_modified = false;
                self.store.put(saved);
            }
            Box::pin(std::future::ready(Ok(())))
        }
    }

    struct Fixture {
        dir: tempfile::TempDir,
        store: DocumentStore,
        editors: Arc<FakeEditors>,
        service: DocumentService,
    }

    impl Fixture {
        fn new(runtime: Arc<dyn Runtime>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = DocumentStore::new();
            let editors = Arc::new(FakeEditors {
                store: store.clone(),
                ..FakeEditors::default()
            });
            let paths = Arc::new(ProjectPaths::new(dir.path()).unwrap());
            let calls = Calls::new(Registry::new(), runtime.clone());
            let service =
                DocumentService::new(store.clone(), paths, calls, runtime, editors.clone());
            Self {
                dir,
                store,
                editors,
                service,
            }
        }

        fn file(&self, name: &str, bytes: &[u8]) {
            let path = self.dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        fn on_disk(&self, name: &str) -> Vec<u8> {
            fs::read(self.dir.path().join(name)).unwrap()
        }

        fn text(&self, name: &str) -> String {
            self.service.text(name.into()).unwrap().text
        }

        fn apply(&self, edits: Vec<DocumentEdits>) -> Result<(), ApiError> {
            wait(self.service.apply(edits))
        }
    }

    fn replace(path: &str, version: Option<u32>, range: Range, text: &str) -> DocumentEdits {
        DocumentEdits {
            path: path.into(),
            version,
            edits: vec![TextEdit::new(range, text)],
        }
    }

    fn at(line: u32, character: u32, length: u32) -> Range {
        Range::new(
            Position::new(line, character),
            Position::new(line, character + length),
        )
    }

    #[test]
    fn pl7_edits_of_three_files_two_open_and_one_on_the_disk_are_made_together() {
        let fixture = Fixture::new(Arc::new(ThreadRuntime));
        fixture.store.put(open("src/a.ts", 3, "let 👋 = user;\n"));
        fixture.store.put(open("src/b.ts", 5, "user;\r\nuser\n"));
        fixture.file("src/c.ts", "// c\r\nuse(user);\r\n".as_bytes());
        fixture
            .apply(vec![
                replace("src/a.ts", Some(3), at(0, 9, 4), "client"),
                DocumentEdits {
                    path: "src/b.ts".into(),
                    version: Some(5),
                    edits: vec![
                        TextEdit::new(at(1, 0, 4), "client"),
                        TextEdit::new(at(0, 0, 4), "client\r\n"),
                    ],
                },
                replace(
                    &fixture.dir.path().join("src/c.ts").to_string_lossy(),
                    None,
                    at(1, 4, 4),
                    "client\n// new line",
                ),
            ])
            .unwrap();
        assert_eq!(fixture.text("src/a.ts"), "let 👋 = client;\n");
        assert_eq!(fixture.text("src/b.ts"), "client\n;\r\nclient\n");
        assert_eq!(
            fixture.on_disk("src/c.ts"),
            "// c\r\nuse(client\r\n// new line);\r\n".as_bytes(),
            "the line breaks of the file"
        );
        let done = lock(&fixture.editors.done);
        let (edits, on_disk) = &done[0];
        assert_eq!(edits.len(), 2);
        let b = &edits[1];
        assert_eq!(
            b.edits,
            [(7..11, "client".into()), (0..4, "client\n".into())],
            "bytes of the text, new text with line feeds"
        );
        assert_eq!(b.in_sequence[0].range, at(1, 0, 4), "from the end");
        assert_eq!(on_disk[0].path, "src/c.ts", "by the name of the documents");
    }

    #[test]
    fn pl7_nothing_is_changed_when_one_version_is_another_one() {
        let fixture = Fixture::new(Arc::new(ThreadRuntime));
        fixture.store.put(open("a.ts", 3, "a"));
        fixture.store.put(open("b.ts", 5, "b"));
        fixture.file("c.ts", b"c");
        let error = fixture
            .apply(vec![
                replace("c.ts", None, at(0, 0, 1), "C"),
                replace("a.ts", Some(3), at(0, 0, 1), "A"),
                replace("b.ts", Some(4), at(0, 0, 1), "B"),
            ])
            .unwrap_err();
        assert_eq!(error.code, "documents.stale");
        assert_eq!(error.place, "document b.ts");
        assert_eq!(fixture.on_disk("c.ts"), b"c");
        assert_eq!(fixture.text("a.ts"), "a");
        assert!(lock(&fixture.editors.done).is_empty());

        let closed = fixture.apply(vec![replace("d.ts", Some(1), at(0, 0, 0), "d")]);
        assert_eq!(closed.unwrap_err().code, "documents.stale");
        let mut unsaved = open("e.ts", 9, "e");
        unsaved.is_modified = true;
        fixture.store.put(unsaved);
        fixture.file("e.ts", b"e");
        let error = fixture.apply(vec![replace("e.ts", None, at(0, 0, 1), "E")]);
        assert_eq!(error.unwrap_err().code, "documents.stale");
        let twice = fixture.apply(vec![
            replace("c.ts", None, at(0, 0, 1), "C"),
            replace("c.ts", None, at(0, 0, 1), "D"),
        ]);
        assert_eq!(twice.unwrap_err().code, "documents.overlapping-edits");
        let overlapping = fixture.apply(vec![DocumentEdits {
            path: "a.ts".into(),
            version: Some(3),
            edits: vec![
                TextEdit::new(at(0, 0, 1), "x"),
                TextEdit::new(at(0, 0, 1), "y"),
            ],
        }]);
        assert_eq!(overlapping.unwrap_err().code, "documents.overlapping-edits");
        let missing = fixture.apply(vec![replace("f.ts", None, at(0, 0, 0), "f")]);
        assert_eq!(missing.unwrap_err().code, "documents.not-found");
        fixture.file("g.png", b"\x89PNG\0");
        let binary = fixture.apply(vec![replace("g.png", None, at(0, 0, 0), "g")]);
        assert_eq!(binary.unwrap_err().code, "documents.not-text");
        assert_eq!(fixture.on_disk("c.ts"), b"c");
    }

    #[test]
    fn pl7_the_disk_is_taken_back_when_an_editor_refuses() {
        let fixture = Fixture::new(Arc::new(ThreadRuntime));
        fixture.store.put(open("a.ts", 3, "a"));
        fixture.file("c.ts", b"c");
        fixture.file("d.ts", b"d");
        *lock(&fixture.editors.refusal) = Some(busy("a.ts"));
        let error = fixture
            .apply(vec![
                replace("c.ts", None, at(0, 0, 1), "C"),
                replace("a.ts", Some(3), at(0, 0, 1), "A"),
                replace("d.ts", None, at(0, 0, 1), "D"),
            ])
            .unwrap_err();
        assert_eq!(error.code, "documents.busy");
        assert_eq!(fixture.on_disk("c.ts"), b"c");
        assert_eq!(fixture.on_disk("d.ts"), b"d");
    }

    /// Only what still has the bytes of the edits is taken back: a file another program changed since keeps
    /// that change.
    #[test]
    fn pl7_taking_the_disk_back_leaves_a_file_that_changed_since() {
        let fixture = Fixture::new(Arc::new(ThreadRuntime));
        fixture.store.put(open("a.ts", 3, "a"));
        fixture.file("c.ts", b"c");
        fixture.file("d.ts", b"d");
        *lock(&fixture.editors.refusal) = Some(busy("a.ts"));
        let d = fixture.dir.path().join("d.ts");
        let theirs = move || fs::write(&d, b"theirs").unwrap();
        *lock(&fixture.editors.meanwhile) = Some(Box::new(theirs));
        let error = fixture
            .apply(vec![
                replace("c.ts", None, at(0, 0, 1), "C"),
                replace("a.ts", Some(3), at(0, 0, 1), "A"),
                replace("d.ts", None, at(0, 0, 1), "D"),
            ])
            .unwrap_err();
        assert_eq!(error.code, "documents.busy");
        assert_eq!(fixture.on_disk("c.ts"), b"c", "taken back");
        assert_eq!(
            fixture.on_disk("d.ts"),
            b"theirs",
            "the other program wrote it since"
        );
    }

    /// A file is looked at again right before it is replaced. Here a file under two names changes between
    /// the check of the edits and its write by the edits of its other name: it is not written over, and
    /// what was written is taken back.
    #[cfg(unix)]
    #[test]
    fn pl7_a_file_that_changed_after_the_edits_were_checked_is_not_written() {
        let fixture = Fixture::new(Arc::new(ThreadRuntime));
        fixture.file("c.ts", b"c");
        let other = fixture.dir.path().join("other.ts");
        fs::hard_link(fixture.dir.path().join("c.ts"), other).unwrap();
        let error = fixture
            .apply(vec![
                replace("c.ts", None, at(0, 0, 1), "C"),
                replace("other.ts", None, at(0, 0, 1), "D"),
            ])
            .unwrap_err();
        assert_eq!(error.code, "documents.stale");
        assert_eq!(error.place, "document other.ts");
        assert_eq!(fixture.on_disk("c.ts"), b"c", "taken back");
        assert_eq!(fixture.on_disk("other.ts"), b"c");
    }

    #[test]
    fn pl7_edits_are_made_when_nobody_waits_for_them() {
        let runtime = ManualRuntime::new();
        let fixture = Fixture::new(runtime.clone());
        fixture.store.put(open("a.ts", 3, "a"));
        fixture.file("c.ts", b"c");
        let call = fixture.service.apply(vec![
            replace("c.ts", None, at(0, 0, 1), "C"),
            replace("a.ts", Some(3), at(0, 0, 1), "A"),
        ]);
        drop(call);
        runtime.run();
        assert_eq!(fixture.on_disk("c.ts"), b"C");
        assert_eq!(fixture.text("a.ts"), "A");
    }

    #[test]
    fn pl7_read_gives_the_text_of_the_document_or_of_the_file() {
        let runtime = ManualRuntime::new();
        let fixture = Fixture::new(runtime.clone());
        fixture.store.put(open("a.ts", 3, "в памяти"));
        fixture.file("a.ts", b"on the disk");
        fixture.file("b.ts", "\u{feff}b\r\n".as_bytes());
        let mut read = fixture.service.read("a.ts".into());
        assert_eq!(
            runtime.result(&mut read).unwrap().as_deref(),
            Ok("в памяти")
        );
        let mut read = fixture.service.read("b.ts".into());
        let polled = futures_lite::future::block_on(futures_lite::future::poll_once(&mut read));
        assert!(polled.is_none(), "the disk is read in a task");
        assert_eq!(runtime.result(&mut read).unwrap().as_deref(), Ok("b\n"));
        let mut read = fixture.service.read("../outside.ts".into());
        runtime.run();
        let error = runtime.result(&mut read).unwrap().unwrap_err();
        assert_eq!(error.code, "project.outside-root");
        // The open ones are known by any name.
        let absolute = fixture.dir.path().join("a.ts");
        let text = fixture
            .service
            .text(absolute.to_string_lossy().into_owned());
        assert_eq!(text.unwrap().version, 3);
        assert_eq!(fixture.service.text("b.ts".into()), None);
        assert_eq!(fixture.service.open_documents().len(), 1);
    }

    /// U23: a file opened on its own is not among the documents of the plugins, nor the active one; the editor and who
    /// names it have its text.
    #[test]
    fn u23_the_plugins_do_not_see_a_file_opened_on_its_own() {
        const ALONE: &str = "/elsewhere/b.ts";
        let fixture = Fixture::new(ManualRuntime::new());
        let snapshot = open(ALONE, 4, "b");
        fixture.store.put(open("a.ts", 3, "a"));
        fixture.store.put(snapshot.clone());
        fixture.store.set_active(ALONE, 0..0, false, snapshot.text);
        assert_eq!(fixture.service.open_documents().len(), 2);
        assert!(fixture.service.active().is_some());
        fixture.service.0.calls.keep_alone(ALONE);
        let open = fixture.service.open_documents().into_iter();
        let paths: Vec<String> = open.map(|document| document.path).collect();
        assert_eq!(paths, ["a.ts"]);
        assert_eq!(fixture.service.active(), None);
        assert_eq!(fixture.text(ALONE), "b");
    }

    /// GIT-2 (step 6 of stage 3): `save` asks the editors for the open documents with changes only, each once,
    /// by the name of the project, and says what they could not write.
    #[test]
    fn git2_save_writes_the_open_documents_with_changes_only() {
        let runtime = ManualRuntime::new();
        let fixture = Fixture::new(runtime.clone());
        let modified = |path: &str, version: u32| OpenDocument {
            is_modified: true,
            ..open(path, version, "text")
        };
        fixture.store.put(modified("a.ts", 3));
        fixture.store.put(open("b.ts", 4, "saved"));
        fixture.store.put(modified("c.ts", 5));
        let absolute = fixture.dir.path().join("a.ts");
        let absolute = absolute.to_string_lossy();
        let paths = [absolute.as_ref(), "a.ts", "b.ts", "d.ts"];
        let mut saving = fixture.service.save(paths.map(str::to_owned).to_vec());
        assert_eq!(runtime.result(&mut saving).unwrap(), Ok(()));
        assert_eq!(*lock(&fixture.editors.saved), [vec!["a.ts".to_owned()]]);
        assert!(!fixture.store.get("a.ts").unwrap().is_modified);
        assert!(fixture.store.get("c.ts").unwrap().is_modified, "not asked");
        // Nothing to save: the editors are not asked.
        let mut saving = fixture.service.save(vec!["a.ts".into(), "b.ts".into()]);
        assert_eq!(runtime.result(&mut saving).unwrap(), Ok(()));
        assert_eq!(lock(&fixture.editors.saved).len(), 1);
        // What the editors could not write is the answer.
        *lock(&fixture.editors.refusal) = Some(not_saved("c.ts", "the disk refused it"));
        let mut saving = fixture.service.save(vec!["c.ts".into()]);
        let error = runtime.result(&mut saving).unwrap().unwrap_err();
        assert_eq!(error.code, "documents.not-saved");
        let mut saving = fixture.service.save(vec!["../outside.ts".into()]);
        runtime.run();
        let error = runtime.result(&mut saving).unwrap().unwrap_err();
        assert_eq!(error.code, "project.outside-root");
    }
}
