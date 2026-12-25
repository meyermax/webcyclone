//! What the list of Show Context Actions has besides the actions of the providers (N14, docs/decisions/0184): one fix for
//! all such problems of the file (NV-131), the comments that keep a checker silent (NV-124), and beside the list what the
//! chosen row changes (NV-130, ED-102).

use std::{collections::BTreeMap, ops::Range as Offsets, sync::Arc};

use rune::{El, Key, KeyEvent, TextStyle, col, row, text as words};
use rust_i18n::t;
use webcyclone_core::{
    Answer, Calls,
    api::{
        commands::{Argument, Command},
        diagnostics::Diagnostic,
        documents::{Document as Record, DocumentEdits, Documents as _},
        languages::{CodeAction, CodeActionKind},
        text::{Position, Range, TextEdit as Edit},
        themes::ColorRole,
        values::Value,
    },
    line_changes,
};
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use crate::{
    bell::Bell,
    editor::{
        Editor,
        code_view::settings,
        language::{
            self,
            ask::{Question, Questions},
            windows::Shared,
        },
        refactor::intentions::list::{Refactoring, Row},
        source::generate::create::Create,
        text,
    },
    window::State,
};

/// Whether the list shows what its chosen row changes.
pub const PREVIEW: &str = "editor.intention-preview";

/// The commands of the plugin of the agent.
const AI_ACTIONS: &str = "agent.actions";
const FIX_PROBLEM: &str = "agent.fix-problem";

/// The most problems that one row fixes.
const MOST_AT_ONCE: usize = 200;
/// The lines of a preview, and the ones around a change.
const LONGEST_PREVIEW: usize = 40;
const AROUND: usize = 1;

/// How much of the color of a line that came or went lies under it.
const GROUND: f32 = 0.16;

pub const PREVIEW_CARD: &str = "intention-preview";

/// A row of the list.
pub(in crate::editor) enum Entry {
    /// Of a provider.
    Action(Answer<CodeAction>),
    FixAll(FixAll),
    /// The edits are known: a comment that keeps a checker silent.
    Edits {
        title: String,
        edits: Vec<DocumentEdits>,
    },
    /// A declaration of the name at the caret, which nothing declares (N15).
    Create(Create),
    /// A refactoring that has a command of its own (N45).
    Refactoring(Refactoring),
}

/// The same fix for every problem of the file with the same code.
pub struct FixAll {
    pub provider: String,
    /// The title of the fix where it was asked for.
    pub like: String,
    pub places: Vec<Range>,
}

impl Entry {
    pub fn title(&self) -> String {
        match self {
            Self::Action(action) => action.value.title.clone(),
            Self::FixAll(all) => {
                t!("editor.problems.fix_all", count = all.places.len()).into_owned()
            }
            Self::Edits { title, .. } => title.clone(),
            Self::Create(create) => create.title.clone(),
            Self::Refactoring(refactoring) => refactoring.title.clone(),
        }
    }

    /// The provider whose words the title is.
    pub fn provider(&self) -> Option<&str> {
        match self {
            Self::Action(action) => Some(&action.provider),
            Self::FixAll(_) | Self::Edits { .. } | Self::Create(_) | Self::Refactoring(_) => None,
        }
    }
}

fn is_fix(action: &Answer<CodeAction>) -> bool {
    action.value.kind == CodeActionKind::QuickFix
}

/// What an action would change, without doing it. `None`: it does more than edit, or its provider does not say, so it has
/// no preview and is not made many at once.
async fn edits_before(
    calls: &Calls,
    record: &Record,
    action: &Answer<CodeAction>,
) -> Option<Vec<DocumentEdits>> {
    let request = calls.preview_code_action(&action.provider, record, &action.value.data);
    request.ok()?.await.ok()?
}

