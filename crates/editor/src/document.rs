//! A document: a file and its text, apart from the views that show it (`docs/decisions/0024`). A view
//! knows its document; the document knows no view.
//!
//! The text and its history of undo are those of an [`EditorState`] of gpui-kit, which a view draws. The
//! document keeps the version, the snapshot that plugins read, what the file on the disk is like and
//! whether the text is the one on the disk.

use std::{
    cmp::Reverse,
    ops::Range as Offsets,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{
    AppContext as _, Context, Entity, EntityId, EntityInputHandler as _, EventEmitter,
    SharedString, Subscription, Task, Window,
    component::input::{
        EditorState, InputEditsEvent, InputEvent, InputHighlighterFactory, Rope, TabSize,
    },
};
use webcyclone_core::{
    api::{
        documents::{
            ActiveEditor, Document as DocumentRecord, DocumentChange, DocumentEvent, Indentation,
        },
        text::{Position, Range, TextEdit},
    },
    documents::{
        FileId, Now, OpenDocument, ReadFile, Stamp, Unreadable, disk,
        editorconfig::Indent,
        text_file::{self, Encoding, LineBreak},
    },
    writes::{Failure, Patience, Stop},
};

use crate::{
    grammars,
    lines::Comments,
    plugin_languages::{DocumentLanguage, highlighter_factory},
    rope::{self, RopeText},
    services::Services,
};

/// What the background read of a file to open found.
pub(crate) struct Opened {
    pub name: String,
    pub file: PathBuf,
    pub read: ReadFile,
    pub indent: Indent,
    /// What `.editorconfig` says about the line breaks.
    pub end_of_line: Option<LineBreak>,
}

/// The editor did not take edits from code: an input method composes text, or the ranges are not of its
/// text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NotTaken;

/// What a document tells the window about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocumentUpdate {
    /// The text changed; `by_undo` when the user took something back.
    Changed { by_undo: bool },
}

/// How the text is written to the disk (UI-7 shows it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFormat {
    pub encoding: Encoding,
    /// The one every line break becomes when the file is written.
    pub line_break: LineBreak,
    /// Whether the file had other line breaks too when it was read.
    pub mixed_line_breaks: bool,
}

/// The file as the document last saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnDisk {
    File {
        stamp: Stamp,
        hash: u64,
    },
    /// It was deleted: the document stays, with changes that are not saved. `was`: the file it had, by which
    /// the document knows it again under another name when the watcher tells the new name in a later go
    /// than the old one (ED-5).
    Deleted {
        was: Option<(Stamp, u64)>,
    },
}

impl OnDisk {
    /// For [`disk::now`].
    pub(crate) fn known(self) -> Option<(Stamp, u64)> {
        match self {
            Self::File { stamp, hash } => Some((stamp, hash)),
            Self::Deleted { .. } => None,
        }
    }

    /// Which file it is or was, if the system says: a file created with it is this one under a new name.
    pub(crate) fn file_id(self) -> Option<FileId> {
        match self {
            Self::File { stamp, .. }
            | Self::Deleted {
                was: Some((stamp, _)),
            } => stamp.id,
            Self::Deleted { was: None } => None,
        }
    }
}

/// What the disk has that the document did not know, while the user decides about it.
#[derive(Clone, Debug)]
pub(crate) enum Conflict {
    /// Another text: Take from the Disk reads it.
    Changed(ReadFile),
    /// What cannot be read as a text any more.
    NotText(Unreadable),
}

/// Why a document was not written (ED-5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NotSaved {
    /// The disk has what the document did not know: the document has a conflict now, or knows that the
    /// file is gone. Nothing is written over it.
    Unseen,
    /// The disk refused it: why. The user is told.
    Refused(String),
}

/// How a save ends.
pub(crate) type Saving = Task<Result<(), NotSaved>>;

/// The last write of a document failed, and its text is only in the editor (docs/decisions/0047).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unwritten {
    /// What the system said, as the documents tell it.
    pub reason: String,
    pub failure: Failure,
}

/// The first pause before a document that the disk refused is written again by itself; every failure
/// doubles it, up to [`RETRY_LONGEST`]. A refusal may go as it came (a disk with room again, a program
/// that lets the process write again), and the bar of the document goes when it does; a write that fails
/// costs one call of the system, and a program that protects the machine may count them.
pub const RETRY_FIRST: Duration = Duration::from_secs(10);
pub const RETRY_LONGEST: Duration = Duration::from_secs(60);

