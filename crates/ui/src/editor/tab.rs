//! One tab of the editors: the document of a file (ED-5, PL-6, PL-7, docs/decisions/0024). Its text is Rune's
//! [`TextEdit`] — caret, selection, input methods, undo — and the store of the documents of the core has a snapshot of
//! each of its versions; the plugins hear what changed. The file on the disk is known by its stamp and the hash of its
//! bytes, so a save never writes over what another program wrote meanwhile.

use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc};

use rune::TextEdit;
use webcyclone_core::{
    ProjectPaths,
    api::documents::{
        ActiveEditor, Document as Record, DocumentChange, DocumentEvent, Indentation,
    },
    documents::{
        DocumentStore, OpenDocument, ReadFile, Stamp,
        text_file::{Encoding, LineBreak, NoSuchLetter, TextFile, Wanted},
    },
};

use super::{
    changes::Changes,
    code_view, guides, language, parts,
    requests::Opened,
    text::{self, Snapshot},
};
use crate::shell::status_bar::DocumentStatus;

/// How the bytes of a file are made of its text (ED-5, UI-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFormat {
    pub encoding: Encoding,
    /// What a save writes for every line break.
    pub line_break: LineBreak,
    /// The encoding of the file on the disk: another one is a change to save (U57).
    pub encoding_on_disk: Encoding,
    /// The encoding of the bytes a write that runs writes: a person may choose another one before it ends.
    pub encoding_of_the_write: Encoding,
    /// The line breaks of the file on the disk, with the same meaning (U39).
    pub line_break_on_disk: LineBreak,
    pub line_break_of_the_write: LineBreak,
    /// The file on the disk has several kinds of them: any choice of a person is a change.
    pub has_mixed_line_breaks: bool,
    /// The person chose one kind for such a file, which is not written yet.
    is_chosen: bool,
}

impl FileFormat {
    /// Whether a save with these line breaks changes the ones of the file.
    pub fn is_broken_otherwise(&self, to: LineBreak) -> bool {
        self.line_break != to || self.has_mixed_line_breaks
    }

    /// The person chose the line breaks; whether there is something to write.
    pub fn break_lines_with(&mut self, to: LineBreak) -> bool {
        let is_new = self.is_broken_otherwise(to);
        self.line_break = to;
        self.is_chosen |= is_new;
        is_new
    }

    /// Whether the file on the disk is written otherwise than the person wants it.
    fn is_changed(&self) -> bool {
        self.encoding != self.encoding_on_disk
            || self.line_break != self.line_break_on_disk
            || self.has_mixed_line_breaks && self.is_chosen
    }

    /// A write takes the format as it is now.
    pub(super) fn goes_to_the_disk(&mut self) {
        self.encoding_of_the_write = self.encoding;
        self.line_break_of_the_write = self.line_break;
    }

    fn is_on_the_disk(&mut self) {
        self.encoding_on_disk = self.encoding_of_the_write;
        self.line_break_on_disk = self.line_break_of_the_write;
        self.has_mixed_line_breaks = false;
        self.is_chosen = false;
    }

    /// The file was read again. One without line breaks, or with several kinds of them, keeps the ones it had here.
    fn read_again(&mut self, file: &TextFile) {
        self.encoding = file.encoding;
        self.line_break = file.line_break_to_write(Some(self.line_break));
        self.goes_to_the_disk();
        self.is_on_the_disk();
        self.has_mixed_line_breaks = file.mixed_line_breaks;
    }
}

/// What the tab knows of its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnDisk {
    /// The bytes of the last read or write.
    File { stamp: Stamp, hash: u64 },
    /// Gone: the next save writes it again. `was`: what the tab knew of it, for the news that it is somewhere else
    /// (`editor.move-file`), which may come after the one that it is gone.
    Deleted { was: Option<(Stamp, u64)> },
}

