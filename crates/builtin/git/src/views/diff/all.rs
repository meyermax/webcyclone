//! All the files of a list in one tab, one under another (G49, GT-144, docs/decisions/0198), as the page of the changes of a
//! merge request has them: the name of each file with how much it changed, and its difference under it, which folds by a
//! press. The rows are the ones of the tab of one file ([`draw::whole_row`]), and so are the layouts, the folds, the flags
//! of a commit and the arrow that takes a change back.
//!
//! One thread reads the files in the order of the list and tells the window after each: the first ones are there while the
//! others are read. After that it reads what changed only.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    sync::Arc,
    thread,
};

use rune::{
    El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextStyle, Tx, TxHandler, Waker, WheelEvent, col,
    el, row, text,
};
use webcyclone_plugin_api::{
    commands::Argument, errors::ApiError, icons::Icon, texts::Message, themes::ColorRole,
};
use webcyclone_view_api::{
    CodeColors, Glyph, Look, NativeView, NativeViews, Texts, UI_TEXT_SIZE, ViewHost, not_open,
};

use super::{
    Core, Together, draw,
    draw::Drawing,
    read::{Compared, Dress},
    rows::Anchor,
};
use crate::{
    diff::{
        DiffKey, DiffSource, Problem, Watch,
        commands::{
            ALL_DIFFS, BY_LINES, COLLAPSE_UNCHANGED, FOLD_FILES, JUMP_TO_SOURCE, NEXT_DIFFERENCE,
            NEXT_FILE, OF_A_COMMIT, PREVIOUS_DIFFERENCE, PREVIOUS_FILE, REVERT_DIFFERENCE,
            SHOW_ONE, TOGGLE_DIFF_LAYOUT,
        },
        first_of,
    },
    views::{
        parts::{Given, SMALL_PICTURE, small},
        shared::Shared,
    },
};

pub const ROOT: &str = "git-all-diffs";
pub const BODY: &str = "git-all-diffs-body";
pub const SAYS: &str = "git-all-diffs-says";

/// The most files that are read: the others are counted.
const MOST: usize = 500;
/// A file with more changed lines than this is folded until somebody opens it.
const LARGE: usize = 1_500;
const BAR: f32 = 32.;
/// How many rows are above a difference that Next Difference goes to.
const ABOVE: usize = 2;
const STEP_ACROSS: f32 = 40.;

/// The key of the name of a file.
pub fn file_key(path: &str) -> String {
    crate::views::rows::escaped("all-diffs-file", path)
}

/// The key of a row of a file.
pub fn row_key(file: usize, row: usize) -> String {
    format!("all-{file}-{row}")
}

pub fn add_all_with(views: &mut NativeViews, source: Arc<dyn DiffSource>) {
    NativeViews::add(views, ALL_DIFFS, move |tab: &str| {
        let key = DiffKey::decode(tab).unwrap_or_else(|| DiffKey::working(tab));
        Box::new(AllView::new(key, source.clone())) as Box<dyn NativeView>
    });
}

/// What the thread read of a file.
type Read = (DiffKey, Result<(Compared, Dress), Problem>);

#[derive(Default)]
struct Data {
    /// The files of the list, and how many are not read.
    list: Option<(Vec<DiffKey>, usize)>,
    read: Vec<Read>,
}

struct File {
    core: Rc<Core>,
    is_folded: bool,
    /// The person folded it or opened it: a new reading does not change that.
    is_chosen: bool,
    problem: Option<Problem>,
    is_read: bool,
}

impl File {
    fn key(&self) -> DiffKey {
        self.core.inner.borrow().key.clone()
    }

    fn is(&self, key: &DiffKey) -> bool {
        self.core.inner.borrow().key == *key
    }

    /// How many rows it has under its name.
    fn rows(&self) -> usize {
        match (self.is_folded, self.has_rows()) {
            (true, _) => 0,
            (false, true) => self.core.inner.borrow().rows.count(),
            // A word instead: it is read, or there is nothing to show.
            (false, false) => 1,
        }
    }

    fn has_rows(&self) -> bool {
        self.problem.is_none() && !self.core.inner.borrow().groups().is_empty()
    }
}

