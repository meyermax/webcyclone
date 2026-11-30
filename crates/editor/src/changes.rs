//! The changes of a document against its base (GIT-1) and the annotations of its lines (GIT-6): what the
//! strip of the margin shows (`crate::gutter`). Why this way: `docs/decisions/0054-vcs-in-the-editor.md`.
//!
//! The provider of version control gives the base of the file seldom: when the document opens and when the
//! repository says that the bases changed. Everything that typing needs is done here: an edit moves the
//! groups of changed lines at once, on the main thread, by its lines; the text is compared with the base off
//! the main thread, one comparison at a time; the edits made meanwhile are played on its result, so a result
//! that comes late is still right. Typing never waits for the provider nor for a comparison (AR-4).

use std::{
    cell::RefCell,
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Pixels, Point, SharedString, Subscription,
    Task, WeakEntity, Window,
    component::input::{
        EditorState, InputEditsEvent, OverviewRulerDecoration, OverviewRulerDecorationCollection,
        OverviewRulerLane, Rope, RopeExt as _,
    },
};
use rust_i18n::t;
use webcyclone_core::{
    VcsStore, VcsUpdate,
    api::{
        commands::Argument,
        vcs::{Annotation, FileBase},
    },
    line_changes::{self, Base, Group, Kind, LineEdit},
};
use webcyclone_ui::VcsColors;

use crate::{document::Document, services::Services};

/// How many old lines the panel of a change shows.
pub const PANEL_LINES: usize = 12;

/// A text of fewer lines is compared after every edit; a bigger one when the typing pauses for
/// [`TYPING_PAUSE`], at the latest [`LONGEST_WAIT`] after the first edit the marks have not seen. A comparison
/// takes about a millisecond for 20 000 lines (`docs/plans/stage-3/report-step-4-core.md`). By the size, not
/// by the time a comparison took: what the user sees does not depend on how busy the machine is.
pub const BIG_TEXT_LINES: usize = 20_000;
pub const TYPING_PAUSE: Duration = Duration::from_millis(60);
pub const LONGEST_WAIT: Duration = Duration::from_millis(250);

/// What the strip shows of the changes of a document, for the tests and the readers of the screen: the
/// lines of the document of a group and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownChange {
    pub lines: Range<usize>,
    pub kind: Kind,
}

/// The column of annotations of a document.
enum Annotations {
    Off,
    /// The provider is asked; dropping the question cancels it.
    Asking {
        _question: Task<()>,
    },
    Shown(Arc<Annotated>),
}

/// The answer of the provider, by the lines of the base, with what the column writes.
pub(crate) struct Annotated {
    /// In the order of the lines of the base.
    lines: Vec<(Range<usize>, usize)>,
    pub(crate) labels: Vec<Label>,
    /// The widest label as it is drawn: measured by the first frame that draws them.
    width: std::sync::Mutex<Option<Pixels>>,
}

/// What the column writes for one revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    /// The date and the author.
    pub text: SharedString,
    /// The first line of the message and who made it when.
    pub tooltip: SharedString,
    pub revision: String,
}

impl Annotated {
    fn new(mut annotations: Vec<Annotation>) -> Self {
        annotations.sort_by_key(|annotation| annotation.lines.start.line);
        let mut lines = Vec::with_capacity(annotations.len());
        let mut labels = Vec::with_capacity(annotations.len());
        for annotation in annotations {
            let start = annotation.lines.start.line as usize;
            let end = annotation.lines.end.line as usize;
            // Whole lines; an end in the middle of a line takes the line too.
            let end = match annotation.lines.end.character {
                0 => end,
                _ => end + 1,
            };
            if end <= start {
                continue;
            }
            lines.push((start..end, labels.len()));
            labels.push(label(&annotation));
        }
        Self {
            lines,
            labels,
            width: std::sync::Mutex::new(None),
        }
    }

