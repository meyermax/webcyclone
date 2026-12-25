//! The changes of a document against its base (GIT-1, RS-2, docs/decisions/0054, 0163): what the strip before the numbers
//! of the lines, the marks at the scroll bar and the panel of a change show ([`super::changes_view`]).
//!
//! The provider of version control gives the base of the file seldom: when the document opens and when the repository
//! says that the bases changed. Everything that typing needs is done here: an edit moves the groups of changed lines at
//! once, on the main thread, by its lines; the text is compared with the base on a thread of the core, one comparison at
//! a time; the edits made meanwhile are played on its result, so a result that comes late is still right. Typing never
//! waits for the provider nor for a comparison (AR-4).

use std::{
    collections::BTreeSet,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::Sender;
use webcyclone_core::{
    VcsUpdate,
    api::{commands::Argument, text::TextEdit, vcs::FileBase},
    line_changes::{self, Base, Group, LineEdit, words},
};

use super::{Editor, Link, News, follow_the_front, sight, tab, tab::Tab, text};

/// How many old lines the panel of a change shows.
pub const PANEL_LINES: usize = 12;

/// A text of fewer lines is compared after every edit; a bigger one when the typing pauses for [`TYPING_PAUSE`], at the
/// latest [`LONGEST_WAIT`] after the first edit the marks have not seen. A comparison takes about a millisecond for
/// 20 000 lines (`docs/plans/stage-3/report-step-4-core.md`). By the size, not by the time a comparison took: what the
/// person sees does not depend on how busy the machine is.
pub const BIG_TEXT_LINES: usize = 20_000;
pub const TYPING_PAUSE: Duration = Duration::from_millis(60);
pub const LONGEST_WAIT: Duration = Duration::from_millis(250);

/// The changes of the document of a tab.
pub struct Changes {
    /// The name of the document the base was asked for; none before the first question.
    path: Option<String>,
    /// A provider is there: the strip keeps its place before the numbers, so the text does not move when the base comes.
    has_provider: bool,
    /// Counts the questions of the base: an answer to an older one is of no use.
    question: u64,
    /// The question of the base on its way; dropping it cancels it.
    asking: Option<Sender<()>>,
    base: Option<Arc<Base>>,
    /// The text was compared with this base.
    is_compared: bool,
    /// In the order of the lines.
    groups: Vec<Group>,
    /// The same with the edits since the last comparison that touch no group: which lines are of the base. The strip does
    /// not show them before the comparison says that they changed something.
    exact: Vec<Group>,
    /// Bumped by every edit; a comparison is for the version it started with.
    version: u64,
    /// The edits since the text of the comparison that runs, by lines, with their versions.
    log: Vec<(u64, LineEdit)>,
    comparing: Comparing,
    /// The text changed while a comparison ran: another one after it.
    again: bool,
    /// An edit was made that no comparison was asked for yet.
    edited: bool,
    /// From how many lines a text is compared when the typing pauses: [`BIG_TEXT_LINES`], other in tests.
    pub(super) big_text: usize,
    last_edit: Option<Instant>,
    /// The group whose panel is open, and where its bar was in the window when the person pressed it.
    panel: Option<(usize, [f32; 4])>,
    /// The lines of the base whose groups have other spaces only (GT-135).
    of_spaces: BTreeSet<(usize, usize)>,
}

/// Which lines of a document are lines of its base ([`Changes::base_lines`]).
#[derive(Clone, PartialEq)]
pub struct BaseLines(Option<Arc<[Group]>>);

impl BaseLines {
    /// The line of the base that a line of the document is.
    pub fn at(&self, line: usize) -> Option<usize> {
        line_changes::base_line(self.0.as_ref()?, line)
    }

    /// Another one when the lines are others.
    pub fn version(&self) -> Vec<(usize, usize, usize, usize)> {
        let groups = self.0.iter().flat_map(|groups| groups.iter());
        let groups = groups.map(|Group { old, new }| (old.start, old.end, new.start, new.end));
        groups.collect()
    }
}

/// What goes on with the comparison of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparing {
    No,
    /// The pause in the typing before the comparison of a big text; since when.
    Waits(Instant),
    Runs,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            path: None,
            has_provider: false,
            question: 0,
            asking: None,
            base: None,
            is_compared: false,
            groups: Vec::new(),
            exact: Vec::new(),
            version: 0,
            log: Vec::new(),
            comparing: Comparing::No,
            again: false,
            edited: false,
            big_text: BIG_TEXT_LINES,
            last_edit: None,
            panel: None,
            of_spaces: BTreeSet::new(),
        }
    }
}