struct Inner {
    files: Vec<File>,
    /// `false` until the list is read.
    is_known: bool,
    more: usize,
    /// The file and the group that Next Difference went to last, or whose arrow or flag was pressed.
    current: Option<(usize, usize)>,
    split: bool,
    is_collapsed: bool,
    seen: u64,
    given: Given,
}

struct All {
    /// The file the tab was opened from.
    key: DiffKey,
    source: Arc<dyn DiffSource>,
    shared: Arc<Shared<Data>>,
    inner: RefCell<Inner>,
    together: Together,
    wake: RefCell<Option<Waker>>,
    line: Cell<f32>,
    offset: Cell<f32>,
    viewport: Cell<f32>,
    across_most: Cell<f32>,
    /// The row the next frame scrolls to.
    go: Cell<Option<usize>>,
    /// The tab has not gone yet to the file it was opened from.
    is_awaited: Cell<bool>,
}

pub struct AllView(Rc<All>);

impl AllView {
    pub fn new(key: DiffKey, source: Arc<dyn DiffSource>) -> Self {
        let inner = Inner {
            files: Vec::new(),
            is_known: false,
            more: 0,
            current: None,
            split: source.split(),
            is_collapsed: source.collapsed(),
            seen: 0,
            given: Given::default(),
        };
        Self(Rc::new(All {
            key,
            source,
            shared: Shared::new(Data::default()),
            inner: RefCell::new(inner),
            together: Together::new(ROOT),
            wake: RefCell::default(),
            line: Cell::new(0.),
            offset: Cell::new(0.),
            viewport: Cell::new(0.),
            across_most: Cell::new(0.),
            go: Cell::new(None),
            is_awaited: Cell::new(true),
        }))
    }
}

impl AllView {
    /// What a person sees of the tab, in a line: the files with their current difference and how many they have. For the
    /// tests.
    pub fn summary(&self) -> String {
        let inner = self.0.inner.borrow();
        if !inner.is_known {
            return "unknown".into();
        }
        let files = inner.files.iter().map(|file| {
            let of = file.core.inner.borrow();
            let state = match (&file.problem, file.is_read) {
                (_, false) => "reading".to_owned(),
                (Some(problem), _) => format!("{problem:?}"),
                (None, true) => {
                    let current = of.current.map(|current| (current + 1).to_string());
                    let current = current.unwrap_or_else(|| "-".into());
                    format!("{current}/{}", of.groups().len())
                }
            };
            let folded = if file.is_folded { " folded" } else { "" };
            format!("{} {state}{folded}", of.key.path)
        });
        files.collect::<Vec<_>>().join(", ")
    }
}

impl Drop for AllView {
    fn drop(&mut self) {
        self.0.shared.close();
    }
}

/// The place of a row: its file, and its row under the name of the file.
fn place(starts: &[usize], at: usize) -> Option<(usize, Option<usize>)> {
    let file = starts
        .partition_point(|start| *start <= at)
        .checked_sub(1)?;
    (file + 1 < starts.len()).then(|| (file, (at - starts[file]).checked_sub(1)))
}

impl Inner {
    /// The first row of each file, its name, and after the last one the count of all.
    fn starts(&self) -> Vec<usize> {
        let mut starts = vec![0];
        let mut at = 0;
        for file in &self.files {
            at += 1 + file.rows();
            starts.push(at);
        }
        starts
    }

    /// How many differences there are, and in how many files.
    fn count(&self) -> (usize, usize) {
        let differences = self
            .files
            .iter()
            .map(|file| file.core.inner.borrow().groups().len());
        (differences.sum(), self.files.len() + self.more)
    }

    fn find(&self, key: &DiffKey) -> Option<usize> {
        self.files.iter().position(|file| file.is(key))
    }

    /// The file and the line of a row, by which it is found again; no line for the name of a file.
    fn anchor(&self, row: usize) -> Option<(DiffKey, Option<Anchor>)> {
        let (file, row) = place(&self.starts(), row)?;
        let of = self.files[file].core.inner.borrow();
        Some((of.key.clone(), row.and_then(|row| of.rows.anchor(row))))
    }

    /// Where the row of an anchor is now.
    fn row_of(&self, (key, line): &(DiffKey, Option<Anchor>)) -> Option<usize> {
        let at = self.find(key)?;
        let file = &self.files[at];
        let line = line.filter(|_| !file.is_folded && file.has_rows());
        let of = file.core.inner.borrow();
        Some(self.starts()[at] + line.map_or(0, |line| 1 + of.rows.find(line)))
    }

