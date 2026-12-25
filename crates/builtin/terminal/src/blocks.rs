//! The commands in the output of a tab (U29, UI-151, docs/decisions/0190): where each one begins, what it wrote, and its
//! output folded into one line.
//!
//! A mark of the shell ([`crate::marks`]) is about the place of the cursor at its time. The lines go elsewhere after that:
//! the scrollback grows, another width wraps them anew. So a command is known by its cells — the ones of its prompt and the
//! last one of what was typed carry its number as a hyperlink, which the model keeps with the cell wherever it goes.
//!
//! The output that is folded leaves the model and comes back from here: the scrolling, the selection, the search and the
//! links go on to see the lines of one screen and know nothing of it.

use std::collections::{BTreeMap, BTreeSet};

use alacritty_terminal::{
    event::EventListener,
    grid::{Dimensions, Grid, Row, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{
        Term, TermMode,
        cell::{Cell, Hyperlink},
    },
    vte::ansi::{self, Color, NamedColor, StdSyncHandler},
};

use crate::{
    limits::RawMark,
    marks::Mark,
    settings::{SCROLLBACK_LIMITS, SCROLLBACK_LINES},
};

/// What the cells of a prompt have, the last cell of what was typed, and the line that an output was folded into; the id
/// of the hyperlink is the number of the command.
const PROMPT: &str = "webcyclone:prompt";
const TYPED: &str = "webcyclone:typed";
const FOLDED: &str = "webcyclone:folded";

/// So many blank rows may be inside a prompt.
const GAP: i32 = 2;
/// The commands whose texts and codes are kept: the older ones have no rows any more.
const COMMANDS: usize = 10_000;
/// So many rows may be folded in a tab, as many as the longest scrollback has.
const FOLDED_ROWS: usize = *SCROLLBACK_LIMITS.end() as usize;

/// A command that something is done with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// The one that was pointed at.
    Number(u32),
    /// The one of the selection, else the last one that is in sight.
    Near,
}

/// An output that is folded.
#[derive(Debug)]
struct Folded {
    rows: Vec<Row<Cell>>,
    columns: usize,
    text: String,
}

/// The rows of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Block {
    /// `None`: its prompt is gone from the scrollback.
    number: Option<u32>,
    starts: Line,
    /// The first and the last row of the output, without the blank ones after it.
    output: Option<(Line, Line)>,
    /// Another prompt came after it.
    is_over: bool,
}

/// What a tab knows of the commands of its shell.
pub struct Blocks {
    /// The number of the last prompt; 0: the shell says nothing of its commands.
    now: u32,
    /// The commands that ran, with their texts when the shell said them.
    commands: BTreeMap<u32, Option<String>>,
    folded: BTreeMap<u32, Folded>,
    /// The lines that the model keeps above the screen.
    pub scrollback: usize,
}

impl Default for Blocks {
    fn default() -> Self {
        Self {
            now: 0,
            commands: BTreeMap::new(),
            folded: BTreeMap::new(),
            scrollback: SCROLLBACK_LINES,
        }
    }
}

fn number_of(cell: &Cell, uri: &str) -> Option<u32> {
    // Most cells have nothing of the kind.
    cell.extra.as_ref()?;
    let link = cell.hyperlink().filter(|link| link.uri() == uri)?;
    link.id().parse().ok()
}

fn number_in(row: &Row<Cell>, uri: &str) -> Option<u32> {
    row[..].iter().find_map(|cell| number_of(cell, uri))
}

/// Whether a hyperlink is a number of a command and no link.
pub fn is_a_number(link: &Hyperlink) -> bool {
    [PROMPT, TYPED, FOLDED].contains(&link.uri())
}

/// The number of the command whose output is folded into the line at the cell.
pub fn folded_at<T>(term: &Term<T>, at: Point) -> Option<u32> {
    number_of(&term.grid()[at], FOLDED)
}

/// The number of the command whose prompt begins in the row.
fn starts<T>(term: &Term<T>, line: Line) -> Option<u32> {
    let number = number_in(&term.grid()[line], PROMPT)?;
    let above = (1..=GAP + 1).map(|rows| line - rows);
    let mut above = above.take_while(|above| *above >= term.topmost_line());
    let goes_on = above.any(|above| number_in(&term.grid()[above], PROMPT) == Some(number));
    (!goes_on).then_some(number)
}

fn is_blank(row: &Row<Cell>) -> bool {
    row[..].iter().all(|cell| cell.c.is_whitespace())
}

fn lines(from: Line, to: Line) -> impl DoubleEndedIterator<Item = Line> {
    (from.0..=to.0).map(Line)
}

