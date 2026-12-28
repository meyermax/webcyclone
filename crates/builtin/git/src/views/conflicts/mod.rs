//! The window Conflicts (G20, GT-150, docs/decisions/0198): a tab of the editors with the files that have conflicts, what
//! each side did to them, and the ways out — one side for whole files, the merge of a file, and the operation that waits:
//! Continue, Skip Commit, Abort. It opens by itself when an operation stops with conflicts and closes when it is over.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    rc::Rc,
    sync::Arc,
    thread,
};

use rune::{El, Key, KeyEvent, TextStyle, Tx, TxHandler, Waker, col, el, row, text};
use webcyclone_plugin_api::{
    commands::Argument, errors::ApiError, icons::Icon, texts::Message, themes::ColorRole,
};
use webcyclone_view_api::{
    Look, NativeView, NativeViews, Says as _, Texts, UI_TEXT_SIZE, ViewHost,
    controls::{self, Face},
    not_open,
};

use super::{
    parts::{Given, bar_height, separator, small},
    rows::{self, List, Place},
    shared::Shared,
};
use crate::{
    conflicts::{ABORT, CONTINUE, SKIP},
    diff::Problem,
    merge::{
        Conflict, Conflicts, Did, MergeSource, Side,
        commands::{ACCEPT_THEIRS, ACCEPT_YOURS, CONFLICTS_VIEW, GROUP, MERGE_FILE},
    },
    repository::Operation as InProgress,
};

#[cfg(test)]
mod tests;

/// The key of the tab, and of the list of the files.
pub const ROOT: &str = "git-conflicts";
pub const FILES: &str = "git-conflicts-files";
/// The key of what the tab says over the list.
pub const SAYS: &str = "git-conflicts-says";

const BAR: f32 = 40.;
const HEADER: f32 = 24.;
/// The columns of what the sides did.
const SIDE: f32 = 110.;

/// The key of the row of a file.
pub fn file_key(path: &str) -> String {
    rows::escaped("conflict", path)
}

/// The key of the row of a directory.
pub fn directory_key(path: &str) -> String {
    rows::escaped("conflict-directory", path)
}

pub fn add_conflicts_with(views: &mut NativeViews, source: Arc<dyn MergeSource>) {
    NativeViews::add(views, CONFLICTS_VIEW, move |_: &str| {
        Box::new(ConflictsView::new(source.clone())) as Box<dyn NativeView>
    });
}

struct Data {
    read: Option<Result<Conflicts, Problem>>,
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    /// A directory with the files under it.
    Directory(String),
    /// The place of a file among the ones with conflicts.
    File(usize),
}

struct Inner {
    /// `None` until the first reading.
    now: Option<Result<Conflicts, Problem>>,
    lines: Rc<Vec<Line>>,
    is_grouped: bool,
    /// The paths that are selected, and the one the next arrow starts from.
    selected: BTreeSet<String>,
    at: Option<String>,
    note: Option<String>,
    seen: u64,
    given: Given,
}

struct Core {
    source: Arc<dyn MergeSource>,
    shared: Arc<Shared<Data>>,
    inner: RefCell<Inner>,
    place: Rc<Place>,
    /// The tab had files or an operation that waited: when both are gone, it goes too.
    had_any: Cell<bool>,
}

pub struct ConflictsView(Rc<Core>);

impl ConflictsView {
    pub fn new(source: Arc<dyn MergeSource>) -> Self {
        let inner = Inner {
            now: None,
            lines: Rc::default(),
            is_grouped: false,
            selected: BTreeSet::new(),
            at: None,
            note: None,
            seen: 0,
            given: Given::default(),
        };
        Self(Rc::new(Core {
            source,
            shared: Shared::new(Data { read: None }),
            inner: RefCell::new(inner),
            place: Rc::default(),
            had_any: Cell::new(false),
        }))
    }
}

impl Drop for ConflictsView {
    fn drop(&mut self) {
        self.0.shared.close();
    }
}

impl Inner {
    fn files(&self) -> &[Conflict] {
        match &self.now {
            Some(Ok(conflicts)) => &conflicts.files,
            _ => &[],
        }
    }