    /// Marks the group a command is about, and no other one.
    fn set_current(&mut self, current: Option<(usize, usize)>) {
        self.current = current;
        for (at, file) in self.files.iter().enumerate() {
            let mut of = file.core.inner.borrow_mut();
            let group = current.filter(|(file, _)| *file == at);
            let group = group.map(|(_, group)| group);
            if of.current != group {
                (of.current, of.line) = (group, None);
                of.version += 1;
            }
        }
    }

    /// What the thread read of a file.
    fn show(&mut self, key: &DiffKey, read: Result<(Compared, Dress), Problem>) {
        let Some(file) = self.files.iter_mut().find(|file| file.is(key)) else {
            return;
        };
        file.is_read = true;
        match read {
            Ok((compared, dress)) => {
                let groups = compared.difference.groups().iter();
                let changed: usize = groups.map(|it| it.old.len().max(it.new.len())).sum();
                if !file.is_chosen {
                    file.is_folded = changed > LARGE;
                }
                file.problem = None;
                file.core.show_compared(compared);
                file.core.inner.borrow_mut().dress = Rc::new(dress);
            }
            Err(problem) => file.problem = Some(problem),
        }
        file.core.inner.borrow_mut().version += 1;
    }
}

impl All {
    fn take(&self) -> bool {
        // A revert or a jump of one of the files says why it failed.
        let is_said = {
            let inner = self.inner.borrow();
            let said = inner.files.iter().filter(|file| file.core.take());
            said.count() > 0
        };
        let is_pressed = self.take_the_pressed();
        let generation = self.shared.generation();
        if generation == self.inner.borrow().seen {
            return is_said || is_pressed;
        }
        let (list, read) = {
            let mut data = self.shared.data();
            (data.list.take(), std::mem::take(&mut data.read))
        };
        self.keeping_the_place(|inner| {
            inner.seen = generation;
            if let Some((list, more)) = list {
                self.list(inner, &list, more);
            }
            for (key, read) in read {
                inner.show(&key, read);
            }
        });
        self.go_to_the_awaited();
        true
    }

    /// The files of the list now: the ones that stay keep what they show.
    fn list(&self, inner: &mut Inner, list: &[DiffKey], more: usize) {
        let current = inner
            .current
            .map(|(file, group)| (inner.files[file].key(), group));
        let mut known = std::mem::take(&mut inner.files);
        let files = list.iter().map(|key| {
            if let Some(at) = known.iter().position(|file| file.is(key)) {
                return known.swap_remove(at);
            }
            let (source, together) = (self.source.clone(), self.together.clone());
            let core = Core::of(key.encode(), key.clone(), source, together);
            // Why a revert did not happen comes from a thread.
            if let Some(wake) = self.wake.borrow().clone() {
                core.shared.connect(wake);
            }
            {
                let mut of = core.inner.borrow_mut();
                of.given = inner.given.clone();
                of.is_annotated = false;
                (of.split, of.collapsed) = (inner.split, inner.is_collapsed);
            }
            File {
                core: Rc::new(core),
                is_folded: false,
                is_chosen: false,
                problem: None,
                is_read: false,
            }
        });
        let files: Vec<File> = files.collect();
        for file in &files {
            // The flags of a tab of a commit are read when it is drawn.
            file.core.inner.borrow_mut().version += 1;
        }
        inner.files = files;
        (inner.more, inner.is_known) = (more, true);
        // The file may have another place, or be gone.
        let current = current.and_then(|(key, group)| Some((inner.find(&key)?, group)));
        inner.set_current(current);
    }

    /// The group whose arrow or flag was pressed last is the current one.
    fn take_the_pressed(&self) -> bool {
        let Some((key, group)) = self.together.pressed.take() else {
            return false;
        };
        let mut inner = self.inner.borrow_mut();
        let current = inner.find(&key).map(|file| (file, group));
        inner.set_current(current);
        true
    }

    fn is_of_a_commit(&self) -> bool {
        self.key.for_commit && self.source.commit().is_some()
    }