/// The rows of the list for a range of the document in front: the quick fixes, the one for all, the declarations that
/// may be made, the other actions, what the editor changes itself (N45), the comments.
pub(in crate::editor) fn entries(
    editor: &Editor,
    actions: Vec<Answer<CodeAction>>,
    created: Vec<Create>,
    ours: Vec<Row>,
    all: Option<FixAll>,
    range: Range,
) -> Vec<Entry> {
    let Some(tab) = editor.front() else {
        return Vec::new();
    };
    let found = found(editor);
    let (fixes, others): (Vec<_>, Vec<_>) = actions.into_iter().partition(is_fix);
    let mut entries: Vec<Entry> = fixes.into_iter().map(Entry::Action).collect();
    entries.extend(all.map(Entry::FixAll));
    entries.extend(created.into_iter().map(Entry::Create));
    entries.extend(others.into_iter().map(Entry::Action));
    entries.extend(ours.into_iter().map(|row| match row {
        Row::Edits { title, edits } => Entry::Edits { title, edits },
        Row::Command(refactoring) => Entry::Refactoring(refactoring),
    }));
    entries.extend(suppressions(&tab.record(), &tab.snapshot, &found, range));
    entries.extend(of_an_agent(editor, &found, range));
    entries
}

/// What an agent can be asked for here, in a build that has one (L35): the first problem of the place, and the list of the
/// requests about the code. They are the last ones: they answer after a while.
fn of_an_agent(editor: &Editor, found: &[&Diagnostic], range: Range) -> Vec<Entry> {
    let has = |command: &str| {
        let link = editor.link.as_ref();
        link.is_some_and(|link| link.calls.registry().find::<Command>(command).is_some())
    };
    let mut rows = Vec::new();
    if let Some(problem) = found.iter().find(|problem| touches(problem, range))
        && has(FIX_PROBLEM)
    {
        let args = vec![
            Argument::new("problem", problem.message.clone()),
            Argument::new("line", Value::Integer(problem.range.start.line.into())),
        ];
        let title = t!("editor.problems.fix_with_ai").into_owned();
        rows.push(Refactoring::new(title, FIX_PROBLEM, args));
    }
    if has(AI_ACTIONS) {
        let title = t!("editor.problems.ai_actions").into_owned();
        rows.push(Refactoring::new(title, AI_ACTIONS, Vec::new()));
    }
    rows.into_iter().map(Entry::Refactoring).collect()
}

/// The problems of the document in front.
fn found(editor: &Editor) -> Vec<&Diagnostic> {
    let found = editor.language.problems.found().iter();
    found.map(|(it, _)| it).collect()
}

fn touches(problem: &Diagnostic, range: Range) -> bool {
    problem.range.start <= range.end && range.start <= problem.range.end
}

// One fix for all (NV-131).

/// Where the problems of the document in front are that are the same as one of the range, if there are more of them.
pub(in crate::editor) fn such_places(editor: &Editor, range: Range) -> Option<Vec<Range>> {
    let found = found(editor);
    let here = found.iter().filter(|problem| touches(problem, range));
    let mut here = here.filter(|problem| problem.code.is_some() && problem.source.is_some());
    let such = |one: &Diagnostic| {
        let such = found
            .iter()
            .filter(|it| it.code == one.code && it.source == one.source);
        such.map(|it| it.range)
            .take(MOST_AT_ONCE)
            .collect::<Vec<_>>()
    };
    here.find_map(|one| Some(such(one)).filter(|places| places.len() > 1))
}

/// The first of the fixes that only edits, for all the places.
pub(in crate::editor) async fn fix_all(
    calls: &Calls,
    record: &Record,
    actions: &[Answer<CodeAction>],
    places: Vec<Range>,
) -> Option<FixAll> {
    for fix in actions.iter().filter(|action| is_fix(action)) {
        if edits_before(calls, record, fix).await.is_some() {
            return Some(FixAll {
                provider: fix.provider.clone(),
                like: fix.value.title.clone(),
                places,
            });
        }
    }
    None
}

/// The title of a fix without the names in it: `Remove unused declaration for: 'x'` is the same fix for `'y'`.
fn without_names(title: &str) -> String {
    let mut kept = String::new();
    let mut quote = None;
    // The mark in a word, as in `don't`, quotes nothing.
    let mut is_in_a_word = false;
    for char in title.chars() {
        match quote {
            Some(open) if char == open => quote = None,
            Some(_) => {}
            None if !is_in_a_word && matches!(char, '\'' | '"' | '`') => quote = Some(char),
            None => kept.push(char),
        }
        is_in_a_word = char.is_alphanumeric();
    }
    kept
}

