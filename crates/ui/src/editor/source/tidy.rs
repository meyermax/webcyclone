//! What puts a document in order (N21, N22, docs/decisions/0183): its imports, then its format, the whole of it or a part.
//! The providers of the languages do both, one after another: the second one has to read the text the first one left. All of
//! it is one step of undo, and typing goes on meanwhile: once the text is another one, the rest is not done.

use std::{
    collections::VecDeque,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::Sender;
use rust_i18n::t;
use webcyclone_core::{
    Answer as Answered, Calls,
    api::{
        BoxFuture,
        documents::{Document as Record, DocumentEdits},
        errors::ApiError,
        languages::{CodeAction, CodeActionKind},
        text::{Position, Range as Place, TextEdit as Edit},
    },
    line_changes::{self, Group},
};

use super::{Said, ask, prettier, saving};
use crate::editor::{
    Editor,
    language::{ask::Question, tools},
    requests::Answer,
    tab::{self, Tab},
    text,
};

/// How many parts of a file are formatted apart: the nearest ones of more are joined, because Prettier starts anew for each.
const MOST_PARTS: usize = 8;

/// A thing to do with a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Step {
    /// Optimize Imports.
    Imports,
    /// What the linter of the project corrects by itself, `eslint --fix`: the preferred action of the kind Source.
    Fixes,
    Format(Parts),
    /// Reformat with Prettier: nobody else formats then.
    Prettier(Parts),
    /// The same of a whole file among many: one that is not for Prettier stays as it is, and nothing is said.
    PrettierOfMany,
}

/// How much of a document is formatted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Parts {
    Whole,
    /// The lines that version control does not have; all of them without version control.
    Changed,
    /// A range of the text as it is when the first step begins.
    Selected(Range<usize>),
}

/// What comes after the steps.
pub(in crate::editor) enum Then {
    /// The document is written, whatever came of the steps, and everybody who waits for that hears of it.
    Save(Vec<Answer<()>>),
    /// The person asked for the steps: an answer that changes nothing is said.
    Say,
    /// Somebody else waits for the end: whether the text changed, or what a provider refused.
    Tell(Sender<Result<bool, String>>),
    /// They follow something else, and nobody waits for them.
    Nothing,
}

/// A document on its way through its steps.
pub struct Run {
    tab: u64,
    steps: VecDeque<Step>,
    then: Then,
    /// The text before the first step.
    before: Arc<str>,
    /// The version the last step left, which the next one is about.
    version: u32,
    /// How many steps of undo were made.
    made: usize,
    /// When the document is written at the latest (AR-4).
    until: Option<Instant>,
    question: Option<Question>,
    /// What a provider refused.
    refused: Option<String>,
}

/// What a provider says to a step: the edits of the document.
pub(in crate::editor) type Found = Result<Vec<Edit>, String>;

/// Begins with the steps, which take `limit` together at most. A save of the same document that is not written yet becomes
/// a part of this one.
pub(in crate::editor) fn start(
    editor: &mut Editor,
    id: u64,
    steps: Vec<Step>,
    mut then: Then,
    limit: Option<Duration>,
) {
    let id = editor.parts.splits.document_of(id);
    let runs = &mut editor.parts.source.tidying;
    if let Then::Save(answers) = &mut then {
        let same = |run: &mut Run| run.tab == id && matches!(run.then, Then::Save(_));
        for run in runs.extract_if(.., same) {
            if let Then::Save(waiting) = run.then {
                answers.extend(waiting);
            }
        }
    }
    let version = version_of(editor, id);
    let before = editor.tab(id).map(|tab| tab.snapshot.clone());
    let run = Run {
        tab: id,
        steps: steps.into(),
        then,
        before: before.unwrap_or_default(),
        version: version.unwrap_or_default(),
        made: 0,
        until: limit.map(|limit| Instant::now() + limit),
        question: None,
        refused: None,
    };
    go_on(editor, run);
}

/// Whether a document is on its way.
#[cfg(test)]
pub(in crate::editor) fn is_busy(editor: &Editor) -> bool {
    !editor.parts.source.tidying.is_empty()
}