    pub(crate) fn width(&self) -> Option<Pixels> {
        *self
            .width
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn set_width(&self, width: Pixels) {
        *self
            .width
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(width);
    }

    /// The label of a line of the base.
    pub(crate) fn of(&self, line: usize) -> Option<&Label> {
        let after = self.lines.partition_point(|(lines, _)| lines.start <= line);
        let (lines, label) = self.lines.get(after.checked_sub(1)?)?;
        lines.contains(&line).then(|| &self.labels[*label])
    }
}

/// The date the core writes, in the time zone of the user (QA-4: its form is a text of the resources).
pub fn date(time: i64) -> String {
    let zone = jiff::tz::TimeZone::system();
    let Ok(timestamp) = jiff::Timestamp::from_second(time) else {
        return String::new();
    };
    let date = timestamp.to_zoned_datetime(zone).date();
    t!(
        "annotations.date",
        year = date.year(),
        month = format!("{:02}", date.month()),
        day = format!("{:02}", date.day())
    )
    .into_owned()
}

fn label(annotation: &Annotation) -> Label {
    let date = date(annotation.time);
    let author = single_line(&annotation.author);
    let summary = single_line(&annotation.summary);
    let text = t!("annotations.label", date = date, author = author).into_owned();
    let tooltip = t!(
        "annotations.tooltip",
        summary = summary,
        author = author,
        date = date,
        revision = annotation.revision
    );
    Label {
        text: text.into(),
        tooltip: tooltip.into_owned().into(),
        revision: annotation.revision.clone(),
    }
}

/// What a plugin gives is data: one line of it.
fn single_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_owned()
}

/// The open panel of a change: its group and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Panel {
    pub group: usize,
    pub at: Point<Pixels>,
}

/// Times that the measurements of typing read (AR-4, docs/plans/stage-3/report-step-4-core.md).
#[derive(Default)]
pub struct Timings {
    /// Of the handler of an edit on the main thread.
    pub on_edit: Vec<Duration>,
    /// Of a comparison off the main thread.
    pub comparisons: Vec<Duration>,
    /// From an edit to the groups of its text.
    pub lag: Vec<Duration>,
}

/// The changes and the annotations of the document of a tab.
pub struct Changes {
    document: WeakEntity<Document>,
    editor: Entity<EditorState>,
    services: Rc<Services>,
    /// The name of the file the base was asked for.
    path: String,
    /// A provider is there: the strip keeps the column of the bar, so the text does not move when the base
    /// comes.
    has_provider: bool,
    base: Option<Arc<Base>>,
    /// In the order of the lines.
    groups: Vec<Group>,
    /// Bumped by every edit; a comparison is for the version it started with.
    version: u64,
    /// The edits since the text of the comparison that runs, by lines, with their versions and times.
    log: Vec<(u64, Instant, LineEdit)>,
    /// The comparison that runs, or the pause before one in a big text.
    comparing: Option<Task<()>>,
    /// The text changed while a comparison ran: another one after it.
    again: bool,
    /// From how many lines a text is compared when the typing pauses: [`BIG_TEXT_LINES`], other in tests.
    big_text: usize,
    last_edit: Instant,
    /// The question of the base on its way; dropping it cancels it.
    asking: Option<Task<()>>,
    annotations: Annotations,
    ruler: Option<OverviewRulerDecorationCollection>,
    panel: Option<Panel>,
    timings: Option<Rc<RefCell<Timings>>>,
    _following: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// The statuses of the files changed: the tab says it in its color.
pub(crate) struct StatusesChanged;

impl EventEmitter<StatusesChanged> for Changes {}

impl Changes {
    pub(crate) fn new(document: &Entity<Document>, cx: &mut Context<Self>) -> Self {
        let (editor, services, path) = {
            let document = document.read(cx);
            (
                document.editor().clone(),
                document.services().clone(),
                document.name().to_owned(),
            )
        };
        let subscriptions = vec![
            cx.subscribe(&editor, Self::on_edits),
            // A rename gives the document another name: its base is another one.
            cx.observe(document, |this, document, cx| {
                if document.read(cx).name() != this.path {
                    this.path = document.read(cx).name().to_owned();
                    this.ask(cx);
                }
            }),
        ];
        let following = services.vcs.as_ref().map(|store| {
            let mut updates = store.subscribe();
            cx.spawn(async move |this, cx| {
                while let Some(updates) = updates.next().await {
                    let heard = this.update(cx, |this, cx| this.heard(updates, cx));
                    if heard.is_err() {
                        return;
                    }
                }
            })
        });
        let mut changes = Self {
            document: document.downgrade(),
            editor,
            services,
            path,
            has_provider: false,
            base: None,
            groups: Vec::new(),
            version: 0,
            log: Vec::new(),
            comparing: None,
            again: false,
            big_text: BIG_TEXT_LINES,
            last_edit: Instant::now(),
            asking: None,
            annotations: Annotations::Off,
            ruler: None,
            panel: None,
            timings: None,
            _following: following,
            _subscriptions: subscriptions,
        };
        changes.ask(cx);
        changes
    }

