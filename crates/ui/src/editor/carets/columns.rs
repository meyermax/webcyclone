//! Column selection (ED-2, E33): a rectangle of the text as one selection for each of its lines. A column is a grapheme
//! cluster — a letter with combining marks, a flag, a family of emoji — and a tab goes to the next stop, as the lines
//! stand one under another.
//!
//! The field of Rune has no caret past the end of a line, where the reference has one: a line that is too short has its
//! caret at its end.

use rune::{Caret, text::segmenter};

use super::occurrences::Carets;

/// A corner of the rectangle: the byte its line starts at, and a column of it, which may be past its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: usize,
    pub column: usize,
}

/// Where a corner goes with an arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

/// The line that starts at `start`, without its break.
fn line_at(text: &str, start: usize) -> &str {
    let rest = &text[start..];
    let end = rest.find('\n').unwrap_or(rest.len());
    rest[..end].strip_suffix('\r').unwrap_or(&rest[..end])
}

fn start_of_line(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |feed| feed + 1)
}

/// The start of the line after the one that starts at `line`.
fn next_line(text: &str, line: usize) -> Option<usize> {
    text[line..].find('\n').map(|feed| line + feed + 1)
}

/// The column after a cluster that stands at `column`.
fn after(cluster: &str, column: usize, tab_size: usize) -> usize {
    match cluster {
        "\t" => column + tab_size - column % tab_size,
        _ => column + 1,
    }
}

impl Place {
    /// The column of an offset of the text.
    pub fn of(text: &str, offset: usize, tab_size: usize) -> Self {
        let line = start_of_line(text, offset);
        let before = segmenter::graphemes(&text[line..offset]);
        Self {
            line,
            column: before.fold(0, |column, cluster| after(cluster, column, tab_size)),
        }
    }

    /// The offset of the column in its line, or the end of a line that is shorter. A column inside a tab is the edge of the
    /// tab that is nearer.
    pub fn offset(self, text: &str, tab_size: usize) -> usize {
        let line = line_at(text, self.line);
        let mut column = 0;
        for (at, cluster) in segmenter::grapheme_indices(line) {
            let next = after(cluster, column, tab_size);
            if self.column < next {
                let is_nearer_to_the_end = self.column - column > next - self.column;
                let inside = if is_nearer_to_the_end {
                    cluster.len()
                } else {
                    0
                };
                return self.line + at + inside;
            }
            column = next;
        }
        self.line + line.len()
    }

    /// The corner after an arrow; one at the edge of the text stays.
    pub fn moved(self, text: &str, step: Step) -> Self {
        match step {
            Step::Left => Self {
                column: self.column.saturating_sub(1),
                ..self
            },
            Step::Right => Self {
                column: self.column + 1,
                ..self
            },
            Step::Up if self.line == 0 => self,
            Step::Up => Self {
                line: start_of_line(text, self.line - 1),
                ..self
            },
            Step::Down => Self {
                line: next_line(text, self.line).unwrap_or(self.line),
                ..self
            },
        }
    }
}

