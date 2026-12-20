//! The tab of a difference (GIT-3): the view of gpui-kit (`Diff`) on a patch that the plugin writes, in two
//! columns or in one, with the groups to go through and to revert (docs/decisions/0050, 0056).
//!
//! Nothing here waits (AR-4): the factory makes the view with an empty state at once; the sides are read
//! through the source (git on a thread of the plugin, the documents of the core), the comparison, the patch
//! and its parsing run in the background, the highlighting in the background of gpui-kit; the main thread
//! only puts the files into the state and draws. A change of a side reads them again, and a reading that a
//! newer change makes stale is dropped.
//!
//! The view of gpui-kit puts itself at the top when it gets new files (`set_files`). So the view remembers
//! the line at the top of the last frame — markers on the unchanged lines around it say where they were drawn
//! — and goes back to it (`scroll_to_line`, the workaround of the probe of step 1).
//!
//! In a tab of a commit Space puts the current group in the commit or leaves it out, as its flag does.
//!
//! The bar and the headers of the sides are the ones of the reference (UI-28, docs/decisions/0154): the previous and
//! the next difference, Jump to Source, the previous and the next file of the list the tab was opened from with their
//! count, Collapse Unchanged Fragments; at the right how many differences there are and how many of them are in the
//! commit, and the layout. Above each side what it is: a revision that cannot be edited, with a lock, or the current
//! version, with the flag of the whole file in a tab of a commit. A tab opened from a list shows the next file in
//! place, and Next Difference at the last difference of a file goes to the next one when it is pressed again.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyContext, KeyDownEvent, ParentElement as _, Pixels,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, Toggled, Window, canvas,
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        diff::{
            Diff, DiffFile as Patch, DiffGutterMarker, DiffHunkSeparator, DiffLinePosition,
            DiffMode, DiffSide, DiffState,
        },
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon as Picture},
    texts::Message,
};
use webcyclone_view_api::{ViewHost, elements, guarded, guarded_listener};

use crate::{
    commit::{Check, Commit, GroupKey, group_keys, tree::file_id},
    diff::{
        CONTEXT_LINES, Change, DiffKey, DiffSource, Difference, Either, Group, Problem, Revision,
        Side, Sides,
        commands::{
            COLLAPSE_UNCHANGED, JUMP_TO_SOURCE, NEXT_DIFFERENCE, NEXT_FILE, PREVIOUS_DIFFERENCE,
            PREVIOUS_FILE, REVERT_DIFFERENCE, TOGGLE_DIFF_LAYOUT,
        },
        first_of,
    },
};

/// The size of the pictures of the bar and of the headers (`look::ICON` of the core).
const PICTURE: Pixels = elements::ICON_SIZE;

/// The unchanged lines before and after the one at the top that have a marker which says where it was drawn:
/// more than a screen, so that a scroll of a page still finds the top among them.
const PROBES_BEFORE: usize = 120;
const PROBES_AFTER: usize = 160;
/// And every so many lines in the whole file: after a jump far away, such as to the end or by the scroll bar,
/// one of them is at the top within these many lines, and the next frame has the markers around it.
const PROBES_EVERY: usize = 32;

/// What the view shows.
enum Shown {
    /// The first reading has not ended.
    Loading,
    Problem(Problem),
    Difference(Box<Compared>),
}

/// Sides that were compared, in the background.
pub struct Compared {
    pub sides: Sides,
    pub difference: Arc<Difference>,
    /// The patch as gpui-kit reads it (`DiffFile`; named `Patch` here, so that the policy of the disk does
    /// not take `…File::` for the file system, crates/app/tests/policy/disk.rs).
    files: Vec<Patch>,
}

/// Compares the sides and parses the patch: in the background.
fn compared(sides: Sides) -> Result<Compared, Problem> {
    let difference = Difference::new(sides.old.clone(), sides.new.clone());
    let patch = difference.patch();
    let files = Patch::parse(&patch).map_err(|error| {
        let message = format!(
            "the patch cannot be read at line {}: {}",
            error.line(),
            error.message()
        );
        Problem::Unreadable(message)
    })?;
    let grammar = grammar_of(&sides.language);
    let files = files
        .into_iter()
        .map(|file| file.with_language(grammar))
        .collect();
    Ok(Compared {
        sides,
        difference: Arc::new(difference),
        files,
    })
}

/// The grammar of gpui-kit for a language of the contract, as the editor has it (`crates/editor/src/grammars.rs`,
/// which a plugin does not see): the editor registers them in the registry of the process, which the
/// highlighting of the difference reads.
fn grammar_of(language: &str) -> &'static str {
    match language {
        "typescript" => "typescript",
        "typescriptreact" => "tsx",
        "javascript" | "javascriptreact" => "javascript",
        "json" | "jsonc" => "json",
        "css" => "css",
        "scss" => "scss",
        "html" => "html",
        "markdown" => "markdown",
        _ => "text",
    }
}

/// What the last frame drew: the markers of the lines with their tops, and the line at the top.
#[derive(Default)]
struct Painted {
    lines: Vec<(DiffLinePosition, Pixels)>,
    top: Option<DiffLinePosition>,
    /// The lines of the new side, from 1, that have a marker each in this frame.
    every_line: std::ops::Range<usize>,
}

/// What a marker of the lane between the numbers and the text is.
#[derive(Clone, Copy)]
enum Marker {
    /// The first line of a group: its revert, or where the current one is.
    Group(usize),
    /// An unchanged line near the top: says where it was drawn.
    Probe,
}

/// The tab of one difference.
pub struct DiffView {
    /// The key the core knows the tab by (`native-views.open`): the file it was opened with.
    tab: String,
    /// The file the tab shows.
    key: DiffKey,
    source: Arc<dyn DiffSource>,
    view_host: Rc<dyn ViewHost>,
    state: Entity<DiffState>,
    shown: Shown,
    /// The group the user went to last, which "Revert Difference" takes back.
    current: Option<usize>,
    /// Why the last revert did not happen.
    note: Option<SharedString>,
    painted: Rc<RefCell<Painted>>,
    /// How many readings ended, and how many differences were put on the screen.
    readings: usize,
    applied: usize,
    /// A reading runs: its sides or its comparison are not there yet.
    busy: Rc<Cell<bool>>,
    _reading: Task<()>,
    /// A tab of a commit (step 6): the keys of its groups, and what is chosen, which the view follows.
    keys: Rc<Vec<GroupKey>>,
    commit: Option<Arc<Commit>>,
    _choosing: Option<Task<()>>,
    /// The list the tab goes through file by file, when it was opened from one (UI-28).
    files: Option<Rc<Vec<DiffKey>>>,
    /// Where the shown file was in the list when it was there last: after it left the list — committed, its last
    /// change reverted, rolled back (UI-27) — the next file is the one that took its place.
    last_at: Cell<Option<usize>>,
    _listing: Task<()>,
    /// Next Difference was pressed at the last difference with a file after it (`Some(true)`), or Previous Difference at
    /// the first one with a file before it: pressed once more, it goes there, as in the reference.
    armed: Option<bool>,
    /// What the bar says about it.
    hint: Option<SharedString>,
    /// The tab went to another file by Next or Previous Difference: its first group, or its last, once it is read.
    pending: Option<bool>,
    /// Waits until the plugin tells the tab to show another file (`DiffTabs`).
    _wanted: Option<Task<()>>,
}