    fn store(&self) -> Option<&VcsStore> {
        self.services.vcs.as_ref()
    }

    /// Whether the strip keeps the column of the bar.
    pub fn is_on(&self) -> bool {
        self.has_provider
    }

    /// Whether a base is there: the document has marks, maybe none.
    pub fn has_base(&self) -> bool {
        self.base.is_some()
    }

    /// The groups shown, in the order of the lines.
    pub fn shown(&self) -> Vec<ShownChange> {
        let groups = self.groups.iter();
        let shown = groups.map(|group| ShownChange {
            lines: group.new.clone(),
            kind: group.kind(),
        });
        shown.collect()
    }

    pub(crate) fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub(crate) fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// Whether the column of annotations is on, also while the provider is asked.
    pub fn annotations_on(&self) -> bool {
        !matches!(self.annotations, Annotations::Off)
    }

    pub(crate) fn annotated(&self) -> Option<&Arc<Annotated>> {
        match &self.annotations {
            Annotations::Shown(annotated) => Some(annotated),
            Annotations::Off | Annotations::Asking { .. } => None,
        }
    }

    /// The label of a line of the document: none for a line that changed since the base.
    pub fn annotation(&self, line: usize) -> Option<Label> {
        let annotated = self.annotated()?;
        let line = line_changes::base_line(&self.groups, line)?;
        // The empty line after the last line break is no line of the base.
        let base = self.base.as_ref()?;
        if line >= base.line_count() {
            return None;
        }
        annotated.of(line).cloned()
    }

    pub(crate) fn panel(&self) -> Option<Panel> {
        self.panel
    }

    /// The group whose panel is open, with its old lines: for the tests and the readers of the screen.
    pub fn open_panel(&self) -> Option<(ShownChange, String)> {
        let panel = self.panel?;
        let group = self.groups.get(panel.group)?;
        let old = self.old_text(group).to_owned();
        let shown = ShownChange {
            lines: group.new.clone(),
            kind: group.kind(),
        };
        Some((shown, old))
    }

    /// The command of the provider for "Show Diff", if it has one.
    pub fn diff_command(&self) -> Option<String> {
        self.store()?.provider()?.diff_command
    }

    /// Takes every text for a big one, which is compared when the typing pauses: for the tests, whose texts
    /// are small.
    pub fn compare_as_a_big_text(&mut self) {
        self.big_text = 0;
    }

    /// Starts writing down the times of typing.
    pub fn record_timings(&mut self) -> Rc<RefCell<Timings>> {
        self.timings.get_or_insert_default().clone()
    }

    pub(crate) fn old_text(&self, group: &Group) -> &str {
        match &self.base {
            Some(base) => base.lines(group.old.clone()),
            None => "",
        }
    }

    /// What the store says now.
    fn heard(&mut self, updates: std::collections::BTreeSet<VcsUpdate>, cx: &mut Context<Self>) {
        let mine = updates.iter().any(|update| match update {
            VcsUpdate::Provider | VcsUpdate::Bases => true,
            VcsUpdate::Base(path) => *path == self.path,
            VcsUpdate::Statuses => false,
        });
        if mine {
            self.ask(cx);
        }
        if updates.contains(&VcsUpdate::Statuses) {
            cx.emit(StatusesChanged);
        }
    }

    /// Asks the provider for the base, and for the annotations if they are on; without a provider, forgets
    /// what it gave.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let provider = self.store().and_then(VcsStore::provider);
        let has_provider = provider.is_some();
        if has_provider != self.has_provider {
            self.has_provider = has_provider;
            cx.notify();
        }
        if !has_provider {
            self.forget(cx);
            return;
        }
        let Some(request) = self.services.calls.vcs_base(&self.path) else {
            return;
        };
        let encoding = match self.document.upgrade() {
            Some(document) => document.read(cx).format().encoding,
            None => return,
        };
        self.asking = Some(cx.spawn(async move |this, cx| {
            // An error or no answer in time: no marks; the user is not told.
            let base = request.await.ok().flatten();
            let decoded = cx
                .background_spawn(async move {
                    let FileBase { content, revision } = base?;
                    let text = line_changes::decode_base(&content, encoding)?;
                    Some(Arc::new(Base::new(text, revision)))
                })
                .await;
            let _ = this.update(cx, |this, cx| this.based(decoded, cx));
        }));
        if self.annotations_on() {
            self.ask_annotations(cx);
        }
    }