    fn waits(&self) -> Option<InProgress> {
        match &self.now {
            Some(Ok(conflicts)) => conflicts.waits,
            _ => None,
        }
    }

    fn lay_out(&mut self) {
        let files = self.files();
        let mut lines = Vec::new();
        let mut last = None;
        // In the order of the index, where the files of a directory are together but for the ones under it.
        let mut order: Vec<usize> = (0..files.len()).collect();
        if self.is_grouped {
            order.sort_by_key(|at| (directory(&files[*at].path), *at));
        }
        for at in order {
            let of = directory(&files[at].path);
            if self.is_grouped && last != Some(of) {
                lines.push(Line::Directory(of.to_owned()));
                last = Some(of);
            }
            lines.push(Line::File(at));
        }
        self.lines = Rc::new(lines);
    }

    /// The files that are selected; the first one when none is.
    fn chosen(&self) -> Vec<Conflict> {
        let files = self.files();
        let chosen = files
            .iter()
            .filter(|file| self.selected.contains(&file.path));
        let chosen: Vec<Conflict> = chosen.cloned().collect();
        match chosen.is_empty() {
            true => files.first().cloned().into_iter().collect(),
            false => chosen,
        }
    }

    /// The paths in the order of the list.
    fn order(&self) -> Vec<&str> {
        let files = self.files();
        let lines = self.lines.iter().filter_map(|line| match line {
            Line::File(at) => Some(files[*at].path.as_str()),
            Line::Directory(_) => None,
        });
        lines.collect()
    }

    /// Selects a file: alone, with the ones from the last one to it, or besides the others.
    fn select(&mut self, path: &str, range: bool, besides: bool) {
        if range && let Some(from) = self.at.clone() {
            let order = self.order();
            let place = |of: &str| order.iter().position(|path| *path == of);
            if let (Some(from), Some(to)) = (place(&from), place(path)) {
                let between = order[from.min(to)..=from.max(to)].iter();
                self.selected = between.map(|path| (*path).to_owned()).collect();
                return;
            }
        }
        if !besides {
            self.selected.clear();
        }
        if !besides || !self.selected.remove(path) {
            self.selected.insert(path.to_owned());
        }
        self.at = Some(path.to_owned());
    }
}

/// The directory of a path, empty for one at the root.
fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

impl Core {
    fn take(&self) -> bool {
        let generation = self.shared.generation();
        if generation == self.inner.borrow().seen {
            return false;
        }
        let read = self.shared.data().read.take();
        let mut inner = self.inner.borrow_mut();
        inner.seen = generation;
        if let Some(read) = read {
            inner.now = Some(read);
            inner.lay_out();
            let paths: BTreeSet<String> =
                inner.files().iter().map(|file| file.path.clone()).collect();
            inner.selected.retain(|path| paths.contains(path));
            inner.at.take_if(|path| !paths.contains(path.as_str()));
            if inner.selected.is_empty()
                && let Some(first) = inner.order().first().map(|path| (*path).to_owned())
            {
                inner.select(&first, false, false);
            }
            let has_any = !inner.files().is_empty() || inner.waits().is_some();
            let is_read = matches!(inner.now, Some(Ok(_)));
            if is_read && !has_any && self.had_any.get() {
                let _ = self.source.close_window();
            }
            self.had_any.set(self.had_any.get() || has_any);
        }
        true
    }

    fn accept(&self, side: Side) {
        let paths: Vec<String> = {
            let chosen = self.inner.borrow().chosen().into_iter();
            chosen.map(|file| file.path).collect()
        };
        if !paths.is_empty() {
            self.said(self.source.accept(paths, side));
        }
    }

    /// The merge of the first file that is selected; a file that a side deleted has nothing to merge.
    fn merge(&self) {
        let chosen = self.inner.borrow().chosen();
        if let Some(file) = chosen.iter().find(|file| file.has_texts()) {
            self.said(self.source.merge(&file.path));
        }
    }

    fn said(&self, done: Result<(), ApiError>) {
        self.inner.borrow_mut().note = done.err().map(|error| error.message);
    }