/// The command that the row is of.
fn block_at<T>(term: &Term<T>, line: Line) -> Option<Block> {
    let (top, bottom) = (term.topmost_line(), term.bottommost_line());
    let own = lines(top, line)
        .rev()
        .find_map(|line| Some((line, starts(term, line)?)));
    let (first, number) = match own {
        Some((first, number)) => (first, Some(number)),
        None => (top, None),
    };
    let next = lines(first + 1, bottom).find(|line| starts(term, *line).is_some());
    // No prompt says where an output begins or ends.
    if number.is_none() && next.is_none() {
        return None;
    }
    let mut last = next.map_or(bottom, |next| next - 1);
    let typed = lines(first, last).find(|line| number_in(&term.grid()[*line], TYPED).is_some());
    let from = match (typed, number) {
        (Some(typed), _) => Some(typed + 1),
        // The beginning of the command is gone, and what is left is its output.
        (None, None) => Some(top),
        (None, Some(_)) => None,
    };
    let output = from.and_then(|from| {
        while last >= from && is_blank(&term.grid()[last]) {
            last -= 1;
        }
        (last >= from).then_some((from, last))
    });
    Some(Block {
        number,
        starts: first,
        output,
        is_over: next.is_some(),
    })
}

/// The nearest command that `fits`, from the row up.
fn nearest<T>(term: &Term<T>, from: Line, fits: impl Fn(&Block) -> bool) -> Option<Block> {
    let mut line = from;
    loop {
        let block = block_at(term, line)?;
        if fits(&block) {
            return Some(block);
        }
        if block.starts <= term.topmost_line() {
            return None;
        }
        line = block.starts - 1;
    }
}

fn find<T: EventListener>(
    term: &Term<T>,
    which: Which,
    fits: impl Fn(&Block) -> bool,
) -> Option<Block> {
    match which {
        Which::Number(number) => {
            let mut rows = lines(term.topmost_line(), term.bottommost_line()).rev();
            let line = rows.find(|line| starts(term, *line) == Some(number))?;
            block_at(term, line).filter(fits)
        }
        Which::Near => {
            let selected = term.selection.as_ref().and_then(|it| it.to_range(term));
            let offset = term.grid().display_offset() as i32;
            let from = match selected {
                Some(selected) => selected.start.line,
                None if offset > 0 => term.bottommost_line() - offset,
                None => term.grid().cursor.point.line,
            };
            nearest(term, from, fits)
        }
    }
}

fn has_output(block: &Block) -> bool {
    block.output.is_some()
}

impl Blocks {
    /// Parses a part of the output with the marks that the filter found in it.
    pub fn advance<T: EventListener>(
        &mut self,
        parser: &mut ansi::Processor<StdSyncHandler>,
        term: &mut Term<T>,
        bytes: &[u8],
        marks: &[RawMark],
    ) {
        let mut from = 0;
        for mark in marks {
            parser.advance(term, &bytes[from..mark.at]);
            from = mark.at;
            if let Some(mark) = Mark::read(mark) {
                // What a synchronized update holds back came before the mark.
                if parser.sync_bytes_count() > 0 {
                    parser.stop_sync(term);
                }
                self.mark(term, mark);
            }
        }
        parser.advance(term, &bytes[from..]);
    }

    fn mark<T>(&mut self, term: &mut Term<T>, mark: Mark) {
        // The second screen is of a program that has shells of its own in it, such as `tmux`.
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let is_a_prompt = match mark {
            Mark::Prompt => {
                self.now += 1;
                true
            }
            Mark::PromptAgain => {
                self.now = self.now.max(1);
                true
            }
            Mark::Input => false,
            Mark::Output(text) => {
                // A shell may say nothing of its prompts.
                if self.now == 0 || self.commands.contains_key(&self.now) {
                    self.now += 1;
                }
                mark_the_typed(term, self.now);
                self.commands.insert(self.now, text);
                if self.commands.len() > COMMANDS {
                    self.commands.pop_first();
                }
                false
            }
        };
        let link = is_a_prompt.then(|| Hyperlink::new(Some(self.now), PROMPT.to_owned()));
        // What is written from now on has it.
        term.grid_mut().cursor.template.set_hyperlink(link);
    }

    /// Whether the shell says where its commands are.
    pub fn is_empty(&self) -> bool {
        self.now == 0
    }

    /// The rows of the screen where a prompt begins, but not the first row of all.
    pub fn borders<T>(&self, term: &Term<T>) -> Vec<usize> {
        if self.is_empty() || term.mode().contains(TermMode::ALT_SCREEN) {
            return Vec::new();
        }
        let first = Line(-(term.grid().display_offset() as i32));
        let is_a_border = |row: &usize| {
            let line = first + *row;
            line > term.topmost_line() && starts(term, line).is_some()
        };
        (0..term.screen_lines()).filter(is_a_border).collect()
    }

    /// The number of the command that a row is of.
    pub fn number_at<T>(&self, term: &Term<T>, line: Line) -> Option<u32> {
        match self.is_empty() {
            true => None,
            false => block_at(term, line)?.number,
        }
    }

    /// Selects the output of a command.
    pub fn select<T: EventListener>(&self, term: &mut Term<T>, which: Which) {
        let block = find(term, which, has_output);
        if let Some((from, to)) = block.and_then(|block| block.output) {
            let (start, end) = (
                Point::new(from, Column(0)),
                Point::new(to, term.last_column()),
            );
            let mut selection = Selection::new(SelectionType::Lines, start, Side::Left);
            selection.update(end, Side::Right);
            term.selection = Some(selection);
        }
    }