impl Changes {
    /// Whether the strip keeps its place before the numbers.
    pub fn is_on(&self) -> bool {
        self.has_provider
    }

    /// Whether a base is there: the document has marks, maybe none.
    pub fn has_base(&self) -> bool {
        self.base.is_some()
    }

    /// The text of the base.
    pub fn base_text(&self) -> Option<&str> {
        self.base.as_deref().map(Base::text)
    }

    /// The base itself: another one has other lines and another history.
    pub fn base(&self) -> Option<&Arc<Base>> {
        self.base.as_ref()
    }

    /// The line of the base that a line of the document is, unless it was changed, also by an edit that was not compared
    /// yet. `None` until the first comparison.
    pub fn base_line(&self, line: usize) -> Option<usize> {
        self.is_compared
            .then(|| line_changes::base_line(&self.exact, line))?
    }

    /// The same for all lines, for a view that is built later.
    pub fn base_lines(&self) -> BaseLines {
        BaseLines(self.is_compared.then(|| self.exact.clone().into()))
    }

    /// The lines of the base that some lines of the document came from.
    pub fn base_range(&self, lines: Range<usize>) -> Range<usize> {
        let of = |line| line_changes::base_line(&self.exact, line);
        let group = |line| {
            let mut groups = self.exact.iter();
            groups.find(|group| group.new.contains(&line))
        };
        let last = lines.end.saturating_sub(1).max(lines.start);
        let start = of(lines.start).or_else(|| Some(group(lines.start)?.old.start));
        let end = of(last)
            .map(|line| line + 1)
            .or_else(|| Some(group(last)?.old.end));
        match (start, end) {
            (Some(start), Some(end)) if self.is_compared => start..end.max(start),
            _ => 0..0,
        }
    }

    /// A base without a provider, for the tests of the others.
    #[cfg(test)]
    pub(crate) fn put_base(&mut self, text: &str) {
        self.base = Some(Arc::new(Base::new(text.to_owned(), String::new())));
    }

    /// Whether the provider did not answer yet.
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The groups shown, in the order of the lines.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// The marks of another tab of the same document (E26), whose questions and comparisons are its own; whether they
    /// were others.
    pub(super) fn show(&mut self, other: &Self) -> bool {
        let differs = self.has_provider != other.has_provider || self.groups != other.groups;
        if differs {
            self.has_provider = other.has_provider;
            self.groups.clone_from(&other.groups);
            self.of_spaces.clone_from(&other.of_spaces);
        }
        differs
    }

    /// Whether a group changed the spaces of its lines only.
    pub fn is_of_spaces(&self, group: &Group) -> bool {
        self.of_spaces.contains(&(group.old.start, group.old.end))
    }

    /// The panel goes on to the next change, or to the one before; round.
    fn turn_the_panel(&mut self, forward: bool) -> Option<usize> {
        let (index, _) = self.panel?;
        let count = self.groups.len();
        let next = match forward {
            true => index + 1,
            false => index + count - 1,
        } % count.max(1);
        // Where its bar is nobody knows before it is drawn: a press on it closes the panel as one elsewhere does.
        self.panel = Some((next, [0.; 4]));
        Some(next)
    }

    /// The group whose panel is open, and where its bar was when it opened.
    pub fn panel(&self) -> Option<(usize, &Group, [f32; 4])> {
        let (index, bar) = self.panel?;
        Some((index, self.groups.get(index)?, bar))
    }

