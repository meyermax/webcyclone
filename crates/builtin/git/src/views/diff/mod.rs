//! The tab of a difference (GIT-3, UI-28, RS-2, docs/decisions/0056, 0154, 0163) on Rune: the sides in two columns or in
//! one, the changed words of the changed lines, the unchanged lines far from a change folded, the numbers of both sides
//! in the middle with the flag of the commit and the arrow that takes a change back between them.
//!
//! Nothing here waits (AR-4): the view is there at once and says that it compares; the sides are read, compared and
//! dressed on its threads ([`read`]), the rows are made of what they brought ([`rows`]) and drawn where they are seen
//! only ([`draw`]).
//!
//! The bar and the headers of the sides are the ones of the reference (UI-28): the previous and the next difference,
//! Jump to Source, the previous and the next file of the list the tab was opened from with their count, Collapse
//! Unchanged Fragments; at the right how many differences there are and how many of them are in the commit, and the
//! layout. A tab opened from a list shows the next file in place, and Next Difference at the last difference of a file
//! goes to the next one when it is pressed again.
//!
//! In a tab of a merge request the conversations stand under their lines ([`talk`]).
//!
//! In a tab of a commit Space puts the current group in the commit or leaves it out, as its flag does; the lines of the
//! groups may have flags of their own ([`lines`]).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    thread,
};

use rune::{El, Live, TextEdit, Tx, Waker};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError, texts::Message};
use webcyclone_view_api::{Look, NativeView, NativeViews, Texts, ViewHost, not_open};

use super::{parts::Given, shared::Shared};
use crate::{
    commit::{Check, Commit, GroupKey, Resolved, group_keys, tree::file_id},
    diff::{
        Content, DiffKey, DiffSource, Difference, Group, Options, Problem, Revision, Side,
        commands::{
            ANNOTATE, ANNOTATE_PREVIOUS, BY_LINES, COLLAPSE_UNCHANGED, COMMENT_LINE, DIFF, EDIT,
            IGNORE_DIFFERENCES, JUMP_TO_SOURCE, NEXT_DIFFERENCE, NEXT_FILE, PREVIOUS_DIFFERENCE,
            PREVIOUS_FILE, REVERT_DIFFERENCE, SHOW_ALL, SHOW_ANNOTATED, SHOW_OPTIONS,
            TOGGLE_DIFF_LAYOUT,
        },
        compare::{PASTE, SWAP_SIDES},
        sides::name_of_side,
        three::THREE_SIDES,
    },
};

mod across;
pub mod all;
pub mod authors;
mod cells;
mod draw;
pub mod lines;
mod lists;
mod pictures;
mod read;
pub mod rows;
pub mod talk;
#[cfg(test)]
mod tests;
pub mod words;

pub(in crate::views) use draw::spans;
pub use draw::{
    BODY, DRESSED, LINE_TINT, ROOT, WORD_TINT, choose_key, fold_key, group_key, part_key, sign_key,
};
pub(super) use read::kinds_of;
pub use read::{Compared, Dress, Text};
use rows::{Anchor, Layout, Opened, Row, Rows, Shows};

/// The factory of the tabs of differences on `source`: for the plugin and for the tests, which give a source of their
/// own.
pub fn add_diff_with(views: &mut NativeViews, source: Arc<dyn DiffSource>) {
    NativeViews::add(views, DIFF, move |tab: &str| {
        // A key of another version of the plugin is not one: the tab says that there is no such revision.
        let key = DiffKey::decode(tab).unwrap_or_else(|| DiffKey::working(tab));
        Box::new(DiffView::new(tab.to_owned(), key, source.clone())) as Box<dyn NativeView>
    });
}

/// What the threads of the tab made, for the main thread.
pub(super) struct Data {
    /// The file the tab shows, and how many files it showed: what a thread read of another one is dropped.
    key: DiffKey,
    epoch: u64,
    read: Option<Result<Compared, Problem>>,
    dress: Option<(Arc<Difference>, Dress)>,
    files: Option<Option<Vec<DiffKey>>>,
    /// The file the plugin tells the tab to show.
    wanted: Option<DiffKey>,
    /// The text that says why a button did nothing, and the reason.
    failed: Option<(&'static str, String)>,
    /// The pictures the window read of the disk: whether of the old side, and the bytes.
    pictures: Vec<(bool, Result<Vec<u8>, String>)>,
    authors: Option<authors::Authors>,
    /// A reading runs: the tab shows what it read before, or that it compares.
    is_reading: bool,
    readings: usize,
}

/// What the tab shows.
enum Shown {
    /// The first reading has not ended.
    Loading,
    Problem(Problem),
    Difference(Box<Compared>),
}

/// So many rows are above what the tab goes to.
const ABOVE: usize = 2;

/// Where the tab scrolls to in the next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Go {
    row: usize,
    /// How much of the row is above the top.
    shift: f32,
}