    /// The text of the output of a command, whole also when it is folded.
    pub fn output<T: EventListener>(&self, term: &Term<T>, which: Which) -> Option<String> {
        let block = find(term, which, has_output)?;
        let (from, to) = block.output?;
        let folded = number_in(&term.grid()[from], FOLDED);
        let folded = folded.and_then(|number| self.folded.get(&number));
        Some(match folded {
            Some(folded) => folded.text.clone(),
            None => text(term, from, to),
        })
    }

    /// The command itself, when the shell said it.
    pub fn command<T: EventListener>(&self, term: &Term<T>, which: Which) -> Option<String> {
        let text = |block: &Block| self.commands.get(&block.number?)?.as_ref();
        let block = find(term, which, |block| text(block).is_some())?;
        text(&block).cloned()
    }

    /// Scrolls to the beginning of the command above what is in sight, or of the next one.
    pub fn go<T: EventListener>(&self, term: &mut Term<T>, is_up: bool) {
        if self.is_empty() {
            return;
        }
        let (top, bottom) = (term.topmost_line(), term.bottommost_line());
        let offset = term.grid().display_offset() as i32;
        let first = Line(-offset);
        let line = match is_up {
            true => {
                let mut above = lines(top, first - 1).rev();
                above
                    .find(|line| starts(term, *line).is_some())
                    .unwrap_or(top)
            }
            false => {
                let mut below = lines(first + 1, bottom);
                below
                    .find(|line| starts(term, *line).is_some())
                    .unwrap_or(bottom)
            }
        };
        // The last screen begins with its row 0.
        term.scroll_display(Scroll::Delta(-line.0.min(0) - offset));
    }

    /// Folds the output of a command that is over into one line — `title`, with the number of the lines in the place of
    /// `%{count}`; one that is folded unfolds.
    pub fn fold<T: EventListener>(&mut self, term: &mut Term<T>, which: Which, title: &str) {
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let Some(block) = find(term, which, has_output) else {
            return;
        };
        let (Some(number), Some((from, to))) = (block.number, block.output) else {
            return;
        };
        if number_in(&term.grid()[from], FOLDED).is_some() {
            return self.unfold(term, number);
        }
        let count = (to.0 - from.0) as usize + 1;
        if !block.is_over || count == 1 || !self.has_room_for(term, count) {
            return;
        }
        let columns = term.columns();
        let text = text(term, from, to);
        let grid = term.grid_mut();
        let rows: Vec<_> = lines(from, to).map(|line| take(grid, line)).collect();
        let title = title.replace("%{count}", &count.to_string());
        grid[from] = title_row(columns, number, &title);
        remove(term, from + 1, count - 1, self.scrollback);
        term.selection = None;
        let folded = Folded {
            rows,
            columns,
            text,
        };
        self.folded.insert(number, folded);
    }

    /// Whether so many rows more may be folded; the outputs whose lines went out of the scrollback make room.
    fn has_room_for<T>(&mut self, term: &Term<T>, count: usize) -> bool {
        let rows = lines(term.topmost_line(), term.bottommost_line());
        let there = rows.filter_map(|line| number_in(&term.grid()[line], FOLDED));
        let there: BTreeSet<u32> = there.collect();
        self.folded.retain(|number, _| there.contains(number));
        let folded: usize = self.folded.values().map(|folded| folded.rows.len()).sum();
        folded + count <= FOLDED_ROWS
    }

    /// The rows that a row stands for when an output is folded in it.
    pub fn folded_in(&self, row: &Row<Cell>) -> Option<&[Row<Cell>]> {
        let folded = self.folded.get(&number_in(row, FOLDED)?)?;
        Some(&folded.rows)
    }

    /// Puts the output of a command back.
    pub fn unfold<T: EventListener>(&mut self, term: &mut Term<T>, number: u32) {
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let mut rows = lines(term.topmost_line(), term.bottommost_line()).rev();
        let line = rows.find(|line| number_in(&term.grid()[*line], FOLDED) == Some(number));
        if let (Some(line), Some(folded)) = (line, self.folded.remove(&number)) {
            let rows = wrapped(folded.rows, folded.columns, term.columns());
            put_in(term, line, rows, self.scrollback);
            term.selection = None;
        }
    }

    /// Puts every output back, such as before a text is looked for in all of them.
    pub fn unfold_all<T: EventListener>(&mut self, term: &mut Term<T>) {
        let numbers: Vec<u32> = self.folded.keys().copied().collect();
        for number in numbers {
            self.unfold(term, number);
        }
    }

    /// The output was cleared.
    pub fn clear(&mut self) {
        self.folded.clear();
    }

    /// The marks count no more: what the shell writes from now on is no prompt.
    pub fn stop<T>(&mut self, term: &mut Term<T>) {
        self.now = 0;
        self.commands.clear();
        term.grid_mut().cursor.template.set_hyperlink(None);
    }
}

