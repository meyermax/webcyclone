//! The tables of a Markdown text (L27, LG-079, ED-146): the columns stand under each other, Tab goes from cell to cell,
//! rows and columns come, go and change places.
//!
//! A table is read into its cells ([`Grid`]), changed there and written anew, so that whatever is done to it leaves it
//! even.

use std::ops::Range;

use rune::Caret;

use super::fences::Fences;
use crate::editor::typing::change::{Change, Edit, indentation, line_end, line_start};

/// Where the words of a column stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// What is done to a table at the cell of the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    RowAbove,
    RowBelow,
    RowUp,
    RowDown,
    RowGoes,
    ColumnBefore,
    ColumnAfter,
    ColumnLeft,
    ColumnRight,
    ColumnGoes,
    Align(Side),
}

/// A cell in the text: all that is between its bars, and the words of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub whole: Range<usize>,
    pub words: Range<usize>,
}

/// A table in the text: its lines, and the cells of each.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Whole lines, without the last line break.
    pub range: Range<usize>,
    /// The line under the head is not among the rows.
    pub rows: Vec<Vec<Cell>>,
    sides: Vec<Side>,
}

/// The cells of a table, as many in each row.
#[derive(Clone, Debug, PartialEq)]
struct Grid {
    before: String,
    sides: Vec<Side>,
    /// The head is the first one.
    rows: Vec<Vec<String>>,
}

/// The cells of a line: what is between the bars, a bar after `\` is a word.
fn cells_of(text: &str, line: &Range<usize>) -> Vec<Cell> {
    let words = &text[line.clone()];
    let start = words.len() - words.trim_start().len();
    let end = words.trim_end().len();
    let mut bars = Vec::new();
    let mut is_escaped = false;
    for (at, sign) in words.bytes().enumerate() {
        if sign == b'|' && !is_escaped {
            bars.push(at);
        }
        is_escaped = sign == b'\\' && !is_escaped;
    }
    let mut from = start;
    if bars.first() == Some(&start) {
        bars.remove(0);
        from += 1;
    }
    let has_an_end = bars.last().is_some_and(|at| at + 1 == end);
    let mut cells = Vec::with_capacity(bars.len() + 1);
    for bar in bars.iter().copied() {
        cells.push(from..bar);
        from = bar + 1;
    }
    if !has_an_end {
        cells.push(from..end.max(from));
    }
    let trimmed = cells.into_iter().map(|cell| {
        let inside = &words[cell.clone()];
        let left = inside.len() - inside.trim_start().len();
        let first = line.start + cell.start + left;
        Cell {
            whole: line.start + cell.start..line.start + cell.end,
            words: first..first + inside.trim().len(),
        }
    });
    trimmed.collect()
}

fn has_a_bar(line: &str) -> bool {
    line.contains('|')
}

/// The sides of the columns when a line is the one under the head.
fn sides_of(text: &str, line: &Range<usize>) -> Option<Vec<Side>> {
    if !has_a_bar(&text[line.clone()]) {
        return None;
    }
    let cells = cells_of(text, line).into_iter();
    let sides = cells.map(|cell| {
        let cell = &text[cell.words];
        let dashes = cell.trim_matches(':');
        let is_one = !dashes.is_empty() && dashes.bytes().all(|sign| sign == b'-');
        let sides = (cell.starts_with(':'), cell.ends_with(':'));
        is_one.then_some(match sides {
            (true, true) => Side::Center,
            (true, false) => Side::Left,
            (false, true) => Side::Right,
            (false, false) => Side::None,
        })
    });
    sides.collect()
}

/// The table whose head is a line, if the line under it says so.
fn table_at(text: &str, head: Range<usize>) -> Option<Table> {
    if !has_a_bar(&text[head.clone()]) || head.end >= text.len() {
        return None;
    }
    let under = head.end + 1..line_end(text, head.end + 1);
    let sides = sides_of(text, &under)?;
    let first = cells_of(text, &head);
    if first.len() != sides.len() {
        return None;
    }
    let mut table = Table {
        range: head.start..under.end,
        rows: vec![first],
        sides,
    };
    while table.range.end < text.len() {
        let next = table.range.end + 1;
        let line = next..line_end(text, next);
        if !has_a_bar(&text[line.clone()]) {
            break;
        }
        table.rows.push(cells_of(text, &line));
        table.range.end = line.end;
    }
    Some(table)
}