/// What the main thread keeps of the tab.
struct Inner {
    key: DiffKey,
    shown: Shown,
    dress: Rc<Dress>,
    rows: Rc<Rows>,
    split: bool,
    collapsed: bool,
    /// What the person chose for all the differences, as the last reading found it.
    options: Options,
    /// How many letters of the code a side has room for, once it was drawn.
    columns: usize,
    /// Who last changed the lines, once it is read, whether it is wanted, and the revision of the line that was pressed
    /// last.
    authors: Rc<authors::Authors>,
    is_annotated: bool,
    annotated: Option<String>,
    /// The lines have a flag each, in a tab of a commit (G5).
    by_lines: bool,
    /// The folds the person opened ([`Rows::stretch_of`]).
    opened: Opened,
    /// The lines with a conversation under them and how many rows each takes ([`talk`]).
    rooms: Vec<(Anchor, usize)>,
    /// The group the person went to last, which Revert Difference takes back.
    current: Option<usize>,
    /// The line of that group the keys are at, by its row in the group, among the flags of the lines (G5).
    line: Option<usize>,
    /// Why the last revert or jump did not happen.
    note: Option<String>,
    /// A tab of a commit: the keys of its groups.
    keys: Vec<GroupKey>,
    /// The list the tab goes through file by file, when it was opened from one (UI-28).
    files: Option<Vec<DiffKey>>,
    /// Where the shown file was in the list when it was there last: after it left the list — committed, its last change
    /// reverted, rolled back (UI-27) — the next file is the one that took its place.
    last_at: Option<usize>,
    /// Next Difference was pressed at the last difference with a file after it (`Some(true)`), or Previous Difference at
    /// the first one with a file before it: pressed once more, it goes there, as in the reference.
    armed: Option<bool>,
    /// The tab went to another file by Next or Previous Difference: its first group, or its last, once it is read.
    pending: Option<bool>,
    /// The side the person chose for the text they paste next: the old one, or the new one (U19).
    paste_into_old: Option<bool>,
    go: Option<Go>,
    /// The generation of the shared data that was taken.
    seen: u64,
    /// Grows with every change: the rows in sight are built again.
    version: u64,
    /// How many times another difference was put on the screen.
    applied: usize,
    given: Given,
}

/// What the differences of a tab have in common: the only one, or all the files of a list ([`all`]).
#[derive(Clone)]
pub(super) struct Together {
    /// The element of the tab that takes the focus.
    root: &'static str,
    /// How far the code is moved to the left.
    across: Live<[f32; 2]>,
    /// The file and the group whose arrow or flag was pressed last, until the tab with all the files takes it.
    pressed: Rc<RefCell<Option<(DiffKey, usize)>>>,
}

impl Together {
    fn new(root: &'static str) -> Self {
        Self {
            root,
            across: Live::new([0., 0.]),
            pressed: Rc::default(),
        }
    }
}

/// The tab of one difference: what its handlers hold.
pub(super) struct Core {
    /// The key the window knows the tab by (`native-views.open`): the file it was opened with.
    tab: String,
    source: Arc<dyn DiffSource>,
    shared: Arc<Shared<Data>>,
    inner: RefCell<Inner>,
    /// Where the rows are scrolled to and how high the part in sight is, as Rune said last.
    offset: Cell<f32>,
    viewport: Cell<f32>,
    /// The height of a line, once the tab was drawn.
    line: Cell<f32>,
    together: Together,
    /// How far the code may be moved to the left.
    across_most: Cell<f32>,
    /// The bars of the two sides; the second one is of the only column too.
    bars: [across::Bar; 2],
    /// Where the buttons of the lists are in the window.
    lists: lists::Places,
    pictures: pictures::Pictures,
    talks: talk::Talks,
}

/// The view of the tab.
pub struct DiffView {
    core: Rc<Core>,
    /// What the commit and the tabs had said when the tab was made.
    heard: (u64, u64),
    /// The field of a comment at a line, and what it was emptied for last ([`talk`]).
    comment: RefCell<TextEdit>,
    filled: Cell<u64>,
}

impl DiffView {
    /// The view of the tab `tab` with `key`. A tab the plugin knows shows what it showed last (`DiffTabs::start`).
    pub fn new(tab: String, key: DiffKey, source: Arc<dyn DiffSource>) -> Self {
        let tabs = source.tabs();
        let commit = source.commit();
        let heard = (
            commit.as_ref().map_or(0, |commit| commit.signal().seen()),
            tabs.as_ref().map_or(0, |tabs| tabs.seen()),
        );
        let key = match &tabs {
            Some(tabs) => tabs.start(&tab, key),
            None => key,
        };
        let core = Core::of(tab, key, source, Together::new(ROOT));
        Self {
            core: Rc::new(core),
            heard,
            comment: RefCell::default(),
            filled: Cell::default(),
        }
    }

    /// The view shows another file: the difference beside the history of a file goes along with the commits (G15).
    pub(crate) fn go_to(&self, key: DiffKey) {
        self.core.show_file(key, None);
    }

    /// What a person sees of the tab, in a line: for the tests.
    pub fn summary(&self) -> String {
        self.core.summary()
    }

    /// Whether a reading runs.
    pub fn is_reading(&self) -> bool {
        self.core.shared.data().is_reading
    }

    pub fn readings(&self) -> usize {
        self.core.shared.data().readings
    }

    pub fn applied(&self) -> usize {
        self.core.inner.borrow().applied
    }
}

impl Drop for DiffView {
    fn drop(&mut self) {
        self.core.shared.close();
        if let Some(tabs) = self.core.source.tabs() {
            tabs.closed(&self.core.tab);
        }
    }
}

impl Inner {
    /// One version of a file has no sides (G14).
    fn is_split(&self) -> bool {
        self.split && !self.key.is_one()
    }

    fn compared(&self) -> Option<&Compared> {
        match &self.shown {
            Shown::Difference(compared) => Some(compared),
            Shown::Loading | Shown::Problem(_) => None,
        }
    }

