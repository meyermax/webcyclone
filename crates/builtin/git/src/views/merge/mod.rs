//! The merge of a file with a conflict (G21, GT-151, GT-152, GT-153, docs/decisions/0198): the person's own version at the
//! left, the other one at the right, the result between them. Each chunk has at its sides what takes it into the result and
//! what leaves it out; the result of a chunk is written by hand in the field under the columns.
//!
//! The decisions are in [`Merge`], the rows in [`rows`], [`draw`] draws them. The three texts are read on a thread, again
//! after every change of the repository: when the file has no conflict any more, the tab closes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    thread,
};

use rune::{El, Live, TextEdit, Tx, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError, texts::Message};
use webcyclone_view_api::{
    CodeKinds, Look, MenuLine, NativeView, NativeViews, Texts, ViewHost, not_open,
};

use super::{parts::Given, shared::Shared};
use crate::{
    diff::Problem,
    merge::{
        MergeSource, Settings, Side, SideCommits, Versions,
        chunks::Kind,
        commands::{
            APPLY, CANCEL, COMPARE, COMPARES, EDIT, MERGE_VIEW, NEXT, PREVIOUS, REDO,
            RESOLVE_SIMPLE, SHOW_DETAILS, TAKE_CHANGES, TAKE_THEIRS, TAKE_YOURS, UNDO, USE_THEIRS,
            USE_YOURS, WHOLE_THEIRS, WHOLE_YOURS,
        },
        model::{Merge, Waiting},
    },
};

mod details;
mod draw;
pub mod rows;
#[cfg(test)]
pub(in crate::views) mod tests;

pub use details::{commit_key, link_key};
pub use draw::{BODY, FIELD, ROOT, leave_key, row_key, take_key};
use rows::Rows;

pub fn add_merge_with(views: &mut NativeViews, source: Arc<dyn MergeSource>) {
    NativeViews::add(views, MERGE_VIEW, move |path: &str| {
        Box::new(MergeView::new(path.to_owned(), source.clone())) as Box<dyn NativeView>
    });
}

/// The colors of the three texts: the base, yours, theirs.
type Kinds = [CodeKinds; 3];

struct Data {
    read: Option<Result<Versions, Problem>>,
    kinds: Option<Kinds>,
    commits: Option<SideCommits>,
}

enum Shown {
    Loading,
    Problem(Problem),
    Merge(Box<Of>),
}

/// The merge that is shown.
struct Of {
    versions: Versions,
    merge: Merge,
}

struct Inner {
    shown: Shown,
    rows: Rc<Rows>,
    kinds: Rc<Kinds>,
    /// The commits of both sides, and whether they are shown.
    commits: SideCommits,
    has_details: bool,
    /// The chunk the person went to last.
    current: Option<usize>,
    /// The chunk whose result is written by hand, and the text of the field.
    written: Option<(usize, String)>,
    note: Option<String>,
    /// Apply was pressed while something waits: pressed again it saves the result as it is.
    armed: bool,
    /// The person decided something, and it is not in the file yet.
    has_words: bool,
    /// The tab was asked to close with words in it.
    asked: Cell<bool>,
    /// The result goes into the file: the tab waits until it has no conflict.
    is_applied: bool,
    settings: Settings,
    /// The row the next frame scrolls to.
    go: Option<usize>,
    seen: u64,
    version: u64,
    given: Given,
}

struct Core {
    path: String,
    source: Arc<dyn MergeSource>,
    shared: Arc<Shared<Data>>,
    inner: RefCell<Inner>,
    /// The height of a line, once the tab was drawn, and how much of the list is in sight.
    line: Cell<f32>,
    viewport: Cell<f32>,
    /// How far the texts are moved to the left, together, and how far they may be.
    across: Live<[f32; 2]>,
    across_most: Cell<f32>,
    /// Where the button Compare Contents is in the window.
    compare_at: Cell<[f32; 4]>,
}

pub struct MergeView {
    core: Rc<Core>,
    /// The text of the field: Rune types into it here, the core has a copy ([`NativeView::typed`]).
    field: RefCell<TextEdit>,
}

impl MergeView {
    pub fn new(path: String, source: Arc<dyn MergeSource>) -> Self {
        let inner = Inner {
            shown: Shown::Loading,
            rows: Rc::default(),
            kinds: Rc::default(),
            commits: SideCommits::default(),
            has_details: false,
            current: None,
            written: None,
            note: None,
            armed: false,
            has_words: false,
            asked: Cell::new(false),
            is_applied: false,
            settings: source.settings(),
            go: None,
            seen: 0,
            version: 0,
            given: Given::default(),
        };
        let core = Core {
            path,
            source,
            shared: Shared::new(Data {
                read: None,
                kinds: None,
                commits: None,
            }),
            inner: RefCell::new(inner),
            line: Cell::new(0.),
            viewport: Cell::new(0.),
            across: Live::new([0., 0.]),
            across_most: Cell::new(0.),
            compare_at: Cell::new([0.; 4]),
        };
        Self {
            core: Rc::new(core),
            field: RefCell::new(TextEdit::new("")),
        }
    }