/// The edits of the fix for each place, one place after another: a provider keeps the actions of its last answer only.
/// With how many of the places they fix.
pub async fn edits_of_all(
    calls: &Calls,
    record: &Record,
    all: &FixAll,
) -> (Vec<DocumentEdits>, usize) {
    let like = without_names(&all.like);
    let (mut edits, mut fixed) = (Vec::new(), 0);
    for place in &all.places {
        let Ok(request) = calls.code_actions(record, *place, None) else {
            break;
        };
        let actions = request.await.unwrap_or_default();
        let is_such = |action: &Answer<CodeAction>| {
            action.provider == all.provider
                && is_fix(action)
                && without_names(&action.value.title) == like
        };
        let Some(action) = actions.into_iter().find(is_such) else {
            continue;
        };
        if let Some(more) = edits_before(calls, record, &action).await
            && joined(&mut edits, more)
        {
            fixed += 1;
        }
    }
    (edits, fixed)
}

/// Adds the edits of one more fix, all of them or, where one of them meets an edit that is there, none. An edit that is
/// there already, such as the same import, is not made twice.
fn joined(edits: &mut Vec<DocumentEdits>, more: Vec<DocumentEdits>) -> bool {
    let meets = |one: &Edit, other: &Edit| {
        one != other && one.range.start < other.range.end && other.range.start < one.range.end
    };
    let is_free = more.iter().all(|document| {
        let there = edits.iter().filter(|it| it.path == document.path);
        let mut there = there.flat_map(|it| &it.edits);
        !there.any(|one| document.edits.iter().any(|other| meets(one, other)))
    });
    if !is_free {
        return false;
    }
    for document in more {
        match edits.iter_mut().find(|it| it.path == document.path) {
            Some(there) => {
                for edit in document.edits {
                    if !there.edits.contains(&edit) {
                        there.edits.push(edit);
                    }
                }
            }
            None => edits.push(document),
        }
    }
    true
}

// The comments (NV-124).

/// The comments for the problems of the range, by who found them: the checkers whose comments are known.
fn suppressions(record: &Record, content: &str, found: &[&Diagnostic], range: Range) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let edits = |at: Position, new_text: String| {
        vec![DocumentEdits {
            path: record.path.clone(),
            version: Some(record.version),
            edits: vec![Edit {
                range: Range::at(at),
                new_text,
            }],
        }]
    };
    // After the line that names the program of a script.
    let top = Position::new(u32::from(content.starts_with("#!")), 0);
    let mut add = |title: String, edits: Vec<DocumentEdits>| {
        // Two problems of a line have one comment.
        if !entries.iter().any(|entry| entry.title() == title) {
            entries.push(Entry::Edits { title, edits });
        }
    };
    let here = found.iter().filter(|problem| touches(problem, range));
    let here: Vec<&Diagnostic> = here.copied().collect();
    for problem in &here {
        let line = problem.range.start.line;
        match (problem.source.as_deref(), &problem.code) {
            (Some("ts" | "typescript"), _) => {
                let comment = comment_over(record, content, line, "@ts-ignore");
                let title = t!("editor.problems.suppress_ts");
                add(title.into_owned(), edits(Position::new(line, 0), comment));
            }
            (Some(source), Some(rule)) => {
                let Some(silence) = Silence::of(source) else {
                    continue;
                };
                let title = t!("editor.problems.suppress_rule", rule = rule);
                let (at, comment) = match silence.rules_over(content, line) {
                    Some(end) => (end, format!("{}{rule}", silence.between)),
                    None => {
                        let directive = format!("{}{rule}", silence.next_line);
                        let comment = match silence.is_block {
                            true => block_over(content, line, &directive),
                            false => comment_over(record, content, line, &directive),
                        };
                        (Position::new(line, 0), comment)
                    }
                };
                add(title.into_owned(), edits(at, comment));
            }
            _ => {}
        }
    }
    for problem in &here {
        match (problem.source.as_deref(), &problem.code) {
            (Some("ts" | "typescript"), _) => {
                let title = t!("editor.problems.suppress_ts_file");
                add(title.into_owned(), edits(top, "// @ts-nocheck\n".into()));
            }
            (Some(source), Some(rule)) => {
                if let Some(silence) = Silence::of(source) {
                    let title = t!("editor.problems.suppress_rule_file", rule = rule);
                    let comment = format!("/* {}{rule} */\n", silence.file);
                    add(title.into_owned(), edits(top, comment));
                }
            }
            _ => {}
        }
    }
    entries
}