    fn groups(&self) -> &[Group] {
        self.compared()
            .map_or(&[], |compared| compared.difference.groups())
    }

    /// Makes the rows of what is shown, by the layout and the folding.
    fn lay_out(&mut self) {
        let folds = self.collapsed && !self.key.is_one();
        let layout = Layout {
            split: self.is_split(),
            context: folds.then_some(self.options.context),
        };
        let columns = Some(self.columns).filter(|columns| self.options.wraps && *columns > 0);
        let rows = self.compared().map(|compared| {
            let difference = &compared.difference;
            let lines = (difference.line_count(true), difference.line_count(false));
            let changes = (difference.groups(), difference.quiet());
            let rows = Rows::new(changes, lines, layout, &self.opened);
            let Some(columns) = columns else {
                return rows.with_talk(&self.rooms);
            };
            let rows = rows.wrapped(|row| {
                let parts = |old: bool| {
                    let line = line_of(*row, old, difference.groups()).map(|(line, _)| line);
                    let text = if old { &compared.old } else { &compared.new };
                    line.map_or(0, |line| cells::parts(text.drawn(line), columns).len())
                };
                match row {
                    // In one column an unchanged line is the one of the new side.
                    Row::Same { .. } if !self.split => parts(false),
                    _ => parts(true).max(parts(false)),
                }
            });
            rows.with_talk(&self.rooms)
        });
        self.rows = Rc::new(rows.unwrap_or_default());
        self.version += 1;
    }

    /// The file before the shown one in the list, or after it. When the shown file left the list where it was, after it
    /// is the file that took its place, and before it the one before that place (UI-27, docs/decisions/0153); a file
    /// that never was in the list has neither.
    fn neighbor(&self, forward: bool) -> Option<&DiffKey> {
        let files = self.files.as_deref()?;
        let next = match files.iter().position(|file| *file == self.key) {
            Some(at) if forward => at + 1,
            Some(at) => at.checked_sub(1)?,
            None if forward => self.last_at?,
            None => self.last_at?.checked_sub(1)?,
        };
        files.get(next)
    }

    /// Where the file is in the list, from zero, and how many files the list has.
    fn file_position(&self) -> Option<(Option<usize>, usize)> {
        let files = self.files.as_deref()?;
        let at = files.iter().position(|file| *file == self.key);
        Some((at, files.len()))
    }

    /// What the bar says of the list: "1 file", "2/5 files", as the reference says it; "5 files" when the shown file left
    /// the list, such as a file that was committed.
    fn files_text(&self) -> Option<String> {
        let message = match self.file_position()? {
            (Some(_), 1) => Message::new("diff.files_one"),
            (Some(at), count) => Message::new("diff.files_position")
                .with("current", (at + 1).to_string())
                .with("count", count.to_string()),
            (None, count) => Message::new("diff.files").with("count", count.to_string()),
        };
        Some(self.given.message(&message))
    }

    /// Whether the text that is pasted next goes to the old side, in a tab that takes pasted ones: where the person
    /// pressed, else the first side that has none.
    fn pastes_into_old(&self) -> Option<bool> {
        if !self.key.is_blank() {
            return None;
        }
        let sides = &self.compared()?.sides;
        let is_empty = |side: &Side| side.content == Content::Bytes(Arc::default());
        let first = is_empty(&sides.old) || !is_empty(&sides.new);
        Some(self.paste_into_old.unwrap_or(first))
    }

    /// What the bar says to the person who pressed Next Difference at the last difference.
    fn hint(&self) -> Option<String> {
        Some(match self.armed? {
            true => self.given.text("diff.press-again-next"),
            false => self.given.text("diff.press-again-previous"),
        })
    }

    /// The line of the new side Jump to Source goes to, from zero: the first one of the current group, of the first group
    /// when the person went to none, else the start; `None` when there is no new side.
    fn source_line(&self) -> Option<usize> {
        let compared = self.compared()?;
        // A text that came with a command is in no file.
        if compared.sides.new.is_absent() || self.key.new.is_given() {
            return None;
        }
        let group = compared.difference.groups().get(self.current.unwrap_or(0));
        Some(group.map_or(0, |group| group.new.start))
    }

    /// The title of the tab: the name of the file and what is compared with what (`diff.title`).
    fn title(&self) -> String {
        if self.key.is_of_two() {
            if self.key.is_blank() {
                return self.given.text("diff.title-of-pasted");
            }
            let name = |revision, path| self.given.message(&name_of_side(revision, path));
            let message = Message::new("diff.title-of-files")
                .with("old", name(&self.key.old, self.key.old_path()))
                .with("new", name(&self.key.new, &self.key.path));
            return self.given.message(&message);
        }
        let name = self.key.path.rsplit('/').next().unwrap_or(&self.key.path);
        if self.key.is_one() {
            let message = Message::new("diff.title-of-one").with("name", name);
            let message = message.with("revision", self.revision_name(&self.key.new));
            return self.given.message(&message);
        }
        let message = Message::new("diff.title")
            .with("name", name)
            .with("old", self.revision_name(&self.key.old))
            .with("new", self.revision_name(&self.key.new));
        self.given.message(&message)
    }

    fn revision_name(&self, revision: &Revision) -> String {
        let short = |id: &str| id.chars().take(7).collect::<String>();
        match revision {
            Revision::Head => "HEAD".into(),
            Revision::Index => self.given.text("diff.short.index"),
            Revision::Commit(id) => short(id),
            Revision::ParentOf(id) => format!("{}^", short(id)),
            // The sides of two have names of their own.
            _ => self.given.text("diff.short.working"),
        }
    }
}

