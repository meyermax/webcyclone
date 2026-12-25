//! The frames of a stack trace in the output (R19, RN-30, RN-125, docs/decisions/0202): the lines that name a file with a
//! line of it. Up and Down the Stack Trace go from one to the next, and a trace from the clipboard is made ready to be
//! shown in a tab of its own.

use std::sync::LazyLock;

use alacritty_terminal::{
    Term,
    event::EventListener,
    grid::{Dimensions, Scroll},
    index::{Line, Point, Side},
    selection::{Selection, SelectionType},
};
use regex::Regex;

use crate::{
    links::{self, Target},
    session::Logical,
};

/// How many lines are looked through for the next frame: a key does not wait longer for it.
const MOST: usize = 20_000;

/// Goes to the next frame above or below and selects its link, in sight: the line it is in and what it opens. It goes from
/// what is selected, else up from the end of the screen or down from its beginning.
pub(crate) fn go<T: EventListener>(term: &mut Term<T>, is_up: bool) -> Option<(Line, Target)> {
    let selected = term.selection.as_ref().and_then(|it| it.to_range(term));
    let (first, last) = in_sight(term);
    let mut at = match (selected, is_up) {
        (Some(range), true) => above(term, Logical::of(term, range.start.line))?,
        (Some(range), false) => below(term, Logical::of(term, range.end.line))?,
        (None, true) => Logical::of(term, last),
        (None, false) => Logical::of(term, first),
    };
    for _ in 0..MOST {
        if let Some((from, to, target)) = frame_in(&at) {
            let mut selection = Selection::new(SelectionType::Simple, from, Side::Left);
            selection.update(to, Side::Right);
            term.selection = Some(selection);
            show(term, from.line);
            return Some((from.line, target));
        }
        at = match is_up {
            true => above(term, at)?,
            false => below(term, at)?,
        };
    }
    None
}

fn above<T>(term: &Term<T>, line: Logical) -> Option<Logical> {
    let above = line.first - 1usize;
    (above >= term.topmost_line()).then(|| Logical::of(term, above))
}

fn below<T>(term: &Term<T>, line: Logical) -> Option<Logical> {
    let below = line.last() + 1usize;
    (below <= term.bottommost_line()).then(|| Logical::of(term, below))
}

/// The first and the last line of the grid that are on the screen.
fn in_sight<T>(term: &Term<T>) -> (Line, Line) {
    let offset = term.grid().display_offset() as i32;
    (Line(-offset), Line(term.screen_lines() as i32 - 1 - offset))
}

/// The first link of a line to a place in a file, with its first and its last cell. A file without a line is no frame: a
/// trace names its files with one.
fn frame_in(line: &Logical) -> Option<(Point, Point, Target)> {
    let found = links::find(&line.text).into_iter().find(|link| {
        let target = &link.target;
        matches!(target, Target::File { line: Some(_), .. })
    })?;
    let cells = line.map.get(found.start..found.end)?;
    let point = |&(line, column): &(Line, usize)| Point::new(line, column.into());
    Some((point(cells.first()?), point(cells.last()?), found.target))
}

/// Scrolls a line of the grid into sight when it is not: to the edge that is nearer.
fn show<T: EventListener>(term: &mut Term<T>, line: Line) {
    let (first, last) = in_sight(term);
    let lines = match line {
        line if line < first => (first - line.0).0,
        line if line > last => (last - line.0).0,
        _ => return,
    };
    term.scroll_display(Scroll::Delta(lines));
}

/// The breaks of a trace that a log wrote as `\n` in one line.
static WRITTEN_BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\\r)?\\n").expect("the pattern of a break"));

/// A text from the clipboard as the output of a program: a trace in one line of a log is unfolded, and what would tell the
/// terminal to do something is left out — a text that was copied is only shown.
pub fn from_a_text(text: &str) -> Vec<u8> {
    let is_folded = !text.trim().contains('\n') && WRITTEN_BREAK.is_match(text);
    let text = match is_folded {
        true => WRITTEN_BREAK.replace_all(text, "\n").replace("\\t", "\t"),
        false => text.to_owned(),
    };
    let mut output = String::with_capacity(text.len());
    for line in text.trim_end().lines() {
        let shown = line
            .chars()
            .filter(|sign| !sign.is_control() || *sign == '\t');
        output.extend(shown);
        output.push_str("\r\n");
    }
    output.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        String::from_utf8(from_a_text(text)).unwrap()
    }

    /// RN-125: a trace of one line of a log has its lines again; a text with lines is left as it is written.
    #[test]
    fn r19_a_trace_in_one_line_is_unfolded() {
        let log = r#"{"stack":"Error: x\n    at run (a.ts:1:2)\r\n\tat main (b.ts:3:4)"}"#;
        assert_eq!(
            shown(log),
            "{\"stack\":\"Error: x\r\n    at run (a.ts:1:2)\r\n\tat main (b.ts:3:4)\"}\r\n"
        );
        assert_eq!(shown("a\\nb\nc\n\n"), "a\\nb\r\nc\r\n");
        assert_eq!(shown(""), "");
    }

    /// RN-125, SEC-5: a copied text tells the terminal nothing: no colors, no title, no clipboard.
    #[test]
    fn r19_a_copied_text_is_only_shown() {
        assert_eq!(shown("\x1b[31mred\x07\u{9b}x"), "[31mredx\r\n");
        assert_eq!(shown("\x1b]52;c;YQ==\x07"), "]52;c;YQ==\r\n");
    }
}