    /// No provider, or it is gone: no marks, no column.
    fn forget(&mut self, cx: &mut Context<Self>) {
        self.asking = None;
        self.comparing = None;
        self.base = None;
        self.groups.clear();
        self.log.clear();
        self.panel = None;
        self.annotations = Annotations::Off;
        if let Some(ruler) = self.ruler.take() {
            ruler.dispose(cx);
        }
        cx.notify();
    }

    fn based(&mut self, base: Option<Arc<Base>>, cx: &mut Context<Self>) {
        self.asking = None;
        self.base = base;
        // The comparison of another base is of no use.
        self.comparing = None;
        self.log.clear();
        if self.base.is_none() {
            self.groups.clear();
            self.panel = None;
            self.show_on_the_ruler(cx);
            cx.notify();
            return;
        }
        self.compare(cx);
    }

    /// An edit: the groups move at once; a comparison of the new text comes after.
    fn on_edits(
        &mut self,
        _: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if self.base.is_none() {
            return;
        }
        let began = Instant::now();
        self.version += 1;
        for (edit, _) in event.edits() {
            let edit = LineEdit {
                start: edit.start_position.row,
                old_end: edit.old_end_position.row,
                new_end: edit.new_end_position.row,
            };
            line_changes::shift(&mut self.groups, edit);
            self.log.push((self.version, began, edit));
        }
        // Its group may be another one now.
        self.panel = None;
        self.last_edit = cx.background_executor().now();
        self.want_comparison(cx);
        if let Some(timings) = &self.timings {
            timings.borrow_mut().on_edit.push(began.elapsed());
        }
        cx.notify();
    }