impl Core {
    /// What the view of a difference keeps, before anything is read.
    fn of(tab: String, key: DiffKey, source: Arc<dyn DiffSource>, together: Together) -> Self {
        let shared = Shared::new(Data {
            key: key.clone(),
            epoch: 0,
            read: None,
            dress: None,
            files: None,
            wanted: None,
            failed: None,
            pictures: Vec::new(),
            authors: None,
            is_reading: true,
            readings: 0,
        });
        let inner = Inner {
            key,
            shown: Shown::Loading,
            dress: Rc::default(),
            rows: Rc::default(),
            split: source.split(),
            collapsed: source.collapsed(),
            by_lines: source.by_lines(),
            options: source.options(),
            columns: 0,
            authors: Rc::default(),
            is_annotated: source.annotated(),
            annotated: None,
            opened: Opened::new(),
            rooms: Vec::new(),
            current: None,
            line: None,
            note: None,
            keys: Vec::new(),
            files: None,
            last_at: None,
            armed: None,
            pending: None,
            paste_into_old: None,
            go: None,
            seen: 0,
            version: 0,
            applied: 0,
            given: Given::default(),
        };
        Self {
            tab,
            source,
            shared,
            inner: RefCell::new(inner),
            offset: Cell::new(0.),
            viewport: Cell::new(0.),
            line: Cell::new(0.),
            together,
            across_most: Cell::new(0.),
            bars: Default::default(),
            lists: Default::default(),
            pictures: Default::default(),
            talks: Default::default(),
        }
    }

    /// The commit, in a tab of a commit.
    fn commit(&self) -> Option<Arc<Commit>> {
        let commit = self.source.commit()?;
        self.inner.borrow().key.for_commit.then_some(commit)
    }

    /// Starts to read the file of the tab, and its list.
    fn read(&self) {
        let (key, epoch) = {
            let data = self.shared.data();
            (data.key.clone(), data.epoch)
        };
        let host = self.inner.borrow().given.host.clone();
        let colors = host.map(|host| host.code_colors());
        let (shared, source, of) = (self.shared.clone(), self.source.clone(), key.clone());
        thread::Builder::new()
            .name("git.view.diff".into())
            .spawn(move || read::read_sides(&shared, &*source, &of, epoch, colors))
            .expect("a thread for the difference");
        let (shared, source) = (self.shared.clone(), self.source.clone());
        thread::Builder::new()
            .name("git.view.diff-files".into())
            .spawn(move || read::list_files(&shared, &*source, &key, epoch))
            .expect("a thread for the list of the files");
        self.ask_for_authors();
    }

    /// Reads who last changed the lines, when somebody wants to know.
    fn ask_for_authors(&self) {
        if !self.inner.borrow().is_annotated {
            return;
        }
        let (key, epoch) = {
            let data = self.shared.data();
            (data.key.clone(), data.epoch)
        };
        let (shared, source) = (self.shared.clone(), self.source.clone());
        thread::Builder::new()
            .name("git.view.diff-authors".into())
            .spawn(move || read::annotate(&shared, &*source, &key, epoch))
            .expect("a thread for the authors");
    }

    /// The tab shows another file of its list: read anew, from the top, or at its first group (`Some(true)`) or its last
    /// one once it is read. The title follows.
    fn show_file(&self, key: DiffKey, go: Option<bool>) {
        {
            let mut inner = self.inner.borrow_mut();
            if key == inner.key && go.is_none() {
                return;
            }
            if let Some(tabs) = self.source.tabs() {
                tabs.showing(&self.tab, &key);
            }
            inner.key = key.clone();
            // Where the new file is, once it is looked up in the list.
            inner.last_at = None;
            inner.shown = Shown::Loading;
            inner.dress = Rc::default();
            inner.authors = Rc::default();
            inner.opened.clear();
            inner.rooms.clear();
            inner.current = None;
            inner.line = None;
            inner.note = None;
            inner.armed = None;
            inner.pending = go;
            inner.keys.clear();
            inner.go = Some(Go { row: 0, shift: 0. });
            inner.lay_out();
        }
        self.leave_the_talk();
        self.together.across.set([0., 0.]);
        self.place_the_bars();
        {
            let mut data = self.shared.data();
            data.key = key;
            data.epoch += 1;
            (data.read, data.dress, data.files, data.failed) = (None, None, None, None);
            data.pictures.clear();
            data.authors = None;
            data.is_reading = true;
        }
        self.read();
        self.remember_place();
    }

    /// Swap Sides (`git.diff-swap-sides`): the sides of two files or texts in the places of each other. The file that is at
    /// the right now is the one that changes are taken into.
    fn swap_sides(&self) {
        let key = self.inner.borrow().key.clone();
        if let Some(swapped) = self.source.swap(&key) {
            self.inner.borrow_mut().paste_into_old = None;
            self.show_file(swapped, None);
        }
    }

    /// Three-Side Viewer (`git.diff-three-sides`): the pasted texts go on in a tab with a middle one.
    fn go_on_with_three(&self) {
        let inner = self.inner.borrow();
        if inner.key.is_blank() {
            let opening = self.source.three_sides(&inner.key);
            read::act(&self.shared, "diff.jump-failed", opening);
        }
    }