    /// Opens the panel of a group, or closes it when it is open.
    pub(super) fn toggle_panel(&mut self, group: usize, bar: [f32; 4]) {
        self.panel = match self.panel {
            Some((open, _)) if open == group => None,
            _ => Some((group, bar)),
        };
    }

    pub(super) fn close_panel(&mut self) -> bool {
        self.panel.take().is_some()
    }

    /// The lines of the base that a group replaced.
    pub fn old_text(&self, group: &Group) -> &str {
        match &self.base {
            Some(base) => base.lines(group.old.clone()),
            None => "",
        }
    }

    /// The lines of the document that took their place.
    pub fn new_text<'a>(&self, group: &Group, text: &'a str) -> &'a str {
        lines_of(text, &group.new)
    }

    /// The text of the document changed by these edits, one after another: the groups move at once; a comparison of the
    /// new text comes after ([`poll`]).
    pub(super) fn edited(&mut self, edits: &[TextEdit]) {
        if self.base.is_none() {
            return;
        }
        self.version += 1;
        for edit in edits {
            let start = edit.range.start.line as usize;
            let edit = LineEdit {
                start,
                old_end: edit.range.end.line as usize,
                new_end: start + text::count_line_feeds(edit.new_text.as_bytes()),
            };
            line_changes::shift(&mut self.groups, edit);
            line_changes::shift_with_new(&mut self.exact, edit);
            self.log.push((self.version, edit));
        }
        // Its group may be another one now.
        self.panel = None;
        self.edited = true;
    }

    /// As when a comparison of the text of now begins: its question and its version, for a test that gives the answer
    /// when it wants.
    #[cfg(test)]
    pub(super) fn begin_a_comparison(&mut self) -> (u64, u64) {
        self.comparing = Comparing::Runs;
        (self.question, self.version)
    }

    /// No provider, or it is gone: no marks and no strip.
    fn forget(&mut self) {
        *self = Self {
            path: self.path.take(),
            question: self.question,
            version: self.version,
            big_text: self.big_text,
            ..Self::default()
        };
    }
}

/// The start of a frame, after the edits of the last one: asks for the bases of the documents that have none yet, or
/// that `updates` of version control are about, and for the comparisons of the texts that changed. Returns whether the
/// strips look another way.
pub(super) fn poll(editor: &mut Editor, updates: Vec<BTreeSet<VcsUpdate>>) -> bool {
    let Some(link) = &editor.link else {
        return false;
    };
    let mut changed = false;
    for tab in &mut editor.tabs {
        let again = updates.iter().flatten().any(|update| match update {
            VcsUpdate::Provider | VcsUpdate::Bases => true,
            VcsUpdate::Base(path) => *path == tab.name,
            VcsUpdate::Statuses => false,
        });
        // A new tab, or a document with another name: its base is another one.
        if again || tab.changes.path.as_ref() != Some(&tab.name) {
            ask(tab, link);
            changed = true;
        }
        if std::mem::take(&mut tab.changes.edited) {
            tab.changes.last_edit = Some(link.runtime.now());
            want_comparison(tab, link);
        }
    }
    // The tabs have the colors of the statuses of their files.
    changed || updates.iter().flatten().next().is_some()
}

/// Asks the provider for the base; without a provider, forgets what it gave.
fn ask(tab: &mut Tab, link: &Link) {
    let changes = &mut tab.changes;
    changes.path = Some(tab.name.clone());
    changes.question += 1;
    let Some(request) = link.calls.vcs_base(&tab.name) else {
        changes.forget();
        return;
    };
    changes.has_provider = true;
    let (asking, dropped) = async_channel::bounded::<()>(1);
    changes.asking = Some(asking);
    let (id, question, encoding) = (tab.id, changes.question, tab.format.encoding);
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        // An error or no answer in time: no marks; the person is not told.
        let answered = async { request.await.ok().flatten() };
        let cancelled = async {
            let _ = dropped.recv().await;
            None
        };
        let base = futures_lite::future::or(answered, cancelled).await;
        let base = base.and_then(|FileBase { content, revision }| {
            let text = line_changes::decode_base(&content, encoding)?;
            Some(Arc::new(Base::new(text, revision)))
        });
        let news = News::Base {
            tab: id,
            question,
            base,
        };
        let _ = send.send(news).await;
    }));
}

