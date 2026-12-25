//! Editing in the code beside a list (N7, N36): what is typed there goes into the file, and no tab opens for it. An open
//! file gets it in its tab at once, as every edit of the person does (`editor::edits`); one that is not open is written to
//! the disk after a pause, when another file is shown and when the list goes away. A file that somebody changed on the
//! disk meanwhile is not written over: the person hears of it, and the file is shown as it is now.
//!
//! A file that is not the person's own, or has the read-only attribute, is only shown: nobody is asked about it here.

use std::sync::Arc;

use async_channel::Receiver;
use rune::Tx;
use webcyclone_core::api::{
    documents::{DocumentEdits, Documents as _},
    errors::ApiError,
    languages::Location,
    positions::Lines,
    text::TextEdit as Edit,
};

use super::{File, Mine, Preview, Shown};
use crate::{
    bell::{Bell, Inbox, answer_of},
    editor::{edits, find::query::Moved, kinds::protection, tab, text},
    find_in_files::rewrite::{Files, Read},
    project::Project,
    window::State,
};

/// So long after the last key a file that is not open is written, in seconds.
const PAUSE: f64 = 0.5;

/// What an editable preview knows about its file.
#[derive(Default)]
pub(super) struct Editing {
    /// Something was typed since the last frame.
    is_typed: bool,
    /// When what was typed goes to the disk, on the clock of the window.
    due: Option<f64>,
    /// The last write and what came of it; nothing is read before it ends.
    writing: Option<Inbox<Result<(), ApiError>>>,
    written: Option<Receiver<()>>,
    /// Lines that came into a file or went out of it, for the list, which has the places of before.
    shifts: Vec<Shift>,
}

/// The lines of a file after `line` are `added` lines further down now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    pub path: String,
    pub line: u32,
    pub added: i64,
}

impl Shift {
    /// Moves a place of the file.
    pub fn moves(&self, place: &mut Location) {
        if place.path != self.path || place.range.start.line <= self.line {
            return;
        }
        for end in [&mut place.range.start, &mut place.range.end] {
            let line = i64::from(end.line) + self.added;
            end.line = u32::try_from(line).unwrap_or_default();
        }
    }
}

/// What was typed: the bytes of the text before and what is there now.
struct Typed {
    path: String,
    before: Arc<str>,
    edit: (std::ops::Range<usize>, String),
}

impl File {
    /// The text of the field is the text of the file; the marks and the line of the place move with it.
    fn take_the_field(&mut self) -> Option<Typed> {
        let edit = text::difference(&self.text, &self.edit.text)?;
        let moved = Moved::between(&self.text, &self.edit.text);
        let marks = self.marks.iter().filter_map(|mark| moved.place(mark));
        self.marks = marks.collect();
        let before = std::mem::replace(&mut self.text, self.edit.text.as_str().into());
        self.lines = Lines::new(&self.text);
        if let Some(mark) = self.marks.first() {
            self.line = self.lines.position(&self.text, mark.start).line as usize;
        }
        Some(Typed {
            path: self.path.clone(),
            before,
            edit,
        })
    }
}

impl Preview {
    /// What is typed in the code changes the file.
    pub fn editable(mut self) -> Self {
        self.editing = Some(Editing::default());
        self
    }

    /// Whether the person can type in the file that is shown.
    pub fn is_editable(&self) -> bool {
        let is_open = matches!(&self.shown, Shown::File(file) if !file.is_locked);
        self.editing.is_some() && is_open
    }

    /// The lines that were typed or deleted since the last call.
    pub fn take_shifts(&mut self) -> Vec<Shift> {
        let editing = self.editing.as_mut();
        editing.map_or_else(Vec::new, |editing| std::mem::take(&mut editing.shifts))
    }

    /// The list moved its places: the one that is shown is the same.
    pub fn follow_the_list(&mut self, shift: &Shift) {
        if let Some(wanted) = &mut self.wanted {
            shift.moves(wanted);
        }
    }

    /// The place of the row that is selected moved with what the person types here: it is the same place, and the caret
    /// stays where they type.
    pub(super) fn follow_the_row(&mut self, place: &Location) {
        let is_there = matches!(&self.shown, Shown::File(file) if file.path == place.path);
        if is_there && self.is_focused() {
            self.wanted = Some(place.clone());
        }
    }