/// The tables of a text, from its top.
pub fn all(text: &str) -> Vec<Table> {
    let mut tables: Vec<Table> = Vec::new();
    let mut fences = Fences::default();
    let mut start = 0;
    while start < text.len() {
        let line = start..line_end(text, start);
        start = line.end + 1;
        if fences.has(&text[line.clone()]) {
            continue;
        }
        if let Some(table) = table_at(text, line) {
            start = table.range.end + 1;
            tables.push(table);
        }
    }
    tables
}

/// The table a place is in.
pub fn at(text: &str, at: usize) -> Option<Table> {
    let line = line_start(text, at)..line_end(text, at);
    if !has_a_bar(&text[line]) {
        return None;
    }
    let mut tables = all(text).into_iter();
    tables.find(|table| table.range.start <= at && at <= table.range.end)
}

/// How wide words are in letters: the ones of East Asia and the pictures are two, a sign over a letter is none.
fn width(words: &str) -> usize {
    let of = |sign: char| match u32::from(sign) {
        0x300..=0x36F | 0x200B..=0x200D | 0xFE00..=0xFE0F => 0,
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1FAFF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    };
    words.chars().map(of).sum()
}

impl Table {
    /// The row and the column of a place; the line under the head is the head.
    pub fn cell(&self, text: &str, at: usize) -> (usize, usize) {
        let line = text[self.range.start..at].matches('\n').count();
        let row = line.saturating_sub(1).min(self.rows.len() - 1);
        let cells = &self.rows[row];
        let column = match line == 1 {
            true => 0,
            false => cells
                .iter()
                .rposition(|cell| cell.whole.start <= at)
                .unwrap_or(0),
        };
        (row, column)
    }

    fn grid(&self, text: &str) -> Grid {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(1);
        let row = |cells: &Vec<Cell>| {
            let words = cells.iter().map(|cell| text[cell.words.clone()].to_owned());
            let empty = std::iter::repeat_n(String::new(), columns - cells.len());
            words.chain(empty).collect()
        };
        let mut sides = self.sides.clone();
        sides.resize(columns, Side::None);
        Grid {
            before: indentation(&text[self.range.clone()]).to_owned(),
            sides,
            rows: self.rows.iter().map(row).collect(),
        }
    }
}

impl Grid {
    /// A new table of empty cells.
    fn new(before: &str, columns: usize, rows: usize) -> Self {
        Self {
            before: before.to_owned(),
            sides: vec![Side::None; columns],
            rows: vec![vec![String::new(); columns]; rows + 1],
        }
    }

    fn widths(&self) -> Vec<usize> {
        let columns = 0..self.sides.len();
        // The line under the head has three dashes, with the blanks around the words.
        let of = |column: usize| self.rows.iter().map(|row| width(&row[column])).max();
        columns.map(|at| of(at).unwrap_or(0).max(1)).collect()
    }

    /// The lines of the table, and where the words of a cell are in them.
    fn written(&self, cell: (usize, usize)) -> (String, Range<usize>) {
        let widths = self.widths();
        let mut lines = String::new();
        let mut place = 0..0;
        for (at, row) in self.rows.iter().enumerate() {
            if at > 0 {
                lines.push('\n');
            }
            lines.push_str(&self.before);
            lines.push('|');
            for (column, words) in row.iter().enumerate() {
                let room = widths[column] - width(words);
                let left = match self.sides[column] {
                    Side::Right => room,
                    Side::Center => room / 2,
                    Side::None | Side::Left => 0,
                };
                lines.push_str(&" ".repeat(left + 1));
                if (at, column) == cell {
                    place = lines.len()..lines.len() + words.len();
                }
                lines.push_str(words);
                lines.push_str(&" ".repeat(room - left + 1));
                lines.push('|');
            }
            if at == 0 {
                lines.push('\n');
                lines.push_str(&self.before);
                lines.push('|');
                for (side, width) in self.sides.iter().zip(&widths) {
                    let (left, right) = match side {
                        Side::None => ('-', '-'),
                        Side::Left => (':', '-'),
                        Side::Center => (':', ':'),
                        Side::Right => ('-', ':'),
                    };
                    lines.push(left);
                    lines.push_str(&"-".repeat(*width));
                    lines.push(right);
                    lines.push('|');
                }
            }
        }
        (lines, place)
    }

