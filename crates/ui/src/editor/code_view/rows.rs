//! Where the lines of a text are on the screen (E35, E40, docs/decisions/0180). Without folds and wraps a line has a row of
//! its own and the row has the number of the line; a folded region takes the rows of its lines but the first, a long line
//! that wraps takes more rows than one. Everything beside the text — the numbers, the marks of the changes, the line of
//! the caret, the guides, the marks at the right edge — asks here, so that it stands beside its line.
//!
//! What is kept is the lines that differ only, so a question costs a search among them and a text of any length without
//! folds costs nothing.

use std::ops::Range;

/// Lines that have no row of their own: they are in the row of the line before the first of them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Hidden {
    lines: Range<usize>,
    /// How many lines are hidden before these.
    before: usize,
}

/// A line that takes more rows than one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wrapped {
    line: usize,
    /// How many rows it takes besides the first.
    more: usize,
    /// How many such rows the lines before it take.
    before: usize,
}

/// The rows of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    lines: usize,
    hidden: Vec<Hidden>,
    wrapped: Vec<Wrapped>,
}

impl Default for Rows {
    fn default() -> Self {
        Self::new(1, [], [])
    }
}

impl Rows {
    /// The rows of a text of `lines` lines. `folded`: the first and the last line of each folded region, in the order of
    /// the text; one that begins where the one before it ends is in the same row. `wrapped`: how many rows a line takes
    /// that has a row, in the order of the lines.
    pub fn new(
        lines: usize,
        folded: impl IntoIterator<Item = (usize, usize)>,
        wrapped: impl IntoIterator<Item = (usize, usize)>,
    ) -> Self {
        let lines = lines.max(1);
        let mut hidden: Vec<Hidden> = Vec::new();
        for (first, last) in folded {
            let of = first + 1..(last + 1).min(lines);
            match hidden.last_mut() {
                _ if of.is_empty() => {}
                Some(before) if of.start <= before.lines.end => {
                    before.lines.end = before.lines.end.max(of.end);
                }
                before => {
                    let before = before.map_or(0, |last| last.before + last.lines.len());
                    hidden.push(Hidden { lines: of, before });
                }
            }
        }
        let mut before = 0;
        let wrapped = wrapped
            .into_iter()
            .filter(|(line, rows)| *line < lines && *rows > 1);
        let wrapped = wrapped.map(|(line, rows)| {
            let more = rows - 1;
            before += more;
            Wrapped {
                line,
                more,
                before: before - more,
            }
        });
        Self {
            lines,
            wrapped: wrapped.collect(),
            hidden,
        }
    }

    /// Whether every line has one row.
    pub fn are_the_lines(&self) -> bool {
        self.hidden.is_empty() && self.wrapped.is_empty()
    }

    /// How many rows there are, one at least.
    pub fn count(&self) -> usize {
        let hidden = self
            .hidden
            .last()
            .map_or(0, |last| last.before + last.lines.len());
        let more = self
            .wrapped
            .last()
            .map_or(0, |last| last.before + last.more);
        self.lines - hidden + more
    }

    /// The hidden lines at or before a line, the last of them.
    fn hidden_before(&self, line: usize) -> Option<&Hidden> {
        let after = self
            .hidden
            .partition_point(|hidden| hidden.lines.start <= line);
        self.hidden[..after].last()
    }

    /// Whether a folded region hides the line.
    pub fn is_hidden(&self, line: usize) -> bool {
        self.hidden_before(line)
            .is_some_and(|hidden| hidden.lines.contains(&line))
    }

    /// The line whose row shows a line: itself, or the first one of the folded region that hides it.
    pub fn shown(&self, line: usize) -> usize {
        match self.hidden_before(line) {
            Some(hidden) if hidden.lines.contains(&line) => hidden.lines.start - 1,
            _ => line,
        }
    }

    /// The first row of a line; of the last line for one past the end.
    pub fn of(&self, line: usize) -> usize {
        let line = self.shown(line.min(self.lines - 1));
        let hidden = self.hidden_before(line);
        let hidden = hidden.map_or(0, |hidden| hidden.before + hidden.lines.len());
        let after = self.wrapped.partition_point(|wrapped| wrapped.line < line);
        let more = self.wrapped[..after].last();
        line - hidden + more.map_or(0, |wrapped| wrapped.before + wrapped.more)
    }

    /// How many rows the line that shows a line takes.
    pub fn height_of(&self, line: usize) -> usize {
        let line = self.shown(line);
        let found = self
            .wrapped
            .binary_search_by_key(&line, |wrapped| wrapped.line);
        found.map_or(1, |at| self.wrapped[at].more + 1)
    }

