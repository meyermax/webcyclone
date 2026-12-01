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

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window, canvas,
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
use webcyclone_plugin_api::texts::Message;
use webcyclone_view_api::{ViewHost, guarded, guarded_listener};

use crate::{
    commit::{Commit, GroupKey, group_keys},
    diff::{
        Change, DiffKey, DiffSource, Difference, Either, Group, Problem, Revision, Sides,
        commands::{NEXT_DIFFERENCE, PREVIOUS_DIFFERENCE, REVERT_DIFFERENCE, TOGGLE_DIFF_LAYOUT},
        first_of,
    },
};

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
}

impl DiffView {
    pub fn new(
        key: DiffKey,
        source: Arc<dyn DiffSource>,
        view_host: Rc<dyn ViewHost>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mode = layout(source.split());
        let state = cx.new(|cx| DiffState::new(Vec::new(), cx).with_mode(mode));
        let busy = Rc::new(Cell::new(true));
        let reading = read(key.clone(), source.clone(), busy.clone(), cx);
        // The flags of the groups of a tab of a commit follow what the window Commit and the commands choose.
        let commit = source.commit().filter(|_| key.for_commit);
        let choosing = commit.clone().map(|commit| {
            cx.spawn(async move |view, cx| {
                let mut seen = commit.signal().seen();
                loop {
                    seen = commit.signal().after(seen).await;
                    if view.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
        Self {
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
        }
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
        format!("{} {mode} {what}", self.key.encode())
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

    /// The next group, or the one before; round, the first one first (`git.next-difference`).
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.groups().len();
        if count == 0 {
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
        if !self.key.is_working() || self.key.for_commit {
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

    /// What the toolbar says of the groups: "Change 2 of 3", or "3 changes" ("1 change") when none is the
    /// current one; nothing without a group.
    pub fn position(&self) -> String {
        let message = match (self.current, self.groups().len()) {
            (_, 0) => return String::new(),
            // Found by the acceptance of stage 3: the toolbar said "1 changes".
            (None, 1) => Message::new("diff.count_one"),
            (None, groups) => Message::new("diff.count").with("count", groups.to_string()),
            (Some(current), groups) => Message::new("diff.position")
                .with("current", (current + 1).to_string())
                .with("count", groups.to_string()),
        };
        self.view_host.message(&message).into()
    }

    fn toolbar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = |key: &str| self.view_host.text(key);
        let groups = self.groups().len();
        let split = self.state.read(cx).mode() == DiffMode::Split;
        let host = self.view_host.clone();
        let run = move |command: &'static str| {
            let host = host.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                host.run(command, window, cx)
            }
        };
        let position = self.position();
        let can_revert = self.key.is_working() && !self.key.for_commit && groups > 0;
        let _ = window;
        h_flex()
            .id("diff-toolbar")
            .flex_shrink_0()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab_bar)
            .child(
                Button::new("diff-previous")
                    .icon(IconName::ArrowUp)
                    .ghost()
                    .xsmall()
                    .tab_stop(false)
                    .disabled(groups == 0)
                    .tooltip(text("commands.previous-difference"))
                    .on_click(guarded("views/diff.rs on_click", run(PREVIOUS_DIFFERENCE))),
            )
            .child(
                Button::new("diff-next")
                    .icon(IconName::ArrowDown)
                    .ghost()
                    .xsmall()
                    .tab_stop(false)
                    .disabled(groups == 0)
                    .tooltip(text("commands.next-difference"))
                    .on_click(guarded("views/diff.rs on_click", run(NEXT_DIFFERENCE))),
            )
            .child(
                div()
                    .min_w(px(64.))
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(position),
            )
            .child(
                Button::new("diff-split")
                    .label(text("diff.layout.split"))
                    .ghost()
                    .xsmall()
                    .tab_stop(false)
                    .selected(split)
                    // The layout that is shown is only marked; the other one switches to itself.
                    .when(!split, |button| {
                        button.on_click(guarded("views/diff.rs on_click", run(TOGGLE_DIFF_LAYOUT)))
                    }),
            )
            .child(
                Button::new("diff-unified")
                    .label(text("diff.layout.unified"))
                    .ghost()
                    .xsmall()
                    .tab_stop(false)
                    .selected(!split)
                    .when(split, |button| {
                        button.on_click(guarded("views/diff.rs on_click", run(TOGGLE_DIFF_LAYOUT)))
                    }),
            )
            .when(can_revert, |bar| {
                bar.child(
                    Button::new("diff-revert")
                        .icon(IconName::Undo)
                        .ghost()
                        .xsmall()
                        .tab_stop(false)
                        .tooltip(text("commands.revert-difference"))
                        .on_click(guarded("views/diff.rs on_click", run(REVERT_DIFFERENCE))),
                )
            })
            .child(div().flex_1())
            .children(self.sides_text(cx))
            .children(
                self.note
                    .clone()
                    .map(|note| div().text_xs().text_color(cx.theme().danger).child(note)),
            )
    }

    /// The labels of the sides and how the file changed.
    fn sides_text(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let Shown::Difference(compared) = &self.shown else {
            return None;
        };
        let (old, new) = (&compared.sides.old, &compared.sides.new);
        let change = match compared.difference.change() {
            Change::Added if compared.sides.untracked => {
                Some(Message::new("diff.change.untracked"))
            }
            Change::Added => Some(Message::new("diff.change.added")),
            Change::Deleted => Some(Message::new("diff.change.deleted")),
            Change::Renamed => {
                Some(Message::new("diff.change.renamed").with("path", old.path.as_str()))
            }
            Change::Modified | Change::Unchanged => None,
        };
        let labels = Message::new("diff.sides")
            .with("old", self.view_host.message(&old.label).to_string())
            .with("new", self.view_host.message(&new.label).to_string());
        Some(
            h_flex()
                .gap_2()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .children(change.map(|change| self.view_host.message(&change)))
                .child(self.view_host.message(&labels)),
        )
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
        let can_revert = self.key.is_working() && !self.key.for_commit;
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
                Marker::Group(group) if chosen.is_some() => {
                    let is_chosen = chosen
                        .as_ref()
                        .and_then(|chosen| chosen.get(group).copied())
                        .unwrap_or(true);
                    let view = view.clone();
                    let theme = cx.theme();
                    let label = match is_chosen {
                        true => include.clone(),
                        false => partly.clone(),
                    };
                    div()
                        .id(("diff-choose", group))
                        .test_support()
                        .role(gpui_kit::Role::CheckBox)
                        .aria_label(label)
                        .aria_toggled(match is_chosen {
                            true => gpui_kit::Toggled::True,
                            false => gpui_kit::Toggled::False,
                        })
                        .relative()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(12.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_sm()
                                .border_1()
                                .border_color(match is_chosen {
                                    true => theme.primary,
                                    false => theme.input,
                                })
                                .when(is_chosen, |this| {
                                    this.bg(theme.primary).text_color(theme.primary_foreground)
                                })
                                .when(!can_choose, |this| this.opacity(0.5))
                                .when(is_chosen, |this| {
                                    this.child(Icon::new(IconName::Check).xsmall())
                                }),
                        )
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
                        .child(drawn)
                        .into_any_element()
                }
                Marker::Group(group) => {
                    let is_current = current == Some(group);
                    let (view, host) = (view.clone(), host.clone());
                    let color = match is_current {
                        true => cx.theme().primary,
                        false => cx.theme().muted_foreground,
                    };
                    div()
                        .id(("diff-group", group))
                        .test_support()
                        .relative()
                        .size_full()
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
                        .when(!can_revert && is_current, |this| this.child("▸"))
                        .child(drawn)
                        .into_any_element()
                }
            }
        };
        let painted = self.painted.clone();
        let _ = window;
        div()
            .relative()
            .size_full()
            .child(
                Diff::new(&self.state)
                    .size_full()
                    .header_visible(false)
                    .hunk_separator(DiffHunkSeparator::LineInfo)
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
        v_flex()
            .id("git-diff")
            .size_full()
            .bg(cx.theme().background)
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
            .child(div().flex_1().min_h_0().child(self.body(window, cx)))
    }
}