    /// The row at the top; the one the next frame scrolls to is there already.
    fn top(&self) -> usize {
        let line = self.line.get();
        match self.go.get() {
            Some(row) => row,
            None if line > 0. => (self.offset.get() / line).round() as usize,
            None => 0,
        }
    }

    /// The file at the top.
    fn on_top(&self) -> usize {
        let starts = self.inner.borrow().starts();
        place(&starts, self.top()).map_or(0, |(file, _)| file)
    }

    /// Changes what the rows are made of; the line at the top stays there. The start of the list stays the start.
    fn keeping_the_place(&self, change: impl FnOnce(&mut Inner)) {
        let row = self.top();
        let mut inner = self.inner.borrow_mut();
        let anchor = if row > 0 { inner.anchor(row) } else { None };
        change(&mut inner);
        let now = anchor.and_then(|anchor| inner.row_of(&anchor));
        if let Some(now) = now.filter(|now| *now != row) {
            self.go.set(Some(now));
        }
    }

    /// The tab was opened from a file: it goes there once the files above it are read and there is enough under its name to
    /// put it at the top, unless the person went elsewhere meanwhile.
    fn go_to_the_awaited(&self) {
        let inner = self.inner.borrow();
        if !self.is_awaited.get() || !inner.is_known {
            return;
        }
        let awaited = inner.find(&self.key);
        let Some(at) = awaited.filter(|_| self.offset.get() <= 0. && inner.current.is_none())
        else {
            self.is_awaited.set(false);
            return;
        };
        let is_read = |files: &[File]| files.iter().all(|file| file.is_read);
        let starts = inner.starts();
        let under = (starts[inner.files.len()] - starts[at]) as f32 * self.line.get();
        let viewport = self.viewport.get();
        let is_enough = is_read(&inner.files) || viewport > 0. && under >= viewport;
        if is_enough && is_read(&inner.files[..=at]) {
            self.is_awaited.set(false);
            self.go.set(Some(starts[at]));
        }
    }

    /// The next difference, or the one before, through the files; round. Without a current one, from the file at the top.
    fn step(&self, forward: bool) {
        self.take_the_pressed();
        let top = self.on_top();
        let mut inner = self.inner.borrow_mut();
        let all: Vec<(usize, usize)> = inner
            .files
            .iter()
            .enumerate()
            .flat_map(|(at, file)| {
                let groups = file.core.inner.borrow().groups().len();
                (0..groups).map(move |group| (at, group))
            })
            .collect();
        if all.is_empty() {
            return;
        }
        let next = match (inner.current, forward) {
            (Some(now), true) => all.iter().position(|it| *it > now),
            (Some(now), false) => all.iter().rposition(|it| *it < now),
            (None, true) => all.iter().position(|(file, _)| *file >= top),
            (None, false) => all.iter().rposition(|(file, _)| *file < top),
        };
        let next = next.unwrap_or(if forward { 0 } else { all.len() - 1 });
        let (file, group) = all[next];
        inner.set_current(Some((file, group)));
        (inner.files[file].is_folded, inner.files[file].is_chosen) = (false, true);
        let row = inner.files[file].core.inner.borrow().rows.of_group(group);
        let row = inner.starts()[file] + 1 + row.unwrap_or_default();
        self.go.set(Some(row.saturating_sub(ABOVE)));
    }

    /// The next file, or the one before; what a command is about is there from now on.
    fn go_to_file(&self, forward: bool) {
        self.take_the_pressed();
        let top = self.on_top();
        let mut inner = self.inner.borrow_mut();
        let next = match forward {
            true => (top + 1).min(inner.files.len().saturating_sub(1)),
            false => top.saturating_sub(1),
        };
        inner.set_current(None);
        self.go.set(inner.starts().get(next).copied());
    }

    fn fold(&self, file: usize) {
        let mut inner = self.inner.borrow_mut();
        if let Some(file) = inner.files.get_mut(file) {
            file.is_folded = !file.is_folded;
            file.is_chosen = true;
        }
    }

    /// Folds every file, or opens them all when they are.
    fn fold_all(&self) {
        self.keeping_the_place(|inner| {
            let is_folded = inner.files.iter().any(|file| !file.is_folded);
            for file in &mut inner.files {
                (file.is_folded, file.is_chosen) = (is_folded, true);
            }
        });
    }