/// What a provider said to the question `id`. Whether something is shown another way.
pub(super) fn heard(editor: &mut Editor, id: u64, found: Found) -> bool {
    let runs = &mut editor.parts.source.tidying;
    let is_of = |run: &Run| {
        let question = run.question.as_ref();
        question.is_some_and(|question| question.is(id))
    };
    let Some(at) = runs.iter().position(is_of) else {
        return false;
    };
    let mut run = runs.remove(at);
    run.question = None;
    // The person may have gone over to another tab of the document since.
    run.tab = editor.parts.splits.document_of(run.tab);
    match found {
        Ok(edits) => {
            if !run.make(editor, &edits) {
                run.steps.clear();
            }
        }
        Err(refused) => run.refused = Some(refused),
    }
    go_on(editor, run);
    true
}

/// The next step that somebody can do, or the end.
fn go_on(editor: &mut Editor, mut run: Run) {
    while let Some(step) = run.steps.pop_front() {
        if version_of(editor, run.tab) != Some(run.version) {
            break;
        }
        match question(editor, &run, step) {
            Ok(Some(question)) => {
                run.question = Some(question);
                editor.parts.source.tidying.push(run);
                return;
            }
            Ok(None) => {}
            // Nobody does it for this language: nothing to say about it on every save.
            Err(_) if !matches!(run.then, Then::Say) => {}
            Err(error) => run.refused = Some(error.message),
        }
    }
    run.end(editor);
}

/// Asks the providers for a step; `None` when there is nothing to do or no time left.
fn question(editor: &mut Editor, run: &Run, step: Step) -> Result<Option<Question>, ApiError> {
    let left = run
        .until
        .map(|until| until.saturating_duration_since(Instant::now()));
    let services = tools::services(editor);
    let (Some(services), Some(tab), false) = (
        services,
        editor.tab(run.tab),
        left.is_some_and(|left| left.is_zero()),
    ) else {
        return Ok(None);
    };
    let record = tab.record();
    let runtime = services.runtime.clone();
    let limit = async move {
        match left {
            Some(left) => runtime.timer(left).await,
            None => std::future::pending().await,
        }
        Ok(Vec::new())
    };
    Ok(match &step {
        Step::Imports | Step::Fixes => {
            let what = match step {
                Step::Fixes => t!("editor.source.tidy.fixes"),
                _ => t!("editor.commands.optimize_imports"),
            };
            let edits = acted(&services, &record, &step)?;
            let done = async move {
                let edits = edits.await;
                edits.map_err(|error| tools::failed(&what, &error.message))
            };
            let task = futures_lite::future::or(done, limit);
            ask(editor, async move { Said::Tidied(task.await) })
        }
        Step::Format(_) | Step::Prettier(_) | Step::PrettierOfMany => {
            let parts = match &step {
                Step::Format(parts) | Step::Prettier(parts) => parts,
                _ => &Parts::Whole,
            };
            let places = match parts {
                Parts::Whole => vec![None],
                Parts::Changed => match changed(tab) {
                    Some(places) => places.into_iter().map(Some).collect(),
                    None => vec![None],
                },
                Parts::Selected(range) => {
                    let after = text::line_edits(&run.before, &tab.snapshot);
                    let at = |offset| text::position(&tab.snapshot, tab::moved(offset, &after));
                    vec![Some(Place::new(at(range.start), at(range.end)))]
                }
            };
            let requests = places.into_iter();
            let requests = requests.map(|place| formatted(&services.calls, &record, &step, place));
            let requests = requests.collect::<Result<Vec<_>, _>>()?;
            if requests.is_empty() {
                return Ok(None);
            }
            let is_asked_for = matches!(run.then, Then::Say);
            let what = match step {
                Step::Prettier(_) | Step::PrettierOfMany => {
                    t!("editor.source.commands.reformat_with_prettier")
                }
                _ => t!("editor.commands.reformat"),
            };
            let formatted = async move {
                let mut edits = Vec::new();
                let mut is_done = false;
                for request in requests {
                    let answer = request.await;
                    let answer = answer.map_err(|error| tools::failed(&what, &error.message))?;
                    is_done |= answer.is_some();
                    edits.extend(answer.into_iter().flatten());
                }
                match is_done || !is_asked_for {
                    true => Ok(edits),
                    false => Err(tools::failed(&what, &t!("editor.source.tidy.no_formatter"))),
                }
            };
            let task = futures_lite::future::or(formatted, limit);
            ask(editor, async move { Said::Tidied(task.await) })
        }
    })
}

/// The edits that a provider is asked for, or why nobody can be asked. `None`: nobody formats the document.
type Asked<T> = Result<BoxFuture<'static, Result<T, ApiError>>, ApiError>;