    /// The result as it is now, and how many chunks wait: for the tests.
    pub fn result(&self) -> Option<(String, Waiting)> {
        let inner = self.core.inner.borrow();
        let of = inner.of()?;
        Some((of.merge.result(), of.merge.waiting()))
    }
}

impl Drop for MergeView {
    fn drop(&mut self) {
        self.core.shared.close();
    }
}

impl Inner {
    fn of(&self) -> Option<&Of> {
        match &self.shown {
            Shown::Merge(of) => Some(of),
            Shown::Loading | Shown::Problem(_) => None,
        }
    }

    fn of_mut(&mut self) -> Option<&mut Of> {
        match &mut self.shown {
            Shown::Merge(of) => Some(of),
            Shown::Loading | Shown::Problem(_) => None,
        }
    }

    fn lay_out(&mut self) {
        let rows = self.of().map(|of| Rows::new(&of.merge));
        self.rows = Rc::new(rows.unwrap_or_default());
        self.version += 1;
    }

    /// Something was decided: the rows are others, and what was said about the result before is old.
    fn decided(&mut self, is_other: bool) {
        self.armed = false;
        if is_other {
            self.note = None;
            self.has_words = true;
            self.asked.set(false);
            self.lay_out();
        }
    }

    fn show(&mut self, chunk: usize) {
        self.current = Some(chunk);
        self.version += 1;
        self.go = self.rows.of_chunk(chunk);
    }
}

impl Core {
    fn decide(&self, change: impl FnOnce(&mut Merge) -> bool) {
        let mut inner = self.inner.borrow_mut();
        let Some(of) = inner.of_mut() else {
            return;
        };
        let is_other = change(&mut of.merge);
        inner.decided(is_other);
    }

    /// The person took a side of a chunk, or left it out: it is the current one.
    fn word(&self, chunk: usize, change: impl FnOnce(&mut Merge) -> bool) {
        self.inner.borrow_mut().current = Some(chunk);
        self.decide(change);
    }

    /// The current chunk, or the first one that waits, or the first one.
    fn current(&self) -> Option<usize> {
        let inner = self.inner.borrow();
        let merge = &inner.of()?.merge;
        let count = merge.chunks().len();
        let waits = || (0..count).find(|chunk| !merge.is_done(*chunk));
        let first = || (count > 0).then_some(0);
        inner.current.or_else(waits).or_else(first)
    }

    /// The next chunk that waits, else the next one; round.
    fn step(&self, forward: bool) {
        let mut inner = self.inner.borrow_mut();
        let Some(of) = inner.of() else {
            return;
        };
        let count = of.merge.chunks().len();
        if count == 0 {
            return;
        }
        let from = inner.current;
        let after = |steps: usize| match (from, forward) {
            (None, true) => steps - 1,
            (None, false) => count - steps,
            (Some(at), true) => (at + steps) % count,
            (Some(at), false) => (at + count - steps) % count,
        };
        let waits = (1..=count)
            .map(after)
            .find(|chunk| !of.merge.is_done(*chunk));
        let next = waits.unwrap_or_else(|| after(1));
        inner.show(next);
    }

    /// The result of the current chunk is written by hand, in the field under the columns: the text the field begins with.
    fn write(&self) -> Option<String> {
        let chunk = self.current()?;
        let mut inner = self.inner.borrow_mut();
        let text = inner.of()?.merge.lines_of(chunk).into_owned();
        inner.written = Some((chunk, text.clone()));
        inner.show(chunk);
        Some(text)
    }

    /// What was written goes into the result, or is forgotten.
    fn written(&self, is_kept: bool) {
        let Some((chunk, mut text)) = self.inner.borrow_mut().written.take() else {
            return;
        };
        if is_kept {
            let has_more = {
                let inner = self.inner.borrow();
                let of = inner.of();
                of.is_some_and(|of| of.merge.chunks()[chunk].base.end < of.merge.base.count())
            };
            // The lines after it begin on a line of their own.
            if has_more && !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            self.word(chunk, |merge| merge.write(chunk, &text));
        }
        self.inner.borrow_mut().version += 1;
    }

