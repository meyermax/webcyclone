//! The changes of a document against its base (GIT-1) and the annotations of its lines (GIT-6): what the
//! strip of the margin shows (`crate::gutter`). Why this way: `docs/decisions/0054-vcs-in-the-editor.md`.
//!
//! The provider of version control gives the base of the file seldom: when the document opens and when the
//! repository says that the bases changed. Everything that typing needs is done here: an edit moves the
//! groups of changed lines at once, on the main thread, by its lines; the text is compared with the base off
//! the main thread, one comparison at a time; the edits made meanwhile are played on its result, so a result
//! that comes late is still right. Typing never waits for the provider nor for a comparison (AR-4).
//!
//! The annotations are one answer of the provider for the document, which the column (GIT-6) and the text after
//! the line of the caret (UI-22, `docs/decisions/0146-inline-blame.md`) share: asked when the column goes on, or as
//! soon as a tab in front has a base, for the text after the line of the caret; kept, asked again with the next base.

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
        settings::Settings as _,
        values::Value,
        vcs::{Annotation, FileBase},
    },
    line_changes::{self, Base, Group, Kind, LineEdit},
};
use webcyclone_ui::{VcsColors, look::AnnotationPart};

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

/// The setting: whether the annotation of the line of the caret is written after its end (UI-22).
pub const INLINE_ANNOTATIONS: &str = "editor.inline-annotations";

/// The setting in the manifest of the editor: on unless the user turns it off; read again when it changes.
pub(crate) fn contributions() -> Vec<webcyclone_core::api::manifest::Contribution> {
    vec![
        webcyclone_core::api::settings::Setting {
            key: INLINE_ANNOTATIONS.into(),
            kind: webcyclone_core::api::values::ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.inline_annotations".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ]
}

/// What the strip shows of the changes of a document, for the tests and the readers of the screen: the
/// lines of the document of a group and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownChange {
    pub lines: Range<usize>,
    pub kind: Kind,
}

/// The answer of the provider about the annotations of the document: one for the column and the line of the caret.
enum Answer {
    Unasked,
    /// The provider is asked; dropping the question cancels it.
    Asking {
        _question: Task<()>,
    },
    Kept(Arc<Annotated>),
    /// Refused or failed: asked again with the next base, or when the user turns the column on.
    Refused,
}

/// The line of the main caret, for the annotation after its end (UI-22).
struct Caret {
    /// The setting [`INLINE_ANNOTATIONS`].
    enabled: bool,
    /// The tab drew a frame since it came to the front: the annotations are asked for it as soon as there is a base.
    shown: bool,
    line: Option<usize>,
    /// The lines the edits since the last comparison touched, with the lines between them: none of them is taken for
    /// a line of the base until a comparison says so, so the text goes at once from a line the user types on.
    edited: Option<Range<usize>>,
}

/// The answer of the provider, by the lines of the base, with what the column writes.
pub(crate) struct Annotated {
    /// In the order of the lines of the base.
    lines: Vec<(Range<usize>, usize)>,
    pub(crate) labels: Vec<Label>,
    /// The widest label as it is drawn: measured by the first frame that draws them.
    width: std::sync::Mutex<Option<Pixels>>,
}

/// What the column and the line of the caret write for one revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    /// The date and the author: the column.
    pub text: SharedString,
    /// The author, the date and the time, the first line of the message: after the line of the caret.
    pub inline: SharedString,
    /// The parts of [`Label::inline`] that have their own colors, in their order.
    pub inline_parts: Arc<[(Range<usize>, AnnotationPart)]>,
    /// The first line of the message and who made it when.
    pub tooltip: SharedString,
    pub revision: String,
}