    /// Puts the clipboard into a side of a tab of pasted texts (`git.diff-paste`).
    fn paste(&self) {
        let mut inner = self.inner.borrow_mut();
        if let Some(old) = inner.pastes_into_old() {
            inner.note = None;
            inner.paste_into_old = None;
            inner.version += 1;
            let pasting = self.source.paste(&inner.key, old);
            read::act(&self.shared, "diff.paste-failed", pasting);
        }
    }

    /// The previous or the next file of the list (`git.diff-previous-file`, `git.diff-next-file`); nothing at an end.
    fn go_to_file(&self, forward: bool) {
        let file = self.inner.borrow().neighbor(forward).cloned();
        if let Some(file) = file {
            self.show_file(file, None);
        }
    }

    /// Where the shown file is in the list, for when it leaves it.
    fn remember_place(&self) {
        let mut inner = self.inner.borrow_mut();
        if let Some((Some(at), _)) = inner.file_position() {
            inner.last_at = Some(at);
        }
    }

    /// Folds the unchanged lines or shows them all; the tabs that open next do the same
    /// (`git.diff-collapse-unchanged`).
    fn toggle_unchanged(&self) {
        if self.inner.borrow().key.is_one() {
            return;
        }
        let collapsed = !self.inner.borrow().collapsed;
        self.source.set_collapsed(collapsed);
        self.keeping_the_place(|inner| {
            inner.collapsed = collapsed;
            inner.opened.clear();
        });
    }

    /// Two columns, or one; the tabs that open next have the same (`git.toggle-diff-layout`).
    fn toggle_layout(&self) {
        if self.inner.borrow().key.is_one() {
            return;
        }
        let split = !self.inner.borrow().split;
        self.source.set_split(split);
        self.keeping_the_place(|inner| {
            inner.split = split;
            inner.line = None;
        });
    }

    /// Shows the lines of the fold at a row, or a part of them.
    fn open_fold(&self, row: usize, shows: Shows) {
        self.keeping_the_place(|inner| {
            let rows = inner.rows.clone();
            rows.open(row, shows, &mut inner.opened);
        });
    }

    /// Changes what the rows are made of; the line at the top stays there.
    fn keeping_the_place(&self, change: impl FnOnce(&mut Inner)) {
        let top = self.top();
        let mut inner = self.inner.borrow_mut();
        change(&mut inner);
        inner.lay_out();
        inner.go = top.map(|(anchor, shift)| Go {
            row: inner.rows.find(anchor),
            shift,
        });
    }

    /// The line at the top, and how much of it is above the top.
    fn top(&self) -> Option<(Anchor, f32)> {
        let inner = self.inner.borrow();
        let line = self.line.get();
        if line <= 0. {
            return None;
        }
        // Not scrolled yet to where it goes: that is its place.
        let (row, shift) = match inner.go {
            Some(go) => (go.row, go.shift),
            None => {
                let row = (self.offset.get() / line).floor();
                (row as usize, self.offset.get() - row * line)
            }
        };
        Some((inner.rows.anchor(row)?, shift))
    }

    /// Jump to Source (`git.diff-jump-to-source`): the working file in the editor at the line of [`Inner::source_line`].
    fn jump_to_source(&self) {
        // Of one version of a file the line at the top; it has no groups.
        let top = self.top().map(|(anchor, _)| anchor);
        let mut inner = self.inner.borrow_mut();
        let line = match (inner.key.is_one(), top) {
            (true, Some(Anchor::Old(line) | Anchor::New(line))) => Some(line),
            _ => inner.source_line(),
        };
        let Some(line) = line else {
            return;
        };
        inner.note = None;
        let jumping = self.source.jump(&inner.key, line);
        read::act(&self.shared, "diff.jump-failed", jumping);
    }

    /// Whether the new side is a file that can be edited.
    fn can_edit(&self) -> bool {
        let inner = self.inner.borrow();
        inner.key.new == Revision::WorkingTree && inner.source_line().is_some()
    }

    /// Edit (`git.diff-edit`): the file in the editor with its old version beside it, at the line of
    /// [`Inner::source_line`].
    fn edit(&self) {
        if !self.can_edit() {
            return;
        }
        let mut inner = self.inner.borrow_mut();
        let line = inner.source_line().unwrap_or(0);
        inner.note = None;
        let editing = self.source.edit(&inner.key, line);
        read::act(&self.shared, "diff.jump-failed", editing);
    }

    /// Takes the current group back, the first one when the person went to none (`git.revert-difference`): an edit of the
    /// open document, one step of undo, else of the file on the disk. The edit is the person's own, not a run of a
    /// program: a project that is not trusted is changed too. A difference of two revisions has nothing to revert.
    fn revert_current(&self) {
        let mut inner = self.inner.borrow_mut();
        if !inner.key.is_working() {
            return;
        }
        let group = inner.current.unwrap_or(0);
        let revert = inner.compared().and_then(|compared| {
            let revert = compared.difference.revert(group)?;
            Some((compared.sides.version, revert))
        });
        let Some((version, revert)) = revert else {
            return;
        };
        inner.note = None;
        let reverting = self.source.revert(&inner.key.path, version, revert);
        read::act(&self.shared, "diff.revert-failed", reverting);
    }