    fn step(&self, down: bool, range: bool) {
        let mut inner = self.inner.borrow_mut();
        let order: Vec<String> = inner.order().into_iter().map(str::to_owned).collect();
        // With Shift the selection goes on from its other end.
        let from = match range {
            true => {
                let ends = |path: &&String| inner.selected.contains(*path);
                let at = inner.at.clone();
                let mut ends = order.iter().filter(ends);
                let (first, last) = (ends.next(), ends.next_back());
                match last {
                    Some(last) if Some(last) != at.as_ref() => Some(last.clone()),
                    _ => first.cloned(),
                }
            }
            false => inner.at.clone(),
        };
        let place = from.and_then(|from| order.iter().position(|path| *path == from));
        let next = match (place, down) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(order.len().saturating_sub(1)),
            (Some(at), false) => at.saturating_sub(1),
        };
        if let Some(path) = order.get(next) {
            inner.select(path, range, false);
            let files = inner.files();
            let row = inner
                .lines
                .iter()
                .position(|line| matches!(line, Line::File(at) if files[*at].path == *path));
            if let Some(row) = row {
                self.place.show(row);
            }
        }
    }
}

impl NativeView for ConflictsView {
    fn title(&self) -> String {
        self.0.inner.borrow().given.text("conflicts.title")
    }

    fn view(&self, look: &Look) -> El {
        view(&self.0, look)
    }