    /// The file a command is about: the one of the current difference, or the one at the top.
    fn of_the_command(&self) -> Option<Rc<Core>> {
        self.take_the_pressed();
        let top = self.on_top();
        let inner = self.inner.borrow();
        let at = inner.current.map_or(top, |(file, _)| file);
        inner.files.get(at).map(|file| file.core.clone())
    }

    fn move_across(&self, points: f32) {
        let now = -self.together.across.get()[0];
        let to = (now + points).clamp(0., self.across_most.get());
        self.together.across.set([-to, 0.]);
    }

    fn scroll_by(&self, points: f32) {
        let line = self.line.get();
        if line > 0. {
            let to = (self.offset.get() + points).max(0.) / line;
            self.go.set(Some(to.round() as usize));
        }
    }
}

type News<'a> = Pin<Box<dyn Future<Output = u64> + Send + 'a>>;

/// Reads the list and its files until the view is gone: all of them, then the ones that changed. The list of a tab of a
/// commit follows the window Commit.
fn read_all(
    shared: &Shared<Data>,
    source: &dyn DiffSource,
    key: &DiffKey,
    colors: Option<CodeColors>,
) {
    let commit = source.commit().filter(|_| key.for_commit);
    // What was read of each file, by the last change of it then.
    let mut known: HashMap<DiffKey, (Watch, Option<u64>)> = HashMap::new();
    let paths = |key: &DiffKey| [Some(key.path.clone()), key.old_path.clone()];
    loop {
        let heard = commit.as_ref().map_or(0, |commit| commit.signal().seen());
        let Some(list) = shared.wait_while(source.files(key)) else {
            return;
        };
        let mut list = list.unwrap_or_else(|| vec![key.clone()]);
        let more = list.len().saturating_sub(MOST);
        list.truncate(MOST);
        known.retain(|key, _| list.contains(key));
        let watch = source
            .changes()
            .watch(list.iter().flat_map(paths).flatten().collect());
        // What changes from here on is read in the next round.
        let seen = watch.seen();
        shared.change(|data| data.list = Some((list.clone(), more)));
        for key in list {
            let (watch, read_at) = known.entry(key.clone()).or_insert_with(|| {
                let watch = source
                    .changes()
                    .watch(paths(&key).into_iter().flatten().collect());
                (watch, None)
            });
            let now = watch.seen();
            if *read_at == Some(now) {
                continue;
            }
            let options = source.options();
            let Some(read) = shared.wait_while(source.read(&key)) else {
                return;
            };
            *read_at = Some(now);
            let read = read.map(|sides| {
                let compared = Compared::of(sides, options);
                let dress = Dress::of(&compared, colors);
                (compared, dress)
            });
            shared.change(|data| data.read.push((key, read)));
        }
        let chosen: News<'_> = match &commit {
            Some(commit) => Box::pin(commit.signal().after(heard)),
            None => Box::pin(std::future::pending()),
        };
        if shared
            .wait_while(first_of(watch.after(seen), chosen))
            .is_none()
        {
            return;
        }
    }
}

impl NativeView for AllView {
    fn title(&self) -> String {
        self.0.inner.borrow().given.text("all-diffs.title")
    }

    fn view(&self, look: &Look) -> El {
        view(&self.0, look)
    }