    /// The next group, or the one before; round, the first one first (`git.next-difference`). In a tab of a list, at the
    /// last group (or the first one going back) with a file after it, the bar says that once more goes there, and once
    /// more goes to the first group of the next file (the last of the previous one): the reference does the same
    /// (`DiffRequestProcessor`, "Press again to go to the next file").
    fn step(&self, forward: bool) {
        let mut inner = self.inner.borrow_mut();
        let count = inner.groups().len();
        let at_the_end = match (inner.current, forward) {
            _ if count == 0 => true,
            (Some(current), true) => current + 1 >= count,
            (Some(current), false) => current == 0,
            (None, _) => false,
        };
        if at_the_end
            && inner.options.next_file
            && !matches!(inner.shown, Shown::Loading)
            && let Some(file) = inner.neighbor(forward).cloned()
        {
            if inner.armed == Some(forward) {
                drop(inner);
                self.show_file(file, Some(forward));
            } else {
                inner.armed = Some(forward);
                inner.version += 1;
            }
            return;
        }
        inner.armed = None;
        inner.version += 1;
        if count == 0 {
            return;
        }
        let next = match (inner.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(current), true) => (current + 1) % count,
            (Some(current), false) => (current + count - 1) % count,
        };
        inner.go_to(next);
    }

    /// What each group is in the commit, in a tab of a commit.
    fn group_states(&self) -> Option<Vec<Resolved>> {
        let commit = self.commit()?;
        let inner = self.inner.borrow();
        let compared = inner.compared()?;
        let states = (0..inner.groups().len()).map(|group| {
            // A part of a group of git goes with the whole of it.
            let key = inner.keys.get(compared.difference.exact_of(group));
            let state = key.and_then(|key| commit.group(&inner.key.path, *key));
            // A file that the statuses do not know yet is all in.
            state.unwrap_or(Resolved::In)
        });
        Some(states.collect())
    }

    /// Whether each group is in the commit, all of it or a part, in a tab of a commit.
    fn chosen_groups(&self) -> Option<Vec<bool>> {
        let states = self.group_states()?.into_iter();
        let chosen = states.map(|state| matches!(state, Resolved::In | Resolved::Part(_)));
        Some(chosen.collect())
    }

    /// Whether the flags of a tab of a commit can be changed now.
    fn can_choose(&self) -> bool {
        self.commit()
            .is_some_and(|commit| commit.groups_can_be_chosen())
    }

    /// The arrow or the flag of a group was pressed: the group is the current one.
    fn press(&self, group: usize) {
        let mut inner = self.inner.borrow_mut();
        inner.current = Some(group);
        inner.line = None;
        inner.version += 1;
        *self.together.pressed.borrow_mut() = Some((inner.key.clone(), group));
    }

    /// Puts a group in the commit or leaves it out, in a tab of a commit; the group is the current one.
    fn choose_group(&self, group: usize, chosen: bool) {
        let Some(commit) = self.commit() else {
            return;
        };
        self.press(group);
        let inner = self.inner.borrow();
        let exact = inner
            .compared()
            .map(|compared| compared.difference.exact_of(group));
        if let Some(key) = exact.and_then(|group| inner.keys.get(group)) {
            commit.set_group(&inner.key.path, &inner.keys, *key, chosen);
        }
    }

    /// Space in a tab of a commit: the current group (Next and Previous Difference go to it; the first one without one)
    /// in the commit or out of it, as a press on its flag does — the keyboard reaches what the pointer does (UI-4).
    /// `false` when the tab has no flags.
    fn toggle_current_group(&self) -> bool {
        let Some(states) = self.group_states() else {
            return false;
        };
        if !self.can_choose() || states.is_empty() {
            return false;
        }
        let current = self.inner.borrow().current.unwrap_or(0);
        let group = current.min(states.len() - 1);
        self.choose_group(group, states[group] != Resolved::In);
        true
    }

    /// The flag of the whole file in a tab of a commit: in it, out of it, or some of its groups; `None` elsewhere, or for
    /// a file the window Commit does not have.
    fn file_check(&self) -> Option<Check> {
        let commit = self.commit()?;
        let state = commit.lock();
        let change = state.tree.as_ref()?;
        let change = change.change(&self.inner.borrow().key.path)?.clone();
        Some(state.choice.check(&change, state.is_locked()))
    }

    /// The flag of the whole file was pressed: the file in the commit, all of its groups, or out of it — as its flag in
    /// the window Commit does.
    fn toggle_file(&self) {
        if self.file_check().is_some()
            && let Some(commit) = self.commit()
        {
            let id = file_id(&self.inner.borrow().key.path);
            commit.toggle(&id);
            self.inner.borrow_mut().version += 1;
        }
    }

    /// What the bar says of the groups at its right, as the reference: "3 differences" ("1 difference"), in a tab of a
    /// commit with how many are in it, "3 differences, 2 included"; nothing without a group.
    fn differences_text(&self) -> Option<String> {
        let chosen = self.chosen_groups();
        let inner = self.inner.borrow();
        let differences = match inner.groups().len() {
            0 => return None,
            1 => Message::new("diff.differences_one"),
            groups => Message::new("diff.differences").with("count", groups.to_string()),
        };
        let differences = inner.given.message(&differences);
        let Some(chosen) = chosen else {
            return Some(differences);
        };
        let chosen = chosen.iter().filter(|chosen| **chosen).count();
        let message = Message::new("diff.included")
            .with("differences", differences)
            .with("count", chosen.to_string());
        Some(inner.given.message(&message))
    }

    fn summary(&self) -> String {
        let chosen = self.chosen_groups();
        let inner = self.inner.borrow();
        let layout = match (inner.key.is_one(), inner.split) {
            (true, _) => "one",
            (false, true) => "split",
            (false, false) => "unified",
        };
        let what = match &inner.shown {
            Shown::Loading => "loading".to_owned(),
            Shown::Problem(problem) => format!("{problem:?}"),
            Shown::Difference(compared) => {
                let groups = compared.difference.groups().len();
                let current = inner.current.map(|current| (current + 1).to_string());
                let current = current.unwrap_or_else(|| "-".into());
                let chosen = chosen.map_or(String::new(), |chosen| {
                    let chosen = chosen.iter().filter(|chosen| **chosen).count();
                    format!(" chosen {chosen}")
                });
                let change = compared.difference.change();
                format!("{change:?} {current}/{groups}{chosen}")
            }
        };
        let unchanged = if inner.collapsed { "" } else { " whole" };
        let file = match inner.file_position() {
            Some((Some(at), count)) => format!(" file {}/{count}", at + 1),
            Some((None, count)) => format!(" file -/{count}"),
            None => String::new(),
        };
        format!("{} {layout}{unchanged}{file} {what}", inner.key.encode())
    }

    /// What a reading gave: the difference, or why there is none.
    fn show(&self, read: Result<Compared, Problem>) {
        match read {
            Err(problem) => {
                let mut inner = self.inner.borrow_mut();
                inner.shown = Shown::Problem(problem);
                inner.lay_out();
            }
            Ok(compared) => {
                self.load_pictures(&compared);
                self.show_compared(compared);
            }
        }
        let mut inner = self.inner.borrow_mut();
        if let Some(line) = self.source.take_line(&inner.key) {
            let group = inner.compared();
            if let Some(group) = group.and_then(|compared| compared.difference.group_at(line)) {
                inner.go_to(group);
            }
        }
        // Next or Previous Difference brought the tab here.
        if let Some(forward) = inner.pending.take() {
            let count = inner.groups().len();
            if count > 0 {
                inner.go_to(if forward { 0 } else { count - 1 });
            }
        }
    }

    fn show_compared(&self, compared: Compared) {
        if let Shown::Difference(shown) = &mut self.inner.borrow_mut().shown {
            let (before, now) = (&shown.sides, &compared.sides);
            let is_same = before.old == now.old
                && before.new == now.new
                && before.language == now.language
                && shown.options == compared.options;
            if is_same {
                // The same texts, maybe another version of the document: what a revert edits.
                shown.sides.version = now.version;
                return;
            }
        }
        let groups = compared.difference.groups().len();
        // A tab of a commit: the groups now, by their lines; a choice of one that is gone is forgotten.
        let commit = self.commit();
        let keys = commit.as_ref().map(|_| group_keys(&compared.difference));
        self.keeping_the_place(|inner| {
            inner.current = inner.current.filter(|current| *current < groups);
            inner.line = None;
            inner.keys = keys.unwrap_or_default();
            // The colors and the words come after the lines.
            inner.dress = Rc::default();
            inner.options = compared.options.clone();
            inner.shown = Shown::Difference(Box::new(compared));
            inner.applied += 1;
        });
        if let Some(commit) = commit {
            let inner = self.inner.borrow();
            commit.seen_groups(&inner.key.path, &inner.keys);
        }
    }

    /// Takes what the threads made since the last frame.
    fn take(&self) -> bool {
        let generation = self.shared.generation();
        if generation == self.inner.borrow().seen {
            return false;
        }
        let (read, dress, files, wanted, failed, pictures, authors) = {
            let mut data = self.shared.data();
            (
                data.read.take(),
                data.dress.take(),
                data.files.take(),
                data.wanted.take(),
                data.failed.take(),
                std::mem::take(&mut data.pictures),
                data.authors.take(),
            )
        };
        {
            let mut inner = self.inner.borrow_mut();
            inner.seen = generation;
            // The flags of a tab of a commit are read when it is drawn.
            inner.version += 1;
            if let Some(files) = files {
                inner.files = files;
            }
            if let Some(authors) = authors.filter(|_| inner.is_annotated) {
                inner.authors = Rc::new(authors);
            }
            if let Some((text, reason)) = failed {
                let message = Message::new(text).with("reason", reason);
                inner.note = Some(inner.given.message(&message));
            }
        }
        self.remember_place();
        for (old, read) in pictures {
            self.pictures.came(old, read);
        }
        if let Some(read) = read {
            self.show(read);
        }
        if let Some((of, dress)) = dress {
            let mut inner = self.inner.borrow_mut();
            let is_shown = inner
                .compared()
                .map(|shown| Arc::ptr_eq(&shown.difference, &of));
            if is_shown == Some(true) {
                inner.dress = Rc::new(dress);
            }
        }
        if let Some(key) = wanted {
            self.show_file(key, None);
        }
        true
    }

    /// Scrolls the rows by so many points.
    fn scroll_by(&self, points: f32) {
        let line = self.line.get();
        let mut inner = self.inner.borrow_mut();
        if line <= 0. {
            return;
        }
        let most = (inner.rows.count() as f32 * line - self.viewport.get()).max(0.);
        let to = (self.offset.get() + points).clamp(0., most);
        let row = (to / line).floor();
        inner.go = Some(Go {
            row: row as usize,
            shift: to - row * line,
        });
    }

    /// How many letters a side has room for: the lines that go on below themselves are cut anew.
    fn has_room_for(&self, columns: usize) {
        if self.inner.borrow().columns == columns {
            return;
        }
        let wraps = self.inner.borrow().options.wraps;
        match wraps {
            true => self.keeping_the_place(|inner| inner.columns = columns),
            false => self.inner.borrow_mut().columns = columns,
        }
    }

    /// Moves the code to the left by so many points, as far as the longest line goes.
    fn move_across(&self, points: f32) {
        let now = -self.together.across.get()[0];
        let to = (now + points).clamp(0., self.across_most.get());
        self.together.across.set([-to, 0.]);
        self.place_the_bars();
    }
}