    /// The line a row shows, and which row of that line it is, from zero.
    pub fn line_at(&self, row: usize) -> (usize, usize) {
        let row = row.min(self.count() - 1);
        // The rows without the ones that long lines take besides their first.
        let first_of = |wrapped: &Wrapped| self.among_the_shown(wrapped.line) + wrapped.before;
        let after = self
            .wrapped
            .partition_point(|wrapped| first_of(wrapped) <= row);
        let (shown, part) = match self.wrapped[..after].last() {
            None => (row, 0),
            Some(wrapped) => {
                let first = first_of(wrapped);
                match row <= first + wrapped.more {
                    true => (first - wrapped.before, row - first),
                    false => (row - wrapped.before - wrapped.more, 0),
                }
            }
        };
        let after = self
            .hidden
            .partition_point(|hidden| hidden.lines.start - hidden.before <= shown);
        let hidden = self.hidden[..after].last();
        let line = shown + hidden.map_or(0, |hidden| hidden.before + hidden.lines.len());
        (line, part)
    }

    /// The number of a line that has a row among the ones that have.
    fn among_the_shown(&self, line: usize) -> usize {
        let hidden = self.hidden_before(line);
        line - hidden.map_or(0, |hidden| hidden.before + hidden.lines.len())
    }

    /// The rows of the lines `lines`: none for no lines, where they would be.
    pub fn of_lines(&self, lines: &Range<usize>) -> Range<usize> {
        let place = |line: usize| match line >= self.lines {
            true => self.count(),
            false => self.of(line),
        };
        if lines.is_empty() {
            let at = place(lines.start);
            return at..at;
        }
        let last = lines.end - 1;
        place(lines.start)..place(last) + usize::from(last < self.lines) * self.height_of(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows found by going over every line: the line of each row and its part.
    fn slowly(
        lines: usize,
        folded: &[(usize, usize)],
        wrapped: &[(usize, usize)],
    ) -> Vec<(usize, usize)> {
        let is_hidden = |line: usize| {
            folded
                .iter()
                .any(|(first, last)| *first < line && line <= *last)
        };
        let rows_of = |line: usize| {
            let found = wrapped.iter().find(|(of, _)| *of == line);
            found.map_or(1, |(_, rows)| *rows)
        };
        let shown = (0..lines).filter(|line| !is_hidden(*line));
        shown
            .flat_map(|line| (0..rows_of(line)).map(move |part| (line, part)))
            .collect()
    }

    /// E35, E40: the rows of a text with folds and wraps are the ones that going over every line finds, both ways.
    #[test]
    fn e35_e40_the_rows_are_found_without_going_over_the_lines() {
        type Pairs = &'static [(usize, usize)];
        let cases: [(usize, Pairs, Pairs); 8] = [
            (1, &[], &[]),
            (5, &[], &[]),
            (10, &[(2, 4)], &[]),
            // `if (a) {...} else {...}`: the second begins where the first ends.
            (12, &[(0, 3), (3, 6), (8, 9)], &[]),
            (12, &[(0, 11)], &[(0, 3)]),
            (9, &[], &[(0, 2), (4, 3), (8, 2)]),
            (
                20,
                &[(1, 3), (5, 6), (10, 15)],
                &[(0, 2), (1, 2), (4, 4), (5, 2), (16, 3), (19, 2)],
            ),
            // A region past the end of the text, as one after an edit that is not known yet.
            (4, &[(2, 9), (7, 8)], &[(6, 2)]),
        ];
        for (lines, folded, wrapped) in cases {
            let rows = Rows::new(lines, folded.iter().copied(), wrapped.iter().copied());
            let expected = slowly(lines, folded, wrapped);
            let context = format!("{lines} {folded:?} {wrapped:?}");
            assert_eq!(rows.count(), expected.len(), "{context}");
            for (row, of) in expected.iter().enumerate() {
                assert_eq!(rows.line_at(row), *of, "{context}: the row {row}");
            }
            assert_eq!(Some(&rows.line_at(1000)), expected.last(), "{context}");
            for line in 0..lines {
                let shown = expected
                    .iter()
                    .rposition(|(of, part)| *of <= line && *part == 0);
                assert_eq!(Some(rows.of(line)), shown, "{context}: the line {line}");
                let is_shown = expected.iter().any(|(of, _)| *of == line);
                assert_eq!(
                    rows.is_hidden(line),
                    !is_shown,
                    "{context}: the line {line}"
                );
                let height = expected
                    .iter()
                    .filter(|(of, _)| *of == rows.shown(line))
                    .count();
                assert_eq!(rows.height_of(line), height, "{context}: the line {line}");
            }
            assert_eq!(
                rows.are_the_lines(),
                folded.is_empty() && wrapped.is_empty()
            );
        }
    }

    /// E35: the mark of changed lines has the rows of the ones that are seen, one that folds hide is the row of the fold.
    #[test]
    fn e35_the_rows_of_some_lines() {
        let rows = Rows::new(10, [(2, 5)], [(7, 3)]);
        assert_eq!(rows.of_lines(&(0..2)), 0..2);
        assert_eq!(rows.of_lines(&(3..5)), 2..3, "inside of the fold");
        assert_eq!(rows.of_lines(&(1..8)), 1..7);
        assert_eq!(rows.of_lines(&(6..6)), 3..3, "nothing, before the line");
        assert_eq!(rows.of_lines(&(10..10)), 9..9, "nothing, at the end");
        assert_eq!(rows.of_lines(&(9..10)), 8..9);
    }
}