impl OnDisk {
    /// What `webcyclone_core::documents::disk::now` takes.
    pub fn known(self) -> Option<(Stamp, u64)> {
        match self {
            Self::File { stamp, hash } => Some((stamp, hash)),
            Self::Deleted { .. } => None,
        }
    }

    /// The file is gone.
    pub fn gone(self) -> Self {
        match self {
            Self::File { stamp, hash } => Self::Deleted {
                was: Some((stamp, hash)),
            },
            gone => gone,
        }
    }
}

/// The file changed on the disk while the text had changes, or cannot be read as a text any more: the bar of the tab
/// asks what to do.
#[derive(Clone, Debug)]
pub enum Conflict {
    Changed(ReadFile),
    NotText { reason: String },
}

/// Two texts by their places in the memory (see [`Tab::is_of_the_version`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Texts {
    changes: u64,
    field: (usize, usize),
    version: usize,
}

/// A tab of the editors.
pub struct Tab {
    /// Unique in the window while it runs: the keys of the elements of the tab.
    pub id: u64,
    /// How the documents name it: relative to the root of the project, or absolute outside of it.
    pub name: String,
    pub file: PathBuf,
    /// The language of the contract (`typescript`, `plaintext`…).
    pub language: String,
    pub edit: TextEdit,
    pub version: u32,
    /// The text of [`Self::version`], which the store of the documents has.
    pub snapshot: Arc<str>,
    /// What [`Self::is_of_the_version`] found last, and of which texts.
    pub(super) compared: Cell<Option<(Texts, bool)>>,
    /// The text of the file as the tab last read or wrote it.
    pub saved: Arc<str>,
    pub format: FileFormat,
    pub indentation: Indentation,
    pub on_disk: OnDisk,
    pub conflict: Option<Conflict>,
    /// Whether a write of the text runs.
    pub saving: bool,
    /// Why the last write failed, until one succeeds.
    pub unwritten: Option<String>,
    /// The hash of the bytes a write that runs writes: the watcher may see that write before the window hears it ended.
    pub writing: Option<u64>,
    /// How many lines the text of [`Self::version`] has, and the line of the caret, from zero: the numbers of the lines.
    pub lines: usize,
    pub caret_line: usize,
    /// How far the text is scrolled, as the last frame drew it (`sight`).
    pub scroll: Rc<Cell<[f32; 2]>>,
    /// The lines that differ from the base of version control (GIT-1).
    pub changes: Changes,
    /// A place of [`Self::snapshot`] whose line is known — the caret, as the tab last looked — so that the line of a
    /// place near it is counted from there, not from the start of a long text.
    pub(super) anchor: (usize, usize),
    /// A line of [`Self::snapshot`] whose start is known, for the guides of the indentation.
    pub near: guides::Near,
    /// What the parts of the editors keep for the tab.
    pub parts: parts::OfTab,
    /// Where the plugins heard the caret was last (PL-6).
    pub(super) told_selection: Option<(usize, usize)>,
}

impl Tab {
    /// A tab for a file that was read, as version `version`.
    pub fn new(
        id: u64,
        opened: Opened,
        language: String,
        indentation: Indentation,
        version: u32,
    ) -> Self {
        let Opened {
            name,
            file,
            read,
            indents: _,
            end_of_line,
        } = opened;
        let ReadFile {
            file: text_file,
            stamp,
            hash,
        } = read;
        let line_break = line_break_to_write(&text_file, end_of_line);
        let format = FileFormat {
            encoding: text_file.encoding,
            line_break,
            encoding_on_disk: text_file.encoding,
            encoding_of_the_write: text_file.encoding,
            line_break_on_disk: line_break,
            line_break_of_the_write: line_break,
            has_mixed_line_breaks: text_file.mixed_line_breaks,
            is_chosen: false,
        };
        let snapshot: Arc<str> = Arc::from(text_file.text.as_str());
        let mut edit = TextEdit::new(text_file.text);
        edit.set_return_inserts_newline(true);
        edit.set_caret(0);
        Self {
            id,
            name,
            file,
            language,
            edit,
            version,
            saved: snapshot.clone(),
            snapshot,
            format,
            indentation,
            on_disk: OnDisk::File { stamp, hash },
            conflict: None,
            saving: false,
            unwritten: None,
            writing: None,
            lines: 1,
            caret_line: 0,
            scroll: Rc::default(),
            changes: Changes::default(),
            anchor: (0, 0),
            near: guides::Near::default(),
            parts: parts::OfTab::default(),
            told_selection: None,
            compared: Cell::default(),
        }
        .measured()
    }

