//! The marks of inheritance before the numbers of the lines (E15, NV-01, NAV-8, docs/decisions/0039, 0180): what
//! implements or overrides a declaration below, what a declaration implements or overrides above. The provider of the
//! language is asked for the lines in sight and [`MARGIN`] around them, after the text has stayed the same for [`PAUSE`]; a
//! scroll to other lines asks at once; until the answer a mark goes with its line. A mark is a command, as everything that
//! has a name (docs/decisions/0016): a press puts the caret on the name and runs Go to Implementation for what is below, Go
//! to Super Method for what is above.
//!
//! The place of the marks is kept as soon as the language has them: the text does not move when they come.

use std::{sync::Arc, time::Duration};

use rune::{Cursor, El, Tx, el};
use webcyclone_core::{
    Calls, Runtime, SettingsStore,
    api::{
        documents::Document as Record,
        languages::{Feature, LineMarkKind, Target},
        text::{Position, Range},
    },
};
use webcyclone_view_api::Look;

use super::{
    folding::folds::Change,
    margin::has_marks_of,
    reading::{Read, Reading},
    rows::Rows,
    settings::is_on,
};
use crate::{
    editor::{
        Editor, Tab, follow_the_front,
        language::{
            ask::Question,
            tools::{self, super_method},
        },
        sight::Height,
        splits::view::enter_tab,
        take_focus, text,
        view::PAD_Y,
        words,
    },
    icons,
    window::State,
};

const KINDS: [LineMarkKind; 4] = [
    LineMarkKind::Implemented,
    LineMarkKind::Implements,
    LineMarkKind::Overridden,
    LineMarkKind::Overrides,
];

/// The setting: whether the marks are shown.
pub const MARKS: &str = "editor.inheritance-marks";
/// Goes from a member to the one it implements or overrides; more of them are a list.
pub const GO_TO_SUPER_METHOD: &str = "editor.go-to-super-method";

/// How long the text stays the same before the marks of a new version are asked for.
pub const PAUSE: Duration = Duration::from_millis(600);
/// How many lines around the ones a scroll shows soon are asked for too: a short scroll needs no question.
const MARGIN: usize = 40;

/// The width of a column of the marks and the size of a picture in it: what is above in the first, what is below next to
/// the numbers.
pub const SLOT: f32 = 14.;
const PICTURE: f32 = 12.;
/// The width of the place of the marks.
pub(in crate::editor) const LANE: f32 = 2. * SLOT;

/// A mark, by the name it is on: its byte, which moves with the edits, and its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub offset: usize,
    pub line: usize,
    pub kind: LineMarkKind,
    pub tooltip: String,
}

/// Whether what the mark tells of is above: the declaration implements or overrides it.
fn is_above(kind: LineMarkKind) -> bool {
    matches!(kind, LineMarkKind::Implements | LineMarkKind::Overrides)
}

/// What an answer is about: the version of the text, the other texts that are open, the first and the last line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Covered {
    version: u32,
    others: u64,
    first: usize,
    last: usize,
}

impl Covered {
    fn is_of_the_same_texts(&self, other: &Self) -> bool {
        (self.version, self.others) == (other.version, other.others)
    }

    fn has(&self, other: &Self) -> bool {
        self.is_of_the_same_texts(other) && self.first <= other.first && other.last <= self.last
    }

    /// Both of them, if no line between them was left out.
    fn with(&self, other: &Self) -> Option<Self> {
        let touches = self.first <= other.last + 1 && other.first <= self.last + 1;
        (self.is_of_the_same_texts(other) && touches).then(|| Self {
            first: self.first.min(other.first),
            last: self.last.max(other.last),
            ..*self
        })
    }
}

/// The marks of a tab.
#[derive(Default)]
pub struct Marks {
    /// The language has marks and the person wants them.
    is_on: bool,
    /// In the order of the text.
    shown: Vec<Mark>,
    covered: Option<Covered>,
    /// The question on its way and what it is about.
    asking: Option<(Covered, Question)>,
}