    /// Apply: the result goes into the file. While something waits, it says so first.
    fn apply(&self) {
        let mut inner = self.inner.borrow_mut();
        let Some(of) = inner.of() else {
            return;
        };
        let Waiting { changes, conflicts } = of.merge.waiting();
        if changes + conflicts > 0 && !inner.armed {
            let note = Message::new("merge.waits")
                .with("changes", changes.to_string())
                .with("conflicts", conflicts.to_string());
            inner.note = Some(inner.given.message(&note));
            inner.armed = true;
            return;
        }
        let result = of.merge.result();
        self.leaves(&mut inner, self.source.apply(&self.path, result));
    }

    /// A side for the whole file.
    fn accept(&self, side: Side) {
        let mut inner = self.inner.borrow_mut();
        let accepted = self.source.accept(vec![self.path.clone()], side);
        self.leaves(&mut inner, accepted);
    }

    fn leaves(&self, inner: &mut Inner, done: Result<(), ApiError>) {
        match done {
            Ok(()) => {
                inner.is_applied = true;
                inner.note = Some(inner.given.text("merge.applying"));
            }
            Err(error) => inner.note = Some(error.message),
        }
    }

    /// Compares two of the texts in a tab of a difference (GT-153).
    fn compare(&self, command: &str) {
        let inner = self.inner.borrow();
        let Some(of) = inner.of() else {
            return;
        };
        let titled = |name: &str| {
            let name = inner.given.text(name);
            format!("{name}: {}", self.path)
        };
        let text = |which: &str| match which {
            "yours" => (titled("merge.yours"), of.merge.yours.all().to_owned()),
            "theirs" => (titled("merge.theirs"), of.merge.theirs.all().to_owned()),
            "base" => (titled("merge.base"), of.merge.base.all().to_owned()),
            _ => (titled("merge.result"), of.merge.result()),
        };
        let pair = command
            .strip_prefix("git.merge-compare-")
            .unwrap_or_default();
        let Some((old, new)) = pair.split_once('-') else {
            return;
        };
        let compared = self
            .source
            .compare(text(old), text(new), &of.versions.language);
        drop(inner);
        if let Err(error) = compared {
            self.inner.borrow_mut().note = Some(error.message);
        }
    }

    fn open_compares(&self) {
        let inner = self.inner.borrow();
        let Some(host) = inner.given.host.clone() else {
            return;
        };
        let lines = COMPARES.map(|(command, title)| MenuLine::Item {
            command: command.into(),
            title: inner.given.text(title),
            available: true,
        });
        drop(inner);
        let [x, y, _, height] = self.compare_at.get();
        host.open_menu((x, y + height), lines.into());
    }

    fn take(&self) -> bool {
        let generation = self.shared.generation();
        if generation == self.inner.borrow().seen {
            return false;
        }
        let (read, kinds, commits) = {
            let mut data = self.shared.data();
            (data.read.take(), data.kinds.take(), data.commits.take())
        };
        let mut inner = self.inner.borrow_mut();
        inner.seen = generation;
        match read {
            Some(Ok(versions)) => self.show(&mut inner, versions),
            // The file has no conflict any more: it was applied here, or resolved elsewhere.
            Some(Err(Problem::UnknownRevision)) => {
                let _ = self.source.close(&self.path);
                inner.has_words = false;
            }
            Some(Err(problem)) => {
                inner.shown = Shown::Problem(problem);
                inner.lay_out();
            }
            None => {}
        }
        if let Some(kinds) = kinds {
            inner.kinds = Rc::new(kinds);
            inner.version += 1;
        }
        if let Some(commits) = commits {
            inner.commits = commits;
        }
        true
    }

    fn show(&self, inner: &mut Inner, versions: Versions) {
        // The same texts: what the person decided stays.
        if inner.of().is_some_and(|of| of.versions == versions) {
            return;
        }
        let mut merge = Merge::new(&versions.base, &versions.yours, &versions.theirs);
        inner.settings = self.source.settings();
        if inner.settings.takes_changes {
            merge.take_changes(None);
        }
        (inner.current, inner.written, inner.has_words) = (None, None, false);
        inner.kinds = Rc::default();
        inner.commits = SideCommits::default();
        inner.shown = Shown::Merge(Box::new(Of { versions, merge }));
        inner.lay_out();
        // To the first conflict.
        let first = inner.of().and_then(|of| {
            let mut chunks = of.merge.chunks().iter();
            chunks.position(|chunk| chunk.kind == Kind::Conflict)
        });
        if let Some(first) = first {
            inner.show(first);
        }
    }

    /// Moves the texts to the left by so many points.
    fn move_across(&self, points: f32) {
        let now = -self.across.get()[0];
        let to = (now + points).clamp(0., self.across_most.get());
        self.across.set([-to, 0.]);
    }
}