    /// Whether the text of the field is the one of [`Self::version`]: between a key and the next frame it is newer. The two
    /// are compared once: a long file has megabytes, and a frame asks this many times (webcyclone-d2x.2).
    pub fn is_of_the_version(&self) -> bool {
        let texts = self.texts();
        if let Some((of, is_the_same)) = self.compared.get()
            && of == texts
        {
            return is_the_same;
        }
        let is_the_same = text::is_the_same(&self.edit.text, &self.snapshot);
        self.compared.set(Some((texts, is_the_same)));
        is_the_same
    }

    /// The two texts as they are in the memory. The field counts its changes; the place and the length are for a text that is
    /// put into the field as a whole.
    fn texts(&self) -> Texts {
        Texts {
            changes: self.edit.content_revision(),
            field: (self.edit.text.as_ptr().addr(), self.edit.text.len()),
            version: self.snapshot.as_ptr().addr(),
        }
    }

    /// The text of the field is a new version.
    fn take_the_text(&mut self) {
        self.snapshot = Arc::from(self.edit.text.as_str());
        self.compared.set(Some((self.texts(), true)));
        self.is_it_the_saved_one();
    }

    /// A text that is the one of the disk is the same one in the memory too, so that nobody compares them again.
    pub(super) fn is_it_the_saved_one(&mut self) {
        let is_one = Arc::ptr_eq(&self.snapshot, &self.saved);
        if !is_one && text::is_the_same(&self.snapshot, &self.saved) {
            self.saved = self.snapshot.clone();
        }
    }

    fn measured(mut self) -> Self {
        self.measure();
        self
    }

    /// Counts the lines of the text and finds the line of the caret, from the start of the text.
    pub fn measure(&mut self) {
        self.lines = text::count_line_feeds(self.snapshot.as_bytes()) + 1;
        self.anchor = (0, 0);
        self.find_the_caret();
    }

    /// The line of the caret of the field, whose text is the snapshot, counted from the anchor; the caret is the anchor
    /// from now on.
    fn find_the_caret(&mut self) {
        let focus = self.edit.focus.min(self.snapshot.len());
        self.caret_line = text::line_near(&self.snapshot, focus, self.anchor);
        self.anchor = (focus, self.caret_line);
        self.near
            .text_changed(&self.snapshot, focus, self.caret_line);
    }

    /// Whether the text has changes that are not on the disk, or its file is gone.
    pub fn is_modified(&self) -> bool {
        self.is_deleted() || self.has_edits()
    }

    /// Whether the person changed something that is not on the disk; a file that is only gone from it has none.
    pub(crate) fn has_edits(&self) -> bool {
        let is_one = Arc::ptr_eq(&self.snapshot, &self.saved);
        self.format.is_changed() || !is_one && !text::is_the_same(&self.snapshot, &self.saved)
    }

    pub fn is_deleted(&self) -> bool {
        matches!(self.on_disk, OnDisk::Deleted { .. })
    }

    /// The name the tab shows: the name of the file.
    pub fn title(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }

    /// The record of the document as plugins see it.
    pub fn record(&self) -> Record {
        Record {
            path: self.name.clone(),
            language: self.language.clone(),
            version: self.version,
            indentation: self.indentation,
        }
    }