    /// Two columns change places.
    fn swap(&mut self, one: usize, other: usize) {
        self.sides.swap(one, other);
        self.rows.iter_mut().for_each(|row| row.swap(one, other));
    }

    /// The cell to stand in after an act at a cell; `None`: it cannot be done there.
    fn act(&mut self, act: Act, (row, column): (usize, usize)) -> Option<(usize, usize)> {
        let columns = self.sides.len();
        let empty = vec![String::new(); columns];
        Some(match act {
            // Nothing is above the head.
            Act::RowAbove | Act::RowBelow => {
                let at = if act == Act::RowAbove {
                    row.max(1)
                } else {
                    row + 1
                };
                self.rows.insert(at, empty);
                (at, column)
            }
            Act::RowUp if row > 1 => {
                self.rows.swap(row, row - 1);
                (row - 1, column)
            }
            Act::RowDown if row > 0 && row + 1 < self.rows.len() => {
                self.rows.swap(row, row + 1);
                (row + 1, column)
            }
            Act::RowGoes if row > 0 => {
                self.rows.remove(row);
                (row.min(self.rows.len() - 1), column)
            }
            Act::ColumnBefore | Act::ColumnAfter => {
                let at = column + usize::from(act == Act::ColumnAfter);
                self.sides.insert(at, Side::None);
                let rows = self.rows.iter_mut();
                rows.for_each(|row| row.insert(at, String::new()));
                (row, at)
            }
            Act::ColumnLeft if column > 0 => {
                self.swap(column, column - 1);
                (row, column - 1)
            }
            Act::ColumnRight if column + 1 < columns => {
                self.swap(column, column + 1);
                (row, column + 1)
            }
            Act::ColumnGoes if columns > 1 => {
                self.sides.remove(column);
                self.rows
                    .iter_mut()
                    .for_each(|row| drop(row.remove(column)));
                (row, column.min(columns - 2))
            }
            Act::Align(side) => {
                self.sides[column] = side;
                (row, column)
            }
            _ => return None,
        })
    }
}

/// Writes a table anew with the caret after the words of a cell.
fn put(text: &str, table: &Table, grid: &Grid, cell: (usize, usize)) -> Change {
    let (lines, place) = grid.written(cell);
    let start = table.range.start;
    let edits = match text[table.range.clone()] == *lines {
        true => Vec::new(),
        false => vec![(table.range.clone(), lines)],
    };
    Change::new(edits, Some(vec![Caret::caret(start + place.end)]))
}

/// Does an act to the table the caret is in; `None`: it is in none, or the act means nothing there.
pub fn act(text: &str, caret: &Caret, act: Act) -> Option<Change> {
    let table = at(text, caret.focus)?;
    let mut grid = table.grid(text);
    let cell = grid.act(act, table.cell(text, caret.focus))?;
    Some(put(text, &table, &grid, cell))
}

/// Carries the row or the column of the caret to another place; the head stays the first row.
pub fn carry(text: &str, caret: &Caret, is_a_row: bool, to: usize) -> Option<Change> {
    let table = at(text, caret.focus)?;
    let (row, column) = table.cell(text, caret.focus);
    let mut grid = table.grid(text);
    let cell = match is_a_row {
        true if row > 0 && (1..grid.rows.len()).contains(&to) => {
            let carried = grid.rows.remove(row);
            grid.rows.insert(to, carried);
            (to, column)
        }
        false if to < grid.sides.len() => {
            let side = grid.sides.remove(column);
            grid.sides.insert(to, side);
            for row in &mut grid.rows {
                let carried = row.remove(column);
                row.insert(to, carried);
            }
            (row, to)
        }
        _ => return None,
    };
    Some(put(text, &table, &grid, cell))
}

