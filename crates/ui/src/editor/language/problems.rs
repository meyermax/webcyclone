//! What is wrong in the document in front (NAV-5, docs/decisions/0033, 0162): the diagnostics of the store of the core,
//! underlined by their severity, the unused code faded, the deprecated names struck out; the next and the previous one,
//! and what the one at the caret says. The rules are the ones of `main` (`crates/editor/src/language/tools.rs`).

use std::ops::Range as Offsets;

use rune::{DecorationStyle, Span, TextDecoration};
use rust_i18n::t;
use webcyclone_core::api::{
    diagnostics::{Diagnostic, DiagnosticTag, Severity},
    themes::ColorRole,
};
use webcyclone_view_api::Look;

use super::{
    super::{kinds::level, tab::Tab, text},
    Editor, sight, tools,
};
use crate::editor::code_view::{
    corner::{BY_SEVERITY, NEXT_PROBLEM},
    settings::choice,
};

/// The problems the text shows.
#[derive(Default)]
pub struct Problems {
    /// The version of the text they are about.
    version: u32,
    /// In the order the providers gave them, with their places in bytes of the text.
    found: Vec<(Diagnostic, Offsets<usize>)>,
    /// What is underlined: the index in `found` and a part of its place ([`by_severity`]).
    pieces: Vec<(usize, Offsets<usize>)>,
    /// The document and the version of its text somebody has looked at, also when nothing was found.
    answered: Option<(String, u32)>,
}

impl Problems {
    /// Whether somebody has looked at the text of a tab as it is now: only then no problems means that there are none.
    pub(in crate::editor) fn are_of(&self, tab: &Tab) -> bool {
        let answered = self.answered.as_ref();
        answered.is_some_and(|(name, version)| *name == tab.name && *version == tab.version)
    }

    /// Whether the window shows something else with `next` in place of these.
    pub(in crate::editor) fn differ(&self, next: &Self) -> bool {
        !(self.is_empty() && next.is_empty()) || self.answered != next.answered
    }

    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    /// The version of the text whose problems they are: while the next ones are on their way they stay, with the places of
    /// the text before.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The messages of the problems at a byte of the text, the one whose place starts first the first.
    pub fn at(&self, offset: usize) -> Vec<String> {
        let here = self.found.iter();
        here.filter(|(_, range)| range.start <= offset && offset <= range.end)
            .map(|(found, _)| message_of(found))
            .collect()
    }

    /// The place of the first problem at a byte.
    pub fn place_at(&self, offset: usize) -> Option<Offsets<usize>> {
        let mut here = self.found.iter();
        here.find(|(_, range)| range.start <= offset && offset <= range.end)
            .map(|(_, range)| range.clone())
    }

    /// How many errors, warnings and weaker problems there are, for the corner of the editor (ED-109); the hints are none.
    pub fn counts(&self) -> [usize; 3] {
        let mut counts = [0; 3];
        for (found, _) in &self.found {
            if let Some(count) = counts.get_mut(rank(found.severity)) {
                *count += 1;
            }
        }
        counts
    }

    /// The problems with their places in bytes, in the order the providers gave them.
    pub fn found(&self) -> &[(Diagnostic, Offsets<usize>)] {
        &self.found
    }

    /// The places, the severities and the messages: for the tests.
    pub fn shown(&self) -> Vec<(Offsets<usize>, Severity, String)> {
        let shown = self.found.iter();
        shown
            .map(|(found, range)| (range.clone(), found.severity, found.message.clone()))
            .collect()
    }

    /// The lines under and through the text.
    pub fn decorations(&self, content: &str, look: &Look) -> Vec<TextDecoration> {
        let mut decorations = Vec::new();
        for (index, range) in &self.pieces {
            let color = look.color(match self.found[*index].0.severity {
                Severity::Error => ColorRole::Error,
                Severity::Warning => ColorRole::Warning,
                Severity::Information => ColorRole::Info,
                Severity::Hint => ColorRole::MutedForeground,
            });
            decorations.push(
                TextDecoration::underline(visible(content, range))
                    .style(DecorationStyle::Wavy)
                    .color(color),
            );
        }
        for (found, range) in &self.found {
            if found.tags.contains(&DiagnosticTag::Deprecated) && !range.is_empty() {
                decorations.push(TextDecoration::strikethrough(range.clone()).color(look.muted()));
            }
        }
        decorations
    }