/// The comments that keep a checker silent (L46): what stands before the rules.
struct Silence {
    next_line: &'static str,
    /// Between two rules.
    between: &'static str,
    file: &'static str,
    /// The language has only comments of the kind `/* */`.
    is_block: bool,
}

impl Silence {
    fn of(source: &str) -> Option<Self> {
        Some(match source {
            // Standard is ESLint with rules of its own.
            "eslint" | "standard" => Self {
                next_line: "eslint-disable-next-line ",
                between: ", ",
                file: "eslint-disable ",
                is_block: false,
            },
            "stylelint" => Self {
                next_line: "stylelint-disable-next-line ",
                between: ", ",
                file: "stylelint-disable ",
                is_block: true,
            },
            "tslint" => Self {
                next_line: "tslint:disable-next-line:",
                between: " ",
                file: "tslint:disable:",
                is_block: false,
            },
            _ => return None,
        })
    }

    /// The end of the rules in a comment of the line before that turns them off for this one.
    fn rules_over(&self, content: &str, line: u32) -> Option<Position> {
        let before = line.checked_sub(1)?;
        let over = content.lines().nth(before as usize)?.trim_end();
        let (start, end) = match self.is_block {
            true => ("/* ", "*/"),
            false => ("// ", ""),
        };
        let rules = over.trim_start().strip_prefix(start)?;
        rules.strip_prefix(self.next_line)?;
        let over = over.strip_suffix(end)?.trim_end();
        let length = over.encode_utf16().count() as u32;
        Some(Position::new(before, length))
    }
}

/// A line with a comment `/* */` before the line `line`, with its indentation.
fn block_over(content: &str, line: u32, directive: &str) -> String {
    let of_the_line = content.lines().nth(line as usize).unwrap_or_default();
    let words = of_the_line.trim_start();
    let indentation = &of_the_line[..of_the_line.len() - words.len()];
    format!("{indentation}/* {directive} */\n")
}

/// A line with a comment before the line `line`, with its indentation. Between the tags of JSX a comment of the language
/// would be a text.
fn comment_over(record: &Record, content: &str, line: u32, directive: &str) -> String {
    let line = line as usize;
    let of_the_line = content.lines().nth(line).unwrap_or_default();
    let words = of_the_line.trim_start();
    let indentation = &of_the_line[..of_the_line.len() - words.len()];
    let before = content
        .lines()
        .take(line)
        .filter(|line| !line.trim().is_empty());
    let is_after_a_tag = before.last().is_some_and(|before| {
        let before = before.trim_end();
        before.ends_with('>') && !before.ends_with("=>")
    });
    let has_tags = matches!(&*record.language, "typescriptreact" | "javascriptreact");
    match has_tags && is_after_a_tag && words.starts_with(['<', '{']) {
        true => format!("{indentation}{{/* {directive} */}}\n"),
        false => format!("{indentation}// {directive}\n"),
    }
}

// What the chosen row changes (NV-130).

/// What the list shows beside itself for a row.
pub struct Preview {
    row: usize,
    asking: Option<Question>,
    pub lines: Vec<Line>,
}

/// A line of a preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Another file has the lines below.
    File(String),
    Same(String),
    Removed(String),
    Added(String),
    /// Lines that are left out.
    Gap,
}