impl Marks {
    /// Whether the marks have their place before the numbers.
    pub(in crate::editor) fn is_on(&self) -> bool {
        self.is_on
    }

    #[cfg(test)]
    pub(super) fn shown(&self) -> &[Mark] {
        &self.shown
    }

    /// The text is another version: the marks go with it, the one of a name that was edited goes.
    pub fn edited(&mut self, change: &Change) {
        let replaced = &change.replaced;
        self.shown.retain(|mark| !replaced.contains(&mark.offset));
        for mark in &mut self.shown {
            if mark.offset >= replaced.end {
                mark.offset = mark.offset + change.inserted - replaced.len();
                mark.line = mark.line.saturating_add_signed(change.lines);
            }
        }
    }
}

/// What a question needs of the project.
#[derive(Clone, Copy)]
pub(super) struct Services<'a> {
    pub calls: &'a Calls,
    pub runtime: &'a Arc<dyn Runtime>,
    pub settings: &'a SettingsStore,
}

/// Asks for the marks of the lines in sight, unless they are there or on their way. `others` is another number when a text
/// of another tab changed: what is above and below may be there. Whether the tab looks another way.
pub(super) fn ask(
    tab: &mut Tab,
    services: &Services,
    others: u64,
    height: &Height,
    reading: &mut Reading,
) -> bool {
    let is_wanted = is_on(services.settings, MARKS)
        && services
            .calls
            .has_feature(&tab.language, Feature::LineMarks);
    if !is_wanted {
        let marks = std::mem::take(&mut tab.parts.code_view.marks);
        return marks.is_on;
    }
    let changed = !std::mem::replace(&mut tab.parts.code_view.marks.is_on, true);
    let Some((first, last)) = height.lines_around(tab, words::STEP) else {
        return changed;
    };
    let wanted = Covered {
        version: tab.version,
        others,
        first,
        last,
    };
    let marks = &tab.parts.code_view.marks;
    let asked = marks.asking.as_ref().map(|(asked, _)| asked);
    let is_there = |covered: &Covered| covered.has(&wanted);
    if marks.covered.as_ref().is_some_and(is_there) || asked.is_some_and(is_there) {
        return changed;
    }
    // Another text waits until it stays; other lines of the same one are asked for at once.
    let covered = marks.covered.as_ref();
    let is_another = covered.is_none_or(|covered| !covered.is_of_the_same_texts(&wanted));
    let of = Covered {
        first: first.saturating_sub(MARGIN),
        last: (last + MARGIN).min(tab.lines.saturating_sub(1)),
        ..wanted
    };
    let pause = is_another.then(|| services.runtime.timer(PAUSE));
    let calls = services.calls.clone();
    let (id, record, text) = (tab.id, tab.record(), tab.snapshot.clone());
    let question = reading.ask(move |_| async move {
        if let Some(pause) = pause {
            pause.await;
        }
        Read::Marks {
            tab: id,
            of,
            found: found(&calls, &record, &text, of).await,
        }
    });
    tab.parts.code_view.marks.asking = Some((of, question));
    changed
}

/// The marks of the lines, in their order. A provider that failed or is gone has none: nobody asked for them by a word.
async fn found(calls: &Calls, record: &Record, content: &str, of: Covered) -> Vec<Mark> {
    let start_of = |line: usize| Position::new(line as u32, 0);
    let lines = Range::new(start_of(of.first), start_of(of.last + 1));
    let Ok(request) = calls.line_marks(record, lines) else {
        return Vec::new();
    };
    let Ok(Some(answer)) = request.await else {
        return Vec::new();
    };
    let locale = rust_i18n::locale().to_string();
    let mut marks = answer.value;
    marks.retain(|mark| (of.first..=of.last).contains(&(mark.name.start.line as usize)));
    marks.sort_by_key(|mark| (mark.name.start, !is_above(mark.kind)));
    let mut near = (0, 0);
    let marks = marks.into_iter().map(|mark| {
        let line = mark.name.start.line as usize;
        let offset = text::offset_near(content, mark.name.start, near);
        near = (offset, line);
        Mark {
            offset,
            line,
            kind: mark.kind,
            tooltip: calls.provider_text(&answer.provider, &mark.tooltip, &locale),
        }
    });
    marks.collect()
}

