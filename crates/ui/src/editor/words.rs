//! The words of the code in sight that `main` colors otherwise than Rune (RS-12, UI-12, docs/decisions/0173): the types
//! of the language, the literals, the constants, the colon. Rune's own colors go over a text of any length step by step
//! and follow each key (RS-11), so they stay, and these words are painted over them: a [`TextHighlight`] changes a color
//! without a new layout of the text.
//!
//! Rune looks through all of them for each letter it paints, so only the lines in sight and a few around them have them.
//! What a line begins in — a comment, a template — is read from the last line before that begins a declaration at the
//! left edge, so a key costs the same in a text of any length.

use std::ops::Range;

use rune::{Color, TextHighlight};
use webcyclone_view_api::Look;

use super::{Tab, code, code_view::rows::Rows, view::PAD_Y};

/// The words are found anew when the first line in sight is another multiple of this.
pub(super) const STEP: usize = 32;
/// The lines before and after the ones in sight that have their words too: a scroll shows them before the next build.
const AROUND: usize = 32;
/// The lines in sight before the height of the viewport is known.
const AT_FIRST: usize = 64;
/// How far back a line at the left edge that begins a declaration is looked for.
const BACK: usize = 512;
/// What such a line begins with.
const DECLARATIONS: [&str; 13] = [
    "abstract ",
    "async ",
    "class ",
    "const ",
    "declare ",
    "enum ",
    "export ",
    "function ",
    "import ",
    "interface ",
    "let ",
    "type ",
    "var ",
];

/// The step a scroll is at, by the height of a line: the words are of another place when it changes.
pub(super) fn step(scroll: f32, line: f32) -> usize {
    ((scroll - PAD_Y).max(0.) / line) as usize / STEP
}

/// The rows in sight of a viewport `height` high, and the ones around them that a scroll shows before the next build.
pub(super) fn rows_in_sight(tab: &Tab, rows: &Rows, line: f32, height: f32) -> Range<usize> {
    let first = (step(tab.scroll.get()[1], line) * STEP).saturating_sub(AROUND);
    let in_sight = match height > 0. {
        true => (height / line).ceil() as usize,
        false => AT_FIRST,
    };
    let last = first + AROUND + STEP + in_sight + AROUND;
    let count = rows.count();
    first.min(count)..last.min(count)
}

/// The parts of the text in the rows in sight: between two of them is what a fold hides.
pub(super) fn in_sight(tab: &Tab, rows: &Rows, line: f32, height: f32) -> Vec<Range<usize>> {
    let shown = rows_in_sight(tab, rows, line, height);
    let start = tab.start_of(rows.line_at(shown.start).0);
    let end = match shown.end < rows.count() {
        true => tab.start_of(rows.line_at(shown.end).0),
        false => tab.snapshot.len(),
    };
    let folds = tab.parts.code_view.folding.folds().seen();
    let after = folds.partition_point(|fold| fold.region.hidden.end <= start);
    let mut parts = Vec::new();
    let mut at = start;
    for fold in &folds[after..] {
        let hidden = &fold.region.hidden;
        if hidden.start >= end {
            break;
        }
        parts.push(at..hidden.start.max(at));
        at = hidden.end;
    }
    parts.push(at..end.max(at));
    parts
}

/// The words of the lines in sight of a viewport `height` high, in their colors, but the ones that `faded` has.
pub(super) fn painted(
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    line: f32,
    height: f32,
    faded: &[Range<usize>],
) -> Vec<TextHighlight> {
    let text = &*tab.snapshot;
    // Between a key and the next frame the text is newer than its snapshot.
    if tab.edit.text.len() != text.len() {
        return Vec::new();
    }
    of_parts(
        text,
        &tab.language,
        in_sight(tab, rows, line, height),
        look,
        |at| {
            let is_in = |range: &Range<usize>| range.start < at.end && at.start < range.end;
            faded.iter().any(is_in)
        },
    )
}

/// The words of `parts` of a text in `language`, in their colors, but the ones to `skip`: also for a text that is no tab
/// (`crate::code_preview`).
pub(crate) fn of_parts(
    text: &str,
    language: &str,
    parts: Vec<Range<usize>>,
    look: &Look,
    skip: impl Fn(&Range<usize>) -> bool,
) -> Vec<TextHighlight> {
    let Some(lexer) = code::lexer_of(language) else {
        return Vec::new();
    };
    let theme = code::syntax_theme(look, language);
    let parts = parts.into_iter().enumerate();
    parts
        .flat_map(|(at, part)| {
            // What a fold hides ends with its bracket or its comment, so the code after it begins anew.
            let begin = match at {
                0 => declaration_before(text, part.start),
                _ => part.start,
            };
            let read = text.get(begin..part.end).unwrap_or_default();
            let words = code::other_kinds(lexer, read).into_iter();
            let words = words.map(move |word| (begin + word.at.start..begin + word.at.end, word));
            words.filter(move |(at, _)| at.end > part.start)
        })
        .filter(|(_, word)| theme.color(word.kind) != theme.color(word.of_rune))
        .filter(|(at, _)| !skip(at))
        .map(|(at, word)| {
            TextHighlight::new(at, Color::TRANSPARENT)
                .color(theme.color(word.kind))
                .pad(0.)
                .vpad(0.)
        })
        .collect()
}

/// The start of the last line at or before `start` that begins a declaration at the left edge, [`BACK`] lines at most;
/// the last line looked at when there is none.
fn declaration_before(text: &str, start: usize) -> usize {
    let mut at = start;
    for _ in 0..BACK {
        let rest = &text[at..];
        if at == 0 || DECLARATIONS.iter().any(|begins| rest.starts_with(begins)) {
            break;
        }
        at = text[..at - 1].rfind('\n').map_or(0, |feed| feed + 1);
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RS-12: the words are read from the declaration the lines in sight belong to, or from the start of the text.
    #[test]
    fn rs12_ui12_the_words_are_read_from_a_declaration() {
        let text = "let a;\n/*\nfunction b() {\n  c;\n  d;\n}\n";
        let of = |line: &str| declaration_before(text, text.find(line).unwrap());
        assert_eq!(of("  d;"), text.find("function").unwrap());
        assert_eq!(of("function"), text.find("function").unwrap());
        assert_eq!(of("/*"), 0);
        let long = " a;\n".repeat(BACK * 2);
        assert_eq!(declaration_before(&long, long.len()), long.len() - BACK * 4);
        assert_eq!(declaration_before(&long, 8), 0);
    }
}