    fn poll(&self, _now: f64) -> bool {
        self.0.take()
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        let all = &self.0;
        match command {
            NEXT_DIFFERENCE => all.step(true),
            PREVIOUS_DIFFERENCE => all.step(false),
            NEXT_FILE => all.go_to_file(true),
            PREVIOUS_FILE => all.go_to_file(false),
            FOLD_FILES => all.fold_all(),
            TOGGLE_DIFF_LAYOUT => all.keeping_the_place(|inner| {
                inner.split = !inner.split;
                all.source.set_split(inner.split);
                for file in &inner.files {
                    file.core.keeping_the_place(|of| of.split = inner.split);
                }
            }),
            COLLAPSE_UNCHANGED => all.keeping_the_place(|inner| {
                inner.is_collapsed = !inner.is_collapsed;
                all.source.set_collapsed(inner.is_collapsed);
                for file in &inner.files {
                    file.core.keeping_the_place(|of| {
                        of.collapsed = inner.is_collapsed;
                        of.opened.clear();
                    });
                }
            }),
            BY_LINES if all.is_of_a_commit() => {
                let by_lines = !all.source.by_lines();
                all.source.set_by_lines(by_lines);
                for file in &all.inner.borrow().files {
                    let mut of = file.core.inner.borrow_mut();
                    (of.by_lines, of.line) = (by_lines, None);
                    of.version += 1;
                }
            }
            REVERT_DIFFERENCE => {
                if let Some(core) = all.of_the_command() {
                    core.revert_current();
                }
            }
            JUMP_TO_SOURCE => {
                if let Some(core) = all.of_the_command() {
                    core.jump_to_source();
                }
            }
            SHOW_ONE => {
                let key = all
                    .of_the_command()
                    .map(|core| core.inner.borrow().key.clone());
                if let Some(key) = key {
                    return all.source.open_one(&key);
                }
            }
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        let all = &self.0;
        *all.wake.borrow_mut() = Some(wake.clone());
        all.shared.connect(wake);
        let colors = all.inner.borrow().given.host.clone();
        let colors = colors.map(|host| host.code_colors());
        let (shared, source, key) = (all.shared.clone(), all.source.clone(), all.key.clone());
        thread::Builder::new()
            .name("git.view.all-diffs".into())
            .spawn(move || read_all(&shared, &*source, &key, colors))
            .expect("a thread for the differences");
    }

    fn texts(&self, texts: Texts) {
        self.0.inner.borrow_mut().given.texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.0.inner.borrow_mut().given.host = Some(host);
    }

    fn shown(&self) {
        // Where it was when it was in sight.
        self.0.go.set(Some(self.0.top()));
    }

    fn settle(&self, tx: &mut Tx) {
        let line = self.0.line.get();
        if line > 0.
            && let Some(row) = self.0.go.take()
        {
            let y = row as f32 * line;
            self.0.offset.set(y);
            tx.scroll_to_y(BODY, y);
        }
    }

    fn focus_key(&self) -> Option<String> {
        Some(ROOT.into())
    }
}

/// A row of the list.
#[derive(Clone)]
enum Shown {
    /// The name of a file.
    Name(usize),
    /// A word instead of the rows of a file.
    Word(String),
    Row(Rc<Drawing>, usize),
}

fn view(all: &Rc<All>, look: &Look) -> El {
    all.line.set(look.code_line);
    let inner = all.inner.borrow();
    let given = &inner.given;
    let keys = all.clone();
    let root = col()
        .key(ROOT)
        .role("region")
        .label(given.text("all-diffs.title"))
        .focusable(true)
        .no_focus_ring()
        .w_full()
        .h_full()
        .min_h(0.)
        .fill(look.editor_card())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .on_key_any(move |event: &KeyEvent, _: &mut Tx| on_key(&keys, event))
        .child(bar(all, &inner, look));
    let root = match all.is_of_a_commit() {
        true => root.key_context(OF_A_COMMIT),
        false => root,
    };
    if !inner.is_known || inner.files.is_empty() {
        let words = match inner.is_known {
            true => "all-diffs.none",
            false => "diff.loading",
        };
        let words = text(given.text(words)).key(SAYS).role("status");
        return root.child(words.color(look.muted()).padding(16.));
    }
    root.child(body(all, &inner, look).grow(1.).min_h(0.))
}

fn on_key(all: &Rc<All>, event: &KeyEvent) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let (line, page) = (all.line.get(), all.viewport.get());
    match &event.key {
        Key::Up => all.scroll_by(-line),
        Key::Down => all.scroll_by(line),
        Key::PageUp => all.scroll_by(line - page),
        Key::PageDown => all.scroll_by(page - line),
        Key::Home => all.go.set(Some(0)),
        Key::End => all.go.set(all.inner.borrow().starts().last().copied()),
        Key::Left => all.move_across(-STEP_ACROSS),
        Key::Right => all.move_across(STEP_ACROSS),
        _ => return false,
    }
    true
}