    /// The end of the last write, for who reads the files.
    pub fn written(&self) -> Option<Receiver<()>> {
        self.editing.as_ref()?.written.clone()
    }

    /// What was typed goes to the disk now: another file is shown, or the list goes away.
    pub fn flush(&mut self, project: &Project, bell: &Bell) {
        let (Some(editing), Shown::File(file)) = (&mut self.editing, &mut self.shown) else {
            return;
        };
        let is_waiting = std::mem::take(&mut editing.is_typed) | editing.due.take().is_some();
        let Some(before) = file.on_disk.clone().filter(|_| is_waiting) else {
            return;
        };
        let Some((range, new)) = text::difference(&before, &file.text) else {
            return;
        };
        file.on_disk = Some(file.text.clone());
        let edit = Edit::new(Lines::new(&before).range(&before, range), new);
        let files = Files::of(project);
        let (path, last) = (file.path.clone(), editing.written.take());
        // Closed when the write ends.
        let (ends, written) = async_channel::bounded::<()>(1);
        editing.written = Some(written);
        let messages = project.messages.clone();
        let (bookmarks, text) = (project.bookmarks.bookmarks.clone(), file.text.clone());
        editing.writing = Some(answer_of(project, bell, async move {
            if let Some(last) = last {
                // It is never sent to: this is the end of the write before.
                let _ = last.recv().await;
            }
            let written = write(&files, path.clone(), &before, edit.clone()).await;
            match &written {
                // No document tells the bookmarks of it.
                Ok(()) => bookmarks.lock().written(&path, &edit, &text),
                // The list may be gone: the person hears of it anyway.
                Err(error) => messages.command_failed(error.clone()),
            }
            drop(ends);
            written
        }));
    }

    /// The text of the tab the file has: what was typed there, and Undo there, is seen here.
    fn follow_the_tab(&mut self, snapshot: &Arc<str>) -> bool {
        let Shown::File(file) = &mut self.shown else {
            return false;
        };
        let is_seen = file.of_tab.as_ref();
        if is_seen.is_some_and(|seen| Arc::ptr_eq(seen, snapshot)) {
            return false;
        }
        file.of_tab = Some(snapshot.clone());
        let Some(edit) = text::difference(&file.text, snapshot) else {
            return false;
        };
        tab::apply(&mut file.edit, &[edit]);
        let typed = file.take_the_field();
        self.moved(typed.as_ref());
        true
    }

    /// Tells the list how the lines moved.
    fn moved(&mut self, typed: Option<&Typed>) {
        let (Some(typed), Some(editing)) = (typed, &mut self.editing) else {
            return;
        };
        let (range, new) = &typed.edit;
        let old = typed.before.get(range.clone()).unwrap_or_default();
        let count = |text: &str| text.matches('\n').count() as i64;
        let added = count(new) - count(old);
        if added != 0 {
            let end = Lines::new(&typed.before).position(&typed.before, range.end);
            editing.shifts.push(Shift {
                path: typed.path.clone(),
                line: end.line,
                added,
            });
        }
    }
}

async fn write(files: &Files, path: String, before: &str, edit: Edit) -> Result<(), ApiError> {
    let Read { text, version } = files.read(&path).await?;
    if text != *before {
        return Err(not_written(&path));
    }
    let edits = DocumentEdits {
        path,
        version,
        edits: vec![edit],
    };
    files.documents.apply(vec![edits]).await
}

fn not_written(path: &str) -> ApiError {
    ApiError {
        code: "editor.preview-not-written".into(),
        place: format!("the file {path}, edited beside a list"),
        message: "it was changed by something else meanwhile, and what was typed is not in it"
            .into(),
        expected: "the file as it was when it was shown".into(),
        fix: "type it again: the file is shown as it is now".into(),
        source: None,
    }
}