    fn poll(&self, _now: f64) -> bool {
        self.0.take()
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        let core = &self.0;
        match command {
            ACCEPT_YOURS => core.accept(Side::Yours),
            ACCEPT_THEIRS => core.accept(Side::Theirs),
            MERGE_FILE => core.merge(),
            GROUP => {
                let mut inner = core.inner.borrow_mut();
                inner.is_grouped = !inner.is_grouped;
                inner.lay_out();
            }
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn connect(&self, wake: Waker) {
        self.0.shared.connect(wake);
        let (shared, source) = (self.0.shared.clone(), self.0.source.clone());
        thread::Builder::new()
            .name("git.view.conflicts".into())
            .spawn(move || {
                let watch = source.changes().watch(Vec::new());
                loop {
                    let seen = watch.seen();
                    let Some(read) = shared.wait_while(source.conflicts()) else {
                        return;
                    };
                    shared.change(|data| data.read = Some(read));
                    if shared.wait_while(watch.after(seen)).is_none() {
                        return;
                    }
                }
            })
            .expect("a thread for the conflicts");
    }

    fn texts(&self, texts: Texts) {
        self.0.inner.borrow_mut().given.texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.0.inner.borrow_mut().given.host = Some(host);
    }

    fn shown(&self) {
        self.0.place.come_back();
    }

    fn settle(&self, tx: &mut Tx) {
        self.0.place.settle(FILES, tx);
    }

    fn focus_key(&self) -> Option<String> {
        Some(FILES.into())
    }
}

/// What waits, in the words of the person.
fn waits(operation: Option<InProgress>) -> &'static str {
    match operation {
        Some(InProgress::Merge) => "conflicts.of.merge",
        Some(InProgress::Rebase) => "conflicts.of.rebase",
        Some(InProgress::CherryPick) => "conflicts.of.cherry-pick",
        Some(InProgress::Revert) => "conflicts.of.revert",
        Some(InProgress::ApplyMailbox) => "conflicts.of.am",
        Some(InProgress::Bisect) | None => "conflicts.of.stash",
    }
}

fn view(core: &Rc<Core>, look: &Look) -> El {
    let inner = core.inner.borrow();
    let given = &inner.given;
    let says = match &inner.now {
        None => given.text("conflicts.loading"),
        Some(Err(problem)) => {
            let reason = match problem {
                Problem::Unreadable(reason) => reason.clone(),
                Problem::NoRepository => given.text("diff.problem.no-repository"),
                other => format!("{other:?}"),
            };
            given.message(&Message::new("conflicts.problem").with("reason", reason))
        }
        Some(Ok(conflicts)) => {
            let of = given.text(waits(conflicts.waits));
            let key = match conflicts.files.len() {
                0 => "conflicts.none",
                1 => "conflicts.one",
                _ => "conflicts.many",
            };
            let count = conflicts.files.len().to_string();
            given.message(&Message::new(key).with("count", count).with("operation", of))
        }
    };
    let mut root = col()
        .key(ROOT)
        .role("region")
        .label(given.text("conflicts.title"))
        .w_full()
        .h_full()
        .min_h(0.)
        .fill(look.editor_card())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .child(
            row().w_full().px(12.).pt(12.).child(
                text(says)
                    .key(SAYS)
                    .role("status")
                    .color(look.text())
                    .wrap_anywhere(),
            ),
        );
    if let Some(note) = &inner.note {
        let note = small(note.clone(), look.color(ColorRole::Error));
        root = root.child(
            note.key("git-conflicts-note")
                .role("alert")
                .px(12.)
                .wrap_anywhere(),
        );
    }
    root.child(bar(core, &inner, look))
        .child(header(given, look))
        .child(files(core, &inner, look))
}

/// The buttons: what becomes of the files that are selected, and of the operation that waits.
fn bar(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let given = &inner.given;
    let has_files = !inner.files().is_empty();
    let button = |command: &'static str, title: &str, face: Face, enabled: bool| {
        let label = given.text(title);
        let help = given.tooltip(&label, command);
        let press = {
            let given = given.clone();
            TxHandler::any(move |tx: &mut Tx| {
                tx.focus(FILES, false);
                given.run(command);
            })
        };
        let button = match enabled {
            true => controls::button(command, label, face, look, press)
                .keyboard_focus_only()
                .preserve_focus_on_press(true),
            false => controls::idle_button(command, label, face, look),
        };
        controls::small(button).help(help)
    };
    let can_merge = inner.chosen().iter().any(Conflict::has_texts);
    let mut bar = row()
        .key("git-conflicts-bar")
        .role("toolbar")
        .label(given.text("conflicts.title"))
        .w_full()
        .h(bar_height(look, BAR))
        .px(12.)
        .gap(8.)
        .center_y()
        .child(button(
            MERGE_FILE,
            "commands.conflicts-merge",
            Face::Main,
            can_merge,
        ))
        .child(button(
            ACCEPT_YOURS,
            "commands.conflicts-accept-yours",
            Face::Plain,
            has_files,
        ))
        .child(button(
            ACCEPT_THEIRS,
            "commands.conflicts-accept-theirs",
            Face::Plain,
            has_files,
        ))
        .child(separator(look));
    let grouped = {
        let core = core.clone();
        row()
            .key(GROUP)
            .role("checkbox")
            .label(given.text("conflicts.group"))
            .says_checked(inner.is_grouped)
            .gap(6.)
            .center_y()
            .child(super::parts::flag(
                given,
                match inner.is_grouped {
                    true => crate::commit::Check::Checked,
                    false => crate::commit::Check::Unchecked,
                },
                true,
                super::parts::BOX,
                look,
            ))
            .child(small(given.text("conflicts.group"), look.text()).a11y_hidden())
            .on_press(TxHandler::any(move |_: &mut Tx| {
                let mut inner = core.inner.borrow_mut();
                inner.is_grouped = !inner.is_grouped;
                inner.lay_out();
            }))
    };
    bar = bar.child(grouped).child(el().grow(1.));
    let Some(operation) = inner.waits() else {
        return bar;
    };
    if !matches!(operation, InProgress::Merge | InProgress::Bisect) {
        bar = bar.child(button(SKIP, "commands.skip-commit", Face::Plain, true));
    }
    bar.child(button(ABORT, "conflicts.abort", Face::Plain, true))
        .child(button(
            CONTINUE,
            "conflicts.continue",
            Face::Main,
            !has_files,
        ))
}