impl Drop for DiffView {
    fn drop(&mut self) {
        if let Some(tabs) = self.source.tabs() {
            tabs.closed(&self.tab);
        }
    }
}

impl DiffView {
    /// The view of the tab `tab`, which the core opened with `key`. A tab the plugin knows shows what it showed last
    /// (`DiffTabs::start`).
    pub fn new(
        tab: String,
        key: DiffKey,
        source: Arc<dyn DiffSource>,
        view_host: Rc<dyn ViewHost>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tabs = source.tabs();
        let key = match &tabs {
            Some(tabs) => tabs.start(&tab, key),
            None => key,
        };
        let mode = layout(source.split());
        let context = context_lines(source.collapsed());
        let state = cx.new(|cx| {
            DiffState::new(Vec::new(), cx)
                .with_mode(mode)
                .with_context_lines(context)
        });
        let busy = Rc::new(Cell::new(true));
        let reading = read(key.clone(), source.clone(), busy.clone(), cx);
        // The flags of the groups of a tab of a commit follow what the window Commit and the commands choose, and so
        // does its list.
        let commit = source.commit().filter(|_| key.for_commit);
        let choosing = commit.clone().map(|commit| {
            cx.spawn(async move |view, cx| {
                let mut seen = commit.signal().seen();
                loop {
                    seen = commit.signal().after(seen).await;
                    let told = view.update(cx, |view, cx| {
                        view.list(cx);
                        cx.notify()
                    });
                    if told.is_err() {
                        return;
                    }
                }
            })
        });
        // Before the task: a word that comes before its first look is not lost.
        let wanted = tabs.map(|tabs| {
            let seen = tabs.seen();
            cx.spawn(async move |view, cx| {
                let mut seen = seen;
                loop {
                    seen = tabs.after(seen).await;
                    let told = view.update(cx, |view, cx| {
                        if let Some(key) = tabs.take_wanted(&view.tab) {
                            view.show_file(key, None, cx);
                        }
                    });
                    if told.is_err() {
                        return;
                    }
                }
            })
        });
        let mut view = Self {
            tab,
            key,
            source,
            view_host,
            state,
            shown: Shown::Loading,
            current: None,
            note: None,
            painted: Rc::default(),
            readings: 0,
            applied: 0,
            busy,
            _reading: reading,
            keys: Rc::default(),
            commit,
            _choosing: choosing,
            files: None,
            last_at: Cell::new(None),
            _listing: Task::ready(()),
            armed: None,
            hint: None,
            pending: None,
            _wanted: wanted,
        };
        view.list(cx);
        view
    }

    /// Reads the list of the tab again: the source says it once, the list of the window Commit as it is now.
    fn list(&mut self, cx: &mut Context<Self>) {
        let listing = self.source.files(&self.key);
        self._listing = cx.spawn(async move |view, cx| {
            let files = listing.await;
            let _ = view.update(cx, |view, cx| {
                view.files = files.map(Rc::new);
                cx.notify();
            });
        });
    }

    /// The tab shows another file of its list: read anew, from the top, or at its first group (`Some(true)`) or its
    /// last one once it is read. The title follows.
    pub fn show_file(&mut self, key: DiffKey, go: Option<bool>, cx: &mut Context<Self>) {
        if key == self.key && go.is_none() {
            return;
        }
        if let Some(tabs) = self.source.tabs() {
            tabs.showing(&self.tab, &key);
        }
        self.key = key;
        // Where the new file is, once it is looked up in the list.
        self.last_at.set(None);
        self.shown = Shown::Loading;
        self.current = None;
        self.note = None;
        self.hint = None;
        self.armed = None;
        self.pending = go;
        self.keys = Rc::default();
        // The top of another file is not the top of this one.
        *self.painted.borrow_mut() = Painted::default();
        self.busy.set(true);
        self._reading = read(self.key.clone(), self.source.clone(), self.busy.clone(), cx);
        cx.notify();
    }

    /// The list of the tab, when it was opened from one.
    pub fn files(&self) -> Option<&[DiffKey]> {
        self.files.as_deref().map(Vec::as_slice)
    }

    /// Where the file is in the list, from zero, and how many files the list has.
    pub fn file_position(&self) -> Option<(Option<usize>, usize)> {
        let files = self.files()?;
        let at = files.iter().position(|file| *file == self.key);
        if at.is_some() {
            self.last_at.set(at);
        }
        Some((at, files.len()))
    }

    /// The file before the shown one in the list, or after it. When the shown file left the list where it was, after it
    /// is the file that took its place, and before it the one before that place (UI-27, docs/decisions/0153); a file
    /// that never was in the list has neither.
    fn neighbor(&self, forward: bool) -> Option<DiffKey> {
        let files = self.files()?;
        match files.iter().position(|file| *file == self.key) {
            Some(at) => {
                self.last_at.set(Some(at));
                let next = match forward {
                    true => at.checked_add(1)?,
                    false => at.checked_sub(1)?,
                };
                files.get(next).cloned()
            }
            None => {
                let place = self.last_at.get()?;
                let next = match forward {
                    true => place,
                    false => place.checked_sub(1)?,
                };
                files.get(next).cloned()
            }
        }
    }

    /// The previous or the next file of the list (`git.diff-previous-file`, `git.diff-next-file`); nothing at an end.
    pub fn go_to_file(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(file) = self.neighbor(forward) {
            self.show_file(file, None, cx);
        }
    }