impl Inner {
    /// Shows a line of the new side with a little of what is above it.
    fn go_to_the_line(&mut self, line: usize) {
        self.version += 1;
        self.go = Some(Go {
            row: self.rows.find(Anchor::New(line)).saturating_sub(ABOVE),
            shift: 0.,
        });
    }

    /// Makes a group the current one and shows it the same way.
    fn go_to(&mut self, group: usize) {
        self.current = Some(group);
        self.line = None;
        self.version += 1;
        if let Some(row) = self.rows.of_group(group) {
            self.go = Some(Go {
                row: row.saturating_sub(ABOVE),
                shift: 0.,
            });
        }
    }
}

impl NativeView for DiffView {
    fn title(&self) -> String {
        self.core.inner.borrow().title()
    }

    fn view(&self, look: &Look) -> El {
        draw::view(&self.core, &self.comment.borrow(), look)
    }

    fn poll(&self, _now: f64) -> bool {
        // All of them, whatever the first one says.
        let is_new = self.core.take() | self.core.pictures.poll();
        let is_said = self.core.poll_the_talk(&self.comment);
        if is_new || is_said {
            self.core.place_the_talk();
            talk::fill_the_field(&self.core.talks, &self.filled, &self.comment);
        }
        is_new || is_said
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        let core = &self.core;
        match command {
            NEXT_DIFFERENCE => core.step(true),
            PREVIOUS_DIFFERENCE => core.step(false),
            TOGGLE_DIFF_LAYOUT => core.toggle_layout(),
            REVERT_DIFFERENCE => core.revert_current(),
            JUMP_TO_SOURCE => core.jump_to_source(),
            EDIT => core.edit(),
            ANNOTATE => core.toggle_authors(),
            ANNOTATE_PREVIOUS => core.annotate_before(),
            SHOW_ANNOTATED => core.show_the_annotated(),
            SHOW_ALL => {
                let key = core.inner.borrow().key.clone();
                return core.source.open_all(&key);
            }
            PREVIOUS_FILE => core.go_to_file(false),
            NEXT_FILE => core.go_to_file(true),
            COLLAPSE_UNCHANGED => core.toggle_unchanged(),
            IGNORE_DIFFERENCES | SHOW_OPTIONS => core.open_list(command),
            SWAP_SIDES => core.swap_sides(),
            PASTE => core.paste(),
            THREE_SIDES => core.go_on_with_three(),
            BY_LINES => core.toggle_by_lines(),
            COMMENT_LINE => core.comment_on_the_current(),
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        self.core.pictures.connect(wake.clone());
        self.core.talks.connect(wake.clone());
        self.core.shared.connect(wake);
        self.core.read();
        let (shared, source) = (self.core.shared.clone(), self.core.source.clone());
        let (tab, heard) = (self.core.tab.clone(), self.heard);
        thread::Builder::new()
            .name("git.view.diff-news".into())
            .spawn(move || read::follow(&shared, &*source, &tab, heard))
            .expect("a thread for the news of the difference");
    }

    fn texts(&self, texts: Texts) {
        self.core.inner.borrow_mut().given.texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.core.inner.borrow_mut().given.host = Some(host);
    }

    fn shown(&self) {
        // Where it was when it was in sight.
        let top = self.core.top();
        let mut inner = self.core.inner.borrow_mut();
        if let Some((anchor, shift)) = top {
            inner.go = Some(Go {
                row: inner.rows.find(anchor),
                shift,
            });
        }
    }

    fn settle(&self, tx: &mut Tx) {
        if let Some(key) = self.core.talks.focus() {
            tx.focus_when_shown(key, false);
        }
        let line = self.core.line.get();
        let mut inner = self.core.inner.borrow_mut();
        // Before the first frame nobody knows how high a line is.
        if line > 0.
            && let Some(go) = inner.go.take()
        {
            let y = go.row as f32 * line + go.shift;
            self.core.offset.set(y);
            tx.scroll_to_y(BODY, y);
        }
    }

    fn focus_key(&self) -> Option<String> {
        Some(ROOT.into())
    }

    fn field(&mut self, key: &str) -> Option<&mut TextEdit> {
        (key == talk::COMMENT).then(|| self.comment.get_mut())
    }
}

/// The line of a row of a side, and its place among the lines of its group.
fn line_of(row: Row, old: bool, groups: &[Group]) -> Option<(usize, Option<(usize, usize)>)> {
    match row {
        Row::Same { old: line, .. } if old => Some((line, None)),
        Row::Same { new: line, .. } => Some((line, None)),
        Row::Changed {
            group,
            old: before,
            new: after,
        } => {
            let line = if old { before } else { after }?;
            let lines = groups.get(group)?;
            let start = if old {
                lines.old.start
            } else {
                lines.new.start
            };
            Some((line, Some((group, line - start))))
        }
        Row::Quiet { old: before, new } => if old { before } else { new }.map(|line| (line, None)),
        Row::Fold { .. } | Row::Talk { .. } => None,
    }
}