fn bar(all: &All, inner: &Inner, look: &Look) -> El {
    let given = &inner.given;
    let (differences, files) = inner.count();
    let count = Message::new("all-diffs.count")
        .with("files", files.to_string())
        .with("differences", differences.to_string());
    let button = |command: &'static str, title: &str, is_on: bool| {
        let title = given.text(title);
        let run = given.clone();
        let press = TxHandler::any(move |tx: &mut Tx| {
            tx.focus(ROOT, false);
            run.run(command);
        });
        let button = webcyclone_view_api::controls::button(
            command,
            title.clone(),
            webcyclone_view_api::controls::Face::Plain,
            look,
            press,
        );
        let button = webcyclone_view_api::controls::small(button)
            .help(given.tooltip(&title, command))
            .keyboard_focus_only()
            .preserve_focus_on_press(true);
        match is_on {
            true => button.fill(look.button_on()),
            false => button,
        }
    };
    let by_lines = all.is_of_a_commit().then(|| {
        let is_on = all.source.by_lines();
        button(BY_LINES, "commands.diff-by-lines", is_on)
    });
    let more = (inner.more > 0).then(|| {
        let more = Message::new("all-diffs.more").with("count", inner.more.to_string());
        small(given.message(&more), look.color(ColorRole::Warning)).key("git-all-diffs-more")
    });
    row()
        .key("git-all-diffs-bar")
        .role("toolbar")
        .label(given.text("all-diffs.title"))
        .w_full()
        .h(BAR)
        .px(8.)
        .gap(6.)
        .center_y()
        .clip_x()
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([0., 0., 1., 0.], look.border())
        .child(button(
            PREVIOUS_DIFFERENCE,
            "commands.previous-difference",
            false,
        ))
        .child(button(NEXT_DIFFERENCE, "commands.next-difference", false))
        .child(button(FOLD_FILES, "all-diffs.fold", false))
        .child(button(
            COLLAPSE_UNCHANGED,
            "commands.diff-collapse-unchanged",
            inner.is_collapsed,
        ))
        .child(button(TOGGLE_DIFF_LAYOUT, "diff.layout.split", inner.split))
        .children(by_lines)
        .child(el().grow(1.))
        .children(more)
        .child(
            small(given.message(&count), look.muted())
                .key("git-all-diffs-count")
                .role("status")
                .nowrap(),
        )
}

fn body(all: &Rc<All>, inner: &Inner, look: &Look) -> El {
    let given = &inner.given;
    let starts = Rc::new(inner.starts());
    let count = starts.last().copied().unwrap_or(0);
    // The numbers of all the files have one width.
    let digits = inner.files.iter().filter_map(|file| {
        let of = file.core.inner.borrow();
        let difference = &of.compared()?.difference;
        let lines = difference
            .line_count(true)
            .max(difference.line_count(false));
        Some(lines.max(1).ilog10() as usize + 1)
    });
    let digits = digits.max().unwrap_or(1);
    let mut widest = 0_f32;
    let shown: Vec<Result<Rc<Drawing>, String>> = inner
        .files
        .iter()
        .map(|file| {
            if file.is_folded {
                return Err(String::new());
            }
            let of = file.core.inner.borrow();
            let word = |key: &str| Err(given.text(key));
            let Some(compared) = of.compared().filter(|_| file.problem.is_none()) else {
                return match (&file.problem, file.is_read) {
                    (None, _) | (_, false) => word("diff.loading"),
                    (Some(problem), true) => Err(given.message(&draw::said_of(problem))),
                };
            };
            if compared.difference.is_binary() {
                return word("diff.binary");
            }
            if compared.difference.groups().is_empty() {
                return word(match compared.difference.exact().is_empty() {
                    true => "diff.identical",
                    false => "diff.only-ignored",
                });
            }
            let drawing = draw::drawing_of(&file.core, &of, compared, look, digits);
            widest = widest.max(drawing.width_of_the_code());
            Ok(drawing)
        })
        .collect();
    let version: Vec<(u64, bool, bool, usize)> = inner
        .files
        .iter()
        .map(|file| {
            let of = file.core.inner.borrow();
            (of.version, file.is_folded, file.is_read, file.rows())
        })
        .collect();
    let version = (
        version,
        (look.id.clone(), look.dark),
        look.code_line.to_bits(),
    );
    let line = look.code_line;
    let (names, places) = (all.clone(), starts.clone());
    let (given, row_look) = (given.clone(), look.clone());
    let of_row = move |at: usize| -> Option<Shown> {
        let (file, row) = place(&places, at)?;
        Some(match (row, &shown[file]) {
            (None, _) => Shown::Name(file),
            (Some(row), Ok(drawing)) => Shown::Row(drawing.clone(), row),
            (Some(_), Err(word)) => Shown::Word(word.clone()),
        })
    };
    let rows = col()
        .key("git-all-diffs-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows_erased(
            count,
            line,
            {
                let starts = starts.clone();
                move |_, at| match place(&starts, at) {
                    Some((file, row)) => Cow::Owned(row_key(file, row.map_or(0, |row| row + 1))),
                    None => Cow::Borrowed("none"),
                }
            },
            move |_, at| {
                let shown = match of_row(at) {
                    // The key of the row itself is the list's.
                    Some(Shown::Name(file)) => {
                        row().child(name(&names, file, &given, &row_look).grow(1.).h_full())
                    }
                    Some(Shown::Word(word)) => row()
                        .px(16.)
                        .center_y()
                        .child(small(word, row_look.muted()).role("status")),
                    Some(Shown::Row(drawing, row)) => draw::whole_row(&drawing, row),
                    None => el(),
                };
                shown.h(line).w_full()
            },
        )
        .virtual_rows_version(version);
    let (scrolled, wheel, measured) = (all.clone(), all.clone(), all.clone());
    let split = inner.split;
    let viewport = col()
        .key(BODY)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |at| {
            scrolled.offset.set(at.offset[1]);
            scrolled.viewport.set(at.viewport[1]);
        })
        .on_wheel_any(move |event: WheelEvent, tx: &mut Tx| {
            if event.dx.abs() <= event.dy.abs() {
                return false;
            }
            wheel.move_across(-event.dx);
            tx.live_only();
            true
        })
        .on_layout_any(move |[_, _, width, _], _: &mut Tx| {
            // About as wide as a side is: the lanes between the sides are the same in every file.
            let side = if split { width / 2. - 80. } else { width - 80. };
            measured.across_most.set((widest - side).max(0.));
            measured.move_across(0.);
        })
        .child(rows);
    col()
        .w_full()
        .child(inner.given.scroll_bar(viewport, false, look))
}