/// The start of a frame: the preview of the row that is chosen now. Whether the window has to be built again.
pub fn follow(editor: &mut Editor, bell: &Bell) -> bool {
    let heard = match &editor.parts.problems.previews {
        Some(previews) => previews.drain(),
        None => Vec::new(),
    };
    let is_wanted = language::is_on(editor, PREVIEW);
    let Some(pick) = editor.language.tools.pick.as_mut() else {
        return false;
    };
    let mut changed = false;
    for (id, lines) in heard {
        if let Some(preview) = pick.preview.as_mut()
            && preview.asking.take_if(|asking| asking.is(id)).is_some()
        {
            changed |= !lines.is_empty();
            preview.lines = lines;
        }
    }
    if !is_wanted {
        return pick.preview.take().is_some();
    }
    let row = pick.selected;
    if pick
        .preview
        .as_ref()
        .is_some_and(|preview| preview.row == row)
    {
        return changed;
    }
    let asked = pick.entry(row).and_then(|(record, entry)| {
        Some(match entry {
            Entry::Action(action) => (record.clone(), Edits::Of(action.clone())),
            Entry::Edits { edits, .. } => (record.clone(), Edits::Known(edits.clone())),
            Entry::FixAll(_) | Entry::Create(_) | Entry::Refactoring(_) => return None,
        })
    });
    let link = editor.link.as_ref();
    let shared = link.and_then(|link| Some((link.calls.clone(), link.windows.shared()?)));
    let runtime = link.map(|link| link.runtime.clone());
    let questions = &mut editor.parts.problems.previews;
    let asking = match (asked, shared, runtime) {
        (Some((record, edits)), Some((calls, shared)), Some(runtime)) => {
            let questions = questions.get_or_insert_with(|| Questions::new(runtime, bell));
            Some(questions.ask(|_| preview_of(calls, shared, record, edits)))
        }
        _ => None,
    };
    pick.preview = Some(Preview {
        row,
        asking,
        lines: Vec::new(),
    });
    true
}

enum Edits {
    Known(Vec<DocumentEdits>),
    Of(Answer<CodeAction>),
}

async fn preview_of(calls: Calls, shared: Arc<Shared>, record: Record, edits: Edits) -> Vec<Line> {
    let edits = match edits {
        Edits::Known(edits) => edits,
        Edits::Of(action) => match edits_before(&calls, &record, &action).await {
            Some(edits) => edits,
            None => return Vec::new(),
        },
    };
    let mut lines = Vec::new();
    // The file in front first.
    let (here, others): (Vec<_>, Vec<_>) = edits.into_iter().partition(|it| it.path == record.path);
    for DocumentEdits { path, edits, .. } in here.into_iter().chain(others) {
        let content = match shared.documents.text(path.clone()) {
            Some(open) => open.text,
            None => shared
                .documents
                .read(path.clone())
                .await
                .unwrap_or_default(),
        };
        let Some(changed) = with_edits(&content, &edits) else {
            continue;
        };
        if path != record.path {
            lines.push(Line::File(path));
        }
        lines.extend(difference(&content, &changed));
    }
    if lines.len() > LONGEST_PREVIEW {
        lines.truncate(LONGEST_PREVIEW);
        lines.push(Line::Gap);
    }
    lines
}

/// A text with the edits made; `None` when two of them meet.
fn with_edits(content: &str, edits: &[Edit]) -> Option<String> {
    let mut places: BTreeMap<(usize, usize), (Offsets<usize>, &str)> = BTreeMap::new();
    for (number, edit) in edits.iter().enumerate() {
        let start = text::offset(content, edit.range.start);
        let end = text::offset(content, edit.range.end).max(start);
        places.insert((start, number), (start..end, &edit.new_text));
    }
    let mut changed = String::with_capacity(content.len());
    let mut done = 0;
    for (place, new_text) in places.into_values() {
        changed.push_str(content.get(done..place.start)?);
        changed.push_str(new_text);
        done = place.end;
    }
    changed.push_str(content.get(done..)?);
    Some(changed)
}