/// The formatting of a document by whoever does it, or by the one that the step names.
pub(super) fn formatted(
    calls: &Calls,
    record: &Record,
    step: &Step,
    place: Option<Place>,
) -> Asked<Option<Vec<Edit>>> {
    if let Step::Prettier(_) | Step::PrettierOfMany = step {
        let request = calls.format_by(prettier::PROVIDER, record, place)?;
        let is_of_many = *step == Step::PrettierOfMany;
        return Ok(Box::pin(async move {
            match request.await {
                Err(error) if is_of_many && error.code == prettier::SKIPPED => Ok(Some(Vec::new())),
                answer => answer,
            }
        }));
    }
    let request = calls.format(record, place)?;
    Ok(Box::pin(async move {
        Ok(request.await?.map(|answer| answer.value))
    }))
}

/// The edits of the action that puts the imports in order, or of the one that corrects the document.
pub(super) fn acted(services: &tools::Services, record: &Record, step: &Step) -> Asked<Vec<Edit>> {
    let start = Place::at(Position::new(0, 0));
    let is_fix = matches!(step, Step::Fixes);
    let kind = match is_fix {
        true => CodeActionKind::Source,
        false => CodeActionKind::OrganizeImports,
    };
    let request = services.calls.code_actions(record, start, Some(kind))?;
    let (services, record) = (services.clone(), record.clone());
    Ok(Box::pin(async move {
        let mut actions = request.await;
        if let (true, Ok(actions)) = (is_fix, &mut actions) {
            // A language server has others of this kind, which nobody asked for.
            actions.retain(|action| action.value.preferred && action.value.kind == kind);
        }
        match is_fix {
            true => corrected(&services, &record, actions?).await,
            false => organized(&services, &record, actions).await,
        }
    }))
}

type Actions = Result<Vec<Answered<CodeAction>>, ApiError>;

/// What each linter corrects in this document: a project may have two of them (L46).
async fn corrected(
    services: &tools::Services,
    record: &Record,
    actions: Vec<Answered<CodeAction>>,
) -> Result<Vec<Edit>, ApiError> {
    let mut of_each = Vec::new();
    for action in actions {
        of_each.push(organized(services, record, Ok(vec![action])).await?);
    }
    Ok(together(of_each))
}

/// The corrections of several linters, which all are of one text. The ones of a linter belong together, so if one of them
/// touches what another linter corrects, they wait for the next save.
fn together(of_each: Vec<Vec<Edit>>) -> Vec<Edit> {
    let mut all: Vec<Edit> = Vec::new();
    for edits in of_each {
        let touches = |edit: &Edit| {
            all.iter().any(|other| {
                edit.range.start <= other.range.end && other.range.start <= edit.range.end
            })
        };
        if !edits.iter().any(touches) {
            all.extend(edits);
        }
    }
    all.sort_by_key(|edit| edit.range.start);
    all
}

/// The edits of the first action in this document.
async fn organized(
    services: &tools::Services,
    record: &Record,
    actions: Actions,
) -> Result<Vec<Edit>, ApiError> {
    let Some(action) = actions?.into_iter().next() else {
        return Ok(Vec::new());
    };
    let calls = &services.calls;
    let request = calls.resolve_code_action(&action.provider, record, &action.value.data)?;
    let of_this = |file: &DocumentEdits| file.path == record.path;
    let edits = request.await?.into_iter().filter(of_this);
    Ok(edits.flat_map(|file| file.edits).collect())
}

/// The lines of a document that version control does not have, as places; `None`: it says nothing of the document.
fn changed(tab: &Tab) -> Option<Vec<Place>> {
    let base = tab.changes.base_text()?;
    let groups = line_changes::compare(base, &tab.snapshot);
    let lines = joined(&groups);
    let start = |line: usize| text::line_start(&tab.snapshot, 0, line);
    let places = lines.into_iter().map(|lines| {
        let end = start(lines.end);
        // The last line without its line break.
        let end = match tab.snapshot[..end].ends_with('\n') {
            true => end - 1,
            false => end,
        };
        let position = |offset| text::position(&tab.snapshot, offset);
        Place::new(position(start(lines.start)), position(end))
    });
    Some(places.collect())
}