/// The last letter of what was typed gets the number: the cursor is in the first row after it.
fn mark_the_typed<T>(term: &mut Term<T>, number: u32) {
    let top = term.topmost_line();
    let cursor = term.grid().cursor.point.line;
    let above = (1..=GAP + 1).map(|rows| cursor - rows);
    let place = above.take_while(|line| *line >= top).find_map(|line| {
        let row = &term.grid()[line];
        let last = row[..].iter().rposition(|cell| !cell.c.is_whitespace())?;
        Some(Point::new(line, Column(last)))
    });
    if let Some(place) = place {
        let link = Hyperlink::new(Some(number), TYPED.to_owned());
        term.grid_mut()[place].set_hyperlink(Some(link));
    }
}

fn text<T>(term: &Term<T>, from: Line, to: Line) -> String {
    let (start, end) = (
        Point::new(from, Column(0)),
        Point::new(to, term.last_column()),
    );
    let mut text = term.bounds_to_string(start, end);
    text.truncate(text.trim_end().len());
    text
}

fn title_row(columns: usize, number: u32, title: &str) -> Row<Cell> {
    let mut row = Row::<Cell>::new(columns);
    let link = Hyperlink::new(Some(number), FOLDED.to_owned());
    for (cell, c) in row[..].iter_mut().zip(title.chars()) {
        cell.c = c;
        cell.fg = Color::Named(NamedColor::BrightBlack);
        cell.set_hyperlink(Some(link.clone()));
    }
    row
}

/// A row, with a blank one in its place.
fn take(grid: &mut Grid<Cell>, line: Line) -> Row<Cell> {
    let blank = Row::new(grid.columns());
    std::mem::replace(&mut grid[line], blank)
}

/// Takes blank rows out, `count` from the row `first`. The older rows come down, so the prompt and the cursor stay where
/// the shell knows them. When the scrollback has fewer rows, the newer ones go up by the rest, with the cursor, as they do
/// when the screen is cleared.
fn remove<T: EventListener>(term: &mut Term<T>, first: Line, count: usize, scrollback: usize) {
    let (history, offset) = (term.history_size(), term.grid().display_offset() as i32);
    let (top, screen) = (term.topmost_line(), term.screen_lines());
    let grid = term.grid_mut();
    for line in lines(top, first - 1).rev() {
        grid[line + count] = take(grid, line);
    }
    let from_history = history.min(count);
    grid.update_history(history - from_history);
    grid.update_history(scrollback);
    let up = count - from_history;
    if up > 0 {
        for line in up..screen {
            grid[Line((line - up) as i32)] = take(grid, Line(line as i32));
        }
        for cursor in [&mut grid.cursor, &mut grid.saved_cursor] {
            cursor.point.line = (cursor.point.line - up).max(Line(0));
        }
    }
    // What the person looks at stays in its place, and the line that is left is in sight when the output was.
    let line = first.0 - 1;
    let wanted = match first.0 + count as i32 - 1 + offset < 0 {
        true => offset,
        false => (line + offset).max(0) - line - from_history as i32,
    };
    let now = grid.display_offset() as i32;
    term.scroll_display(Scroll::Delta(wanted - now));
}

/// Puts rows in the place of the row `line`; the older rows go up, and the newer ones stay with the cursor. What has no
/// room in the scrollback after that is the oldest.
fn put_in<T: EventListener>(
    term: &mut Term<T>,
    line: Line,
    rows: Vec<Row<Cell>>,
    scrollback: usize,
) {
    let count = rows.len().saturating_sub(1);
    let history = term.history_size();
    let offset = term.grid().display_offset() as i32;
    let screen = term.screen_lines();
    let grid = term.grid_mut();
    // The room for them at the bottom, without the background of what the program writes now.
    let written = std::mem::take(&mut grid.cursor.template);
    grid.update_history(history + count);
    let mut left = count;
    while left > 0 {
        let step = left.min(screen);
        grid.scroll_up(&(Line(0)..Line(screen as i32)), step);
        left -= step;
    }
    grid.cursor.template = written;
    let (first, bottom) = (line - count, grid.bottommost_line());
    for line in lines(first + 1, bottom - count).rev() {
        grid[line + count] = take(grid, line);
    }
    for (line, row) in lines(first, bottom).zip(rows) {
        grid[line] = row;
    }
    grid.update_history(scrollback);
    let wanted = match line.0 + offset < 0 {
        true => offset,
        false => offset + count as i32,
    };
    let now = term.grid().display_offset() as i32;
    term.scroll_display(Scroll::Delta(wanted - now));
}