    /// What the bar says of the list: "1 file", "2/5 files", as the reference says it; "5 files" when the shown file
    /// left the list, such as a file that was committed.
    pub fn files_text(&self) -> Option<String> {
        let (at, count) = self.file_position()?;
        let message = match (at, count) {
            (Some(_), 1) => Message::new("diff.files_one"),
            (Some(at), count) => Message::new("diff.files_position")
                .with("current", (at + 1).to_string())
                .with("count", count.to_string()),
            (None, count) => Message::new("diff.files").with("count", count.to_string()),
        };
        Some(self.view_host.message(&message).into())
    }

    /// Whether the unchanged lines far from a change are folded.
    pub fn is_collapsed(&self, cx: &App) -> bool {
        self.state.read(cx).context_lines().is_some()
    }

    /// Folds the unchanged lines or shows them all; the tabs that open next do the same
    /// (`git.diff-collapse-unchanged`).
    pub fn toggle_unchanged(&mut self, cx: &mut Context<Self>) {
        let collapsed = !self.is_collapsed(cx);
        self.source.set_collapsed(collapsed);
        self.state.update(cx, |state, cx| {
            state.set_context_lines(context_lines(collapsed), cx)
        });
        cx.notify();
    }

    /// Jump to Source (`git.diff-jump-to-source`): the working file in the editor at the first line of the current
    /// group, of the first one when the user went to none, else at its start. Nothing for a file that is not on the
    /// new side.
    pub fn jump_to_source(&mut self, cx: &mut Context<Self>) {
        let Some(line) = self.source_line() else {
            return;
        };
        let jumping = self.source.jump(&self.key, line);
        self.note = None;
        cx.spawn(async move |view, cx| {
            let jumped = jumping.await;
            let _ = view.update(cx, |view, cx| {
                if let Err(error) = jumped {
                    let message = Message::new("diff.jump-failed").with("reason", error.message);
                    view.note = Some(view.view_host.message(&message));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The line of the new side Jump to Source goes to, from zero; `None` when there is no new side.
    pub fn source_line(&self) -> Option<usize> {
        let Shown::Difference(compared) = &self.shown else {
            return None;
        };
        if compared.sides.new.is_absent() {
            return None;
        }
        let groups = compared.difference.groups();
        let group = groups.get(self.current.unwrap_or(0));
        Some(group.map_or(0, |group| group.new.start))
    }

    /// What the bar says to the user who pressed Next Difference at the last difference.
    pub fn hint(&self) -> Option<&SharedString> {
        self.hint.as_ref()
    }

    /// Why the last revert or jump did not happen.
    pub fn note(&self) -> Option<&SharedString> {
        self.note.as_ref()
    }

    pub fn key(&self) -> &DiffKey {
        &self.key
    }

    pub fn state(&self) -> &Entity<DiffState> {
        &self.state
    }

    /// What was compared, once it is there.
    pub fn compared(&self) -> Option<&Compared> {
        match &self.shown {
            Shown::Difference(compared) => Some(compared),
            Shown::Loading | Shown::Problem(_) => None,
        }
    }

    pub fn problem(&self) -> Option<&Problem> {
        match &self.shown {
            Shown::Problem(problem) => Some(problem),
            _ => None,
        }
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.shown, Shown::Loading)
    }

    /// Whether a reading runs: the tab shows what it read before, or that it compares.
    pub fn is_reading(&self) -> bool {
        self.busy.get()
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn readings(&self) -> usize {
        self.readings
    }

    /// How many times another difference was put on the screen.
    pub fn applied(&self) -> usize {
        self.applied
    }

    /// The line at the top as the last frame drew it.
    pub fn top_line(&self) -> Option<DiffLinePosition> {
        self.painted.borrow().top.clone()
    }

    /// The title of the tab: the name of the file and what is compared with what (`diff.title`).
    pub fn title(&self, _: &App) -> SharedString {
        let name = self.key.path.rsplit('/').next().unwrap_or(&self.key.path);
        let message = Message::new("diff.title")
            .with("name", name)
            .with("old", self.revision_name(&self.key.old))
            .with("new", self.revision_name(&self.key.new));
        self.view_host.message(&message)
    }

    fn revision_name(&self, revision: &Revision) -> String {
        let short = |id: &str| id.chars().take(7).collect::<String>();
        match revision {
            Revision::Head => "HEAD".into(),
            Revision::Index => self.view_host.text("diff.short.index").into(),
            Revision::WorkingTree => self.view_host.text("diff.short.working").into(),
            Revision::Commit(id) => short(id),
            Revision::ParentOf(id) => format!("{}^", short(id)),
        }
    }

    /// What a user sees of the tab, in a line: for the tests of the application.
    pub fn summary(&self, cx: &App) -> String {
        let mode = match self.state.read(cx).mode() {
            DiffMode::Split => "split",
            _ => "unified",
        };
        let what = match &self.shown {
            Shown::Loading => "loading".to_owned(),
            Shown::Problem(problem) => format!("{problem:?}"),
            Shown::Difference(compared) => {
                let groups = compared.difference.groups().len();
                let current = self
                    .current
                    .map_or("-".to_owned(), |current| (current + 1).to_string());
                let chosen = self.chosen_groups().map_or(String::new(), |chosen| {
                    let chosen = chosen.iter().filter(|chosen| **chosen).count();
                    format!(" chosen {chosen}")
                });
                format!(
                    "{:?} {current}/{groups}{chosen}",
                    compared.difference.change()
                )
            }
        };
        // The whole file, its place in the list (UI-28): only where they are, so that the lines of a tab of one file stay
        // as they were.
        let unchanged = match self.is_collapsed(cx) {
            true => "",
            false => " whole",
        };
        let file = match self.file_position() {
            Some((Some(at), count)) => format!(" file {}/{count}", at + 1),
            Some((None, count)) => format!(" file -/{count}"),
            None => String::new(),
        };
        format!("{} {mode}{unchanged}{file} {what}", self.key.encode())
    }

    /// Whether each group is chosen for the commit, in a tab of a commit (step 6).
    pub fn chosen_groups(&self) -> Option<Vec<bool>> {
        let commit = self.commit.as_ref()?;
        let chosen = self.keys.iter().map(|key| {
            let chosen = commit.group_chosen(&self.key.path, *key);
            // A file that the statuses do not know yet is all in.
            chosen.unwrap_or(true)
        });
        Some(chosen.collect())
    }

    /// Puts a group in the commit or leaves it out, in a tab of a commit (step 6).
    pub fn choose_group(&mut self, group: usize, chosen: bool, cx: &mut Context<Self>) {
        let (Some(commit), Some(key)) = (&self.commit, self.keys.get(group)) else {
            return;
        };
        commit.set_group(&self.key.path, &self.keys, *key, chosen);
        cx.notify();
    }

    /// Space in a tab of a commit: the current group (Next and Previous Difference go to it; the first one
    /// without one) in the commit or out of it, as a click on its flag does — the keyboard reaches what the
    /// pointer does (UI-4; the acceptance of stage 3). `false` when the tab has no flags.
    pub fn toggle_current_group(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(chosen) = self.chosen_groups() else {
            return false;
        };
        let can_choose = self
            .commit
            .as_ref()
            .is_some_and(|commit| commit.groups_can_be_chosen());
        if !can_choose || chosen.is_empty() {
            return false;
        }
        let group = self.current.unwrap_or(0).min(chosen.len() - 1);
        self.current = Some(group);
        self.choose_group(group, !chosen[group], cx);
        true
    }

    fn groups(&self) -> &[Group] {
        match &self.shown {
            Shown::Difference(compared) => compared.difference.groups(),
            Shown::Loading | Shown::Problem(_) => &[],
        }
    }

    /// The next group, or the one before; round, the first one first (`git.next-difference`). In a tab of a list, at
    /// the last group (or the first one going back) with a file after it, the bar says that once more goes there, and
    /// once more goes to the first group of the next file (the last of the previous one): the reference does the same
    /// (`DiffRequestProcessor`, "Press again to go to the next file").
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.groups().len();
        let at_the_end = match (self.current, forward) {
            _ if count == 0 => true,
            (Some(current), true) => current + 1 >= count,
            (Some(current), false) => current == 0,
            (None, _) => false,
        };
        if at_the_end
            && !self.is_loading()
            && let Some(file) = self.neighbor(forward)
        {
            if self.armed == Some(forward) {
                self.show_file(file, Some(forward), cx);
            } else {
                self.armed = Some(forward);
                let hint = match forward {
                    true => self.view_host.text("diff.press-again-next"),
                    false => self.view_host.text("diff.press-again-previous"),
                };
                self.hint = Some(hint);
                cx.notify();
            }
            return;
        }
        self.armed = None;
        self.hint = None;
        if count == 0 {
            cx.notify();
            return;
        }
        let next = match (self.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(current), true) => (current + 1) % count,
            (Some(current), false) => (current + count - 1) % count,
        };
        self.go_to(next, cx);
    }

    /// Makes a group the current one and shows it with a little of what is above it.
    fn go_to(&mut self, group: usize, cx: &mut Context<Self>) {
        self.current = Some(group);
        let Shown::Difference(compared) = &self.shown else {
            return;
        };
        let Some(path) = compared.files.first().map(|file| file.path().clone()) else {
            return;
        };
        let mode = self.state.read(cx).mode();
        let mark = mark(&path, &compared.difference.groups()[group], mode);
        let above = DiffLinePosition::new(path, mark.side(), mark.line().saturating_sub(2).max(1));
        self.state.update(cx, |state, cx| {
            let position = match state.has_line(&above) {
                true => above,
                false => mark,
            };
            state.scroll_to_line(position, cx);
        });
        cx.notify();
    }

    /// Two columns, or one; the tabs that open next have the same (`git.toggle-diff-layout`).
    pub fn toggle_layout(&mut self, cx: &mut Context<Self>) {
        let split = self.state.read(cx).mode() != DiffMode::Split;
        self.source.set_split(split);
        self.state
            .update(cx, |state, cx| state.set_mode(layout(split), cx));
        cx.notify();
    }

    /// Takes the current group back, the first one when the user went to none (`git.revert-difference`): an
    /// edit of the open document, one step of undo, else of the file on the disk. The edit is the user's
    /// own, not a run of a program: a project that is not trusted is changed too. A difference of two
    /// revisions has nothing to revert.
    pub fn revert_current(&mut self, cx: &mut Context<Self>) {
        let Shown::Difference(compared) = &self.shown else {
            return;
        };
        if !self.key.is_working() {
            return;
        }
        let group = self.current.unwrap_or(0);
        let Some(revert) = compared.difference.revert(group) else {
            return;
        };
        let reverting = self
            .source
            .revert(&self.key.path, compared.sides.version, revert);
        self.note = None;
        cx.spawn(async move |view, cx| {
            let reverted = reverting.await;
            let _ = view.update(cx, |view, cx| {
                if let Err(error) = reverted {
                    let message = Message::new("diff.revert-failed").with("reason", error.message);
                    view.note = Some(view.view_host.message(&message));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What a reading gave: the difference, or why there is none.
    fn show(&mut self, read: Result<Compared, Problem>, cx: &mut Context<Self>) {
        self.readings += 1;
        match read {
            Err(problem) => self.shown = Shown::Problem(problem),
            Ok(compared) => self.show_compared(compared, cx),
        }
        if let Some(line) = self.source.take_line(&self.key)
            && let Shown::Difference(compared) = &self.shown
            && let Some(group) = compared.difference.group_at(line)
        {
            self.go_to(group, cx);
        }
        // Next or Previous Difference brought the tab here.
        if let Some(forward) = self.pending.take() {
            let count = self.groups().len();
            if count > 0 {
                self.go_to(if forward { 0 } else { count - 1 }, cx);
            }
        }
        cx.notify();
    }

    fn show_compared(&mut self, compared: Compared, cx: &mut Context<Self>) {
        if let Shown::Difference(shown) = &mut self.shown {
            let (before, now) = (&shown.sides, &compared.sides);
            if before.old == now.old && before.new == now.new && before.language == now.language {
                // The same texts, maybe another version of the document: what a revert edits.
                shown.sides.version = now.version;
                return;
            }
        }
        let top = self.painted.borrow().top.clone();
        let files = compared.files.clone();
        let groups = compared.difference.groups().len();
        self.state.update(cx, |state, cx| {
            state.set_files(files, cx);
            if let Some(top) = top {
                state.scroll_to_line(top, cx);
            }
        });
        self.current = self.current.filter(|current| *current < groups);
        // A tab of a commit: the groups now, by their lines; a choice of one that is gone is forgotten.
        if let Some(commit) = &self.commit {
            self.keys = Rc::new(group_keys(&compared.difference));
            commit.seen_groups(&self.key.path, &self.keys);
        }
        self.shown = Shown::Difference(Box::new(compared));
        self.applied += 1;
    }

    /// The markers of the lane: the first line of every group, and the unchanged lines around the top.
    fn markers(
        &self,
        compared: &Compared,
        mode: DiffMode,
    ) -> (Vec<DiffGutterMarker>, HashMap<DiffLinePosition, Marker>) {
        let Some(path) = compared.files.first().map(|file| file.path().clone()) else {
            return Default::default();
        };
        let groups = compared.difference.groups();
        let mut markers = Vec::new();
        let mut kinds = HashMap::new();
        // Groups first: a line keeps the first marker given for it.
        for (ix, group) in groups.iter().enumerate() {
            let position = mark(&path, group, mode);
            kinds.insert(position.clone(), Marker::Group(ix));
            let label = self.view_host.text("diff.revert-marker");
            markers.push(DiffGutterMarker::new(("group", ix), position).with_label(label));
        }
        if compared.difference.new_side().is_absent() {
            return (markers, kinds);
        }
        let top = self.painted.borrow().top.clone();
        let center = top
            .filter(|top| top.side() == DiffSide::Modified)
            .map_or(1, |top| top.line());
        let lines = compared.difference.line_count(false);
        let first = center.saturating_sub(PROBES_BEFORE).max(1);
        let last = (center + PROBES_AFTER).min(lines);
        self.painted.borrow_mut().every_line = first..last + 1;
        let far = (1..=lines).step_by(PROBES_EVERY);
        let far = far.filter(|line| !(first..=last).contains(line));
        for line in (first..=last).chain(far) {
            if in_a_group(groups, line - 1) {
                continue;
            }
            let position = DiffLinePosition::new(path.clone(), DiffSide::Modified, line);
            kinds.entry(position.clone()).or_insert(Marker::Probe);
            markers.push(DiffGutterMarker::new(("line", line), position));
        }
        (markers, kinds)
    }

    /// What the bar says of the groups at its right, as the reference: "3 differences" ("1 difference"), in a tab of a
    /// commit with how many are in it, "3 differences, 2 included"; nothing without a group.
    pub fn differences_text(&self) -> String {
        let differences = match self.groups().len() {
            0 => return String::new(),
            // Found by the acceptance of stage 3: the toolbar said "1 changes".
            1 => Message::new("diff.differences_one"),
            groups => Message::new("diff.differences").with("count", groups.to_string()),
        };
        let differences = self.view_host.message(&differences).to_string();
        let Some(chosen) = self.chosen_groups() else {
            return differences;
        };
        let chosen = chosen.iter().filter(|chosen| **chosen).count();
        let message = Message::new("diff.included")
            .with("differences", differences)
            .with("count", chosen.to_string());
        self.view_host.message(&message).into()
    }

    /// The flag of the whole file in a tab of a commit: in it, out of it, or some of its groups; `None` elsewhere, or
    /// for a file the window Commit does not have.
    pub fn file_check(&self) -> Option<Check> {
        let commit = self.commit.as_ref()?;
        let state = commit.lock();
        let change = state.tree.as_ref()?.change(&self.key.path)?.clone();
        Some(state.choice.check(&change, state.is_locked()))
    }

    /// The flag of the whole file was clicked: the file in the commit, all of its groups, or out of it — as its flag in
    /// the window Commit does.
    pub fn toggle_file(&mut self, cx: &mut Context<Self>) {
        if let Some(commit) = &self.commit
            && self.file_check().is_some()
        {
            commit.toggle(&file_id(&self.key.path));
            cx.notify();
        }
    }

    /// A button of the bar: a command of the registry (UI-4) with its title and its keys in the tooltip, as Find Action
    /// writes them.
    #[allow(clippy::too_many_arguments)]
    fn bar_button(
        &self,
        command: &'static str,
        title: &str,
        glyph: Glyph,
        enabled: bool,
        toggle: Option<bool>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let title = self.view_host.text(title);
        let tooltip = match elements::shortcut(command, window, cx) {
            Some(keys) => SharedString::from(format!("{title}  {keys}")),
            None => title.clone(),
        };
        let host = self.view_host.clone();
        let color = match enabled {
            true => cx.theme().foreground,
            false => cx.theme().muted_foreground.opacity(0.5),
        };
        let button = Button::new(SharedString::from(command))
            .ghost()
            .small()
            .tab_stop(false)
            .tooltip(tooltip)
            .when_some(toggle, |button, on| button.selected(on).toggled(on))
            .disabled(!enabled)
            .on_click(guarded(
                "views/diff.rs on_click",
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    host.run(command, window, cx)
                },
            ));
        let button = match glyph {
            Glyph::Contract(picture) => button.child(elements::icon(&picture, PICTURE, None, cx)),
            Glyph::Tinted(picture) => {
                button.child(elements::icon(&picture, PICTURE, Some(color), cx))
            }
            Glyph::Kit(name) => button.icon(name),
            Glyph::Layout(split) => button.child(layout_glyph(split, color)),
        };
        div()
            .id(SharedString::from(format!("{command}-place")))
            .test_support()
            .flex_none()
            .aria_label(title)
            .child(button)
            .into_any_element()
    }

    /// The bar of the reference (UI-28): the previous and the next difference, Jump to Source, the previous and the next
    /// file of the list with their count, Collapse Unchanged Fragments; at the right what the bar has to say, how many
    /// differences there are (and how many are in the commit) and the two layouts.
    fn toolbar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let groups = self.groups().len();
        let split = self.state.read(cx).mode() == DiffMode::Split;
        let collapsed = self.is_collapsed(cx);
        let list = self.files_text();
        let (previous_file, next_file) = (self.neighbor(false), self.neighbor(true));
        let can_jump = self.source_line().is_some();
        let theme = cx.theme().clone();
        let differences = self.differences_text();
        let separator = || {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(16.))
                .mx_1()
                .bg(theme.border)
        };
        h_flex()
            .id("diff-toolbar")
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.view_host.text("diff.toolbar"))
            .flex_shrink_0()
            .gap_0p5()
            .px_2()
            .py_0p5()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.tab_bar)
            .child(self.bar_button(
                PREVIOUS_DIFFERENCE,
                "commands.previous-difference",
                Glyph::Contract(Picture::Action(ActionIcon::Previous)),
                groups > 0 || previous_file.is_some(),
                None,
                window,
                cx,
            ))
            .child(self.bar_button(
                NEXT_DIFFERENCE,
                "commands.next-difference",
                Glyph::Contract(Picture::Action(ActionIcon::Next)),
                groups > 0 || next_file.is_some(),
                None,
                window,
                cx,
            ))
            .child(self.bar_button(
                JUMP_TO_SOURCE,
                "commands.diff-jump-to-source",
                Glyph::Tinted(Picture::Action(ActionIcon::Draft)),
                can_jump,
                None,
                window,
                cx,
            ))
            .when_some(list, |bar, list| {
                bar.child(separator())
                    .child(self.bar_button(
                        PREVIOUS_FILE,
                        "commands.diff-previous-file",
                        Glyph::Kit(IconName::ArrowLeft),
                        previous_file.is_some(),
                        None,
                        window,
                        cx,
                    ))
                    .child(
                        div()
                            .id("diff-files")
                            .test_support()
                            .flex_none()
                            .px_1()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .aria_label(SharedString::from(list.clone()))
                            .child(list),
                    )
                    .child(self.bar_button(
                        NEXT_FILE,
                        "commands.diff-next-file",
                        Glyph::Kit(IconName::ArrowRight),
                        next_file.is_some(),
                        None,
                        window,
                        cx,
                    ))
            })
            .child(separator())
            .child(self.bar_button(
                COLLAPSE_UNCHANGED,
                "commands.diff-collapse-unchanged",
                Glyph::Contract(Picture::Action(ActionIcon::CollapseAll)),
                true,
                Some(collapsed),
                window,
                cx,
            ))
            .child(div().flex_1())
            .children(self.hint.clone().map(|hint| {
                div()
                    .id("diff-hint")
                    .test_support()
                    .px_2()
                    .text_xs()
                    .text_color(theme.info)
                    .child(hint)
            }))
            .children(
                self.note
                    .clone()
                    .map(|note| div().px_2().text_xs().text_color(theme.danger).child(note)),
            )
            .when(!differences.is_empty(), |bar| {
                bar.child(
                    div()
                        .id("diff-differences")
                        .test_support()
                        .flex_none()
                        .px_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .aria_label(SharedString::from(differences.clone()))
                        .child(differences),
                )
            })
            // The layout that is shown is only marked; the other one switches to itself.
            .child(self.bar_button(
                TOGGLE_DIFF_LAYOUT,
                "diff.layout.split",
                Glyph::Layout(true),
                !split,
                Some(split),
                window,
                cx,
            ))
            .child(
                div()
                    .id("diff-unified-place")
                    .test_support()
                    .flex_none()
                    .aria_label(self.view_host.text("diff.layout.unified"))
                    .child({
                        let host = self.view_host.clone();
                        let title = self.view_host.text("diff.layout.unified");
                        let color = match split {
                            true => theme.foreground,
                            false => theme.muted_foreground.opacity(0.5),
                        };
                        Button::new("diff-unified")
                            .ghost()
                            .small()
                            .tab_stop(false)
                            .tooltip(title)
                            .selected(!split)
                            .toggled(!split)
                            .disabled(!split)
                            .child(layout_glyph(false, color))
                            .on_click(guarded(
                                "views/diff.rs on_click",
                                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                    host.run(TOGGLE_DIFF_LAYOUT, window, cx)
                                },
                            ))
                    }),
            )
    }

    /// What each side is, above it (UI-28): at the left a lock, the revision and the name of the file; at the right the
    /// current version — with the flag of the whole file in a tab of a commit — or the revision with a lock.
    fn headers(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let Shown::Difference(compared) = &self.shown else {
            return None;
        };
        let split = self.state.read(cx).mode() == DiffMode::Split;
        let theme = cx.theme().clone();
        let change = match compared.difference.change() {
            Change::Added if compared.sides.untracked => {
                Some(Message::new("diff.change.untracked"))
            }
            Change::Added => Some(Message::new("diff.change.added")),
            Change::Deleted => Some(Message::new("diff.change.deleted")),
            Change::Renamed => Some(
                Message::new("diff.change.renamed").with("path", compared.sides.old.path.as_str()),
            ),
            Change::Modified | Change::Unchanged => None,
        };
        // A new file says so at the left, where nothing is; a deleted or a renamed one at the right.
        let change = change.map(|change| self.view_host.message(&change));
        let (old_note, new_note) = match compared.difference.change() {
            Change::Added => (change, None),
            _ => (None, change),
        };
        let old = self.side_header(&compared.sides.old, false, old_note, cx);
        let new = self.side_header(&compared.sides.new, true, new_note, cx);
        Some(
            h_flex()
                .id("diff-headers")
                .test_support()
                .flex_shrink_0()
                .w_full()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(split, |this| this.border_r_1().border_color(theme.border))
                        .child(old),
                )
                .child(div().flex_1().min_w_0().child(new)),
        )
    }

    fn side_header(
        &self,
        side: &Side,
        is_new: bool,
        change: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let working = is_new && self.key.is_working();
        let title: SharedString = match working {
            true => self.view_host.text("diff.current-version"),
            false => self.view_host.message(&side.label),
        };
        // The file at the left.
        let name = (!is_new).then(|| SharedString::from(side.path.clone()));
        let read_only = self.view_host.text("diff.read-only");
        let mut label = title.to_string();
        if !working {
            label = format!("{label}, {read_only}");
        }
        for part in name.iter().chain(change.iter()) {
            label = format!("{label}, {part}");
        }
        let check = self.file_check().filter(|_| is_new);
        let id = match is_new {
            true => "diff-header-new",
            false => "diff-header-old",
        };
        h_flex()
            .id(id)
            .test_support()
            .role(Role::Heading)
            .aria_label(SharedString::from(label))
            .h(elements::ROW_HEIGHT)
            .px_2()
            .gap_1p5()
            .min_w_0()
            .overflow_hidden()
            .text_xs()
            .bg(theme.tab_bar)
            .when_some(check, |this, check| this.child(self.file_flag(check, cx)))
            .when(!working, |this| {
                this.child(div().flex_none().child(elements::icon(
                    &Picture::Action(ActionIcon::Locked),
                    PICTURE,
                    Some(theme.muted_foreground),
                    cx,
                )))
            })
            .child(div().flex_none().text_color(theme.foreground).child(title))
            .children(name.map(|name| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(name)
            }))
            .children(change.map(|change| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(change)
            }))
            .into_any_element()
    }

    /// The flag of the whole file in a tab of a commit: three states, as the flag of the file in the window Commit;
    /// locked while an operation waits.
    fn file_flag(&self, check: Check, cx: &mut Context<Self>) -> AnyElement {
        let can_choose = self
            .commit
            .as_ref()
            .is_some_and(|commit| commit.groups_can_be_chosen());
        let (label, toggled) = match check {
            Check::Checked => (self.view_host.text("commit.checked"), Toggled::True),
            Check::Unchecked => (self.view_host.text("commit.unchecked"), Toggled::False),
            Check::Partial => (self.view_host.text("commit.partial"), Toggled::Mixed),
        };
        let view = cx.entity().downgrade();
        div()
            .id(("diff-file-flag", 0usize))
            .test_support()
            .flex_none()
            .child(flag(check, can_choose, cx))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(toggled)
            .when(can_choose, |this| {
                this.cursor_pointer().on_click(guarded(
                    "views/diff.rs on_click",
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = view.update(cx, |view, cx| view.toggle_file(cx));
                    },
                ))
            })
            .into_any_element()
    }