/// The name of a file: a press folds its difference or opens it, two presses open the file in a tab of its own.
fn name(all: &Rc<All>, at: usize, given: &Given, look: &Look) -> El {
    let inner = all.inner.borrow();
    let Some(file) = inner.files.get(at) else {
        return el();
    };
    let of = file.core.inner.borrow();
    let groups = of.groups().iter();
    let (removed, added) = groups.fold((0, 0), |(old, new), group| {
        (old + group.old.len(), new + group.new.len())
    });
    let path = of.key.path.clone();
    let arrow = match file.is_folded {
        true => Glyph::Collapsed,
        false => Glyph::Expanded,
    };
    let pressed = all.clone();
    let title = Message::new("all-diffs.file")
        .with("path", path.as_str())
        .with("added", added.to_string())
        .with("removed", removed.to_string());
    let note = of.note.clone().map(|note| {
        small(note, look.color(ColorRole::Error))
            .role("alert")
            .truncate()
            .shrink()
    });
    row()
        .key(file_key(&path))
        .role("button")
        .label(given.message(&title))
        .expanded(!file.is_folded)
        .px(8.)
        .gap(6.)
        .center_y()
        .fill(look.color(ColorRole::TabBarBackground))
        .border_sides([1., 0., 1., 0.], look.border())
        .hover(look.hover())
        .child(
            given
                .glyph_of(arrow, SMALL_PICTURE, look, Some(look.muted()))
                .a11y_hidden(),
        )
        .child(
            given
                .icon(&Icon::File(path.clone()), look, None)
                .a11y_hidden(),
        )
        .child(small(path, look.text()).truncate().shrink())
        .child(small(format!("+{added}"), look.color(ColorRole::Success)))
        .child(small(
            format!("\u{2212}{removed}"),
            look.color(ColorRole::Error),
        ))
        .children(note)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            tx.focus(ROOT, false);
            pressed.fold(at);
            if tx.press_clicks() == 2 {
                let inner = pressed.inner.borrow();
                if let Some(file) = inner.files.get(at) {
                    let key = file.core.inner.borrow().key.clone();
                    let _ = pressed.source.open_one(&key);
                }
            }
        }))
}