/// The answer to a question of the base. Returns whether the strip looks another way.
pub(super) fn based(editor: &mut Editor, id: u64, question: u64, base: Option<Arc<Base>>) -> bool {
    let Some((tab, link)) = editor.tab_and_link(id) else {
        return false;
    };
    let changes = &mut tab.changes;
    if changes.question != question {
        return false;
    }
    changes.asking = None;
    changes.base = base;
    changes.is_compared = false;
    // The comparison of another base is of no use.
    changes.comparing = Comparing::No;
    changes.log.clear();
    if changes.base.is_none() {
        changes.groups.clear();
        changes.exact.clear();
        changes.panel = None;
        return true;
    }
    compare(tab, link);
    false
}

/// A comparison of the text as it is now: at once, one at a time. A text of [`BIG_TEXT_LINES`] or more is compared when
/// the typing pauses for [`TYPING_PAUSE`], at the latest [`LONGEST_WAIT`] after the first edit it did not see: every
/// keystroke of a file of 100 000 lines would take a few milliseconds of a processor that others need. The groups move
/// with the edits meanwhile.
fn want_comparison(tab: &mut Tab, link: &Link) {
    if tab.changes.comparing != Comparing::No {
        tab.changes.again = true;
        return;
    }
    if tab.lines < tab.changes.big_text {
        compare(tab, link);
        return;
    }
    tab.changes.comparing = Comparing::Waits(link.runtime.now());
    wait(tab, link);
}

/// Tells the window when a pause in the typing may have passed.
fn wait(tab: &Tab, link: &Link) {
    let timer = link.runtime.timer(TYPING_PAUSE);
    let send = link.send.clone();
    let news = News::Paused {
        tab: tab.id,
        question: tab.changes.question,
    };
    link.runtime.spawn(Box::pin(async move {
        timer.await;
        let _ = send.send(news).await;
    }));
}

/// The time of a pause passed: the text is compared if the typing paused, or if the marks waited long enough.
pub(super) fn paused(editor: &mut Editor, id: u64, question: u64) {
    let Some((tab, link)) = editor.tab_and_link(id) else {
        return;
    };
    let Comparing::Waits(since) = tab.changes.comparing else {
        return;
    };
    if tab.changes.question != question {
        return;
    }
    let now = link.runtime.now();
    let rested = tab
        .changes
        .last_edit
        .is_none_or(|edit| now.duration_since(edit) >= TYPING_PAUSE);
    if rested || now.duration_since(since) >= LONGEST_WAIT {
        compare(tab, link);
    } else {
        wait(tab, link);
    }
}

/// Compares the text of the last version with the base on a thread of the core. The text is shared, not copied.
fn compare(tab: &mut Tab, link: &Link) {
    let changes = &mut tab.changes;
    let Some(base) = changes.base.clone() else {
        return;
    };
    changes.comparing = Comparing::Runs;
    changes.again = false;
    let (id, question, version) = (tab.id, changes.question, changes.version);
    let text = tab.snapshot.clone();
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        // A text bigger than the limit has no marks.
        let groups = match text.len() <= line_changes::LARGEST {
            true => line_changes::compare(base.text(), &text),
            false => Vec::new(),
        };
        let of_spaces = groups.iter().filter(|group| {
            let new = &text[line_span(&text, &group.new)];
            words::are_the_same_without_spaces(base.lines(group.old.clone()), new)
        });
        let of_spaces = of_spaces
            .map(|group| (group.old.start, group.old.end))
            .collect();
        let news = News::Compared {
            tab: id,
            question,
            version,
            groups,
            of_spaces,
        };
        let _ = send.send(news).await;
    }));
}