/// What the background write did: the stamp and the hash of the file and the text it has; or what the
/// disk had instead of the file the document knew; or why the disk refused.
type Written = Result<Result<(Stamp, u64, Rope), Box<Now>>, Box<disk::Unwritten>>;

pub struct Document {
    /// Its entity: what the services know it by.
    id: EntityId,
    services: Rc<Services>,
    name: String,
    file: PathBuf,
    /// Of the contract, from the registry: a built-in language or one of a plugin (PL-11).
    language: DocumentLanguage,
    editor: Entity<EditorState>,
    version: u32,
    /// The text of `version`: what plugins read.
    text: Rope,
    carriage_returns: usize,
    format: FileFormat,
    indent: Indent,
    on_disk: OnDisk,
    /// The text that is on the disk, as the editor has it.
    saved: Rope,
    saved_version: u32,
    is_modified: bool,
    /// What the disk has now that the document did not know, while the user has to decide about it.
    conflict: Option<Conflict>,
    /// Edits made from code whose events of the editor are told already.
    told: usize,
    /// The user pressed undo: the next change takes something back.
    undo_pressed: bool,
    /// The plugins hear where the user is once the effects of this moment are over (PL-6).
    selection_to_tell: bool,
    is_saving: bool,
    save_again: bool,
    /// How long the next save waits for a write the system refused (docs/decisions/0114): once, when somebody waits
    /// to decide — the question before closing or quitting — or after a write whose tries ended.
    save_again_patience: Patience,
    /// Stops the write that runs, when the document is saved again: the older text never lands over the newer one.
    saving_stop: Option<Stop>,
    /// Who waits for the next save.
    waiting: Vec<async_channel::Sender<Result<(), NotSaved>>>,
    /// Why the last write failed, until a write works or there is nothing to write.
    unwritten: Option<Unwritten>,
    /// The next write by itself after a failure, and the pause before the one after it.
    retry: Option<Task<()>>,
    retry_pause: Duration,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<DocumentUpdate> for Document {}

impl Document {
    pub(crate) fn new(
        services: Rc<Services>,
        opened: Opened,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opened {
            name,
            file,
            read,
            indent,
            end_of_line,
        } = opened;
        let format = FileFormat {
            encoding: read.file.encoding,
            line_break: read.file.line_break_to_write(end_of_line),
            mixed_line_breaks: read.file.mixed_line_breaks,
        };
        let language = DocumentLanguage::of(&name, services.calls.registry());
        grammars::register();
        language.configure(cx);
        let text: SharedString = read.file.text.into();
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.editor.clone())
                .line_number(true)
                .folding(true)
                // Wrapping lays out every line of the file before the first frame
                // (docs/plans/stage-0/report-bench.md).
                .soft_wrap(false)
                .tab_size(tab_size(indent))
                .default_value(text)
        });
        if language.is_of_plugin() {
            let factory = highlighter_factory(services.grammars.clone(), &language);
            editor.update(cx, |editor, cx| editor.set_highlighter_factory(factory, cx));
        }
        // The editor of a closed document may outlive it: the session of the grammar of a plugin — an instance
        // in the host of plugins — goes with the document (docs/decisions/0080).
        cx.on_release(|document: &mut Self, cx| {
            if document.language.is_of_plugin() {
                let none: InputHighlighterFactory = Rc::new(|_| None);
                document
                    .editor
                    .update(cx, |editor, cx| editor.set_highlighter_factory(none, cx));
            }
        })
        .detach();
        let rope = editor.read(cx).text().clone();
        let carriage_returns = rope::carriage_returns(&rope, 0..rope.len());
        let subscriptions = [
            cx.subscribe(&editor, Self::on_edits),
            cx.subscribe_in(&editor, window, Self::on_input),
            cx.observe(&editor, Self::on_editor),
        ];
        let version = services.store.next_version();
        let this = Self {
            id: cx.entity_id(),
            language,
            services,
            name,
            file,
            editor,
            version,
            saved: rope.clone(),
            text: rope,
            carriage_returns,
            format,
            indent,
            on_disk: OnDisk::File {
                stamp: read.stamp,
                hash: read.hash,
            },
            saved_version: version,
            is_modified: false,
            conflict: None,
            told: 0,
            undo_pressed: false,
            selection_to_tell: false,
            is_saving: false,
            save_again: false,
            save_again_patience: Patience::Again,
            saving_stop: None,
            waiting: Vec::new(),
            unwritten: None,
            retry: None,
            retry_pause: RETRY_FIRST,
            _subscriptions: subscriptions,
        };
        this.publish();
        this
    }

    /// How the documents name the file: relative to the root of the project, or absolute outside of it.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn file(&self) -> &PathBuf {
        &self.file
    }

    /// The language of the contract (`documents.wit`), the value of the key `editor-language`: a built-in one
    /// or one that a plugin contributes (PL-11).
    pub fn language(&self) -> &str {
        &self.language.id
    }

    /// The same, to keep.
    pub(crate) fn language_id(&self) -> SharedString {
        self.language.id.clone()
    }

    /// How comments are written in its language: Comment with Line Comment and Block Comment (ED-2, PL-11).
    pub(crate) fn comments(&self) -> Comments<'_> {
        self.language.comments()
    }

    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// The calls of plugins: the menu of the editor asks the registry with them.
    pub(crate) fn calls(&self) -> &webcyclone_core::Calls {
        &self.services.calls
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn format(&self) -> FileFormat {
        self.format
    }

    pub fn indentation(&self) -> Indentation {
        self.indent.indentation
    }

    /// Whether the text is not the one on the disk, or the file is gone.
    pub fn is_modified(&self) -> bool {
        self.is_modified
    }

    /// Whether the disk has what the document did not know and the user has to decide about: the file
    /// changed while the text had changes of the user, or it cannot be read as a text any more.
    pub fn has_conflict(&self) -> bool {
        self.conflict.is_some()
    }

    /// Why the file cannot be read as a text any more, when that is the conflict.
    pub fn not_text(&self) -> Option<&str> {
        match &self.conflict {
            Some(Conflict::NotText(unreadable)) => Some(&unreadable.error.message),
            Some(Conflict::Changed(_)) | None => None,
        }
    }

    /// The text of the disk the conflict is about, if there is one.
    pub(crate) fn conflict_read(&self) -> Option<ReadFile> {
        match &self.conflict {
            Some(Conflict::Changed(read)) => Some(read.clone()),
            Some(Conflict::NotText(_)) | None => None,
        }
    }

    pub fn is_deleted(&self) -> bool {
        matches!(self.on_disk, OnDisk::Deleted { .. })
    }

    /// Why the text is not on the disk: the last write failed (docs/decisions/0047). Until a write works,
    /// or the text is the one on the disk again.
    pub fn unwritten(&self) -> Option<&Unwritten> {
        self.unwritten.as_ref()
    }

    pub(crate) fn text(&self) -> &Rope {
        &self.text
    }

    /// Whether the text has carriage returns: positions of the contract count them as line breaks.
    pub(crate) fn has_carriage_returns(&self) -> bool {
        self.carriage_returns > 0
    }

    /// The position of the contract of a byte of the text (`text.wit`): for the requests of the editor.
    pub(crate) fn position(&self, offset: usize) -> Position {
        rope::position(&self.text, offset, self.carriage_returns > 0)
    }

    /// The byte of the text at a position of the contract.
    pub(crate) fn offset(&self, position: Position) -> usize {
        rope::offset(&self.text, position, self.carriage_returns > 0)
    }

    pub(crate) fn services(&self) -> &Rc<Services> {
        &self.services
    }

    pub(crate) fn on_disk(&self) -> OnDisk {
        self.on_disk
    }

    pub(crate) fn is_saving(&self) -> bool {
        self.is_saving
    }

    /// The record of the contract.
    pub(crate) fn record(&self) -> DocumentRecord {
        DocumentRecord {
            path: self.name.clone(),
            language: self.language.id.to_string(),
            version: self.version,
            indentation: self.indent.indentation,
        }
    }

    /// Whether an input method composes text in the editor: then it is not edited from code.
    pub(crate) fn is_composing(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.marked_text_range(window, cx).is_some()
        })
    }

    pub(crate) fn press_undo(&mut self) {
        self.undo_pressed = true;
    }

    /// The user is here now: plugins learn it from `documents.active`, and the ones that listen to the
    /// selection hear it (PL-6).
    pub(crate) fn activate(&mut self, cx: &mut Context<Self>) {
        self.services.set_active(cx.weak_entity());
        self.publish_selection(cx);
        self.tell_selection_later(cx);
    }

    /// Puts the snapshot where plugins read it.
    fn publish(&self) {
        let has_carriage_return = self.carriage_returns > 0;
        let text = RopeText::new(self.text.clone(), has_carriage_return);
        self.services.store.put(OpenDocument {
            document: self.record(),
            text: Arc::new(text),
            is_modified: self.is_modified,
        });
    }

    fn publish_selection(&self, cx: &Context<Self>) {
        if !self.services.is_active(cx.entity_id()) {
            return;
        }
        self.services.navigation.look_later();
        let editor = self.editor.read(cx);
        let Some((selection, reversed)) = editor.selected_ranges().into_iter().next() else {
            return;
        };
        // Ahead of the snapshot for a moment while the editor tells its edits.
        let text = editor.text().clone();
        let text = Arc::new(RopeText::new(text, self.carriage_returns > 0));
        let store = &self.services.store;
        store.set_active(&self.name, selection, reversed, text);
    }

    fn on_editor(&mut self, _: Entity<EditorState>, cx: &mut Context<Self>) {
        self.publish_selection(cx);
        self.tell_selection_later(cx);
    }

    /// The listeners with `selections` hear where the user is (PL-6) after the edits of this moment are
    /// told: the effects of an update come in order, and the edits of a key come with the same update as its
    /// move. Once for all the notifications of the moment; nothing when the caret did not move (`Services`).
    fn tell_selection_later(&mut self, cx: &mut Context<Self>) {
        if self.selection_to_tell || !self.services.is_active(cx.entity_id()) {
            return;
        }
        self.selection_to_tell = true;
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.tell_selection(cx));
        });
    }

    fn tell_selection(&mut self, cx: &mut Context<Self>) {
        self.selection_to_tell = false;
        if !self.services.is_active(cx.entity_id()) {
            return;
        }
        let editor = self.editor.read(cx);
        // A text the document has not taken yet: its edits come, and with them this again.
        if editor.text().len() != self.text.len() {
            return;
        }
        let Some((selection, reversed)) = editor.selected_ranges().into_iter().next() else {
            return;
        };
        let (start, end) = (self.position(selection.start), self.position(selection.end));
        let active = ActiveEditor {
            path: self.name.clone(),
            version: self.version,
            selection: Range::new(start, end),
            caret: if reversed { start } else { end },
        };
        self.services.tell_selection(&self.language.id, active);
    }

    fn on_input(
        &mut self,
        _: &Entity<EditorState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI tells it only in an active window: the tabs tell it too (`activate`).
        if matches!(event, InputEvent::Focus) {
            self.activate(cx);
        }
    }

    /// Typing, pasting, undo: the edits of the editor become a change of the contract, with positions in
    /// UTF-16 counted on the rope.
    fn on_edits(
        &mut self,
        _: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if self.told > 0 {
            self.told -= 1;
            return;
        }
        let Some((_, last)) = event.edits().last() else {
            return;
        };
        let last = last.clone();
        let mut before = self.text.clone();
        let mut carriage_returns = self.carriage_returns;
        let mut edits = Vec::new();
        for (edit, after) in event.edits() {
            if edit.old_end_byte > before.len() {
                // Not the text this one knew: the whole of it is told anew.
                let whole = rope::range(&self.text, 0..self.text.len(), self.carriage_returns > 0);
                edits = vec![TextEdit::new(whole, last.to_string())];
                carriage_returns = rope::carriage_returns(&last, 0..last.len());
                break;
            }
            let (old, new) = rope::changed_part(&before, after, edit);
            if !old.is_empty() || !new.is_empty() {
                let range = rope::range(&before, old.clone(), carriage_returns > 0);
                let new_text = after.slice(new.clone()).to_string();
                carriage_returns -= rope::carriage_returns(&before, old);
                carriage_returns += rope::carriage_returns(after, new);
                edits.push(TextEdit::new(range, new_text));
            }
            before = after.clone();
        }
        self.carriage_returns = carriage_returns;
        let by_undo = std::mem::take(&mut self.undo_pressed);
        // Whoever types is here.
        if !self.services.is_active(cx.entity_id()) {
            self.services.set_active(cx.weak_entity());
        }
        if edits.is_empty() {
            self.text = last;
            return;
        }
        let change = self.commit(last, edits, cx);
        self.services
            .tell(&self.language.id, DocumentEvent::Changed(change));
        cx.emit(DocumentUpdate::Changed { by_undo });
    }

    /// A new version of the text, in the snapshot before anybody hears of it.
    fn commit(
        &mut self,
        text: Rope,
        edits: Vec<TextEdit>,
        cx: &mut Context<Self>,
    ) -> DocumentChange {
        let previous_version = self.version;
        self.version = self.services.store.next_version();
        self.text = text;
        self.update_modified();
        self.publish();
        cx.notify();
        DocumentChange {
            path: self.name.clone(),
            previous_version,
            version: self.version,
            edits: Some(edits),
        }
    }

    fn update_modified(&mut self) {
        let is_saved = self.version == self.saved_version
            || (self.text.len() == self.saved.len() && self.text == self.saved);
        if is_saved {
            self.saved_version = self.version;
        }
        let is_modified = self.is_deleted() || !is_saved;
        if is_modified != self.is_modified {
            self.is_modified = is_modified;
            self.publish();
        }
        if !is_modified {
            self.forget_failure();
        }
    }

    /// Nothing is left that a failed write did not write.
    fn forget_failure(&mut self) {
        if self.unwritten.is_some() {
            self.services.written(self.id);
        }
        self.unwritten = None;
        self.retry = None;
        self.retry_pause = RETRY_FIRST;
    }

    /// Edits made by code: one step of undo; the cursors and the view stay on their text. `in_sequence`
    /// tells them as the event `changed` does; without it they are counted here. The change is returned
    /// for the caller to tell, `None` when the text is the same; the error is that the editor did not take
    /// the edits.
    pub(crate) fn edit(
        &mut self,
        edits: Vec<(Offsets<usize>, String)>,
        in_sequence: Option<Vec<TextEdit>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Option<DocumentChange>, NotTaken> {
        if edits.is_empty() {
            return Ok(None);
        }
        let in_sequence = in_sequence.unwrap_or_else(|| self.in_sequence(&edits));
        let editor = self.editor.clone();
        let applied = editor.update(cx, |editor, cx| editor.apply_edits(edits, window, cx));
        if !applied {
            return Err(NotTaken);
        }
        let text = self.editor.read(cx).text().clone();
        if text.len() == self.text.len() && text == self.text {
            // Its event, if any, has nothing to tell.
            return Ok(None);
        }
        self.told += 1;
        self.carriage_returns = rope::carriage_returns(&text, 0..text.len());
        Ok(Some(self.commit(text, in_sequence, cx)))
    }

    /// Edits whose ranges do not start at the same place, one after another: from the end, so that an
    /// edit does not move the ones before it.
    fn in_sequence(&self, edits: &[(Offsets<usize>, String)]) -> Vec<TextEdit> {
        let mut sorted: Vec<_> = edits.iter().collect();
        sorted.sort_by_key(|(offsets, _)| Reverse(offsets.start));
        let has_carriage_return = self.carriage_returns > 0;
        let edits = sorted.into_iter().map(|(offsets, new_text)| {
            let range = rope::range(&self.text, offsets.clone(), has_carriage_return);
            TextEdit::new(range, new_text.clone())
        });
        edits.collect()
    }

    /// The text of the disk replaces the text, by the edits that make one of the other; one step of undo.
    /// `None` if the editor did not take them.
    pub(crate) fn reload(
        &mut self,
        read: ReadFile,
        edits: Vec<(Offsets<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Option<DocumentChange>, NotTaken> {
        let change = self.edit(edits, None, window, cx)?;
        self.format.encoding = read.file.encoding;
        if let (Some(line_break), false) = (read.file.line_break, read.file.mixed_line_breaks) {
            self.format.line_break = line_break;
        }
        self.format.mixed_line_breaks = read.file.mixed_line_breaks;
        self.on_disk = OnDisk::File {
            stamp: read.stamp,
            hash: read.hash,
        };
        self.conflict = None;
        self.saved = self.text.clone();
        self.saved_version = self.version;
        self.update_modified();
        self.publish();
        cx.notify();
        Ok(change)
    }

    /// The disk has what the document did not know: another text while this one has changes of the user,
    /// or something that is not a text.
    pub(crate) fn set_conflict(&mut self, conflict: Conflict, cx: &mut Context<Self>) {
        self.conflict = Some(conflict);
        cx.notify();
    }

    /// The user keeps the text: saving writes it over what the disk has, the one the conflict is about.
    /// What the disk gets after that is a conflict again.
    pub(crate) fn keep_changes(&mut self, cx: &mut Context<Self>) {
        let known = match self.conflict.take() {
            Some(Conflict::Changed(read)) => Some((read.stamp, read.hash)),
            // Without the bytes only the stamp tells the file.
            Some(Conflict::NotText(unreadable)) => unreadable
                .stamp
                .map(|stamp| (stamp, unreadable.hash.unwrap_or_default())),
            None => None,
        };
        if let Some((stamp, hash)) = known {
            self.on_disk = OnDisk::File { stamp, hash };
        }
        cx.notify();
    }

    /// The file is gone from the disk.
    pub(crate) fn set_deleted(&mut self, cx: &mut Context<Self>) {
        let was = match self.on_disk {
            OnDisk::File { stamp, hash } => Some((stamp, hash)),
            OnDisk::Deleted { was } => was,
        };
        self.on_disk = OnDisk::Deleted { was };
        self.conflict = None;
        self.update_modified();
        self.publish();
        cx.notify();
    }

    /// The disk has the content the document knows, with another stamp: written again by somebody, or by
    /// us. Whatever the disk had meanwhile is gone: there is nothing to decide about.
    pub(crate) fn set_stamp(&mut self, stamp: Stamp, cx: &mut Context<Self>) {
        if let OnDisk::File { hash, .. } = self.on_disk {
            self.on_disk = OnDisk::File { stamp, hash };
        }
        self.conflict = None;
        cx.notify();
    }

    /// The file has another name now: the document is closed and opened again under it. Returns the
    /// language it had.
    pub(crate) fn rename(
        &mut self,
        name: String,
        file: PathBuf,
        cx: &mut Context<Self>,
    ) -> SharedString {
        let had = self.language.id.clone();
        self.services.store.remove(&self.name);
        self.services.navigation.renamed(&self.name, &name);
        self.name = name;
        self.file = file;
        let language = DocumentLanguage::of(&self.name, self.services.calls.registry());
        self.take_language(language, cx);
        // Deleted, it is found again under the new name: the file it had.
        if let OnDisk::Deleted {
            was: Some((stamp, hash)),
        } = self.on_disk
        {
            self.on_disk = OnDisk::File { stamp, hash };
            self.conflict = None;
        }
        self.version = self.services.store.next_version();
        if !self.is_modified {
            self.saved_version = self.version;
        }
        self.update_modified();
        self.publish();
        cx.notify();
        had
    }

    /// The registry has another language for the name of the file now: a plugin of a language came or went
    /// (PL-11). Like a rename without another name: the plugins hear that the document was closed in the
    /// language it had and opened in the new one, so it gets a new version. Returns the language it had if it is
    /// another one now; a language of the same id whose contribution changed takes its brackets and comments.
    pub(crate) fn follow_language(&mut self, cx: &mut Context<Self>) -> Option<SharedString> {
        let language = DocumentLanguage::of(&self.name, self.services.calls.registry());
        if language == self.language {
            return None;
        }
        let had = self.language.id.clone();
        let is_other = language.id != had;
        self.take_language(language, cx);
        if !is_other {
            cx.notify();
            return None;
        }
        self.version = self.services.store.next_version();
        if !self.is_modified {
            self.saved_version = self.version;
        }
        self.publish();
        cx.notify();
        Some(had)
    }

    /// Gives the editor the name, the grammar and the brackets of the language. A language of a plugin that
    /// changed in any way — another one, the same one registered again with another grammar — gets a new
    /// highlighter: the session of the grammar before ends with the one it had (docs/decisions/0080).
    fn take_language(&mut self, language: DocumentLanguage, cx: &mut Context<Self>) {
        language.configure(cx);
        if language.is_of_plugin() && language != self.language {
            let factory = highlighter_factory(self.services.grammars.clone(), &language);
            self.editor
                .update(cx, |editor, cx| editor.set_highlighter_factory(factory, cx));
        }
        if language.editor != self.language.editor {
            let name = language.editor.clone();
            self.editor
                .update(cx, |editor, cx| editor.set_highlighter(name, cx));
        }
        self.language = language;
    }

    /// `.editorconfig` says another thing now. Returns whether the indentation changed.
    pub(crate) fn set_indent(&mut self, indent: Indent, cx: &mut Context<Self>) -> bool {
        if indent == self.indent {
            return false;
        }
        let changed = indent.indentation != self.indent.indentation;
        self.indent = indent;
        self.editor
            .update(cx, |editor, cx| editor.set_tab_size(tab_size(indent), cx));
        self.publish();
        cx.notify();
        changed
    }

    /// Writes the text to the disk in the background. The task ends when it is written, or why it was not;
    /// a failure is shown to the user. Nothing is written when the text is the one on the disk.
    ///
    /// The file is looked at right before it is replaced (ED-5): when the disk has what the document did
    /// not know — another text, something that is not a text, no file where the document knows one — it is
    /// not written, and the document has a conflict, or is deleted, as when the watcher tells it. The user
    /// writes over it with Keep Mine, or with [`Self::save_over_once`] after a question.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) -> Saving {
        self.save_with(Patience::Again, cx)
    }

    /// Saves as [`Self::save`] does, and a refusal of the system is not tried again: for whoever decides right after
    /// it — the question before a tab, a project or the application closes (docs/decisions/0114).
    pub(crate) fn save_once(&mut self, cx: &mut Context<Self>) -> Saving {
        self.save_with(Patience::Once, cx)
    }

    /// A save while a write runs comes after it, with the newest text, and stops it: if the system refused the one that
    /// runs, it is not tried again, and the newer one is tried at once (docs/decisions/0114) — the person who saves
    /// sees a try now, and the older text never lands over the newer one.
    pub(crate) fn save_with(&mut self, patience: Patience, cx: &mut Context<Self>) -> Saving {
        let (answer, answers) = async_channel::bounded(1);
        self.waiting.push(answer);
        match self.is_saving {
            // After the one that writes now, which may have an older text.
            true => {
                if patience == Patience::Once {
                    self.save_again_patience = Patience::Once;
                }
                self.save_again = true;
                if let Some(stop) = &self.saving_stop {
                    stop.stop();
                }
            }
            false => self.start_saving(patience, cx),
        }
        cx.spawn(async move |_, _| {
            let gone = NotSaved::Refused("the document is closed".into());
            answers.recv().await.unwrap_or(Err(gone))
        })
    }

    /// Saves over what the disk has now, as the user said after a question: Keep Mine, then save, tried once (see
    /// [`Self::save_once`]).
    pub(crate) fn save_over_once(&mut self, cx: &mut Context<Self>) -> Saving {
        self.keep_changes(cx);
        self.save_once(cx)
    }

    fn start_saving(&mut self, patience: Patience, cx: &mut Context<Self>) {
        let waiting = std::mem::take(&mut self.waiting);
        if !self.is_modified {
            for answer in waiting {
                let _ = answer.try_send(Ok(()));
            }
            return;
        }
        self.is_saving = true;
        let stop = Stop::new();
        self.saving_stop = Some(stop.clone());
        let text = self.text.clone();
        let version = self.version;
        let format = self.format;
        let known = self.on_disk.known();
        let (file, name) = (self.file.clone(), self.name.clone());
        let writing = cx.background_spawn(async move {
            let bytes = text_file::encode(&text.to_string(), format.encoding, format.line_break);
            let hash = disk::hash(&bytes);
            // Asked before every try: a file another program changed while a try waited is a conflict, as at once.
            let still = {
                let name = name.clone();
                move |target: &Path| match disk::now(target, &name, known) {
                    Now::Same | Now::SameBytes(_) => Ok(()),
                    // A file the document knows is gone is written again.
                    Now::Missing if known.is_none() => Ok(()),
                    now => Err(Box::new(now)),
                }
            };
            let written = disk::write_again(&file, bytes, &name, patience, Some(&stop), still);
            let written = written.await?;
            Some(written.map(|written| written.map(|stamp| (stamp, hash, text))))
        });
        cx.spawn(async move |this, cx| {
            let written = writing.await;
            let mut waiting = waiting;
            let saved = this.update(cx, |this, cx| match written {
                Some(written) => Some(this.saved(written, version, cx)),
                // A newer save took its place: its waiters wait for that one.
                None => {
                    this.waiting.append(&mut waiting);
                    this.replaced(cx);
                    None
                }
            });
            let saved = match saved {
                Ok(Some(saved)) => saved,
                Ok(None) => return,
                Err(_) => Err(NotSaved::Refused("the document is closed".into())),
            };
            for answer in waiting {
                // Nobody may be waiting.
                let _ = answer.try_send(saved.clone());
            }
        })
        .detach();
    }

    /// The write that ran was stopped for a newer one: that one starts now.
    fn replaced(&mut self, cx: &mut Context<Self>) {
        self.is_saving = false;
        self.saving_stop = None;
        self.save_again = false;
        let patience = std::mem::replace(&mut self.save_again_patience, Patience::Again);
        self.start_saving(patience, cx);
        cx.notify();
    }

    fn saved(
        &mut self,
        written: Written,
        version: u32,
        cx: &mut Context<Self>,
    ) -> Result<(), NotSaved> {
        self.is_saving = false;
        self.saving_stop = None;
        let saved = match written {
            Ok(Ok((stamp, hash, text))) => {
                self.on_disk = OnDisk::File { stamp, hash };
                self.conflict = None;
                self.saved = text;
                self.saved_version = version;
                self.forget_failure();
                self.update_modified();
                self.publish();
                let mut record = self.record();
                record.version = version;
                self.services
                    .tell(&self.language.id, DocumentEvent::Saved(record));
                if let Some(saves) = &self.services.saves {
                    saves(&self.file);
                }
                Ok(())
            }
            Ok(Err(now)) => {
                self.learn(*now, cx);
                Err(NotSaved::Unseen)
            }
            Err(unwritten) => {
                let disk::Unwritten { error, failure } = *unwritten;
                let why = error.message.clone();
                self.unwritten = Some(Unwritten {
                    reason: why.clone(),
                    failure,
                });
                self.services.unwritten(cx.entity_id(), failure, error);
                self.retry_later(cx);
                Err(NotSaved::Refused(why))
            }
        };
        if std::mem::take(&mut self.save_again) {
            let patience = std::mem::replace(&mut self.save_again_patience, Patience::Again);
            self.start_saving(patience, cx);
        }
        cx.notify();
        saved
    }

    /// After a failed write, the documents that save themselves try again after a pause that grows, as long
    /// as the text is not written and nothing else has to be decided about first (docs/decisions/0047).
    fn retry_later(&mut self, cx: &mut Context<Self>) {
        let pause = self.retry_pause;
        self.retry_pause = (pause * 2).min(RETRY_LONGEST);
        self.retry = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            let _ = this.update(cx, |this, cx| {
                let writes_itself = this.unwritten.is_some()
                    && this.is_modified
                    && !this.is_deleted()
                    && this.conflict.is_none()
                    && this.services.autosaves(cx);
                // Once: the tries of a write the system refused ended already; the pace is this one
                // (docs/decisions/0047, 0114).
                if writes_itself {
                    this.save_once(cx).detach();
                }
            });
        }));
    }

    /// What a save found on the disk instead of the file the document knew.
    fn learn(&mut self, now: Now, cx: &mut Context<Self>) {
        match now {
            Now::Changed(read) => self.set_conflict(Conflict::Changed(read), cx),
            Now::NotText(unreadable) => self.set_conflict(Conflict::NotText(unreadable), cx),
            Now::Missing => self.set_deleted(cx),
            // Written over: never refused.
            Now::Same | Now::SameBytes(_) => {}
        }
    }
}

fn tab_size(indent: Indent) -> TabSize {
    let size = match indent.indentation.tabs {
        true => indent.tab_width,
        false => indent.indentation.size,
    };
    TabSize {
        tab_size: usize::try_from(size.max(1)).unwrap_or(4),
        hard_tabs: indent.indentation.tabs,
    }
}