/// The rows of a screen that was `from` columns wide, for one of `to` columns: the model wraps them as its own.
fn wrapped(rows: Vec<Row<Cell>>, from: usize, to: usize) -> Vec<Row<Cell>> {
    if from == to {
        return rows;
    }
    let count = rows.len();
    let mut grid = Grid::<Cell>::new(count, from, count.saturating_mul(from));
    for (line, row) in rows.into_iter().enumerate() {
        grid[Line(line as i32)] = row;
    }
    grid.cursor.point.line = grid.bottommost_line();
    grid.resize(true, count, to);
    let rows = lines(grid.topmost_line(), grid.bottommost_line()).map(|line| grid[line].clone());
    let mut rows: Vec<_> = rows.collect();
    while rows.len() > 1 && rows.last().is_some_and(is_blank) {
        rows.pop();
    }
    rows
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::{event::VoidListener, term::Config};

    use super::*;
    use crate::{limits::OutputFilter, session::GridSize};

    const TITLE: &str = "+ %{count} lines";

    struct Shell {
        term: Term<VoidListener>,
        blocks: Blocks,
        parser: ansi::Processor<StdSyncHandler>,
        filter: OutputFilter,
    }

    impl Shell {
        fn new(columns: usize, lines: usize, scrollback: usize) -> Self {
            let config = Config {
                scrolling_history: scrollback,
                ..Config::default()
            };
            Self {
                term: Term::new(config, &GridSize { columns, lines }, VoidListener),
                blocks: Blocks {
                    scrollback,
                    ..Blocks::default()
                },
                parser: ansi::Processor::new(),
                filter: OutputFilter::default(),
            }
        }

        fn say(&mut self, text: &str) {
            let bytes = self.filter.filter(text.as_bytes()).into_owned();
            let marks = self.filter.take_marks();
            let Self {
                term,
                blocks,
                parser,
                ..
            } = self;
            blocks.advance(parser, term, &bytes, &marks);
        }

        fn prompt(&mut self) {
            self.say("\x1b]133;A\x07\x1b]133;P\x07$ \x1b]133;B\x07");
        }

        /// What was typed at the prompt runs, writes and ends.
        fn runs(&mut self, command: &str, output: &str) {
            self.say(&format!(
                "{command}\r\n\x1b]133;C;cmdline_url={command}\x07{output}"
            ));
            self.prompt();
        }

        /// The lines from the first one of the scrollback, without the blank ones at the end.
        fn all(&self) -> Vec<String> {
            let rows = lines(self.term.topmost_line(), self.term.bottommost_line());
            let rows = rows.map(|line| {
                let row = self.term.grid()[line][..].iter();
                row.map(|cell| cell.c)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            });
            let mut rows: Vec<String> = rows.collect();
            while rows.last().is_some_and(String::is_empty) {
                rows.pop();
            }
            rows
        }

        /// The first line in sight.
        fn first(&self) -> String {
            let above = self.term.history_size() - self.term.grid().display_offset();
            self.all().get(above).cloned().unwrap_or_default()
        }

        fn cursor(&self) -> (i32, usize) {
            let cursor = self.term.grid().cursor.point;
            (cursor.line.0, cursor.column.0)
        }

        fn output(&self, which: Which) -> Option<String> {
            self.blocks.output(&self.term, which)
        }

        fn command(&self, which: Which) -> Option<String> {
            self.blocks.command(&self.term, which)
        }

        fn fold(&mut self, number: u32) {
            let which = Which::Number(number);
            self.blocks.fold(&mut self.term, which, TITLE);
        }

        fn resize(&mut self, columns: usize, lines: usize) {
            self.term.resize(GridSize { columns, lines });
        }
    }

    fn numbers(from: u32, to: u32) -> String {
        (from..=to).map(|n| format!("{n}\r\n")).collect()
    }

    fn joined(from: u32, to: u32) -> String {
        numbers(from, to).trim_end().replace("\r\n", "\n")
    }

    /// Three commands: ten lines, none, two lines with a blank one between them.
    fn shell(lines: usize, scrollback: usize) -> Shell {
        let mut shell = Shell::new(20, lines, scrollback);
        shell.say("hello\r\n");
        shell.prompt();
        shell.runs("seq 10", &numbers(1, 10));
        shell.runs("true", "");
        shell.runs("two", "a\r\n\r\nb\r\n\r\n");
        shell
    }

    /// U29, UI-151: a border is over each prompt but the first line of all, wherever the lines go; a prompt of two rows
    /// and one that is drawn again have one, and what a program writes has none.
    #[test]
    fn u29_the_borders_of_the_commands() {
        let mut shell = shell(24, 100);
        let borders = |shell: &Shell| shell.blocks.borders(&shell.term);
        assert_eq!(borders(&shell), [1, 12, 13, 18]);
        shell.resize(20, 8);
        assert_eq!(shell.first(), "10");
        assert_eq!(borders(&shell), [1, 2, 7]);
        shell.term.scroll_display(Scroll::Top);
        assert_eq!(borders(&shell), [1]);

        let mut two_rows = Shell::new(20, 10, 100);
        let prompt = "\x1b]133;A\x07\x1b]133;P\x07~/work\r\n\r\n$ \x1b]133;B\x07";
        two_rows.say(prompt);
        two_rows.say("ls\r\n\x1b]133;C\x07file\r\n");
        two_rows.say(prompt);
        assert_eq!(borders(&two_rows), [4], "the first row of all has none");
        two_rows.say("\r\x1b[2A\x1b[J\x1b]133;P\x07~/work\r\n$ \x1b]133;B\x07");
        assert_eq!(borders(&two_rows), [4], "the same prompt, drawn again");

        // A program with the whole screen has shells of its own.
        two_rows.say("\x1b[?1049h\x1b[H\x1b]133;A\x07$ \x1b]133;C\x07\r\n\r\n");
        assert_eq!(borders(&two_rows), [0; 0]);
        two_rows.say("\x1b[?1049l");
        assert_eq!(borders(&two_rows), [4]);

        let mut silent = Shell::new(20, 10, 100);
        silent.say("$ ls\r\nfile\r\n$ ");
        assert!(silent.blocks.is_empty());
        assert_eq!(borders(&silent), [0; 0]);
        assert_eq!(silent.blocks.number_at(&silent.term, Line(1)), None);
        assert_eq!(silent.output(Which::Near), None);
        silent.blocks.go(&mut silent.term, true);
        assert_eq!(silent.term.grid().display_offset(), 0);
    }

    /// U29, UI-151: the output of a command, without the blank lines after it, and the command as the shell said it.
    #[test]
    fn u29_the_output_and_the_text_of_a_command() {
        let mut shell = shell(8, 100);
        assert_eq!(shell.output(Which::Number(1)), Some(joined(1, 10)));
        assert_eq!(shell.output(Which::Number(2)), None);
        assert_eq!(shell.output(Which::Number(3)).as_deref(), Some("a\n\nb"));
        assert_eq!(shell.output(Which::Number(9)), None);
        assert_eq!(shell.command(Which::Number(2)).as_deref(), Some("true"));
        // The last one that has an output, and the last one that ran.
        assert_eq!(shell.output(Which::Near).as_deref(), Some("a\n\nb"));
        assert_eq!(shell.command(Which::Near).as_deref(), Some("two"));

        let at = |shell: &Shell, line| shell.blocks.number_at(&shell.term, Line(line));
        let found: Vec<_> = (-11..8).map(|line| at(&shell, line)).collect();
        let mut expected = vec![None];
        expected.extend([Some(1); 11]);
        expected.extend([
            Some(2),
            Some(3),
            Some(3),
            Some(3),
            Some(3),
            Some(3),
            Some(4),
        ]);
        assert_eq!(found, expected);

        // What is in sight and what is selected say which one is meant.
        shell.term.scroll_display(Scroll::Top);
        assert_eq!(shell.command(Which::Near).as_deref(), Some("seq 10"));
        shell.blocks.select(&mut shell.term, Which::Number(3));
        assert_eq!(
            shell.term.selection_to_string().as_deref(),
            Some("a\n\nb\n")
        );
        assert_eq!(shell.command(Which::Near).as_deref(), Some("two"));

        // A command that runs still has what it wrote so far.
        shell.term.selection = None;
        shell.term.scroll_display(Scroll::Bottom);
        shell.say("yes\r\n\x1b]133;C\x07y\r\ny\r\n");
        assert_eq!(shell.output(Which::Near).as_deref(), Some("y\ny"));
        assert_eq!(
            shell.command(Which::Near).as_deref(),
            Some("two"),
            "it said no command"
        );
    }

    /// U29: a shell that marks the output only, and an output whose command is gone from the scrollback.
    #[test]
    fn u29_an_output_without_its_beginning() {
        let mut shell = Shell::new(20, 4, 5);
        shell.prompt();
        shell.runs("seq 20", &numbers(1, 20));
        assert_eq!(shell.output(Which::Near), Some(joined(13, 20)));
        shell.term.scroll_display(Scroll::Top);
        assert_eq!(shell.blocks.number_at(&shell.term, Line(-5)), None);
        let before = shell.all();
        shell.blocks.fold(&mut shell.term, Which::Near, TITLE);
        assert_eq!(shell.all(), before, "nothing to unfold it at");

        let mut bare = Shell::new(20, 10, 100);
        bare.say("$ ls\r\n\x1b]133;C\x07file\r\n$ pwd\r\n\x1b]133;C\x07/\r\n");
        assert_eq!(
            bare.output(Which::Near),
            None,
            "no prompt says where it ends"
        );
        assert_eq!(bare.blocks.borders(&bare.term), [0; 0]);
    }

    /// U29, UI-151: to the command above and to the next one.
    #[test]
    fn u29_from_command_to_command() {
        let mut shell = shell(4, 100);
        let mut go = |is_up| {
            shell.blocks.go(&mut shell.term, is_up);
            shell.first()
        };
        let up = [go(true), go(true), go(true), go(true), go(true)];
        assert_eq!(up, ["$ two", "$ true", "$ seq 10", "hello", "hello"]);
        let down = [go(false), go(false), go(false), go(false), go(false)];
        assert_eq!(down, ["$ seq 10", "$ true", "$ two", "", ""]);
        assert_eq!(shell.term.grid().display_offset(), 0);
    }

    /// U29, UI-151: an output goes into one line and comes back as it was, and the prompt stays under the cursor; the
    /// output that is folded is copied whole.
    #[test]
    fn u29_an_output_is_folded_and_comes_back() {
        for lines in [24, 8, 3] {
            let mut shell = shell(lines, 100);
            let (before, cursor) = (shell.all(), shell.cursor());
            shell.fold(1);
            let mut folded = before.clone();
            folded.splice(2..12, ["+ 10 lines".to_owned()]);
            assert_eq!(shell.all(), folded, "{lines} lines");
            let line = shell.cursor().0 + shell.term.history_size() as i32;
            assert_eq!(line, 9, "the prompt has the cursor");
            assert_eq!(shell.output(Which::Number(1)), Some(joined(1, 10)));
            if lines == 24 {
                assert_eq!(shell.blocks.borders(&shell.term), [1, 3, 4, 9]);
            }
            // The next run gets it whole too.
            let kept = crate::kept::output_of(&shell.term, &shell.blocks);
            let whole = "2\r\n".to_owned() + &before[4..].join("\r\n");
            let kept = kept
                .unwrap_or_default()
                .replace("\x1b[0m", "")
                .replace("\x1b[0;90m", "");
            assert!(kept.contains(&whole), "{kept:?}");

            // The shell goes on.
            shell.runs("pwd", "/\r\n");
            assert_eq!(shell.all()[9..], ["$ pwd", "/", "$"]);
            shell.fold(1);
            assert_eq!(shell.all()[..18], before[..18], "{lines} lines");
            assert_eq!(shell.all()[18..], ["$ pwd", "/", "$"]);
            assert_eq!(shell.cursor().1, cursor.1);
            assert_eq!(shell.output(Which::Number(1)), Some(joined(1, 10)));
        }
    }

    /// U29: what may not be folded, and the room that the folded lines have.
    #[test]
    fn u29_what_is_not_folded() {
        let mut shell = shell(24, 100);
        shell.runs("one", "1\r\n");
        shell.say("yes\r\n\x1b]133;C;cmdline_url=yes\x07y\r\ny\r\n");
        let before = shell.all();
        for number in [2, 4, 5, 7] {
            shell.fold(number);
            assert_eq!(shell.all(), before, "{number}");
        }
        shell.say("\x1b[?1049h");
        shell.fold(1);
        shell.say("\x1b[?1049l");
        assert_eq!(shell.all(), before, "behind the screen of a program");

        assert!(shell.blocks.has_room_for(&shell.term, FOLDED_ROWS));
        assert!(!shell.blocks.has_room_for(&shell.term, FOLDED_ROWS + 1));
        shell.fold(1);
        assert!(shell.blocks.has_room_for(&shell.term, FOLDED_ROWS - 10));
        assert!(!shell.blocks.has_room_for(&shell.term, FOLDED_ROWS - 9));
        // The lines are gone, and what was folded in them goes too.
        shell.say("\x1b[H\x1b[2J\x1b[3J");
        assert!(shell.blocks.has_room_for(&shell.term, FOLDED_ROWS));
    }

    /// U29: the lines that come back are wrapped for the width of now.
    #[test]
    fn u29_an_output_comes_back_into_another_width() {
        let long = "0123456789abcdefghijklmnopqrstuvwxyz";
        for (width, wrapped) in [
            (
                12,
                &["0123456789ab", "cdefghijklmn", "opqrstuvwxyz", "end"][..],
            ),
            (20, &["0123456789abcdefghij", "klmnopqrstuvwxyz", "end"][..]),
            (40, &[long, "end"][..]),
        ] {
            let mut shell = Shell::new(20, 10, 100);
            shell.prompt();
            shell.runs("long", &format!("{long}\r\nend\r\n"));
            shell.fold(1);
            shell.resize(width, 10);
            shell.fold(1);
            let mut expected = vec!["$ long"];
            expected.extend(wrapped);
            expected.push("$");
            assert_eq!(shell.all(), expected);
            let output = format!("{long}\nend");
            assert_eq!(shell.output(Which::Number(1)), Some(output));
            let line = shell.cursor().0 + shell.term.history_size() as i32;
            assert_eq!((line as usize, shell.cursor().1), (expected.len() - 1, 2));
        }
    }

    /// U29: a person who is scrolled back keeps the place: the line of the fold is where the output began, or the first
    /// one when that was out of sight.
    #[test]
    fn u29_the_screen_stays_where_a_person_looks() {
        let mut shell = Shell::new(20, 6, 200);
        shell.prompt();
        shell.runs("seq 30", &numbers(1, 30));
        shell.runs("seq 40", &numbers(1, 40));
        shell.runs("seq 20", &numbers(1, 20));
        let to = |shell: &mut Shell, line: usize| {
            shell.term.scroll_display(Scroll::Top);
            shell.term.scroll_display(Scroll::Delta(-(line as i32)));
            shell.first()
        };
        // The command is in sight.
        assert_eq!(to(&mut shell, 29), "29");
        shell.fold(2);
        assert_eq!(shell.first(), "29");
        shell.fold(2);
        assert_eq!(shell.first(), "29");
        // The middle of its output is.
        assert_eq!(to(&mut shell, 50), "19");
        shell.fold(2);
        assert_eq!(shell.first(), "+ 40 lines");
        shell.fold(2);
        assert_eq!(shell.first(), "1");
        // The output is above.
        assert_eq!(to(&mut shell, 50), "19");
        shell.fold(1);
        assert_eq!(shell.first(), "19");
        shell.fold(1);
        assert_eq!(shell.first(), "19");
    }

    /// U29: with less room above the screen the oldest lines go when an output comes back, never the new ones.
    #[test]
    fn u29_the_scrollback_keeps_its_limit() {
        let mut shell = Shell::new(20, 5, 12);
        shell.prompt();
        shell.runs("seq 10", &numbers(1, 10));
        shell.fold(1);
        assert_eq!(shell.all(), ["$ seq 10", "+ 10 lines", "$"]);
        shell.runs("seq 11", &numbers(1, 11));
        shell.fold(1);
        assert_eq!(shell.term.history_size(), 12);
        let expected = format!("{}\n$ seq 11\n{}\n$", joined(7, 10), joined(1, 11));
        assert_eq!(shell.all().join("\n"), expected);
        // As many lines as the settings say.
        shell.runs("seq 50", &numbers(1, 50));
        assert_eq!(shell.term.history_size(), 12);
    }

    /// U29, U4: before a text is looked for every output comes back; the marks count no more once the setting is off.
    #[test]
    fn u29_everything_unfolds() {
        let mut shell = shell(8, 100);
        let before = shell.all();
        shell.fold(1);
        shell.fold(3);
        assert_eq!(shell.all().len(), before.len() - 11);
        let at = Point::new(shell.term.topmost_line() + 2, Column(3));
        assert_eq!(folded_at(&shell.term, at), Some(1));
        let after = Point::new(at.line, Column(15));
        assert_eq!(folded_at(&shell.term, after), None);
        let row = &shell.term.grid()[at.line];
        assert_eq!(shell.blocks.folded_in(row).map(<[_]>::len), Some(10));
        shell.blocks.unfold_all(&mut shell.term);
        assert_eq!(shell.all(), before);
        shell.blocks.stop(&mut shell.term);
        assert_eq!(shell.blocks.borders(&shell.term), [0; 0]);
    }

    /// U29: what a program holds back until its screen is whole was written before the mark after it: the border is over
    /// the prompt, not over what was held back.
    #[test]
    fn u29_a_mark_after_an_output_that_is_held_back() {
        let mut shell = Shell::new(20, 10, 100);
        shell.say("one\r\n\x1b[?2026htwo\r\n");
        shell.prompt();
        shell.say("\x1b[?2026l");
        assert_eq!(shell.all(), ["one", "two", "$"]);
        assert_eq!(shell.blocks.borders(&shell.term), [2]);
    }

    /// U29: the marks of a shell inside of a program with the whole screen are not counted, so the commands after it have
    /// their numbers; a shell that marks its outputs alone has a number for each.
    #[test]
    fn u29_the_numbers_of_the_commands() {
        let mut shell = shell(24, 100);
        shell.say("\x1b[?1049h\x1b]133;A\x07$ \x1b]133;A\x07$ \x1b[?1049l");
        shell.runs("pwd", "/\r\n");
        assert_eq!(shell.command(Which::Number(4)).as_deref(), Some("pwd"));

        let mut bare = Shell::new(20, 10, 100);
        for command in ["ls", "pwd"] {
            bare.say(&format!(
                "{command}\r\n\x1b]133;C;cmdline_url={command}\x07"
            ));
        }
        let commands: Vec<_> = bare.blocks.commands.into_iter().collect();
        let of = |number, command: &str| (number, Some(command.to_owned()));
        assert_eq!(commands, [of(1, "ls"), of(2, "pwd")]);
    }

    /// U29, REL-1: the oldest commands are forgotten, so a shell that runs for weeks takes no more memory.
    #[test]
    fn u29_the_commands_have_their_limit() {
        let mut shell = Shell::new(20, 4, 5);
        for _ in 0..COMMANDS + 3 {
            shell.say("\x1b]133;A\x07\x1b]133;C\x07");
        }
        assert_eq!(shell.blocks.commands.len(), COMMANDS);
        assert_eq!(shell.blocks.commands.keys().next(), Some(&4));
    }

    /// U29, UI-151: with no command below, the next one is the end of the output.
    #[test]
    fn u29_below_the_last_command() {
        let mut shell = Shell::new(20, 4, 100);
        shell.prompt();
        shell.say(&format!("seq 30\r\n\x1b]133;C\x07{}", numbers(1, 30)));
        shell.term.scroll_display(Scroll::Delta(10));
        assert_eq!(shell.term.grid().display_offset(), 10);
        shell.blocks.go(&mut shell.term, false);
        assert_eq!(shell.term.grid().display_offset(), 0);
    }
}