/// The groups of the text of the version `version`. Returns whether the strip looks another way.
pub(super) fn compared(
    editor: &mut Editor,
    id: u64,
    question: u64,
    version: u64,
    (mut groups, of_spaces): (Vec<Group>, BTreeSet<(usize, usize)>),
) -> bool {
    let Some((tab, link)) = editor.tab_and_link(id) else {
        return false;
    };
    let changes = &mut tab.changes;
    if changes.question != question || changes.comparing != Comparing::Runs {
        return false;
    }
    changes.comparing = Comparing::No;
    // The edits made while it was compared move its groups as they moved the shown ones.
    changes.log.retain(|(logged, _)| *logged > version);
    let mut exact = groups.clone();
    for (_, edit) in &changes.log {
        line_changes::shift(&mut groups, *edit);
        line_changes::shift_with_new(&mut exact, *edit);
    }
    let differs = !changes.is_compared || changes.exact != exact;
    (changes.is_compared, changes.exact) = (true, exact);
    let has_other_marks = changes.groups != groups || changes.of_spaces != of_spaces;
    changes.of_spaces = of_spaces;
    if has_other_marks {
        changes.groups = groups;
        changes.panel = None;
    }
    if changes.again || version != changes.version {
        want_comparison(tab, link);
    }
    differs || has_other_marks
}

/// The lines of a text.
pub(super) fn lines_of<'a>(text: &'a str, lines: &Range<usize>) -> &'a str {
    &text[line_span(text, lines)]
}

/// The bytes of the lines of a group in the text; an empty group is the start of its line.
fn line_span(text: &str, lines: &Range<usize>) -> Range<usize> {
    let start = text::line_start(text, 0, lines.start);
    start..text::line_start(text, start, lines.end - lines.start)
}

/// The old lines of the groups come back (GIT-1): one edit of the text, one step of undo.
pub(super) fn revert(editor: &mut Editor, id: u64, groups: &[usize]) {
    // Whatever the person typed since the last frame moves the groups first.
    follow_the_front(editor);
    change(editor, id, |tab| {
        // The last one first: the places of the ones before it stay as they are.
        let mut reverted: Vec<&Group> = groups
            .iter()
            .filter_map(|index| tab.changes.groups.get(*index))
            .collect();
        reverted.sort_by_key(|group| std::cmp::Reverse(group.new.start));
        let edits = reverted.into_iter().map(|group| {
            let span = line_span(&tab.snapshot, &group.new);
            (span, tab.changes.old_text(group).to_owned())
        });
        edits.collect()
    });
}

/// The old lines of a group come after its new ones (GT-136, Append): one edit of the text too.
pub(super) fn append(editor: &mut Editor, id: u64, group: usize) {
    follow_the_front(editor);
    change(editor, id, |tab| {
        let Some(group) = tab.changes.groups.get(group) else {
            return Vec::new();
        };
        let end = line_span(&tab.snapshot, &group.new).end;
        let mut old = tab.changes.old_text(group).to_owned();
        // After a last line without a line break.
        if end > 0 && !tab.snapshot[..end].ends_with('\n') && !old.is_empty() {
            old = format!("\n{}", old.trim_end_matches('\n'));
        }
        vec![(end..end, old)]
    });
}

/// Edits the text of a tab at the places that `edits` says, one after another.
fn change(editor: &mut Editor, id: u64, edits: impl FnOnce(&Tab) -> Vec<(Range<usize>, String)>) {
    let Some((tab, link)) = editor.tab_and_link(id) else {
        return;
    };
    tab.changes.panel = None;
    if tab.is_composing() {
        return;
    }
    let (store, told) = (link.store.clone(), link.told.clone());
    let edits = edits(tab);
    let in_sequence = edits
        .iter()
        .map(|(span, old)| TextEdit {
            range: webcyclone_core::api::text::Range::new(
                text::position(&tab.snapshot, span.start),
                text::position(&tab.snapshot, span.end),
            ),
            new_text: old.clone(),
        })
        .collect();
    tab::apply(&mut tab.edit, &edits);
    if let Some(event) = tab.commit(&store, in_sequence) {
        told.document_event(&tab.language, event);
    }
    editor.dirty = true;
}