    /// A comparison of the text as it is now: at once, one at a time. A text of [`BIG_TEXT_LINES`] or more
    /// is compared when the typing pauses for [`TYPING_PAUSE`], at the latest
    /// [`LONGEST_WAIT`] after the first edit it did not see: every keystroke of a file of 100 000 lines would
    /// take a few milliseconds of a processor that others need. The groups move with the edits meanwhile.
    fn want_comparison(&mut self, cx: &mut Context<Self>) {
        if self.comparing.is_some() {
            self.again = true;
            return;
        }
        if self.editor.read(cx).text().lines_len() < self.big_text {
            self.compare(cx);
            return;
        }
        // The clock of the executor: the one of the tests too.
        let first = cx.background_executor().now();
        self.comparing = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TYPING_PAUSE).await;
                let now = cx.background_executor().now();
                let paused = this.update(cx, |this, _| {
                    now - this.last_edit >= TYPING_PAUSE || now - first >= LONGEST_WAIT
                });
                if paused.unwrap_or(true) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.comparing = None;
                this.compare(cx);
            });
        }));
    }

    /// Compares the text of the editor with the base off the main thread. The rope is shared, not copied.
    fn compare(&mut self, cx: &mut Context<Self>) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let rope: Rope = self.editor.read(cx).text().clone();
        let version = self.version;
        self.again = false;
        self.comparing = Some(cx.spawn(async move |this, cx| {
            let compared = cx
                .background_spawn(async move {
                    let began = Instant::now();
                    // A text bigger than the limit has no marks.
                    let groups = (rope.len() <= line_changes::LARGEST).then(|| {
                        let text = rope.to_string();
                        line_changes::compare(base.text(), &text)
                    });
                    (groups, began.elapsed())
                })
                .await;
            let _ = this.update(cx, |this, cx| this.compared(version, compared, cx));
        }));
    }

    fn compared(
        &mut self,
        version: u64,
        (groups, took): (Option<Vec<Group>>, Duration),
        cx: &mut Context<Self>,
    ) {
        self.comparing = None;
        if let Some(timings) = &self.timings {
            let mut timings = timings.borrow_mut();
            timings.comparisons.push(took);
            // The edit that made the compared text: the marks of its text are here now.
            let edit = self
                .log
                .iter()
                .rev()
                .find(|(logged, _, _)| *logged == version);
            if let Some((_, at, _)) = edit {
                timings.lag.push(at.elapsed());
            }
        }
        // The edits made while it was compared move its groups as they moved the shown ones.
        self.log.retain(|(logged, _, _)| *logged > version);
        let mut groups = groups.unwrap_or_default();
        for (_, _, edit) in &self.log {
            line_changes::shift(&mut groups, *edit);
        }
        self.groups = groups;
        self.show_on_the_ruler(cx);
        if self.again || version != self.version {
            self.again = false;
            self.want_comparison(cx);
        }
        cx.notify();
    }

    /// The marks on the scroll bar, in the lane of version control (`OverviewRulerLane::Left`). The editor
    /// moves and draws every mark with every keystroke and frame, so there are at most [`RULER_MARKS`]: groups
    /// closer than a part of the text are one mark, as they are one pixel of the bar anyway.
    fn show_on_the_ruler(&mut self, cx: &mut Context<Self>) {
        let colors = webcyclone_ui::ThemeRoles::global(cx).vcs;
        let rope = self.editor.read(cx).text().clone();
        let marks: Vec<_> = ruler_runs(&self.groups, rope.lines_len())
            .into_iter()
            .map(|(lines, kind)| {
                let span = line_span(
                    &rope,
                    &Group {
                        old: 0..0,
                        new: lines,
                    },
                );
                OverviewRulerDecoration::new(span)
                    .with_lane(OverviewRulerLane::Left)
                    .with_color(color(kind, &colors))
            })
            .collect();
        match &self.ruler {
            Some(ruler) => ruler.set(marks, cx),
            None if !marks.is_empty() => {
                let ruler = self.editor.update(cx, |editor, cx| {
                    editor.create_overview_ruler_decorations_collection(marks, cx)
                });
                self.ruler = Some(ruler);
            }
            None => {}
        }
    }

    /// Opens the panel of a group, or closes it when it is open.
    pub(crate) fn toggle_panel(&mut self, group: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.panel = match self.panel {
            Some(open) if open.group == group => None,
            _ => Some(Panel { group, at }),
        };
        cx.notify();
    }

    pub(crate) fn close_panel(&mut self, cx: &mut Context<Self>) {
        if self.panel.take().is_some() {
            cx.notify();
        }
    }

    /// The old lines of groups come back (GIT-1): one edit of the editor, one step of undo.
    pub(crate) fn revert(&mut self, groups: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let rope = self.editor.read(cx).text().clone();
        let edits: Vec<(Range<usize>, String)> = groups
            .iter()
            .filter_map(|group| self.groups.get(*group))
            .map(|group| (line_span(&rope, group), self.old_text(group).to_owned()))
            .collect();
        self.panel = None;
        if edits.is_empty() {
            return;
        }
        self.editor
            .update(cx, |editor, cx| editor.apply_edits(edits, window, cx));
        cx.notify();
    }

    /// The groups at the lines of the selections.
    pub(crate) fn groups_at_selections(&self, cx: &App) -> Vec<usize> {
        let editor = self.editor.read(cx);
        let text = editor.text();
        let mut found = Vec::new();
        for (range, _) in editor.selected_ranges() {
            let first = text.offset_to_point(range.start).row;
            let last = text.offset_to_point(range.end).row;
            for (index, group) in self.groups.iter().enumerate() {
                let (start, end) = (group.new.start, group.new.end.max(group.new.start + 1));
                if start <= last && first < end && !found.contains(&index) {
                    found.push(index);
                }
            }
        }
        found.sort_unstable();
        found
    }

    /// The caret goes to the start of the next group after its line, or the one before; round.
    pub(crate) fn go_to_change(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        if self.groups.is_empty() {
            return false;
        }
        let editor = self.editor.read(cx);
        let text = editor.text();
        let line = text.offset_to_point(editor.cursor()).row;
        let groups = &self.groups;
        let target = match forward {
            true => groups
                .iter()
                .position(|group| group.new.start > line)
                .unwrap_or(0),
            false => {
                // The groups before the one of the caret, or before its line.
                let here = line_changes::group_at(groups, line);
                let before =
                    here.unwrap_or_else(|| groups.partition_point(|group| group.new.start < line));
                before.checked_sub(1).unwrap_or(groups.len() - 1)
            }
        };
        let start = self.groups[target].new.start;
        let offset = match start >= text.lines_len() {
            true => text.len(),
            false => text.line_start_offset(start),
        };
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(offset..offset, cx)
        });
        cx.notify();
        true
    }

    /// The column of annotations goes on, asking the provider, or off.
    pub(crate) fn toggle_annotations(&mut self, cx: &mut Context<Self>) {
        match self.annotations_on() {
            true => self.annotations = Annotations::Off,
            false if self.has_provider => self.ask_annotations(cx),
            false => {}
        }
        cx.notify();
    }

    fn ask_annotations(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.services.calls.vcs_annotations(&self.path) else {
            return;
        };
        let messages = self.services.messages.clone();
        let question = cx.spawn(async move |this, cx| {
            let answer = request.await;
            let annotated = match answer {
                Ok(annotations) => {
                    cx.background_spawn(async move { Arc::new(Annotated::new(annotations)) })
                        .await
                }
                Err(error) => {
                    // The user asked for them and waits: what went wrong is said.
                    messages.command_failed(error);
                    let _ = this.update(cx, |this, cx| {
                        this.annotations = Annotations::Off;
                        cx.notify();
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.annotations = Annotations::Shown(annotated);
                cx.notify();
            });
        });
        self.annotations = Annotations::Asking {
            _question: question,
        };
    }

    /// A click on an annotation: the command of the provider with the file and the revision.
    pub(crate) fn annotation_clicked(&self, revision: &str, cx: &mut Context<Self>) {
        let Some(command) = self
            .store()
            .and_then(|store| store.provider()?.annotation_command)
        else {
            return;
        };
        let arguments = vec![
            Argument::new("path", self.path.clone()),
            Argument::new("revision", revision),
        ];
        self.run(&command, arguments, cx);
    }

    /// "Show Diff" of the panel: the command of the provider with the file and the line of the change.
    pub(crate) fn show_diff(&mut self, group: usize, cx: &mut Context<Self>) {
        let Some(command) = self.diff_command() else {
            return;
        };
        let (Some(group), Some(document)) = (self.groups.get(group), self.document.upgrade())
        else {
            return;
        };
        let document = document.read(cx);
        let start = line_span(self.editor.read(cx).text(), group).start;
        let line = document.position(start).line;
        let arguments = vec![
            Argument::new("path", self.path.clone()),
            Argument::new("line", i64::from(line)),
        ];
        self.panel = None;
        self.run(&command, arguments, cx);
        cx.notify();
    }

    /// Runs a command of the provider; what goes wrong with it is said, as for a command of the user.
    fn run(&self, command: &str, arguments: Vec<Argument>, cx: &mut Context<Self>) {
        let messages = self.services.messages.clone();
        match self.services.calls.run_command(command, arguments) {
            Ok(call) => cx
                .background_spawn(async move {
                    if let Err(error) = call.await {
                        messages.command_failed(error);
                    }
                })
                .detach(),
            Err(error) => messages.command_failed(error),
        }
    }
}

/// How many marks of the changes the scroll bar has at most.
pub const RULER_MARKS: usize = 400;

/// The lines of the marks on the scroll bar: groups closer than `lines / RULER_MARKS` to the one before are
/// joined; a mark of groups of different kinds is a modified one.
pub fn ruler_runs(groups: &[Group], lines: usize) -> Vec<(Range<usize>, Kind)> {
    let near = (lines / RULER_MARKS).max(1);
    let mut runs: Vec<(Range<usize>, Kind)> = Vec::new();
    for group in groups {
        let kind = group.kind();
        match runs.last_mut() {
            Some((run, run_kind)) if group.new.start <= run.end + near => {
                run.end = run.end.max(group.new.end);
                if *run_kind != kind {
                    *run_kind = Kind::Modified;
                }
            }
            _ => runs.push((group.new.clone(), kind)),
        }
    }
    runs
}

/// The bytes of the lines of a group in the rope; an empty group is the start of its line.
pub(crate) fn line_span(rope: &Rope, group: &Group) -> Range<usize> {
    let lines = rope.lines_len();
    let at = |line: usize| match line >= lines {
        true => rope.len(),
        false => rope.line_start_offset(line),
    };
    at(group.new.start)..at(group.new.end)
}

/// The color of a group: the theme roles of version control (UI-5).
pub fn color(kind: Kind, colors: &VcsColors) -> gpui_kit::Hsla {
    match kind {
        Kind::Added => colors.added,
        Kind::Modified => colors.modified,
        Kind::Deleted => colors.deleted,
    }
}