/// The person typed in the field of the preview.
pub(super) fn typed(s: &mut State, mine: Mine) {
    let Some(preview) = mine(s) else {
        return;
    };
    let Shown::File(file) = &mut preview.shown else {
        return;
    };
    let Some(typed) = file.take_the_field() else {
        return;
    };
    preview.moved(Some(&typed));
    let tab = s.editor.named(&typed.path);
    let Some((id, is_the_same)) = tab.map(|tab| (tab.id, *tab.edit.text == *typed.before)) else {
        if let Some(editing) = mine(s).and_then(|preview| preview.editing.as_mut()) {
            editing.is_typed = true;
        }
        return;
    };
    let is_made = is_the_same && edits::make(&mut s.editor, id, &[typed.edit], None);
    if !is_made
        && let Some(preview) = mine(s)
        && let Shown::File(file) = &mut preview.shown
    {
        // The next frame shows the text of the tab again.
        file.of_tab = None;
    }
}

/// What an editable preview has to do in each frame, after [`super::poll`]: the text of the tab of its file, the write to
/// the disk. Whether it changed.
pub fn follow(s: &mut State, mine: Mine, now: f64, tx: &mut Tx) -> bool {
    let Some(Shown::File(file)) = mine(s).map(|preview| &preview.shown) else {
        return false;
    };
    let path = file.path.clone();
    if path.is_empty() {
        // It is read again ([`Preview::forget`]).
        return false;
    }
    let of_tab = s.editor.named(&path).map(|tab| tab.snapshot.clone());
    let is_foreign = protection::is_protected(&s.editor, &path);
    let Some(project) = s.project.clone() else {
        return false;
    };
    let Some(preview) = mine(s) else {
        return false;
    };
    let mut changed = false;
    if let Shown::File(file) = &mut preview.shown {
        let is_locked = file.is_read_only || is_foreign;
        changed |= is_locked != file.is_locked;
        file.is_locked = is_locked;
    }
    let answer = preview.editing.as_ref().and_then(|it| it.writing.as_ref());
    let answers = answer.map_or_else(Vec::new, Inbox::drain);
    if answers.iter().any(Result::is_err) {
        let bell = s.bell.clone();
        if let Some(preview) = mine(s) {
            preview.read_again(&project, &bell);
        }
        return true;
    }
    if let Some(snapshot) = of_tab {
        // The file was opened before what was typed here went to the disk: it goes through the tab then.
        if preview.is_waiting() {
            hand_to_the_tab(s, mine, &path);
            return true;
        }
        if let Shown::File(file) = &mut preview.shown {
            file.on_disk = None;
        }
        return preview.follow_the_tab(&snapshot) || changed;
    }
    let bell = s.bell.clone();
    let Some(preview) = mine(s) else {
        return changed;
    };
    let (Some(editing), Shown::File(file)) = (&mut preview.editing, &mut preview.shown) else {
        return changed;
    };
    if file.of_tab.take().is_some() || file.on_disk.is_none() {
        // The tab was closed, with what it had saved or thrown away.
        preview.read_again(&project, &bell);
        return true;
    }
    if std::mem::take(&mut editing.is_typed) {
        editing.due = Some(now + PAUSE);
    }
    let due = editing.due;
    match due {
        Some(due) if now >= due => preview.flush(&project, &bell),
        Some(due) => tx.wake_at(due),
        None => {}
    }
    changed
}

/// What was typed and is not on the disk yet goes into the tab the file has got meanwhile.
fn hand_to_the_tab(s: &mut State, mine: Mine, path: &str) {
    let Some(preview) = mine(s) else {
        return;
    };
    let (Some(editing), Shown::File(file)) = (&mut preview.editing, &mut preview.shown) else {
        return;
    };
    (editing.is_typed, editing.due) = (false, None);
    let edit = file.on_disk.take().and_then(|before| {
        let edit = text::difference(&before, &file.text)?;
        Some((before, edit))
    });
    file.of_tab = None;
    let tab = s
        .editor
        .named(path)
        .map(|tab| (tab.id, tab.edit.text.clone()));
    if let (Some((before, edit)), Some((id, text))) = (edit, tab)
        && *text == *before
    {
        edits::make(&mut s.editor, id, &[edit], None);
    }
}

impl Preview {
    fn is_waiting(&self) -> bool {
        let editing = self.editing.as_ref();
        editing.is_some_and(|editing| editing.is_typed || editing.due.is_some())
    }
}