/// What the provider answered: its marks take the place of the ones of its lines. Whether the tab looks another way.
pub(super) fn heard(tab: &mut Tab, of: Covered, found: Vec<Mark>) -> bool {
    let version = tab.version;
    let marks = &mut tab.parts.code_view.marks;
    if marks
        .asking
        .take_if(|(asked, _)| *asked == of)
        .is_none_or(|_| version != of.version)
    {
        return false;
    }
    let joined = marks.covered.and_then(|covered| covered.with(&of));
    let mut shown = std::mem::take(&mut marks.shown);
    match joined {
        Some(_) => shown.retain(|mark| !(of.first..=of.last).contains(&mark.line)),
        None => shown.clear(),
    }
    shown.extend(found);
    shown.sort_by_key(|mark| mark.offset);
    marks.shown = shown;
    marks.covered = Some(joined.unwrap_or(of));
    true
}

/// The key of a mark: its line from one and its column.
pub fn mark_key(line: usize, column: usize) -> String {
    format!("line-mark-{}-{column}", line + 1)
}

/// The marks of the lines in sight, for the margin; their place begins at `left`.
pub(in crate::editor) fn view(
    settings: &SettingsStore,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    left: f32,
    line: f32,
    height: f32,
) -> Vec<El> {
    let shown = &tab.parts.code_view.marks.shown;
    if shown.is_empty() {
        return Vec::new();
    }
    let wanted = KINDS.map(|kind| (kind, has_marks_of(settings, kind)));
    let is_wanted = |mark: &&Mark| wanted.contains(&(mark.kind, true));
    let in_sight = words::rows_in_sight(tab, rows, line, height);
    let (first, last) = (rows.line_at(in_sight.start).0, rows.line_at(in_sight.end).0);
    let from = shown.partition_point(|mark| mark.line < first);
    let mut taken = None;
    let there = shown[from..].iter().take_while(|mark| mark.line <= last);
    let there = there.filter(is_wanted);
    // One for a column of a line, and none for a line that a fold hides.
    let there = there.filter(|mark| {
        let place = Some((mark.line, is_above(mark.kind)));
        !rows.is_hidden(mark.line) && std::mem::replace(&mut taken, place) != place
    });
    let id = tab.id;
    let marks = there.map(|mark| {
        let column = usize::from(!is_above(mark.kind));
        let top = PAD_Y + rows.of(mark.line) as f32 * line + (line - SLOT) / 2.;
        let (at, kind) = (mark.line, mark.kind);
        el().key(mark_key(at, column))
            .pin(Some(left + column as f32 * SLOT), Some(top), None, None)
            .size(SLOT, SLOT)
            .center()
            .role("button")
            .label(mark.tooltip.clone())
            .help(mark.tooltip.clone())
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| press(&mut s.editor, id, at, kind))
            .child(icons::line_mark(kind).element(look.dark, PICTURE, None))
    });
    marks.collect()
}

/// A mark was pressed: the caret goes to its name, and the command of its direction runs there.
fn press(editor: &mut Editor, id: u64, line: usize, kind: LineMarkKind) {
    enter_tab(editor, id);
    take_focus(editor);
    if editor.dirty {
        follow_the_front(editor);
    }
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let shown = &tab.parts.code_view.marks.shown;
    let pressed = shown
        .iter()
        .find(|mark| mark.line == line && mark.kind == kind);
    let Some(at) = pressed.map(|mark| mark.offset) else {
        return;
    };
    tab.select(at, at);
    editor.touched();
    follow_the_front(editor);
    match is_above(kind) {
        true => super_method::go(editor),
        false => tools::go_to(editor, Target::Implementation),
    }
}