/// The lines that differ, each run with the ones around it.
fn difference(before: &str, after: &str) -> Vec<Line> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();
    let slice = |lines: &[&str], range: Offsets<usize>| {
        let range = range.start.min(lines.len())..range.end.min(lines.len());
        lines[range]
            .iter()
            .map(|line| (*line).to_owned())
            .collect::<Vec<_>>()
    };
    let mut lines = Vec::new();
    // The first line of the text before that is not shown yet.
    let mut next = 0;
    for group in line_changes::compare(before, after) {
        let from = group.old.start.saturating_sub(AROUND).max(next);
        let from = from.min(group.old.start);
        if from > next && !lines.is_empty() {
            lines.push(Line::Gap);
        }
        lines.extend(
            slice(&old, from..group.old.start)
                .into_iter()
                .map(Line::Same),
        );
        lines.extend(
            slice(&old, group.old.clone())
                .into_iter()
                .map(Line::Removed),
        );
        lines.extend(slice(&new, group.new).into_iter().map(Line::Added));
        next = group.old.end + AROUND;
        lines.extend(slice(&old, group.old.end..next).into_iter().map(Line::Same));
    }
    lines
}

/// F1 and ⌃J in the list turn the preview on and off, as the documentation beside other lists. Whether the key was one.
pub fn key(s: &mut State, event: &KeyEvent) -> bool {
    let pick = s.editor.language.tools.pick();
    if !pick.is_some_and(|pick| pick.entry(pick.selected).is_some()) {
        return false;
    }
    let mods = event.mods;
    let is_plain = !(mods.ctrl || mods.alt || mods.shift || mods.cmd);
    let is_control = mods.ctrl && !(mods.alt || mods.shift || mods.cmd);
    let is_it = match &event.key {
        Key::Function(1) => is_plain,
        Key::Text(key) => is_control && key.eq_ignore_ascii_case("j"),
        _ => false,
    };
    if is_it {
        settings::toggle(s, PREVIEW);
    }
    is_it
}

/// The list with the preview at its right, when there is one.
pub fn beside(s: &State, list: El) -> El {
    let preview = s.editor.language.tools.pick();
    let preview = preview.and_then(|pick| pick.preview.as_ref());
    let Some(preview) = preview.filter(|preview| !preview.lines.is_empty()) else {
        return list;
    };
    let look = &s.look;
    let lines = preview.lines.iter().map(|line| line_view(s, line, look));
    let card = language::view::card(PREVIEW_CARD, look)
        .role("group")
        .label(t!("editor.problems.preview").into_owned())
        .max_w(560.)
        .py(6.)
        .child(col().children(lines));
    row()
        .key("intentions")
        .items_start()
        .gap(4.)
        .child(list)
        .child(card)
}