impl NativeView for MergeView {
    fn title(&self) -> String {
        let name = self.core.path.rsplit('/').next().unwrap_or(&self.core.path);
        let title = Message::new("merge.title").with("name", name);
        self.core.inner.borrow().given.message(&title)
    }

    fn view(&self, look: &Look) -> El {
        draw::view(&self.core, &self.field.borrow(), look)
    }

    fn poll(&self, _now: f64) -> bool {
        self.core.take()
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        let core = &self.core;
        let of_the_current = |side: Side| {
            if let Some(chunk) = core.current() {
                core.word(chunk, |merge| merge.use_side(chunk, side));
            }
        };
        let with_imports = core.inner.borrow().settings.resolves_imports;
        match command {
            NEXT => core.step(true),
            PREVIOUS => core.step(false),
            TAKE_CHANGES => core.decide(|merge| merge.take_changes(None)),
            TAKE_YOURS => core.decide(|merge| merge.take_changes(Some(Side::Yours))),
            TAKE_THEIRS => core.decide(|merge| merge.take_changes(Some(Side::Theirs))),
            RESOLVE_SIMPLE => core.decide(|merge| merge.resolve_simple(with_imports)),
            USE_YOURS => of_the_current(Side::Yours),
            USE_THEIRS => of_the_current(Side::Theirs),
            EDIT => {
                if let Some(text) = core.write() {
                    self.field.replace(TextEdit::new(&text));
                }
            }
            UNDO => core.decide(Merge::undo),
            REDO => core.decide(Merge::redo),
            COMPARE => core.open_compares(),
            SHOW_DETAILS => {
                let has_details = &mut core.inner.borrow_mut().has_details;
                *has_details = !*has_details;
            }
            APPLY => core.apply(),
            CANCEL => {
                core.inner.borrow_mut().has_words = false;
                core.source.close(&core.path)?;
            }
            WHOLE_YOURS => core.accept(Side::Yours),
            WHOLE_THEIRS => core.accept(Side::Theirs),
            _ if COMPARES.iter().any(|(id, _)| *id == command) => core.compare(command),
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        let core = &self.core;
        core.shared.connect(wake);
        let host = core.inner.borrow().given.host.clone();
        let colors = host.map(|host| host.code_colors());
        let (shared, source) = (core.shared.clone(), core.source.clone());
        let path = core.path.clone();
        thread::Builder::new()
            .name("git.view.merge".into())
            .spawn(move || {
                let watch = source.changes().watch(Vec::new());
                let mut known = None;
                loop {
                    let seen = watch.seen();
                    let Some(read) = shared.wait_while(source.versions(&path)) else {
                        return;
                    };
                    let versions = read.as_ref().ok().cloned();
                    shared.change(|data| data.read = Some(read));
                    // The colors and the commits come after the texts.
                    if let Some(versions) = versions
                        && known.as_ref() != Some(&versions)
                    {
                        if let Some(colors) = colors {
                            let texts = [&versions.base, &versions.yours, &versions.theirs];
                            let kinds = texts.map(|text| (colors.kinds)(&versions.language, text));
                            shared.change(|data| data.kinds = Some(kinds));
                        }
                        let Some(commits) = shared.wait_while(source.commits(&versions)) else {
                            return;
                        };
                        shared.change(|data| data.commits = Some(commits));
                        known = Some(versions);
                    }
                    if shared.wait_while(watch.after(seen)).is_none() {
                        return;
                    }
                }
            })
            .expect("a thread for the merge");
    }

    fn texts(&self, texts: Texts) {
        self.core.inner.borrow_mut().given.texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.inner.borrow_mut().given.host = Some(host);
    }

    /// Words that are not in the file are lost with the tab: it says so once.
    fn may_close(&self) -> bool {
        let mut inner = self.core.inner.borrow_mut();
        if !inner.has_words || inner.is_applied || inner.asked.replace(true) {
            return true;
        }
        inner.note = Some(inner.given.text("merge.not-applied"));
        false
    }

    fn settle(&self, tx: &mut Tx) {
        let line = self.core.line.get();
        let mut inner = self.core.inner.borrow_mut();
        if line > 0.
            && let Some(row) = inner.go.take()
        {
            // With a few lines above it.
            let y = (row as f32 - 3.).max(0.) * line;
            tx.scroll_to_y(BODY, y);
        }
    }

    fn focus_key(&self) -> Option<String> {
        Some(ROOT.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        (key == FIELD).then(|| self.field.get_mut())
    }

    fn typed(&self, _key: &str) {
        let text = self.field.borrow().text.to_string();
        if let Some((_, written)) = &mut self.core.inner.borrow_mut().written {
            *written = text;
        }
    }
}