    /// A line instead of the difference: it is being read, there is none, or it is not text.
    fn message(&self, key: Message, cx: &App) -> impl IntoElement + use<> {
        div()
            .id("diff-message")
            .test_support()
            .track_focus(&self.state.read(cx).focus_handle(cx))
            .size_full()
            .p_4()
            .text_color(cx.theme().muted_foreground)
            .child(self.view_host.message(&key))
    }

    fn body(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let compared = match &self.shown {
            Shown::Loading => {
                return self
                    .message(Message::new("diff.loading"), cx)
                    .into_any_element();
            }
            Shown::Problem(problem) => {
                let message = match problem {
                    Problem::NoRepository => Message::new("diff.problem.no-repository"),
                    Problem::OutsideOfTheRepository => Message::new("diff.problem.outside"),
                    Problem::UnknownRevision => Message::new("diff.problem.unknown-revision"),
                    Problem::Unreadable(reason) => {
                        Message::new("diff.problem.unreadable").with("reason", reason.as_str())
                    }
                };
                return self.message(message, cx).into_any_element();
            }
            Shown::Difference(compared) => compared,
        };
        if compared.difference.is_binary() {
            return self
                .message(Message::new("diff.binary"), cx)
                .into_any_element();
        }
        if compared.difference.groups().is_empty() {
            return self
                .message(Message::new("diff.identical"), cx)
                .into_any_element();
        }
        let mode = self.state.read(cx).mode();
        let (markers, kinds) = self.markers(compared, mode);
        let kinds = Rc::new(kinds);
        // A tab of a commit reverts too, as the reference does it (decision 64 of the plan of step 6b).
        let can_revert = self.key.is_working();
        let current = self.current;
        let view = cx.entity().downgrade();
        // A tab of a commit: a flag for each group, in the lane of the markers (answer 2 of the probe of step 1).
        let chosen = self.chosen_groups();
        let can_choose = self
            .commit
            .as_ref()
            .is_some_and(|commit| commit.groups_can_be_chosen());
        let (include, partly) = (
            self.view_host.text("commit.include-change"),
            self.view_host.text("commit.unchecked"),
        );
        let (painted, host) = (self.painted.clone(), self.view_host.clone());
        let marker = move |marker: &DiffGutterMarker, _: &mut Window, cx: &mut App| {
            let kind = kinds
                .get(marker.position())
                .copied()
                .unwrap_or(Marker::Probe);
            let position = marker.position().clone();
            let painted = painted.clone();
            let drawn = canvas(
                move |bounds: Bounds<Pixels>, _, _| {
                    painted
                        .borrow_mut()
                        .lines
                        .push((position.clone(), bounds.top()))
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full();
            match kind {
                Marker::Probe => div().relative().size_full().child(drawn).into_any_element(),
                // The middle lane of the reference (UI-28): the flag of the commit at the left, in a tab of a commit,
                // and the arrow that takes the group back — or where the current one is — at the right.
                Marker::Group(group) => {
                    let has_flag = chosen.is_some();
                    let flag = chosen.as_ref().map(|chosen| {
                        let is_chosen = chosen.get(group).copied().unwrap_or(true);
                        let view = view.clone();
                        let (label, check, toggled) = match is_chosen {
                            true => (include.clone(), Check::Checked, Toggled::True),
                            false => (partly.clone(), Check::Unchecked, Toggled::False),
                        };
                        div()
                            .id(("diff-choose", group))
                            .test_support()
                            .role(Role::CheckBox)
                            .aria_label(label)
                            .aria_toggled(toggled)
                            .h_full()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(flag(check, can_choose, cx))
                            .when(can_choose, |this| {
                                this.cursor_pointer().on_click(guarded(
                                    "views/diff.rs on_click",
                                    move |_, _, cx| {
                                        let _ = view.update(cx, |view, cx| {
                                            view.current = Some(group);
                                            view.choose_group(group, !is_chosen, cx);
                                        });
                                    },
                                ))
                            })
                    });
                    let is_current = current == Some(group);
                    let (view, host) = (view.clone(), host.clone());
                    let color = match is_current {
                        true => cx.theme().primary,
                        false => cx.theme().muted_foreground,
                    };
                    let arrow = div()
                        .id(("diff-group", group))
                        .test_support()
                        .h_full()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_sm()
                        .text_color(color)
                        .when(is_current, |this| this.bg(cx.theme().primary.opacity(0.15)))
                        .when(can_revert, |this| {
                            this.cursor_pointer()
                                .hover(|this| this.bg(cx.theme().list_hover))
                                .on_click(guarded(
                                    "views/diff.rs on_click",
                                    move |_, window, cx| {
                                        // The group is the current one, then the button runs the command, as Find
                                        // Action does (UI-4).
                                        let _ = view.update(cx, |view, cx| {
                                            view.current = Some(group);
                                            cx.notify();
                                        });
                                        host.run(REVERT_DIFFERENCE, window, cx);
                                    },
                                ))
                                .child(Icon::new(IconName::Undo).xsmall())
                        })
                        .when(!can_revert && is_current, |this| this.child("▸"));
                    h_flex()
                        .relative()
                        .size_full()
                        .children(flag)
                        .when(has_flag || can_revert || is_current, |this| {
                            this.child(arrow)
                        })
                        .child(drawn)
                        .into_any_element()
                }
            }
        };
        let painted = self.painted.clone();
        let row_height = elements::code_line_height(window, cx);
        div()
            .relative()
            .size_full()
            .child(
                Diff::new(&self.state)
                    .size_full()
                    .header_visible(false)
                    .hunk_separator(DiffHunkSeparator::LineInfo)
                    // The numbers of both sides in the middle, one lane for the flag and the arrow between them, rows
                    // as high as the lines of the editor (patch 0009, docs/decisions/0154).
                    .middle_gutters(true)
                    .when_some(row_height, |diff, height| diff.row_height(height))
                    .gutter_markers(markers)
                    .render_gutter_marker(marker),
            )
            // After the difference: its markers have said where they are; the first one from the top is the
            // line at the top.
            .child(
                canvas(
                    move |bounds: Bounds<Pixels>, window, _| {
                        let mut painted = painted.borrow_mut();
                        let lines = std::mem::take(&mut painted.lines);
                        let below = lines
                            .into_iter()
                            .filter(|(_, top)| *top >= bounds.top() - px(2.));
                        let top =
                            below.min_by(|(_, a), (_, b)| f32::from(*a).total_cmp(&f32::from(*b)));
                        if let Some((position, _)) = top {
                            // Found among the markers far apart: the next frame has every line around it.
                            if !painted.every_line.contains(&position.line()) {
                                window.request_animation_frame();
                            }
                            painted.top = Some(position);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .into_any_element()
    }
}

/// Where the marker of a group is: its first line, on the side that is drawn first.
fn mark(path: &SharedString, group: &Group, mode: DiffMode) -> DiffLinePosition {
    let on_old = DiffLinePosition::new(path.clone(), DiffSide::Original, group.old.start + 1);
    let on_new = DiffLinePosition::new(path.clone(), DiffSide::Modified, group.new.start + 1);
    match mode {
        // In one column the lines that go come first.
        DiffMode::Split if !group.new.is_empty() => on_new,
        DiffMode::Split => on_old,
        _ if !group.old.is_empty() => on_old,
        _ => on_new,
    }
}

/// Whether a line of the new side, from zero, is in a group.
fn in_a_group(groups: &[Group], line: usize) -> bool {
    let after = groups.partition_point(|group| group.new.end <= line);
    groups
        .get(after)
        .is_some_and(|group| group.new.contains(&line))
}

/// What a button of the bar shows.
enum Glyph {
    /// A picture of the contract in the color of its role (`docs/decisions/0143`).
    Contract(Picture),
    /// The same in the color of the text of the bar: the pencil of Jump to Source is purple as a draft.
    Tinted(Picture),
    /// A picture of gpui-kit, where the set has none.
    Kit(IconName),
    /// The two layouts, drawn: two columns, or one.
    Layout(bool),
}

/// Two columns side by side, or one column with lines: the pictures of the switch of the layout.
fn layout_glyph(split: bool, color: gpui_kit::Hsla) -> AnyElement {
    let frame = || {
        div()
            .h(px(12.))
            .border_1()
            .border_color(color)
            .rounded(px(2.))
    };
    match split {
        true => h_flex()
            .gap(px(2.))
            .child(frame().w(px(6.)))
            .child(frame().w(px(6.)))
            .into_any_element(),
        false => frame()
            .w(px(14.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.))
            .px(px(2.))
            .child(div().h(px(1.)).w_full().bg(color))
            .child(div().h(px(1.)).w_full().bg(color))
            .into_any_element(),
    }
}

/// The box of a flag of three states, as the flags of the window Commit: the one of gpui-kit has two. Dim when it
/// cannot be changed.
fn flag(check: Check, enabled: bool, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let on = check != Check::Unchecked;
    let icon = match check {
        Check::Checked => Some(IconName::Check),
        Check::Partial => Some(IconName::Minus),
        Check::Unchecked => None,
    };
    div()
        .flex_none()
        .size(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .border_1()
        .border_color(match on {
            true => theme.primary,
            false => theme.input,
        })
        .when(on, |this| {
            this.bg(theme.primary).text_color(theme.primary_foreground)
        })
        .when(!enabled, |this| this.opacity(0.5))
        .children(icon.map(|icon| Icon::new(icon).xsmall()))
        .into_any_element()
}

/// The unchanged lines a folded difference keeps around a change: the ones of `git diff`.
fn context_lines(collapsed: bool) -> Option<usize> {
    collapsed.then_some(CONTEXT_LINES)
}

fn layout(split: bool) -> DiffMode {
    match split {
        true => DiffMode::Split,
        false => DiffMode::Unified,
    }
}

/// Reads the sides now and again after every change of them; a reading that a newer change makes stale is
/// dropped, with the thread work it waited for and the comparison it started.
fn read(
    key: DiffKey,
    source: Arc<dyn DiffSource>,
    busy: Rc<Cell<bool>>,
    cx: &mut Context<DiffView>,
) -> Task<()> {
    let mut paths = vec![key.path.clone()];
    paths.extend(key.old_path.clone());
    let watch = source.changes().watch(paths);
    cx.spawn(async move |view, cx| {
        let mut seen = watch.seen();
        loop {
            busy.set(true);
            let reading = source.read(&key);
            let executor = cx.background_executor().clone();
            let compared = async move {
                let sides = reading.await?;
                executor.spawn(async move { compared(sides) }).await
            };
            match first_of(compared, watch.after(seen)).await {
                Either::First(compared) => {
                    let shown = view.update(cx, |view, cx| view.show(compared, cx));
                    if shown.is_err() {
                        return;
                    }
                    busy.set(false);
                    seen = watch.after(seen).await;
                }
                Either::Second(newer) => seen = newer,
            }
        }
    })
}

impl Focusable for DiffView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle(cx)
    }
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The keys of the conditions of Compare Previous File and Compare Next File: written out, as the policy of the
        // texts reads them.
        let context = match (
            self.neighbor(false).is_some(),
            self.neighbor(true).is_some(),
        ) {
            (true, true) => Some("git-diff-previous-file git-diff-next-file"),
            (true, false) => Some("git-diff-previous-file"),
            (false, true) => Some("git-diff-next-file"),
            (false, false) => None,
        };
        let context = context.and_then(|context| KeyContext::parse(context).ok());
        let headers = self.headers(cx);
        v_flex()
            .id("git-diff")
            .size_full()
            .bg(cx.theme().background)
            .when_some(context, |this, context| this.key_context(context))
            .on_key_down(guarded_listener(
                cx,
                "views/diff.rs listener",
                |this, event: &KeyDownEvent, _, cx| {
                    let keystroke = &event.keystroke;
                    if keystroke.key == "space"
                        && !keystroke.modifiers.modified()
                        && this.toggle_current_group(cx)
                    {
                        cx.stop_propagation();
                    }
                },
            ))
            .child(self.toolbar(window, cx))
            .children(headers)
            .child(div().flex_1().min_h_0().child(self.body(window, cx)))
    }
}