impl Annotated {
    fn new(mut annotations: Vec<Annotation>) -> Self {
        annotations.sort_by_key(|annotation| annotation.lines.start.line);
        let mut lines = Vec::with_capacity(annotations.len());
        let mut labels = Vec::with_capacity(annotations.len());
        let zone = jiff::tz::TimeZone::system();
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
            labels.push(label(&annotation, &zone));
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

/// The date and the time the line of the caret writes, in the time zone of the user, as [`date`] does.
pub fn date_time(time: i64) -> String {
    date_time_in(time, &jiff::tz::TimeZone::system())
}

/// The date and the time in a time zone, in the form of the resources.
fn date_time_in(time: i64, zone: &jiff::tz::TimeZone) -> String {
    let Ok(timestamp) = jiff::Timestamp::from_second(time) else {
        return String::new();
    };
    let zoned = timestamp.to_zoned_datetime(zone.clone());
    let date = t!(
        "annotations.date",
        year = zoned.year(),
        month = format!("{:02}", zoned.month()),
        day = format!("{:02}", zoned.day())
    );
    let time = t!(
        "annotations.time",
        hour = format!("{:02}", zoned.hour()),
        minute = format!("{:02}", zoned.minute())
    );
    t!("annotations.date_time", date = date, time = time).into_owned()
}

fn label(annotation: &Annotation, zone: &jiff::tz::TimeZone) -> Label {
    let date = date(annotation.time);
    let author = single_line(&annotation.author);
    let summary = single_line(&annotation.summary);
    let text = t!("annotations.label", date = date, author = author).into_owned();
    let when = date_time_in(annotation.time, zone);
    // The form without its values: each value is a part with its own color.
    let form = match summary.is_empty() {
        true => t!("annotations.inline_bare"),
        false => t!("annotations.inline"),
    };
    let values = [
        ("author", author.as_str(), AnnotationPart::Author),
        ("when", when.as_str(), AnnotationPart::Time),
        ("summary", summary.as_str(), AnnotationPart::Summary),
    ];
    let (inline, inline_parts) = fill(&form, &values);
    let tooltip = t!(
        "annotations.tooltip",
        summary = summary,
        author = author,
        date = date,
        revision = annotation.revision
    );
    Label {
        text: text.into(),
        inline: inline.into(),
        inline_parts: inline_parts.into(),
        tooltip: tooltip.into_owned().into(),
        revision: annotation.revision.clone(),
    }
}

/// A form of the resources with its values `%{name}`, and the part of each piece of the text: a value has the part
/// given with it, what the form has between the values is a separator. A value is never read as a form.
fn fill(
    form: &str,
    values: &[(&str, &str, AnnotationPart)],
) -> (String, Vec<(Range<usize>, AnnotationPart)>) {
    let mut text = String::new();
    let mut parts = Vec::new();
    let mut push = |piece: &str, part: AnnotationPart| {
        if !piece.is_empty() {
            let start = text.len();
            text.push_str(piece);
            parts.push((start..text.len(), part));
        }
    };
    let mut rest = form;
    while let Some(start) = rest.find("%{") {
        let Some(length) = rest[start..].find('}') else {
            break;
        };
        push(&rest[..start], AnnotationPart::Separator);
        let name = &rest[start + 2..start + length];
        match values.iter().find(|(key, _, _)| *key == name) {
            Some((_, value, part)) => push(value, *part),
            None => push(&rest[start..=start + length], AnnotationPart::Separator),
        }
        rest = &rest[start + length + 1..];
    }
    push(rest, AnnotationPart::Separator);
    (text, parts)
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
    /// The column of annotations is on.
    column: bool,
    answer: Answer,
    caret: Caret,
    ruler: Option<OverviewRulerDecorationCollection>,
    panel: Option<Panel>,
    timings: Option<Rc<RefCell<Timings>>>,
    /// The groups are of the base: a comparison with it ended. Before, no line is known to be one of the base.
    matched: bool,
    _following: Option<Task<()>>,
    _setting: Task<()>,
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
            // The caret comes to another line: the text after the line it left goes in the same frame.
            cx.observe(&editor, |this, _, cx| this.caret_maybe_moved(cx)),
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
        // The setting is turned on and off while the tab is open.
        let mut settings = services.settings.subscribe();
        let setting = cx.spawn(async move |this, cx| {
            while let Some(change) = settings.next().await {
                let ours = change.key == INLINE_ANNOTATIONS;
                if ours && this.update(cx, |this, cx| this.read_setting(cx)).is_err() {
                    return;
                }
            }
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
            column: false,
            answer: Answer::Unasked,
            caret: Caret {
                enabled: false,
                shown: false,
                line: None,
                edited: None,
            },
            ruler: None,
            panel: None,
            timings: None,
            matched: false,
            _following: following,
            _setting: setting,
            _subscriptions: subscriptions,
        };
        changes.caret.enabled = changes.setting_is_on();
        changes.ask(cx);
        changes.caret_maybe_moved(cx);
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
        self.column
    }

    /// The answer, when the column is on and has it.
    pub(crate) fn annotated(&self) -> Option<&Arc<Annotated>> {
        self.column.then(|| self.kept()).flatten()
    }

    fn kept(&self) -> Option<&Arc<Annotated>> {
        match &self.answer {
            Answer::Kept(annotated) => Some(annotated),
            Answer::Unasked | Answer::Asking { .. } | Answer::Refused => None,
        }
    }

    /// Whether the answer about the annotations is kept, whoever asked for it.
    pub fn has_annotations(&self) -> bool {
        self.kept().is_some()
    }

    /// The label of a line of the document: none for a line that changed since the base, or without an answer.
    pub fn annotation(&self, line: usize) -> Option<Label> {
        let annotated = self.kept()?;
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
        // The annotations are of the base: asked again at once by the column that is on, and for the text after the
        // line of the caret of a tab in front; for a tab behind, when it comes to the front.
        if self.column {
            self.ask_annotations(cx);
        } else {
            self.answer = Answer::Unasked;
            self.want_answer(cx);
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
        self.column = false;
        self.answer = Answer::Unasked;
        self.matched = false;
        self.caret.edited = None;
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
        self.matched = false;
        self.caret.edited = None;
        if self.base.is_none() {
            self.groups.clear();
            self.panel = None;
            self.show_on_the_ruler(cx);
            cx.notify();
            return;
        }
        self.compare(cx);
        // The first base of a tab in front: the annotations are asked with the comparison.
        self.want_answer(cx);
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
            // The text after an edited line goes at once, before the comparison says that the line changed.
            self.caret.edited = Some(edited_lines(self.caret.edited.take(), edit));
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
        // The lines of the base are known now, also the edited ones, unless edits came after the compared text.
        self.matched = true;
        if self.log.is_empty() {
            self.caret.edited = None;
        }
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

    /// The column of annotations goes on, asking the provider unless the answer is kept, or off.
    pub(crate) fn toggle_annotations(&mut self, cx: &mut Context<Self>) {
        match self.column {
            true => self.column = false,
            false if self.has_provider => {
                self.column = true;
                if matches!(self.answer, Answer::Unasked | Answer::Refused) {
                    self.ask_annotations(cx);
                }
            }
            false => {}
        }
        cx.notify();
    }

    /// Asks the provider for the annotations. A refusal or an error is said only when the column is on then: the
    /// user turned it on and waits; the line of the caret says nothing (UI-22).
    fn ask_annotations(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.services.calls.vcs_annotations(&self.path) else {
            return;
        };
        let messages = self.services.messages.clone();
        let question = cx.spawn(async move |this, cx| {
            let answer = match request.await {
                Ok(annotations) => Answer::Kept(
                    cx.background_spawn(async move { Arc::new(Annotated::new(annotations)) })
                        .await,
                ),
                Err(error) => {
                    let _ = this.update(cx, |this, _| {
                        if this.column {
                            messages.command_failed(error);
                            this.column = false;
                        }
                    });
                    Answer::Refused
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.answer = answer;
                cx.notify();
            });
        });
        self.answer = Answer::Asking {
            _question: question,
        };
    }

    fn setting_is_on(&self) -> bool {
        let setting = self.services.settings.get(INLINE_ANNOTATIONS.into());
        !matches!(setting, Ok(Value::Boolean(false)))
    }

    /// The setting changed: off, the text goes and nothing is asked for it; on, the text is there at once, asked for
    /// a tab in front.
    fn read_setting(&mut self, cx: &mut Context<Self>) {
        let enabled = self.setting_is_on();
        if enabled == self.caret.enabled {
            return;
        }
        self.caret.enabled = enabled;
        self.want_answer(cx);
        cx.notify();
    }

    /// The editor changed: when the main caret is on another line, the text after the line it left goes and the one
    /// after the new line comes in the same frame. Only the line of the caret is looked up.
    fn caret_maybe_moved(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let line = editor.text().offset_to_point(editor.cursor()).row;
        if self.caret.line == Some(line) {
            return;
        }
        self.caret.line = Some(line);
        if self.caret.enabled && self.kept().is_some() {
            cx.notify();
        }
    }

    /// Whether the tab drew a frame since it came to the front.
    pub(crate) fn is_shown(&self) -> bool {
        self.caret.shown
    }

    /// The tab drew a frame in front: the layer of the margin tells after the frame, so the opening of a file does not
    /// wait for the question. The annotations are asked now if the text after the line of the caret needs them.
    pub(crate) fn came_to_the_front(&mut self, cx: &mut Context<Self>) {
        self.caret.shown = true;
        self.want_answer(cx);
    }

    /// The tab went behind another one: it draws no frames and asks nothing until it is in front again.
    pub(crate) fn went_behind(&mut self) {
        self.caret.shown = false;
    }

    /// The line of the caret, when the text after its end is wanted: the setting is on, a provider gave the base and
    /// it was compared, and the line is one of the base that no edit touched since. The focus is the layer's to see.
    fn inline_line(&self) -> Option<usize> {
        let caret = &self.caret;
        if !(caret.enabled && self.has_provider && self.matched) {
            return None;
        }
        let line = caret.line?;
        if caret
            .edited
            .as_ref()
            .is_some_and(|edited| edited.contains(&line))
        {
            return None;
        }
        let base = self.base.as_ref()?;
        let line_of_base = line_changes::base_line(&self.groups, line)?;
        (line_of_base < base.line_count()).then_some(line)
    }

    /// A tab in front whose file has a base asks for the annotations at once, for the text after the line of the
    /// caret, wherever the caret is and whether the editor has the focus or not: once, in the background, without a
    /// word when they do not come.
    fn want_answer(&mut self, cx: &mut Context<Self>) {
        let caret = &self.caret;
        let wanted = caret.enabled && caret.shown && self.has_provider && self.base.is_some();
        if wanted && matches!(self.answer, Answer::Unasked) {
            self.ask_annotations(cx);
        }
    }

    /// The line of the main caret and its label, when the text after its end is shown (UI-22). The layer draws it
    /// only while the editor has the focus.
    pub fn inline_annotation(&self) -> Option<(usize, Label)> {
        let line = self.inline_line()?;
        Some((line, self.annotation(line)?))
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

/// The lines the edits since the last comparison touched, with the lines between them, after one more edit: the
/// lines before it move with it, as the groups do.
fn edited_lines(edited: Option<Range<usize>>, edit: LineEdit) -> Range<usize> {
    let touched = edit.start..edit.new_end + 1;
    let Some(lines) = edited else {
        return touched;
    };
    let delta = edit.new_end as isize - edit.old_end as isize;
    let moved = if lines.start > edit.old_end {
        lines.start.saturating_add_signed(delta)..lines.end.saturating_add_signed(delta)
    } else if lines.end > edit.start {
        let end = lines.end.saturating_add_signed(delta).max(edit.new_end + 1);
        lines.start.min(edit.start)..end
    } else {
        lines
    };
    moved.start.min(touched.start)..moved.end.max(touched.end)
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

#[cfg(test)]
mod tests {
    use jiff::tz::{Offset, TimeZone};

    use super::*;

    /// 2026-11-30 12:00 UTC and 2025-01-02 12:00 UTC.
    const LATER: i64 = 1_796_040_000;
    const EARLIER: i64 = 1_735_819_200;

    /// UI-22: the date and the time are of the time zone of the user, in the form of the resources; the date is
    /// written as the column writes it.
    #[test]
    fn ui22_the_date_and_the_time_are_of_the_time_zone_of_the_user() {
        assert_eq!(date_time_in(LATER, &TimeZone::UTC), "2026-11-30 12:00");
        let east = TimeZone::fixed(Offset::constant(5));
        assert_eq!(date_time_in(LATER, &east), "2026-11-30 17:00");
        let west = TimeZone::fixed(Offset::constant(-11));
        assert_eq!(date_time_in(EARLIER - 3_600 * 2, &west), "2025-01-01 23:00");
        assert_eq!(date_time(i64::MAX), "");
        assert!(date_time(LATER).starts_with(&date(LATER)));
    }

    /// UI-22: the text after the line of the caret is its form with the values, each value a part of its own and what
    /// is between them separators; a value that looks like a form stays as it is, a name the form does not know is a
    /// separator.
    #[test]
    fn ui22_the_parts_of_the_text_are_its_values_and_what_is_between_them() {
        use AnnotationPart::{Author, Separator, Summary, Time};
        let values = [
            ("author", "Ann %{when}", Author),
            ("when", "2026-11-30 12:00", Time),
            ("summary", "Fix", Summary),
        ];
        let (text, parts) = fill("%{author}, %{when} • %{summary}", &values);
        assert_eq!(text, "Ann %{when}, 2026-11-30 12:00 • Fix");
        let pieces: Vec<_> = parts
            .iter()
            .map(|(range, part)| (&text[range.clone()], *part))
            .collect();
        assert_eq!(
            pieces,
            [
                ("Ann %{when}", Author),
                (", ", Separator),
                ("2026-11-30 12:00", Time),
                (" • ", Separator),
                ("Fix", Summary),
            ]
        );
        let (text, parts) = fill("%{when}: %{who}", &values);
        assert_eq!(text, "2026-11-30 12:00: %{who}");
        assert_eq!(
            parts,
            [(0..16, Time), (16..18, Separator), (18..24, Separator)]
        );
    }

    /// UI-22: the lines edited since the last comparison move with the next edits, as the groups do, and take the lines
    /// of the next edit in.
    #[test]
    fn ui22_the_edited_lines_move_with_the_edits() {
        let edit = |start, old_end, new_end| LineEdit {
            start,
            old_end,
            new_end,
        };
        // A key on line 4.
        let edited = edited_lines(None, edit(4, 4, 4));
        assert_eq!(edited, 4..5);
        // Lines 1 and 2 above it are joined: line 4 is line 3 now.
        assert_eq!(edited_lines(Some(edited.clone()), edit(1, 2, 1)), 1..4);
        // Enter on line 4 twice: the line and the two new ones.
        assert_eq!(edited_lines(Some(edited.clone()), edit(4, 4, 6)), 4..7);
        // A key below: the lines between are taken in.
        assert_eq!(edited_lines(Some(edited), edit(9, 9, 9)), 4..10);
    }
}