/// The groups at the lines of the selection of the document in front go back.
pub(super) fn revert_selected(editor: &mut Editor) {
    follow_the_front(editor);
    let Some(tab) = editor.front() else {
        return;
    };
    let selected = tab.edit.anchor.min(tab.edit.focus)..tab.edit.anchor.max(tab.edit.focus);
    let line_of = |offset: usize| text::position(&tab.snapshot, offset).line as usize;
    let (first, last) = (line_of(selected.start), line_of(selected.end));
    let groups = tab.changes.groups.iter().enumerate();
    let found: Vec<usize> = groups
        .filter(|(_, group)| {
            let end = group.new.end.max(group.new.start + 1);
            group.new.start <= last && first < end
        })
        .map(|(index, _)| index)
        .collect();
    let id = tab.id;
    if !found.is_empty() {
        revert(editor, id, &found);
    }
}

/// The caret goes to the start of the next group after its line, or of the one before; round.
pub(super) fn go_to_change(editor: &mut Editor, forward: bool) {
    follow_the_front(editor);
    let Some(tab) = editor.front_mut() else {
        return;
    };
    let groups = &tab.changes.groups;
    if groups.is_empty() {
        return;
    }
    let line = tab.caret_line;
    let target = if forward {
        groups
            .iter()
            .position(|group| group.new.start > line)
            .unwrap_or(0)
    } else {
        // The groups before the one of the caret, or before its line.
        let here = line_changes::group_at(groups, line);
        let before = here.unwrap_or_else(|| groups.partition_point(|group| group.new.start < line));
        before.checked_sub(1).unwrap_or(groups.len() - 1)
    };
    let caret = text::line_start(&tab.snapshot, 0, groups[target].new.start);
    tab.select(caret, caret);
    let id = tab.id;
    sight::want(editor, id);
    editor.dirty = true;
}

/// The arrows of the panel (GT-134): the caret goes to the next change, or to the one before, and its panel is open.
pub(super) fn turn_the_panel(editor: &mut Editor, id: u64, forward: bool) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let Some(group) = tab.changes.turn_the_panel(forward) else {
        return;
    };
    let caret = text::line_start(&tab.snapshot, 0, tab.changes.groups[group].new.start);
    tab.select(caret, caret);
    sight::want(editor, id);
    editor.dirty = true;
}

/// Show Diff of the panel: the command of the provider with the file and the line of the change. What goes wrong with it
/// is said, as for a command of the person.
pub(super) fn show_diff(editor: &mut Editor, id: u64, group: usize) {
    let Some((tab, link)) = editor.tab_and_link(id) else {
        return;
    };
    tab.changes.panel = None;
    let command = link.vcs.provider().and_then(|vcs| vcs.diff_command);
    let (Some(command), Some(group)) = (command, tab.changes.groups.get(group)) else {
        return;
    };
    // A deletion after the last line is at that line.
    let line = group.new.start.min(tab.lines.saturating_sub(1));
    let args = vec![
        Argument::new("path", tab.name.clone()),
        Argument::new("line", i64::try_from(line).unwrap_or(i64::MAX)),
    ];
    let messages = link.messages.clone();
    match link.calls.run_command(&command, args) {
        Ok(call) => link.runtime.spawn(Box::pin(async move {
            if let Err(error) = call.await {
                messages.command_failed(error);
            }
        })),
        Err(error) => messages.command_failed(error),
    }
}

/// Whether the provider has a command for Show Diff.
pub(super) fn has_diff(editor: &Editor) -> bool {
    let provider = editor.link.as_ref().and_then(|link| link.vcs.provider());
    provider.is_some_and(|vcs| vcs.diff_command.is_some())
}