    /// What the person typed at the caret, from the change that made the version the tab has.
    pub fn typed(&self, change: &DocumentChange) -> Option<String> {
        let caret = self.snapshot.floor_char_boundary(self.edit.focus);
        language::typed(change.edits.as_deref(), &self.snapshot, caret, self.anchor)
    }

    /// The version the tab has, as the store keeps it.
    fn shared(&self) -> Arc<Snapshot> {
        Arc::new(Snapshot::new(self.snapshot.clone(), self.anchor))
    }

    /// Puts the version the tab has into the store of the documents.
    pub fn publish(&self, store: &DocumentStore) {
        store.put(OpenDocument {
            document: self.record(),
            text: self.shared(),
            is_modified: self.is_modified(),
        });
    }

    /// The text of the field became another one: a new version for the store, and the change for the plugins. `None`
    /// when the text is the one of the version the tab has.
    pub fn follow(&mut self, store: &DocumentStore) -> Option<DocumentEvent> {
        // The texts themselves, whatever was found before: what is missed here is lost for the documents and for the disk.
        if text::is_the_same(&self.edit.text, &self.snapshot) {
            self.compared.set(Some((self.texts(), true)));
            return None;
        }
        let change = text::change(&self.snapshot, &self.edit.text, self.anchor);
        let previous_version = self.version;
        self.version = store.next_version();
        self.take_the_text();
        let edit = change.as_ref().map(|change| {
            // The anchor moves with the text around it; one in the replaced text goes to its start.
            let (at, line) = self.anchor;
            let start = change.edit.range.start.line as usize;
            self.anchor = if at <= change.replaced.start {
                (at, line)
            } else if at >= change.replaced.end {
                let at = at - change.replaced.len() + change.inserted;
                (at, line.saturating_add_signed(change.lines))
            } else {
                (change.replaced.start, start)
            };
            self.lines = self.lines.saturating_add_signed(change.lines).max(1);
            change.edit.clone()
        });
        self.find_the_caret();
        if let Some(change) = &change {
            parts::edited(self, change);
        }
        if let Some(edit) = &edit {
            self.changes.edited(std::slice::from_ref(edit));
        }
        self.publish(store);
        Some(DocumentEvent::Changed(DocumentChange {
            path: self.name.clone(),
            previous_version,
            version: self.version,
            edits: edit.map(|edit| vec![edit]),
        }))
    }

    /// Edits of a plugin were made in the field (`documents.apply`): a new version, and the event tells the edits as the
    /// plugin gave them, one after another.
    pub fn commit(
        &mut self,
        store: &DocumentStore,
        in_sequence: Vec<webcyclone_core::api::text::TextEdit>,
    ) -> Option<DocumentEvent> {
        if *self.edit.text == *self.snapshot {
            return None;
        }
        let change = text::change(&self.snapshot, &self.edit.text, self.anchor);
        let previous_version = self.version;
        self.version = store.next_version();
        self.take_the_text();
        self.measure();
        if let Some(change) = &change {
            parts::edited(self, change);
        }
        self.changes.edited(&in_sequence);
        self.publish(store);
        Some(DocumentEvent::Changed(DocumentChange {
            path: self.name.clone(),
            previous_version,
            version: self.version,
            edits: Some(in_sequence),
        }))
    }

    /// Where the caret and the selection are now, if the plugins did not hear it yet; the store has it too.
    pub fn selection(&mut self, store: &DocumentStore) -> Option<ActiveEditor> {
        let (anchor, focus) = (self.edit.anchor, self.edit.focus);
        let place = (
            anchor.min(self.snapshot.len()),
            focus.min(self.snapshot.len()),
        );
        if self.told_selection == Some(place) {
            return None;
        }
        self.told_selection = Some(place);
        self.find_the_caret();
        self.make_active(store);
        store.active()
    }