/// The lines of the groups that have some, in at most [`MOST_PARTS`] parts.
fn joined(groups: &[Group]) -> Vec<Range<usize>> {
    let groups = groups.iter().filter(|group| !group.new.is_empty());
    let mut parts: Vec<Range<usize>> = groups.map(|group| group.new.clone()).collect();
    while parts.len() > MOST_PARTS {
        let gap = |at: &usize| parts[at + 1].start - parts[*at].end;
        let nearest = (0..parts.len() - 1).min_by_key(gap).unwrap_or_default();
        parts[nearest].end = parts[nearest + 1].end;
        parts.remove(nearest + 1);
    }
    parts
}

/// The version of the text of a tab, with what was typed since the last frame.
fn version_of(editor: &mut Editor, id: u64) -> Option<u32> {
    let link = editor.link.as_ref()?;
    let (store, told) = (link.store.clone(), link.told.clone());
    let tab = editor.tab_mut(id)?;
    if let Some(event) = tab.follow(&store) {
        told.document_event(&tab.language, event);
    }
    Some(tab.version)
}

/// Makes edits in a tab, whose carets and selections move with the text around them; the view stays.
pub(super) fn make(tab: &mut Tab, edits: &[(Range<usize>, String)]) {
    let carets = tab.edit.has_extra_carets().then(|| tab.edit.carets());
    tab::apply(&mut tab.edit, edits);
    if let Some(carets) = carets {
        tab.select_each(&crate::editor::edits::moved(&carets, edits));
    }
}

/// The edits of a provider that change a text, in the order of their places, none over another.
pub(super) fn in_bytes(text: &str, edits: &[Edit]) -> Vec<(Range<usize>, String)> {
    let mut offsets = text::Places::new(text);
    let places = edits.iter().map(|edit| {
        let start = offsets.offset(edit.range.start);
        let end = offsets.offset(edit.range.end);
        (start..end.max(start), edit.new_text.clone())
    });
    let mut places: Vec<_> = places
        .filter(|(range, new)| text[range.clone()] != **new)
        .collect();
    places.sort_by_key(|(range, _)| (range.start, range.end));
    // The parts of a file that are formatted apart may give the same edit, or one of a statement around both.
    let mut end = 0;
    let mut last = None;
    places.retain(|edit| {
        let is_apart = end <= edit.0.start && last.as_ref() != Some(edit);
        if is_apart {
            end = edit.0.end;
            last = Some(edit.clone());
        }
        is_apart
    });
    places
}

/// The edits that make a text of another one, by its lines: the marks and the folds of the others stay.
pub(super) fn by_lines(before: &str, after: &str) -> Vec<(Range<usize>, String)> {
    let starts = |text: &str| -> Vec<usize> {
        let lines = text.split_inclusive('\n');
        let ends = lines.scan(0, |at, line| {
            *at += line.len();
            Some(*at)
        });
        [0].into_iter().chain(ends).collect()
    };
    let (old, new) = (starts(before), starts(after));
    let groups = line_changes::compare(before, after).into_iter();
    let edits = groups.map(|group| {
        let lines = new[group.new.start]..new[group.new.end];
        let replaced = old[group.old.start]..old[group.old.end];
        (replaced, after[lines].to_owned())
    });
    edits.collect()
}

impl Run {
    /// Makes the edits of a provider. `false`: the text is not the one they are about.
    fn make(&mut self, editor: &mut Editor, edits: &[Edit]) -> bool {
        if version_of(editor, self.tab) != Some(self.version) {
            return false;
        }
        let Some(tab) = editor.tab(self.tab).filter(|tab| !tab.is_composing()) else {
            return false;
        };
        let places = in_bytes(&tab.snapshot, edits);
        self.make_in_bytes(editor, &places);
        true
    }

    fn make_in_bytes(&mut self, editor: &mut Editor, edits: &[(Range<usize>, String)]) {
        if edits.is_empty() {
            return;
        }
        if let Some(tab) = editor.tab_mut(self.tab) {
            make(tab, edits);
            self.made += 1;
        }
        self.version = version_of(editor, self.tab).unwrap_or(self.version);
        editor.touched();
    }