    /// The places of the code that nothing uses.
    pub fn unused(&self) -> Vec<Offsets<usize>> {
        let unused = self.found.iter().filter(|(found, range)| {
            found.tags.contains(&DiagnosticTag::Unnecessary) && !range.is_empty()
        });
        unused.map(|(_, range)| range.clone()).collect()
    }

    /// The code that nothing uses, faded.
    pub fn spans(&self, look: &Look) -> Vec<Span> {
        let unused = self.unused().into_iter();
        unused
            .map(|range| Span::new(range.start, range.end).color(look.muted()))
            .collect()
    }
}

/// A problem between two characters has the one after it underlined, or the one before the end of the line.
fn visible(content: &str, range: &Offsets<usize>) -> Offsets<usize> {
    if !range.is_empty() {
        return range.clone();
    }
    let at = content.floor_char_boundary(range.start);
    match content[at..].chars().next().filter(|next| *next != '\n') {
        Some(next) => at..at + next.len_utf8(),
        None => {
            let before = content[..at].chars().next_back();
            at - before
                .filter(|before| *before != '\n')
                .map_or(0, char::len_utf8)..at
        }
    }
}

/// What the person reads of a problem: its message, and the places it names.
pub fn message_of(found: &Diagnostic) -> String {
    let mut message = found.message.clone();
    for related in &found.related {
        let line = related.location.range.start.line + 1;
        let (path, said) = (&related.location.path, &related.message);
        message.push_str(&format!("\n{path}:{line}: {said}"));
    }
    message
}

/// The diagnostics of the store for the document in front, if they are about its text; of another version they wait for
/// the next publication. Whether the text shows others now.
pub(in crate::editor) fn mark(editor: &mut Editor) -> bool {
    let found = match editor.front() {
        Some(tab) => of(editor, tab),
        None => Some(Problems::default()),
    };
    let Some(problems) = found else {
        return false;
    };
    let changed = editor.language.problems.differ(&problems);
    editor.language.problems = problems;
    editor.language.marks += 1;
    changed
}

/// The problems of the text of a tab; `None` when the ones of the store are about another version of it.
pub(in crate::editor) fn of(editor: &Editor, tab: &Tab) -> Option<Problems> {
    let link = editor.link.as_ref();
    let Some(shared) = link.and_then(|link| link.windows.shared()) else {
        return Some(Problems::default());
    };
    let published = shared.diagnostics.of(&tab.name);
    let current: Vec<_> = published
        .iter()
        .filter(|published| published.version.is_none_or(|of| of == tab.version))
        .collect();
    if current.is_empty() && !published.is_empty() {
        return None; // for another text: the next one comes
    }
    // Nothing about no version is what a provider says when it takes back what it said (`diagnostics.wit`).
    let is_answer = current
        .iter()
        .any(|published| published.version.is_some() || !published.diagnostics.is_empty());
    let content = &*tab.snapshot;
    let found: Vec<(Diagnostic, Offsets<usize>)> = current
        .iter()
        .flat_map(|published| published.diagnostics.iter())
        .filter(|found| level::shows(editor, &tab.name, found.severity))
        .map(|found| {
            let start = text::offset(content, found.range.start);
            let end = text::offset(content, found.range.end).max(start);
            (found.clone(), start..end)
        })
        .collect();
    let ranges: Vec<_> = found.iter().map(|(_, range)| range.clone()).collect();
    let severities: Vec<_> = found.iter().map(|(found, _)| found.severity).collect();
    Some(Problems {
        version: tab.version,
        pieces: by_severity(&ranges, &severities),
        found,
        answered: is_answer.then(|| (tab.name.clone(), tab.version)),
    })
}