    /// The tab comes to the front: the plugins hear where its caret is again, though it did not move, and
    /// `documents.active` names it.
    pub fn comes_to_the_front(&mut self) {
        self.edit.focused = true;
        self.told_selection = None;
    }

    /// The tab is the one the person works in: `documents.active` names it.
    pub fn make_active(&self, store: &DocumentStore) {
        let (anchor, focus) = (self.edit.anchor, self.edit.focus);
        let length = self.snapshot.len();
        let (anchor, focus) = (anchor.min(length), focus.min(length));
        store.set_active(
            &self.name,
            anchor.min(focus)..anchor.max(focus),
            focus < anchor,
            self.shared(),
        );
    }

    /// The file is at another place now: the same document under another name, in the language of that name, as another
    /// version. One that the tab took for gone is the file it had.
    pub fn moved_to(&mut self, name: String, file: PathBuf, language: String, version: u32) {
        self.name = name;
        self.file = file;
        self.language = language;
        self.version = version;
        if let OnDisk::Deleted {
            was: Some((stamp, hash)),
        } = self.on_disk
        {
            self.on_disk = OnDisk::File { stamp, hash };
        }
        // The plugins hear where the caret is in the document of the new name.
        self.told_selection = None;
    }

    /// The text that was written as the version `version`: the file is the text of the tab, if nothing changed since.
    pub fn written(&mut self, text: Arc<str>, stamp: Stamp, hash: u64) {
        self.saving = false;
        self.saved = text;
        self.is_it_the_saved_one();
        self.format.is_on_the_disk();
        self.on_disk = OnDisk::File { stamp, hash };
        self.conflict = None;
        self.unwritten = None;
    }

    /// The text of the disk replaces the text of the tab, as one step of undo that keeps the caret on the lines that
    /// stay.
    pub fn take_from_disk(&mut self, read: ReadFile) {
        let new = read.file.text.clone();
        replace_by_lines(&mut self.edit, &new);
        self.saved = Arc::from(new.as_str());
        self.is_it_the_saved_one();
        self.format.read_again(&read.file);
        self.on_disk = OnDisk::File {
            stamp: read.stamp,
            hash: read.hash,
        };
        self.conflict = None;
    }

    /// The bytes a save writes now; the error is a letter that the encoding of the file has no byte for.
    pub fn bytes(&self) -> Result<Vec<u8>, NoSuchLetter> {
        webcyclone_core::documents::text_file::encode(
            &self.snapshot,
            self.format.encoding,
            self.format.line_break,
        )
    }

    /// What is known about the encoding of the file, for who reads it again.
    pub fn wanted(&self, paths: &ProjectPaths) -> Wanted {
        match self.format.encoding_on_disk {
            encoding @ Encoding::OneByte(_) => Wanted::of(encoding),
            _ => paths.encoding_of(&self.name),
        }
    }

    /// What the status bar says of the document (UI-7): the caret from 1, its column in UTF-16 units as the contract
    /// counts, the characters of the selection, how the file is written.
    pub fn status(&self) -> DocumentStatus {
        let text = &*self.snapshot;
        let (anchor, focus) = (
            text.floor_char_boundary(self.edit.anchor),
            text.floor_char_boundary(self.edit.focus),
        );
        let line_start = text[..focus].rfind('\n').map_or(0, |at| at + 1);
        let column = text[line_start..focus].encode_utf16().count();
        let selected = text[anchor.min(focus)..anchor.max(focus)].chars().count();
        DocumentStatus {
            line: self.caret_line as u32 + 1,
            column: column as u32 + 1,
            selected,
            carets: self.edit.carets().len(),
            encoding: self.format.encoding.name().into(),
            line_breaks: self.format.line_break.name().into(),
            indentation: self.indentation,
            is_locked: false,
            indents_from: self.parts.status.from,
        }
    }

    /// Whether an input method composes a character in the text now.
    pub fn is_composing(&self) -> bool {
        self.edit.is_composing()
    }
}

