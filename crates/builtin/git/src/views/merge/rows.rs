//! The rows of a merge (G21, docs/decisions/0198): what stands beside what in the three columns. Pure: made of the chunks
//! and of what was decided about them.

use std::ops::Range;

use crate::merge::model::{Merge, Text};

/// A row. The lines are counted from zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A line that nobody changed: its place in each text, and its number in the result.
    Same {
        base: usize,
        yours: usize,
        theirs: usize,
        result: usize,
    },
    Of(Changed),
}

/// A row of a chunk; a column with fewer lines than the others has nothing there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    pub chunk: usize,
    pub is_first: bool,
    pub yours: Option<usize>,
    pub theirs: Option<usize>,
    /// Its place among the lines of the chunk in the result, and its number there.
    pub result: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    rows: Vec<Row>,
    /// The first row of each chunk.
    chunks: Vec<usize>,
}

impl Rows {
    pub fn new(merge: &Merge) -> Self {
        let mut made = Self::default();
        let (mut at, mut result) = ([0_usize; 3], 0);
        for (index, chunk) in merge.chunks().iter().enumerate() {
            made.same(&mut at, chunk.base.start, &mut result);
            made.chunks.push(made.rows.len());
            let count = Text::new(&merge.lines_of(index)).count();
            let line = |lines: &Range<usize>, row: usize| {
                Some(lines.start + row).filter(|line| lines.contains(line))
            };
            // A chunk with nothing on any side still has a row for its buttons.
            let height = chunk.yours.len().max(chunk.theirs.len()).max(count).max(1);
            made.rows.extend((0..height).map(|row| {
                Row::Of(Changed {
                    chunk: index,
                    is_first: row == 0,
                    yours: line(&chunk.yours, row),
                    theirs: line(&chunk.theirs, row),
                    result: (row < count).then_some((row, result + row)),
                })
            }));
            result += count;
            at = [chunk.base.end, chunk.yours.end, chunk.theirs.end];
        }
        made.same(&mut at, merge.base.count(), &mut result);
        made
    }

    /// The lines up to `end` of the base.
    fn same(&mut self, at: &mut [usize; 3], end: usize, result: &mut usize) {
        while at[0] < end {
            let [base, yours, theirs] = *at;
            self.rows.push(Row::Same {
                base,
                yours,
                theirs,
                result: *result,
            });
            *at = at.map(|line| line + 1);
            *result += 1;
        }
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn get(&self, row: usize) -> Option<Row> {
        self.rows.get(row).copied()
    }

    /// The first row of a chunk.
    pub fn of_chunk(&self, chunk: usize) -> Option<usize> {
        self.chunks.get(chunk).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::Side;

    /// A row in a few signs: `=0/0/0>0` a line that nobody changed, `~0 1/-/2>1` of a chunk.
    fn written(rows: &Rows) -> Vec<String> {
        let line = |line: Option<usize>| line.map_or("-".to_owned(), |line| line.to_string());
        let rows = (0..rows.count()).filter_map(|at| rows.get(at));
        let row = |row: Row| match row {
            Row::Same {
                base,
                yours,
                theirs,
                result,
            } => format!("={yours}/{base}/{theirs}>{result}"),
            Row::Of(of) => format!(
                "~{} {}/{}>{}",
                of.chunk,
                line(of.yours),
                line(of.theirs),
                line(of.result.map(|(_, number)| number))
            ),
        };
        rows.map(row).collect()
    }

    /// GT-151: the lines of the three columns are beside each other; the result of a chunk grows with what is taken, and the
    /// numbers after it with it.
    #[test]
    fn g21_gt151_the_rows_of_the_three_columns() {
        let mut merge = Merge::new("a\nb\nc\nd\n", "a\nB1\nB2\nc\nd\n", "a\nB3\nc\n");
        assert_eq!(
            written(&Rows::new(&merge)),
            ["=0/0/0>0", "~0 1/1>1", "~0 2/->-", "=3/2/2>2", "~1 4/->3"]
        );
        assert!(merge.take(0, Side::Yours) && merge.take(0, Side::Theirs));
        assert!(merge.take(1, Side::Theirs));
        let rows = Rows::new(&merge);
        assert_eq!(
            written(&rows),
            [
                "=0/0/0>0", "~0 1/1>1", "~0 2/->2", "~0 -/->3", "=3/2/2>4", "~1 4/->-"
            ]
        );
        assert_eq!((rows.of_chunk(0), rows.of_chunk(1)), (Some(1), Some(5)));
        assert_eq!(rows.of_chunk(2), None);
        assert_eq!(Rows::new(&Merge::new("", "", "")).count(), 0);
    }
}