fn line_view(s: &State, line: &Line, look: &Look) -> El {
    let style = s.code_font.style();
    let (sign, said, color) = match line {
        Line::File(path) => {
            let font = TextStyle::new(UI_TEXT_SIZE, 420.);
            let path = words(path.as_str()).font(font).color(look.muted());
            return row().px(10.).py(2.).child(path);
        }
        Line::Gap => ("", "…", None),
        Line::Same(said) => (" ", said.as_str(), None),
        Line::Removed(said) => ("−", said.as_str(), Some(ColorRole::Error)),
        Line::Added(said) => ("+", said.as_str(), Some(ColorRole::Success)),
    };
    let ink = match line {
        Line::Gap | Line::Same(_) => look.muted(),
        _ => look.popup_text(),
    };
    let digit = rune::text::advance("0", style);
    let line = row()
        .px(10.)
        .h(style.line_px())
        .child(words(sign).font(style).color(look.muted()).w(2. * digit))
        .child(words(said).font(style).color(ink).truncate());
    match color {
        Some(role) => line.fill(look.color(role).alpha(GROUND)),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{diagnostics::Severity, documents::Indentation};

    use super::*;

    fn record(language: &str) -> Record {
        Record {
            path: "a.tsx".into(),
            language: language.into(),
            version: 3,
            indentation: Indentation {
                size: 2,
                tabs: false,
            },
        }
    }

    fn problem(line: u32, source: &str, code: &str) -> Diagnostic {
        Diagnostic {
            range: Range::new(Position::new(line, 2), Position::new(line, 4)),
            severity: Severity::Error,
            message: "wrong".into(),
            code: Some(code.into()),
            source: Some(source.into()),
            tags: Vec::new(),
            related: Vec::new(),
        }
    }

    /// The titles and the texts with the comments, for the problems at a line.
    fn comments(
        language: &str,
        content: &str,
        found: &[Diagnostic],
        line: u32,
    ) -> Vec<(String, String)> {
        let found: Vec<_> = found.iter().collect();
        let at = Range::at(Position::new(line, 3));
        let entries = suppressions(&record(language), content, &found, at).into_iter();
        entries
            .map(|entry| {
                let title = entry.title();
                let Entry::Edits { edits, .. } = entry else {
                    panic!("{title}");
                };
                assert_eq!((edits.len(), edits[0].version), (1, Some(3)));
                (
                    title,
                    with_edits(content, &edits[0].edits).expect("the text"),
                )
            })
            .collect()
    }

    /// N14, NV-124: a comment of the checker over the line, with its indentation, or for the whole file.
    #[test]
    fn n14_the_comments_that_keep_a_checker_silent() {
        let content = "#!/usr/bin/env node\nif (a) {\n  bc();\n}\n";
        let found = [
            problem(2, "ts", "2322"),
            problem(2, "ts", "2304"),
            problem(2, "eslint", "no-undef"),
            problem(1, "eslint", "no-empty"),
            problem(2, "clippy", "x"),
        ];
        let said = comments("typescript", content, &found, 2);
        let expected = [
            (
                "Suppress with // @ts-ignore",
                "#!/usr/bin/env node\nif (a) {\n  // @ts-ignore\n  bc();\n}\n",
            ),
            (
                "Suppress 'no-undef' for the line",
                "#!/usr/bin/env node\nif (a) {\n  // eslint-disable-next-line no-undef\n  bc();\n}\n",
            ),
            (
                "Suppress with // @ts-nocheck in the whole file",
                "#!/usr/bin/env node\n// @ts-nocheck\nif (a) {\n  bc();\n}\n",
            ),
            (
                "Suppress 'no-undef' in the whole file",
                "#!/usr/bin/env node\n/* eslint-disable no-undef */\nif (a) {\n  bc();\n}\n",
            ),
        ];
        let expected = expected.map(|(title, text)| (title.to_owned(), text.to_owned()));
        assert_eq!(said, expected);
    }

    /// L46: the other checkers have comments of their own; one that has none is not silenced.
    #[test]
    fn l46_the_comments_of_the_other_checkers() {
        let css = "a {\n  color: #ff;\n}\n";
        let found = [problem(1, "stylelint", "color-no-invalid-hex")];
        let said = comments("scss", css, &found, 1);
        let line =
            "a {\n  /* stylelint-disable-next-line color-no-invalid-hex */\n  color: #ff;\n}\n";
        assert_eq!(said[0].1, line);
        assert_eq!(
            said[1].1,
            format!("/* stylelint-disable color-no-invalid-hex */\n{css}")
        );
        let another = [problem(2, "stylelint", "x")];
        let said = comments("css", line, &another, 2);
        assert!(said[0].1.contains("next-line color-no-invalid-hex, x */\n"));

        let code = "var a = 1;\n";
        let said = comments("typescript", code, &[problem(0, "tslint", "no-var")], 0);
        assert_eq!(
            said[0].1,
            "// tslint:disable-next-line:no-var\nvar a = 1;\n"
        );
        assert_eq!(said[1].1, "/* tslint:disable:no-var */\nvar a = 1;\n");
        let said = comments("javascript", code, &[problem(0, "standard", "no-var")], 0);
        assert_eq!(
            said[0].1,
            "// eslint-disable-next-line no-var\nvar a = 1;\n"
        );
        assert!(comments("javascript", code, &[problem(0, "jshint", "W117")], 0).is_empty());
    }

    /// N14, NV-124: another rule goes to the comment there is, and between tags the comment is one of JSX.
    #[test]
    fn n14_a_comment_that_is_there_and_a_comment_between_tags() {
        let content = "// eslint-disable-next-line имя\n  ab();\n";
        let found = [problem(1, "eslint", "no-undef")];
        let said = comments("typescript", content, &found, 1);
        assert_eq!(
            said[0].1,
            "// eslint-disable-next-line имя, no-undef\n  ab();\n"
        );

        let content = "const a = () =>\n  <A>\n\n    <B c={1} />\n  </A>;\n";
        let over = |language, line| {
            let found = [problem(line, "ts", "2322")];
            comments(language, content, &found, line)[0].1.clone()
        };
        let in_jsx = "const a = () =>\n  <A>\n\n    {/* @ts-ignore */}\n    <B c={1} />\n  </A>;\n";
        assert_eq!(over("typescriptreact", 3), in_jsx);
        let before = "const a = () =>\n  // @ts-ignore\n  <A>\n\n    <B c={1} />\n  </A>;\n";
        assert_eq!(over("typescriptreact", 1), before);
        let generic = "const a = () =>\n  <A>\n\n    // @ts-ignore\n    <B c={1} />\n  </A>;\n";
        assert_eq!(over("typescript", 3), generic);
    }

    fn edit(start: u32, end: u32, new_text: &str) -> Edit {
        Edit {
            range: Range::new(Position::new(0, start), Position::new(0, end)),
            new_text: new_text.into(),
        }
    }

    fn of(path: &str, edits: Vec<Edit>) -> DocumentEdits {
        DocumentEdits {
            path: path.into(),
            version: None,
            edits,
        }
    }

    /// N14, NV-131: the fixes of many places are one change: the same edit once, one that meets another with none of its
    /// fix.
    #[test]
    fn n14_the_edits_of_many_fixes_are_joined() {
        let mut edits = Vec::new();
        let import = edit(0, 0, "import x;");
        assert!(joined(
            &mut edits,
            vec![of("a", vec![import.clone(), edit(4, 6, "one")])]
        ));
        assert!(joined(
            &mut edits,
            vec![of("a", vec![import.clone(), edit(6, 8, "two")])]
        ));
        assert!(!joined(
            &mut edits,
            vec![
                of("b", vec![import.clone()]),
                of("a", vec![edit(5, 7, "no")])
            ]
        ));
        assert!(joined(&mut edits, vec![of("b", vec![import.clone()])]));
        // The same edit of some text once more meets nothing.
        assert!(joined(&mut edits, vec![of("a", vec![edit(4, 6, "one")])]));
        let of_a = vec![import.clone(), edit(4, 6, "one"), edit(6, 8, "two")];
        assert_eq!(edits, [of("a", of_a), of("b", vec![import])]);
        assert_eq!(
            without_names("Remove 'x' from \"y z\" of `w`"),
            without_names("Remove 'long' from \"\" of `v`")
        );
        assert_ne!(without_names("Remove 'x'"), without_names("Add 'x'"));
        assert_ne!(without_names("Don't add"), without_names("Don't remove"));
    }

    /// N14, NV-130: a preview has the lines that change with one around them, and says what it leaves out.
    #[test]
    fn n14_a_preview_is_the_lines_that_change() {
        let before = "a\nb\nc\nd\ne\nf\ng\n";
        let edits = [
            Edit {
                range: Range::new(Position::new(5, 0), Position::new(5, 1)),
                new_text: "F".into(),
            },
            Edit {
                range: Range::at(Position::new(1, 0)),
                new_text: "new\n".into(),
            },
        ];
        let after = with_edits(before, &edits).expect("the text");
        assert_eq!(after, "a\nnew\nb\nc\nd\ne\nF\ng\n");
        let same = |line: &str| Line::Same(line.into());
        assert_eq!(
            difference(before, &after),
            [
                same("a"),
                Line::Added("new".into()),
                same("b"),
                Line::Gap,
                same("e"),
                Line::Removed("f".into()),
                Line::Added("F".into()),
                same("g"),
            ]
        );
        // Nothing is said to be left out above the first change.
        assert_eq!(
            difference("a\nb\nc\nd\n", "a\nb\nc\nD\n"),
            [
                same("c"),
                Line::Removed("d".into()),
                Line::Added("D".into())
            ]
        );
        let meeting = [edit(0, 1, "x"), edit(0, 1, "y")];
        assert_eq!(with_edits("abc", &meeting), None);
    }
}