/// The row and the column of the caret, and how many of both the table has.
pub fn place(text: &str, caret: &Caret) -> Option<[(usize, usize); 2]> {
    let table = at(text, caret.focus)?;
    let (row, column) = table.cell(text, caret.focus);
    Some([(row, table.rows.len()), (column, table.sides.len())])
}

/// The side of the column of the caret.
pub fn side(text: &str, caret: &Caret) -> Option<Side> {
    let table = at(text, caret.focus)?;
    let (_, column) = table.cell(text, caret.focus);
    table.sides.get(column).copied()
}

/// Tab in a table: the next cell, after the last one a new row; Shift+Tab: the one before.
pub fn step(text: &str, caret: &Caret, is_back: bool) -> Option<Change> {
    let table = at(text, caret.focus)?;
    let mut grid = table.grid(text);
    let columns = grid.sides.len();
    let (row, column) = table.cell(text, caret.focus);
    let now = row * columns + column;
    let next = match is_back {
        true => now.saturating_sub(1),
        false => now + 1,
    };
    if next == grid.rows.len() * columns {
        grid.rows.push(vec![String::new(); columns]);
    }
    Some(put(text, &table, &grid, (next / columns, next % columns)))
}

/// Enter in a table: a row comes under the one of the caret. An empty last row goes, and the table ends there.
pub fn enter(text: &str, caret: &Caret) -> Option<Change> {
    let line = line_start(text, caret.focus);
    let is_at_the_start = text[line..caret.focus].trim().is_empty();
    if !caret.is_empty() || is_at_the_start {
        return None;
    }
    let table = at(text, caret.focus)?;
    let (row, _) = table.cell(text, caret.focus);
    let mut grid = table.grid(text);
    let is_empty = grid.rows[row].iter().all(String::is_empty);
    if is_empty && row > 0 && row + 1 == grid.rows.len() {
        grid.rows.pop();
        let (mut lines, _) = grid.written((0, 0));
        lines.push('\n');
        let after = table.range.start + lines.len();
        return Some(Change::one(table.range.clone(), lines, after));
    }
    grid.act(Act::RowBelow, (row, 0))?;
    Some(put(text, &table, &grid, (row + 1, 0)))
}

/// A new table under the line of the caret, or in its place when the line is empty; `None`: the caret is in one.
pub fn insert(text: &str, caret: &Caret, columns: usize, rows: usize) -> Option<Change> {
    if at(text, caret.focus).is_some() {
        return None;
    }
    let line = line_start(text, caret.focus)..line_end(text, caret.focus);
    let words = &text[line.clone()];
    let (lines, place) = Grid::new(indentation(words), columns, rows).written((0, 0));
    // A table is a paragraph of its own: an empty line before it and after it.
    let is_empty = words.trim().is_empty();
    let has_words_above = line.start > 0 && {
        let above = line_start(text, line.start - 1)..line.start;
        !text[above].trim().is_empty()
    };
    let before = match (is_empty, has_words_above) {
        (true, false) => "",
        (true, true) => "\n",
        (false, _) => "\n\n",
    };
    let has_words_below = text[line.end..].strip_prefix('\n').is_some_and(|rest| {
        let next = &rest[..rest.find('\n').unwrap_or(rest.len())];
        !next.trim().is_empty()
    });
    let after = if has_words_below { "\n" } else { "" };
    let gone = if is_empty { line } else { line.end..line.end };
    let at = gone.start + before.len() + place.start;
    Some(Change::one(gone, format!("{before}{lines}{after}"), at))
}