fn header(given: &Given, look: &Look) -> El {
    let cell = |key: &str| small(given.text(key), look.muted());
    row()
        .w_full()
        .h(HEADER)
        .px(12.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(cell("conflicts.name").grow(1.))
        .child(cell("conflicts.yours").w(SIDE))
        .child(cell("conflicts.theirs").w(SIDE))
}

fn files(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let given = inner.given.clone();
    let list = List {
        key: FILES,
        role: "list",
        label: given.text("conflicts.files"),
        contexts: Vec::new(),
        place: &core.place,
        look,
    };
    let version = {
        let mut hasher = DefaultHasher::new();
        (inner.seen, inner.is_grouped, &inner.selected).hash(&mut hasher);
        (look.id.clone(), look.dark, hasher.finish())
    };
    let (lines, files) = (inner.lines.clone(), Rc::new(inner.files().to_vec()));
    let selected = Rc::new(inner.selected.clone());
    let keys = {
        let (lines, files) = (lines.clone(), files.clone());
        move |at: usize| match &lines[at] {
            Line::Directory(path) => directory_key(path),
            Line::File(file) => file_key(&files[*file].path),
        }
    };
    let (is_grouped, rows_core, on_key) = (inner.is_grouped, core.clone(), core.clone());
    let look = look.clone();
    let count = lines.len();
    let build = move |at: usize, focused: bool| match &lines[at] {
        Line::Directory(path) => {
            let name = match path.is_empty() {
                true => given.text("conflicts.root"),
                false => path.clone(),
            };
            rows::Row {
                spoken: name.clone(),
                label: name,
                color: look.muted(),
                icon: Some(Icon::Directory),
                ..rows::Row::default()
            }
            .draw(&given, &look, focused)
        }
        Line::File(file) => {
            let file = &files[*file];
            let is_selected = selected.contains(&file.path);
            file_row(
                &rows_core,
                file,
                is_grouped,
                (is_selected, focused),
                &given,
                &look,
            )
        }
    };
    list.draw(count, keys, build, version, move |event, _| {
        pressed(&on_key, event)
    })
}

/// A file: its name with its directory, and what each side did.
fn file_row(
    core: &Rc<Core>,
    file: &Conflict,
    is_grouped: bool,
    (selected, focused): (bool, bool),
    given: &Given,
    look: &Look,
) -> El {
    let word = |did: Did| {
        given.text(match did {
            Did::Modified => "conflicts.did.modified",
            Did::Added => "conflicts.did.added",
            Did::Deleted => "conflicts.did.deleted",
        })
    };
    let color = |did: Did| match did {
        Did::Modified => look.color(ColorRole::VcsModified),
        Did::Added => look.color(ColorRole::VcsAdded),
        Did::Deleted => look.color(ColorRole::VcsDeleted),
    };
    let name = file.path.rsplit('/').next().unwrap_or(&file.path);
    let directory = directory(&file.path);
    let spoken = Message::new("conflicts.spoken")
        .with("path", file.path.as_str())
        .with("yours", word(file.yours))
        .with("theirs", word(file.theirs));
    let shown = rows::Row {
        spoken: given.message(&spoken),
        depth: usize::from(is_grouped),
        icon: Some(Icon::File(file.path.clone())),
        label: name.to_owned(),
        color: look.color(ColorRole::VcsConflicted),
        detail: (!is_grouped && !directory.is_empty()).then(|| directory.to_owned()),
        selected,
        ..rows::Row::default()
    };
    let cell = |did: Did| {
        small(word(did), color(did))
            .w(SIDE)
            .shrink_by(0.)
            .a11y_hidden()
    };
    let (core, path) = (core.clone(), file.path.clone());
    shown
        .draw(given, look, focused)
        .child(cell(file.yours))
        .child(cell(file.theirs))
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            tx.focus(FILES, false);
            let mods = tx.mods();
            let is_twice = tx.press_clicks() == 2;
            let is_alone = !mods.shift && !mods.cmd && !mods.ctrl;
            core.inner
                .borrow_mut()
                .select(&path, mods.shift, mods.cmd || mods.ctrl);
            if is_twice && is_alone {
                core.merge();
            }
        }))
}

fn pressed(core: &Rc<Core>, event: &KeyEvent) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    match &event.key {
        Key::Up => core.step(false, event.mods.shift),
        Key::Down => core.step(true, event.mods.shift),
        Key::Enter => core.merge(),
        _ => return false,
    }
    true
}