/// Next and Previous Highlighted Error: errors and warnings, around the end of the document; the message is shown there.
/// With the setting only the errors, while there are some.
pub(in crate::editor) fn next(editor: &mut Editor, forward: bool) {
    let Some(caret) = editor.front().map(|tab| tab.edit.focus) else {
        return;
    };
    let serious = editor
        .language
        .problems
        .found
        .iter()
        .filter(|(found, _)| matches!(found.severity, Severity::Error | Severity::Warning));
    let worst = serious.clone().map(|(found, _)| rank(found.severity)).min();
    let link = editor.link.as_ref();
    let only_worst = link.is_some_and(|link| choice(&link.settings, NEXT_PROBLEM) == BY_SEVERITY);
    let serious = serious.filter(|(found, _)| !only_worst || Some(rank(found.severity)) == worst);
    let mut found: Vec<(usize, String)> = serious
        .map(|(found, range)| (range.start, found.message.clone()))
        .collect();
    found.sort_by_key(|(offset, _)| *offset);
    found.dedup_by_key(|(offset, _)| *offset);
    let next = match forward {
        true => found
            .iter()
            .find(|(offset, _)| *offset > caret)
            .or(found.first()),
        false => found
            .iter()
            .rev()
            .find(|(offset, _)| *offset < caret)
            .or(found.last()),
    };
    let Some((offset, message)) = next.cloned() else {
        return tools::say(editor, t!("editor.tools.no_problems").into_owned());
    };
    super::put_caret(editor, offset);
    if let Some(id) = editor.front {
        sight::want(editor, id);
    }
    tools::say(editor, message);
}

/// Show Error Description: the problems at the caret.
pub(in crate::editor) fn describe(editor: &mut Editor) {
    let Some(caret) = editor.front().map(|tab| tab.edit.focus) else {
        return;
    };
    let here = editor.language.problems.at(caret);
    let said = match here.is_empty() {
        true => t!("editor.tools.no_problem_here").into_owned(),
        false => here.join("\n"),
    };
    tools::say(editor, said);
}

/// The more severe, the less.
fn rank(severity: Severity) -> usize {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Information => 2,
        Severity::Hint => 3,
    }
}

/// The parts of the ranges of diagnostics that the text underlines, in the order of the text: where they overlap, the
/// more severe one stays, so an error is not hidden under the hint of unreachable code (NAV-5). The less severe one is
/// cut around the more severe one. Each part is the index of its diagnostic and a range; an empty range stays as it is.
fn by_severity(ranges: &[Offsets<usize>], severities: &[Severity]) -> Vec<(usize, Offsets<usize>)> {
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by_key(|&index| rank(severities[index]));
    let mut taken: Vec<Offsets<usize>> = Vec::new();
    let mut pieces = Vec::new();
    for index in order {
        let range = ranges[index].clone();
        if range.is_empty() {
            pieces.push((index, range));
            continue;
        }
        let mut left = vec![range.clone()];
        for above in &taken {
            left = left
                .into_iter()
                .flat_map(|part| {
                    let before = part.start..above.start.min(part.end);
                    let after = above.end.max(part.start)..part.end;
                    [before, after]
                        .into_iter()
                        .filter(|piece| !piece.is_empty())
                })
                .collect();
        }
        pieces.extend(left.into_iter().map(|piece| (index, piece)));
        taken.push(range);
    }
    pieces.sort_by_key(|(index, range)| (range.start, range.end, *index));
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NAV-5: the hint of unreachable code covers a whole block; the error in it keeps its line, the hint has the rest.
    #[test]
    fn rs1_nav5_an_error_is_over_a_hint_that_covers_it() {
        let severities = [Severity::Hint, Severity::Error, Severity::Warning];
        let pieces = by_severity(&[0..20, 5..8, 7..12], &severities);
        assert_eq!(pieces, [(0, 0..5), (1, 5..8), (2, 8..12), (0, 12..20)]);
        let empty = by_severity(&[4..4, 0..9], &[Severity::Hint, Severity::Error]);
        assert_eq!(empty, [(1, 0..9), (0, 4..4)], "an empty one stays");
    }

    /// NAV-5: a problem without a width is seen on the character after it, at the end of a line on the one before.
    #[test]
    fn rs1_nav5_a_problem_without_a_width_is_seen() {
        let content = "дом\n\nx";
        assert_eq!(visible(content, &(0..0)), 0..2);
        assert_eq!(visible(content, &(6..6)), 4..6);
        assert_eq!(visible(content, &(7..7)), 7..7, "an empty line");
        assert_eq!(visible(content, &(9..9)), 8..9);
        assert_eq!(visible(content, &(0..4)), 0..4);
    }
}