/// What makes the tables of a text even, or the ones that touch a range of it.
pub fn even(text: &str, within: &Range<usize>) -> Vec<Edit> {
    let tables = all(text).into_iter();
    let here = tables.filter(|it| it.range.start <= within.end && within.start <= it.range.end);
    let edits = here.filter_map(|table| {
        let (lines, _) = table.grid(text).written((0, 0));
        (text[table.range.clone()] != *lines).then_some((table.range, lines))
    });
    edits.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::{edited, marked};

    const TABLE: &str = "| a | bcd |\n|---|-----|\n| e | f   |";

    fn made(text: &str, rule: impl Fn(&str, &Caret) -> Option<Change>) -> Option<String> {
        let (plain, carets) = marked::read(text);
        rule(&plain, &carets[0])?;
        Some(marked::run(text, |text, carets| {
            rule(text, &carets[0]).unwrap()
        }))
    }

    /// L27, LG-079, ED-146: the columns stand under each other, by the sides the line under the head says.
    #[test]
    fn l27_lg079_ed146_a_table_becomes_even() {
        let made = |text: &str| edited(text, &even(text, &(0..text.len())));
        assert_eq!(made("a|bcd\n-|-\ne|f"), TABLE);
        assert_eq!(made(TABLE), TABLE);
        assert_eq!(
            made("x\n\n  |a|b|c|\n  |:-|:-:|-:|\n  |long|long|long|\n\ny | z"),
            "x\n\n  | a    |  b   |    c |\n  |:-----|:----:|-----:|\n  | long | long | long |\n\ny | z"
        );
        // A bar after `\` is a word, a row may have fewer cells or more; wide letters are two.
        assert_eq!(
            made("|a|b|\n|-|-|\n|x\\|y|\n|日本|c|d|"),
            "| a    | b |   |\n|------|---|---|\n| x\\|y |   |   |\n| 日本 | c | d |"
        );
        // No tables: a code, a line under the head with other cells.
        for text in ["```\na|b\n-|-\n```", "a|b\n-|-|-", "a|b\nc|d", "a|b", ""] {
            assert_eq!(made(text), text);
        }
    }

    /// L27, LG-079: Tab goes over the cells, makes the table even and adds a row at its end; Shift+Tab goes back.
    #[test]
    fn l27_lg079_tab_goes_from_cell_to_cell() {
        let next = |text: &str| made(text, |text, caret| step(text, caret, false));
        let back = |text: &str| made(text, |text, caret| step(text, caret, true));
        assert_eq!(
            next("|a‸|bcd|\n|-|-|\n|e|f|").as_deref(),
            Some("| a | bcd‸ |\n|---|-----|\n| e | f   |")
        );
        assert_eq!(
            next("| a | bcd‸ |\n|---|-----|\n| e | f   |").as_deref(),
            Some("| a | bcd |\n|---|-----|\n| e‸ | f   |")
        );
        assert_eq!(
            next("| a | bcd |\n|---|-----|\n| e | f‸   |").as_deref(),
            Some("| a | bcd |\n|---|-----|\n| e | f   |\n| ‸  |     |")
        );
        assert_eq!(
            back("| a | bcd |\n|---|-----|\n| e‸ | f   |").as_deref(),
            Some("| a | bcd‸ |\n|---|-----|\n| e | f   |")
        );
        assert_eq!(
            back("| ‸a | b |\n|---|---|").as_deref(),
            Some("| a‸ | b |\n|---|---|")
        );
        assert_eq!(next("a‸ b"), None);
    }

    /// L27, LG-079, ED-146: Enter adds a row under the one of the caret; in an empty last one the table ends.
    #[test]
    fn l27_lg079_ed146_enter_in_a_table() {
        assert_eq!(
            made("| a‸ | b |\n|---|---|\n| c | d |", enter).as_deref(),
            Some("| a | b |\n|---|---|\n| ‸  |   |\n| c | d |")
        );
        assert_eq!(
            made("| a | b |\n|---|---|\n| c | d |\n| ‸  |   |\n", enter).as_deref(),
            Some("| a | b |\n|---|---|\n| c | d |\n‸\n")
        );
        assert_eq!(made("‸| a | b |\n|---|---|", enter), None);
        assert_eq!(made("| a | b |‸", enter), None);
    }

    /// L27, LG-079, ED-146: rows and columns come, go, change places and sides; the head stays the first row.
    #[test]
    fn l27_lg079_ed146_the_rows_and_the_columns() {
        const HERE: &str = "| a | b |\n|---|--:|\n| c | d‸ |\n| e | f |";
        for (what, expected) in [
            (
                Act::RowAbove,
                "| a | b |\n|---|--:|\n|   |  ‸ |\n| c | d |\n| e | f |",
            ),
            (
                Act::RowBelow,
                "| a | b |\n|---|--:|\n| c | d |\n|   |  ‸ |\n| e | f |",
            ),
            (Act::RowDown, "| a | b |\n|---|--:|\n| e | f |\n| c | d‸ |"),
            (Act::RowGoes, "| a | b |\n|---|--:|\n| e | f‸ |"),
            (
                Act::ColumnBefore,
                "| a |   | b |\n|---|---|--:|\n| c | ‸  | d |\n| e |   | f |",
            ),
            (
                Act::ColumnAfter,
                "| a | b |   |\n|---|--:|---|\n| c | d | ‸  |\n| e | f |   |",
            ),
            (
                Act::ColumnLeft,
                "| b | a |\n|--:|---|\n| d‸ | c |\n| f | e |",
            ),
            (Act::ColumnGoes, "| a |\n|---|\n| c‸ |\n| e |"),
            (
                Act::Align(Side::Center),
                "| a | b |\n|---|:-:|\n| c | d‸ |\n| e | f |",
            ),
        ] {
            let after = made(HERE, |text, caret| act(text, caret, what));
            assert_eq!(after.as_deref(), Some(expected), "{what:?}");
        }
        for what in [Act::RowUp, Act::ColumnRight] {
            assert_eq!(made(HERE, |text, caret| act(text, caret, what)), None);
        }
        let to =
            |is_a_row: bool, to: usize| made(HERE, |text, caret| carry(text, caret, is_a_row, to));
        assert_eq!(
            to(true, 2).as_deref(),
            Some("| a | b |\n|---|--:|\n| e | f |\n| c | d‸ |")
        );
        assert_eq!(
            to(false, 0).as_deref(),
            Some("| b | a |\n|--:|---|\n| d‸ | c |\n| f | e |")
        );
        assert_eq!((to(true, 0), to(true, 3), to(false, 2)), (None, None, None));
        let (text, carets) = marked::read(HERE);
        assert_eq!(side(&text, &carets[0]), Some(Side::Right));
        assert_eq!(place(&text, &carets[0]), Some([(1, 3), (1, 2)]));
        let head = "| a‸ |\n|---|\n| b |";
        for what in [Act::RowUp, Act::RowDown, Act::RowGoes, Act::ColumnGoes] {
            assert_eq!(made(head, |text, caret| act(text, caret, what)), None);
        }
    }

    /// L27, LG-079: a new table is a paragraph of its own.
    #[test]
    fn l27_lg079_a_new_table() {
        let new = |text: &str| made(text, |text, caret| insert(text, caret, 2, 1)).unwrap();
        let table = "| ‸  |   |\n|---|---|\n|   |   |";
        assert_eq!(new("‸"), table);
        assert_eq!(new("a‸"), format!("a\n\n{table}"));
        assert_eq!(new("a\n‸\nb"), format!("a\n\n{table}\n\nb"));
        assert_eq!(new("a\n\n‸\n\nb"), format!("a\n\n{table}\n\nb"));
        let inside = made("| a‸ |\n|---|", |text, caret| insert(text, caret, 2, 1));
        assert_eq!(inside, None);
    }

    /// NFR-1: a long table is written anew at a key without a pause.
    #[test]
    fn l27_nfr1_a_long_table() {
        let text = format!("| a | b |\n|---|---|\n{}", "| c | d |\n".repeat(20_000));
        let started = std::time::Instant::now();
        let caret = Caret::caret(3);
        assert!(step(&text, &caret, false).is_some());
        assert!(started.elapsed().as_secs() < 5);
    }
}