    /// After the last step.
    fn end(mut self, editor: &mut Editor) {
        let is_ours = version_of(editor, self.tab) == Some(self.version);
        if is_ours && matches!(self.then, Then::Save(_)) {
            let edits = saving::cleaning(editor, self.tab);
            self.make_in_bytes(editor, &edits);
        }
        if is_ours && self.made > 1 {
            self.join(editor);
        }
        match self.then {
            Then::Save(answers) => {
                if let Some(refused) = self.refused {
                    tools::say(editor, refused);
                }
                let mut answers = answers.into_iter();
                crate::editor::save(editor, self.tab, answers.next());
                for answer in answers {
                    crate::editor::save(editor, self.tab, Some(answer));
                }
            }
            Then::Tell(told) => {
                let said = match (self.refused, is_ours) {
                    (Some(refused), _) => Err(refused),
                    (None, false) => Err(t!("editor.source.tidy.stale").into_owned()),
                    (None, true) => Ok(self.made > 0),
                };
                let _ = told.try_send(said);
            }
            Then::Nothing => {}
            Then::Say if editor.tab(self.tab).is_none() => {}
            Then::Say => {
                let said = match (self.refused, is_ours, self.made) {
                    (Some(refused), ..) => refused,
                    (None, false, _) => t!("editor.source.tidy.stale").into_owned(),
                    (None, true, 0) => t!("editor.source.tidy.nothing").into_owned(),
                    _ => return,
                };
                tools::say(editor, said);
            }
        }
    }

    /// The steps of undo become one: they are taken back and what they made is made at once. The text is the same after it,
    /// so nobody hears of a change.
    fn join(&self, editor: &mut Editor) {
        let Some(tab) = editor.tab_mut(self.tab) else {
            return;
        };
        let after = tab.edit.text.clone();
        let carets = tab.edit.carets();
        for _ in 0..self.made {
            tab.edit.undo();
        }
        if *tab.edit.text != *self.before {
            // The history is not the one of these steps: it stays as it is.
            for _ in 0..self.made {
                tab.edit.redo();
            }
            return;
        }
        tab::apply(&mut tab.edit, &by_lines(&self.before, &after));
        tab.select_each(&carets);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N22: the lines that stay are not touched when the steps become one.
    #[test]
    fn n22_the_text_changes_by_its_lines() {
        for (before, after, count) in [
            ("a\nb\nc\nd\n", "A\nb\nc\nD\n", 2),
            ("a\nb", "a\nb\n", 1),
            ("", "a\n", 1),
            ("a\nя\n", "a\n", 1),
            ("a", "a", 0),
        ] {
            let edits = by_lines(before, after);
            assert_eq!(edits.len(), count, "{before:?}");
            let mut text = before.to_owned();
            for (range, new) in edits.into_iter().rev() {
                text.replace_range(range, &new);
            }
            assert_eq!(text, after);
        }
    }

    /// L46: what two linters correct in one text goes in together, in its order; the one whose corrections touch the ones of the
    /// other waits, with all of its own.
    #[test]
    fn l46_the_corrections_of_two_linters() {
        let edit = |line: u32, new: &str| {
            let place = Place::new(Position::new(line, 0), Position::new(line, 3));
            Edit::new(place, new)
        };
        let lines = |of_each: Vec<Vec<Edit>>| -> Vec<(u32, String)> {
            let all = together(of_each).into_iter();
            all.map(|edit| (edit.range.start.line, edit.new_text))
                .collect()
        };
        let line = |line: u32, new: &str| (line, new.to_owned());
        let apart = vec![vec![edit(4, "a"), edit(9, "a")], vec![edit(1, "b")]];
        assert_eq!(lines(apart), [line(1, "b"), line(4, "a"), line(9, "a")]);
        let touching = vec![vec![edit(4, "a")], vec![edit(1, "b"), edit(4, "b")]];
        assert_eq!(lines(touching), [line(4, "a")]);
        assert!(lines(vec![Vec::new(), Vec::new()]).is_empty());
    }

    /// N22: the changed lines go to the provider in a few parts: the nearest ones are joined, the deleted ones are none.
    #[test]
    fn n22_many_changes_are_a_few_parts() {
        let group = |new: Range<usize>| Group {
            old: new.clone(),
            new,
        };
        let few = [group(1..2), group(4..4), group(7..9)];
        assert_eq!(joined(&few), [1..2, 7..9]);
        let many: Vec<Group> = (0..10).map(|at| group(at * 10..at * 10 + at)).collect();
        let parts = joined(&many);
        assert_eq!(parts.len(), MOST_PARTS);
        // The gaps get smaller to the end.
        assert_eq!(parts.last(), Some(&(80..99)));
        assert_eq!(parts[6], 70..77);
        assert_eq!(parts[0], 10..11);
    }
}