/// The selections of the rectangle between two corners, the one on the line of `head` first: it is the primary caret, and
/// every caret is on the side of `head`. Without the `mode`, lines that nothing is selected on have no caret when another
/// line has a selection, as in the reference.
pub fn block(text: &str, anchor: Place, head: Place, tab_size: usize, mode: bool) -> Carets {
    let (first, last) = (anchor.line.min(head.line), anchor.line.max(head.line));
    let mut carets = Vec::new();
    let mut line = Some(first);
    while let Some(at) = line.filter(|line| *line <= last) {
        let offset = |place: Place| Place { line: at, ..place }.offset(text, tab_size);
        carets.push(Caret::selection(offset(anchor), offset(head)));
        line = next_line(text, at);
    }
    if head.line > anchor.line {
        carets.rotate_right(1);
    }
    if !mode && carets.iter().any(|caret| !caret.is_empty()) {
        carets.retain(|caret| !caret.is_empty());
    }
    carets
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "abcdef\ne\u{301}👩‍👩‍👧xyz\nab\n🇺🇦🇺🇦🇺🇦🇺🇦\n";

    /// The place of a column of the line number `line`.
    fn at(text: &str, line: usize, column: usize) -> Place {
        let mut start = 0;
        for _ in 0..line {
            start = next_line(text, start).unwrap();
        }
        Place {
            line: start,
            column,
        }
    }

    fn selected<'t>(text: &'t str, carets: &[Caret]) -> Vec<&'t str> {
        let ranges = carets.iter().map(|caret| caret.range());
        ranges.map(|(start, end)| &text[start..end]).collect()
    }

    /// ED-2, ED-7, E33: a block is counted in grapheme clusters, a short line ends it; the line of the head is the primary
    /// one, and its side has the carets.
    #[test]
    fn e33_a_block_has_the_same_columns_on_every_line() {
        let down = block(TEXT, at(TEXT, 0, 1), at(TEXT, 3, 3), 4, false);
        assert_eq!(selected(TEXT, &down), ["🇺🇦🇺🇦", "bc", "👩‍👩‍👧x", "b"]);
        assert!(down.iter().all(|caret| caret.focus > caret.anchor));
        let up = block(TEXT, at(TEXT, 3, 3), at(TEXT, 0, 1), 4, false);
        assert_eq!(selected(TEXT, &up)[0], "bc");
        assert_eq!(up.len(), 4);
        assert!(up.iter().all(|caret| caret.focus < caret.anchor));
    }

    /// E33: a line without anything selected has a caret in the mode only, or when no line has a selection.
    #[test]
    fn e33_a_short_line_has_a_caret_in_the_mode_only() {
        let (from, to) = (at(TEXT, 0, 3), at(TEXT, 3, 4));
        let dragged = block(TEXT, from, to, 4, false);
        assert_eq!(selected(TEXT, &dragged), ["🇺🇦", "d", "y"]);
        let in_the_mode = block(TEXT, from, to, 4, true);
        assert_eq!(selected(TEXT, &in_the_mode), ["🇺🇦", "d", "y", ""]);
        let end = TEXT.find("ab\n").unwrap() + 2;
        assert_eq!(in_the_mode[3], Caret::caret(end), "at its end");
        let carets = block(TEXT, at(TEXT, 0, 1), at(TEXT, 2, 1), 4, false);
        assert_eq!(carets.len(), 3, "carets one under another");
    }

    /// E33: a tab goes to the next stop, a column inside it is the nearer edge; an offset is its column and back.
    #[test]
    fn e33_a_tab_is_as_wide_as_the_stop_it_goes_to() {
        let text = "\tab\n    ab\na\tb\n";
        let b = text.find('b').unwrap();
        assert_eq!(Place::of(text, b, 4), at(text, 0, 5));
        let block = block(text, at(text, 0, 4), at(text, 2, 5), 4, false);
        assert_eq!(selected(text, &block), ["b", "a", "a"]);
        let inside = |column| at(text, 2, column).offset(text, 4) - at(text, 2, 0).line;
        assert_eq!([inside(1), inside(2), inside(3), inside(4)], [1, 1, 2, 2]);
        assert_eq!(at(text, 0, 2).offset(text, 4), 0, "in the middle of a tab");
        let past_the_end = Place { line: 0, column: 9 };
        assert_eq!(past_the_end.offset("ab\r\nabcd", 4), 2, "before the break");
        for (offset, _) in segmenter::grapheme_indices(TEXT) {
            assert_eq!(Place::of(TEXT, offset, 4).offset(TEXT, 4), offset);
        }
        assert_eq!(Place::of(TEXT, 0, 4), Place { line: 0, column: 0 });
        let x = TEXT.find("xyz").unwrap();
        assert_eq!(Place::of(TEXT, x, 4), at(TEXT, 1, 2));
    }

    /// E33: a corner keeps its column over a short line, and stays at the edges of the text.
    #[test]
    fn e33_a_corner_moves_with_the_arrows() {
        let from = at(TEXT, 1, 4);
        let down = from.moved(TEXT, Step::Down);
        assert_eq!(down, at(TEXT, 2, 4));
        assert_eq!(down.moved(TEXT, Step::Up), from);
        assert_eq!(from.moved(TEXT, Step::Left), at(TEXT, 1, 3));
        assert_eq!(from.moved(TEXT, Step::Right), at(TEXT, 1, 5));
        let first = at(TEXT, 0, 0);
        assert_eq!(first.moved(TEXT, Step::Up), first);
        assert_eq!(first.moved(TEXT, Step::Left), first);
        let last = at(TEXT, 4, 0);
        assert_eq!(last.moved(TEXT, Step::Down), last);
    }
}