/// The line break a save writes: the file's own, else what `.editorconfig` asks for, else `\n`.
fn line_break_to_write(file: &TextFile, wanted: Option<LineBreak>) -> LineBreak {
    file.line_break_to_write(wanted)
}

/// Replaces the text of a field by `new` as one step of undo: only the lines that changed, so a caret on the others
/// stays where it was.
pub fn replace_by_lines(edit: &mut TextEdit, new: &str) {
    let edits = text::line_edits(&edit.text, new);
    apply(edit, &edits);
}

/// Makes byte edits of the text of a field — ranges of the text before, which do not overlap — as one step of undo. At
/// one place insertions keep their order and come before a replacement, as the plugins are told (`positions::apply`). The
/// caret and the selection move with the text around them.
pub fn apply(edit: &mut TextEdit, edits: &[(std::ops::Range<usize>, String)]) {
    if edits.is_empty() {
        return;
    }
    // The field would replace all of what a fold hides by an edit in it.
    code_view::folding::reveal_edits(edit, edits);
    let (anchor, focus) = (edit.anchor, edit.focus);
    let mut ascending = edits.to_vec();
    ascending.sort_by_key(|(range, _)| (range.start, range.end));
    edit.undo_group(|edit| {
        for (range, new) in ascending.iter().rev() {
            edit.set_selection(range.start, range.end);
            edit.insert(new);
        }
    });
    edit.break_history_group();
    let moved = |offset: usize| moved(offset, &ascending);
    edit.set_selection(moved(anchor), moved(focus));
}

/// Where a byte offset of the text before the edits is after them: one inside a replaced range goes to the end of
/// what replaced it. The edits are in the order of their ranges.
pub fn moved(offset: usize, edits: &[(std::ops::Range<usize>, String)]) -> usize {
    let mut shift: isize = 0;
    for (range, new) in edits {
        if range.end <= offset {
            shift += new.len() as isize - range.len() as isize;
        } else if range.start < offset {
            return (range.start as isize + shift) as usize + new.len();
        }
    }
    (offset as isize + shift).max(0) as usize
}

#[cfg(test)]
mod tests {
    use webcyclone_core::documents::editorconfig::DEFAULT_INDENTATION;

    use super::*;

    /// NFR-1: for a key the text before the caret is not read from its start: the version the store keeps and what was
    /// typed are counted from the line the tab knows. One that is wrong there is wrong everywhere by as much.
    #[test]
    fn sa_nfr1_a_key_is_counted_from_the_line_of_the_caret() {
        let text = "one\ntwo\n".to_owned();
        let end = text.len();
        let read = ReadFile {
            stamp: Stamp {
                id: None,
                size: end as u64,
                modified: None,
            },
            hash: 0,
            file: TextFile {
                text,
                encoding: Encoding::Utf8,
                line_break: Some(LineBreak::Lf),
                mixed_line_breaks: false,
            },
        };
        let opened = Opened {
            name: "a.ts".into(),
            file: "/a.ts".into(),
            read,
            indents: Default::default(),
            end_of_line: None,
        };
        let store = DocumentStore::new();
        let mut tab = Tab::new(
            1,
            opened,
            "typescript".into(),
            DEFAULT_INDENTATION,
            store.next_version(),
        );
        tab.publish(&store);
        tab.anchor = (end, 1000);
        tab.edit.set_selection(end, end);
        let caret = tab.selection(&store).unwrap().selection.end;
        assert_eq!((caret.line, caret.character), (1000, 0));

        tab.edit.insert("x");
        let Some(DocumentEvent::Changed(change)) = tab.follow(&store) else {
            panic!("the text changed");
        };
        assert_eq!(change.edits.as_ref().unwrap()[0].range.start.line, 1000);
        assert_eq!(tab.typed(&change).as_deref(), Some("x"));
    }
}
