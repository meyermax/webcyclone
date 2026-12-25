//! The search in the output of a tab (U4, UI-144, docs/decisions/0190): the whole scrollback and the screen, line by line
//! as the program wrote them — the rows a long line was wrapped into are one line. The task that parses looks through the
//! output, never a frame; a frame only marks what is found on the rows it draws.
//!
//! The match in front is the selection of the model: it goes with its lines while the program writes on, and Copy copies
//! it.

use std::time::{Duration, Instant};

use alacritty_terminal::{
    event::EventListener,
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{Term, cell::Flags},
};
use regex::{Regex, RegexBuilder};

/// More matches than these are not counted: the oldest ones of a letter that is everywhere are not found.
pub const LIMIT: usize = 10_000;
/// While the program writes on, its output is looked through again so often at most.
pub const INTERVAL: Duration = Duration::from_millis(250);
/// A look takes a fifth of the time of the task that parses at most.
const SHARE: u32 = 4;
/// The rows at the top of the screen that the bar of the search covers: a match under them is not in sight.
const COVERED: i32 = 2;

/// What is looked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
}

/// What the bar of the search says: how many matches there are and which one is in front, from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub matches: usize,
    /// There are more than [`LIMIT`].
    pub is_cut: bool,
    pub current: Option<usize>,
}

/// The first and the last cell of a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Match {
    start: Point,
    end: Point,
}

/// A line as the program wrote it: the text of its rows and the cell of each byte.
#[derive(Default)]
struct Written {
    text: String,
    cells: Vec<Point>,
}

impl Written {
    fn push<T>(&mut self, term: &Term<T>, line: Line) {
        let row = &term.grid()[line];
        for column in 0..term.columns() {
            let cell = &row[Column(column)];
            let spacers = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
            if cell.flags.intersects(spacers) {
                continue;
            }
            self.text.push(cell.c);
            let point = Point::new(line, Column(column));
            self.cells
                .extend(std::iter::repeat_n(point, cell.c.len_utf8()));
        }
    }

    /// The matches in the line, without the blank cells after its end.
    fn matches<T>(&self, term: &Term<T>, regex: &Regex) -> Vec<Match> {
        let text = self.text.trim_end();
        let found = regex.find_iter(text).filter(|found| !found.is_empty());
        let found = found.map(|found| {
            let mut end = self.cells[found.end() - 1];
            // A wide character has two cells.
            let cell = &term.grid()[end.line][end.column];
            if cell.flags.contains(Flags::WIDE_CHAR) {
                end.column = Column((end.column.0 + 1).min(term.columns() - 1));
            }
            Match {
                start: self.cells[found.start()],
                end,
            }
        });
        found.collect()
    }
}

fn top<T>(term: &Term<T>) -> Line {
    Line(-(term.grid().history_size() as i32))
}

fn bottom<T>(term: &Term<T>) -> Line {
    Line(term.screen_lines() as i32 - 1)
}

/// Whether the line goes on in the next row.
fn wraps<T>(term: &Term<T>, line: Line) -> bool {
    let last = Column(term.columns() - 1);
    term.grid()[line][last].flags.contains(Flags::WRAPLINE)
}

/// The search of a tab, while its bar is open.
pub struct Search {
    regex: Regex,
    matches: Vec<Match>,
    is_cut: bool,
    current: Option<usize>,
    /// The output changed since it was looked through.
    is_stale: bool,
    looked: Option<Instant>,
    /// How long the output waits after a look: a long one is looked through seldom, so that the program is not held up.
    interval: Duration,
}

impl Search {
    /// `None` when there is nothing to look for.
    pub fn new(query: &Query) -> Option<Self> {
        if query.text.is_empty() {
            return None;
        }
        // An escaped text is refused only when it is longer than a program for it may be.
        let regex = RegexBuilder::new(&regex::escape(&query.text))
            .case_insensitive(!query.match_case)
            .build();
        Some(Self {
            regex: regex.ok()?,
            matches: Vec::new(),
            is_cut: false,
            current: None,
            is_stale: true,
            looked: None,
            interval: INTERVAL,
        })
    }

    /// The program wrote something, or the lines went elsewhere.
    pub fn outdate(&mut self) {
        self.is_stale = true;
    }

    /// How long the output waits to be looked through again; `None`: it was already.
    pub fn is_due_in(&self) -> Option<Duration> {
        let looked = self.looked.map_or(self.interval, |looked| looked.elapsed());
        self.is_stale.then(|| self.interval.saturating_sub(looked))
    }

    pub fn count(&self) -> Count {
        Count {
            matches: self.matches.len(),
            is_cut: self.is_cut,
            current: self.current,
        }
    }

    /// Looks through the whole output, if it changed: from its end, where the newest matches are.
    pub fn look<T: EventListener>(&mut self, term: &Term<T>) {
        if self.is_stale {
            let started = Instant::now();
            self.matches.clear();
            self.is_cut = false;
            let (top, mut last) = (top(term), bottom(term));
            while last >= top {
                let mut first = last;
                while first > top && wraps(term, first - 1usize) {
                    first -= 1usize;
                }
                let mut written = Written::default();
                let mut line = first;
                while line <= last {
                    written.push(term, line);
                    line += 1usize;
                }
                self.matches
                    .extend(written.matches(term, &self.regex).into_iter().rev());
                if self.matches.len() > LIMIT {
                    self.matches.truncate(LIMIT);
                    self.is_cut = true;
                    break;
                }
                last = first - 1usize;
            }
            self.matches.reverse();
            self.is_stale = false;
            self.looked = Some(Instant::now());
            self.interval = INTERVAL.max(started.elapsed() * SHARE);
        }
        self.follow(term);
    }

    /// Which match is selected now.
    fn follow<T: EventListener>(&mut self, term: &Term<T>) {
        if self.is_stale {
            return;
        }
        let range = term.selection.as_ref().and_then(|it| it.to_range(term));
        self.current = range.and_then(|range| {
            let at = self
                .matches
                .binary_search_by_key(&range.start, |it| it.start);
            at.ok().filter(|&at| self.matches[at].end == range.end)
        });
    }

    /// Selects the match a new query is about: the one where the selection begins or the last one before it — without a
    /// selection, the last one in sight or above.
    pub fn select_the_nearest<T: EventListener>(&mut self, term: &mut Term<T>) {
        self.look(term);
        let from = match term.selection.as_ref().and_then(|it| it.to_range(term)) {
            Some(range) => range.start,
            None => in_sight(term).1,
        };
        let before = self.matches.partition_point(|it| it.start <= from);
        match self.matches.len() {
            // What was selected is the match of the query before.
            0 => {
                term.selection = None;
                self.current = None;
            }
            _ => self.select(term, before.saturating_sub(1)),
        }
    }

    /// Selects the next or the previous match, round.
    pub fn step<T: EventListener>(&mut self, term: &mut Term<T>, is_forward: bool) {
        self.look(term);
        if self.matches.is_empty() {
            return;
        }
        let range = term.selection.as_ref().and_then(|it| it.to_range(term));
        let (first, last) = in_sight(term);
        let at = match (is_forward, range) {
            (true, Some(range)) => self.matches.partition_point(|it| it.start <= range.start),
            (true, None) => self.matches.partition_point(|it| it.start < first),
            (false, Some(range)) => self.matches.partition_point(|it| it.start < range.start),
            (false, None) => self.matches.partition_point(|it| it.start <= last),
        };
        let count = self.matches.len();
        let at = match is_forward {
            true => at % count,
            false => (at + count - 1) % count,
        };
        self.select(term, at);
    }

    fn select<T: EventListener>(&mut self, term: &mut Term<T>, at: usize) {
        let Match { start, end } = self.matches[at];
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        term.selection = Some(selection);
        self.current = Some(at);
        // In the middle of the screen, unless it is in sight.
        let offset = term.grid().display_offset() as i32;
        let lines = term.screen_lines() as i32;
        let row = start.line.0 + offset;
        if row < COVERED.min(lines / 2) || row >= lines {
            let wanted = lines / 2 - start.line.0;
            let wanted = wanted.clamp(0, term.grid().history_size() as i32);
            term.scroll_display(Scroll::Delta(wanted - offset));
        }
    }

    /// The matches in the rows on the screen: the row, its first column and the one after its last. The lines are looked
    /// through as they are now, whatever [`Search::look`] saw.
    pub fn on_the_screen<T: EventListener>(
        &mut self,
        term: &Term<T>,
    ) -> Vec<(usize, usize, usize)> {
        self.follow(term);
        let (first, last) = in_sight(term);
        let mut line = first.line;
        // A line that is longer than the screen is looked through from a screen above it.
        let least = (line - term.screen_lines()).max(top(term));
        while line > least && wraps(term, line - 1usize) {
            line -= 1usize;
        }
        let mut found = Vec::new();
        while line <= last.line {
            let mut written = Written::default();
            loop {
                written.push(term, line);
                line += 1usize;
                if line > last.line || !wraps(term, line - 1usize) {
                    break;
                }
            }
            // The rest of a match that goes on under the screen.
            if line > last.line && line <= bottom(term) && wraps(term, line - 1usize) {
                written.push(term, line);
            }
            found.extend(written.matches(term, &self.regex));
        }
        let mut cells = Vec::new();
        for Match { start, end } in found {
            let mut line = start.line.max(first.line);
            while line <= end.line.min(last.line) {
                let from = if line == start.line {
                    start.column.0
                } else {
                    0
                };
                let to = match line == end.line {
                    true => end.column.0 + 1,
                    false => term.columns(),
                };
                cells.push(((line.0 - first.line.0) as usize, from, to));
                line += 1usize;
            }
        }
        cells
    }
}

/// The first and the last cell on the screen.
fn in_sight<T>(term: &Term<T>) -> (Point, Point) {
    let first = Line(-(term.grid().display_offset() as i32));
    let last = first + (term.screen_lines() - 1);
    (
        Point::new(first, Column(0)),
        Point::new(last, Column(term.columns() - 1)),
    )
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::{
        event::VoidListener,
        term::Config,
        vte::ansi::{Processor, StdSyncHandler},
    };

    use super::*;
    use crate::session::GridSize;

    struct Tab {
        term: Term<VoidListener>,
        parser: Processor<StdSyncHandler>,
    }

    impl Tab {
        /// A screen of four rows with ten cells, and what a program wrote to it.
        fn new(output: &str) -> Self {
            let size = GridSize {
                columns: 10,
                lines: 4,
            };
            let mut tab = Self {
                term: Term::new(Config::default(), &size, VoidListener),
                parser: Processor::new(),
            };
            tab.says(output);
            tab
        }

        fn says(&mut self, output: &str) {
            self.parser.advance(&mut self.term, output.as_bytes());
        }

        /// The text that is selected, and the first row on the screen.
        fn at(&self) -> (String, String) {
            let selected = self.term.selection_to_string().unwrap_or_default();
            let first = in_sight(&self.term).0;
            let mut row = Written::default();
            row.push(&self.term, first.line);
            (selected, row.text.trim_end().to_owned())
        }
    }

    fn of(text: &str) -> Search {
        search_with(text, false)
    }

    fn search_with(text: &str, match_case: bool) -> Search {
        let query = Query {
            text: text.to_owned(),
            match_case,
        };
        Search::new(&query).unwrap()
    }

    fn numbered(search: &Search) -> (Option<usize>, usize) {
        let count = search.count();
        (count.current, count.matches)
    }

    fn lines(count: usize) -> String {
        let lines = (1..=count).map(|line| format!("line {line}"));
        lines.collect::<Vec<_>>().join("\r\n")
    }

    /// UI-144: the whole scrollback is looked through; the last match in sight is first, the ones after and before it go
    /// round; a match out of sight comes to the middle of the screen.
    #[test]
    fn u4_ui144_the_matches_go_round() {
        let mut tab = Tab::new(&lines(12));
        let mut search = of("LINE 1");
        search.select_the_nearest(&mut tab.term);
        // 1, 10, 11 and 12.
        assert_eq!(numbered(&search), (Some(3), 4));
        assert_eq!(tab.at(), ("line 1".into(), "line 9".into()));
        search.step(&mut tab.term, true);
        assert_eq!(numbered(&search), (Some(0), 4));
        assert_eq!(tab.at(), ("line 1".into(), "line 1".into()));
        search.step(&mut tab.term, true);
        assert_eq!(numbered(&search), (Some(1), 4));
        assert_eq!(tab.at(), ("line 1".into(), "line 8".into()));
        search.step(&mut tab.term, false);
        search.step(&mut tab.term, false);
        assert_eq!(numbered(&search), (Some(3), 4));
        // In sight already, so nothing scrolls; the bar covers the first two rows.
        tab.term.scroll_display(Scroll::Bottom);
        tab.term.scroll_display(Scroll::Delta(1));
        search.step(&mut tab.term, false);
        assert_eq!(numbered(&search), (Some(2), 4));
        assert_eq!(tab.at().1, "line 8");
        tab.term.scroll_display(Scroll::Bottom);
        search.step(&mut tab.term, false);
        assert_eq!(numbered(&search), (Some(1), 4));
        assert_eq!(tab.at().1, "line 8");
    }

    /// UI-144: without a match in front the next one is looked for from the top of what is in sight, the previous one
    /// from its end.
    #[test]
    fn u4_ui144_the_first_step_is_from_what_is_in_sight() {
        let mut tab = Tab::new(&lines(12));
        let mut search = of("line");
        tab.term.scroll_display(Scroll::Delta(4));
        search.look(&tab.term);
        assert_eq!(numbered(&search), (None, 12));
        search.step(&mut tab.term, true);
        assert_eq!(search.count().current, Some(4), "line 5");
        tab.term.selection = None;
        tab.term.scroll_display(Scroll::Bottom);
        tab.term.scroll_display(Scroll::Delta(4));
        search.step(&mut tab.term, false);
        assert_eq!(search.count().current, Some(7), "line 8");
        // Of a text that is typed letter by letter the match stays, and one that is no more goes to the one before.
        let mut longer = of("line 8");
        longer.select_the_nearest(&mut tab.term);
        assert_eq!(numbered(&longer), (Some(0), 1));
        let mut other = of("e 7");
        other.select_the_nearest(&mut tab.term);
        assert_eq!(tab.at().0, "e 7");
        let mut missing = of("line 77");
        missing.select_the_nearest(&mut tab.term);
        assert_eq!(numbered(&missing), (None, 0));
        assert_eq!(tab.at().0, "", "what the search selected is no match now");
        missing.step(&mut tab.term, true);
        assert_eq!(numbered(&missing), (None, 0));
    }

    /// UI-144: capital letters, the characters of expressions, a long line in several rows, wide characters; the blanks
    /// after a line are not its text.
    #[test]
    fn u4_ui144_what_is_a_match() {
        let tab = Tab::new("One one ONE\r\n1+1 .*\r\nnumbers 漢字x\r\nab  ");
        let count = |text: &str, match_case: bool| {
            let mut search = search_with(text, match_case);
            search.look(&tab.term);
            search.count().matches
        };
        assert_eq!(count("one", false), 3);
        assert_eq!(count("one", true), 1);
        assert_eq!(count("1+1", false), 1);
        assert_eq!(count(".*", false), 1);
        assert_eq!(count("e one", true), 1);
        // «ONE» and «漢字» go on in the next row.
        assert_eq!(count("e ONE", true), 1);
        assert_eq!(count("字x", false), 1);
        assert_eq!(count("ab ", false), 0);
        assert!(Search::new(&Query::default()).is_none());
    }

    /// UI-144: the cells of the matches on the screen: a match in two rows, a wide character with both of its cells, and
    /// only the part in sight.
    #[test]
    fn u4_ui144_the_cells_on_the_screen() {
        let mut tab = Tab::new("needle one two needle\r\n漢字漢\r\n");
        let mut search = of("two");
        // «needle one» «␣two needl» «e»: the first row is above the screen.
        assert_eq!(search.on_the_screen(&tab.term), [(0, 1, 4)]);
        let mut search = of("needle");
        assert_eq!(search.on_the_screen(&tab.term), [(0, 5, 10), (1, 0, 1)]);
        let mut search = of("字");
        assert_eq!(search.on_the_screen(&tab.term), [(2, 2, 4)]);
        let mut search = of("one two");
        assert_eq!(search.on_the_screen(&tab.term), [(0, 0, 4)]);
        tab.term.scroll_display(Scroll::Top);
        assert_eq!(search.on_the_screen(&tab.term), [(0, 7, 10), (1, 0, 4)]);
        // The line goes on under the screen.
        let mut tab = Tab::new("1\r\n2\r\n3\r\none two needle");
        tab.term.scroll_display(Scroll::Top);
        assert_eq!(of("needle").on_the_screen(&tab.term), [(3, 8, 10)]);
    }

    /// UI-144, AR-4: the match in front goes with its line while the program writes on; the output is looked through
    /// again after a while only.
    #[test]
    fn u4_ui144_the_search_goes_on_with_the_output() {
        let mut tab = Tab::new(&lines(5));
        let mut search = of("line");
        assert_eq!(search.is_due_in(), Some(Duration::ZERO));
        search.select_the_nearest(&mut tab.term);
        assert_eq!(search.is_due_in(), None);
        tab.says("\r\nline 6\r\nline 7");
        search.outdate();
        let wait = search.is_due_in().unwrap();
        assert!(!wait.is_zero() && wait <= INTERVAL, "{wait:?}");
        // The lines moved: the count is the one from before until the output is looked through.
        search.on_the_screen(&tab.term);
        assert_eq!(numbered(&search), (Some(4), 5));
        search.look(&tab.term);
        assert_eq!(numbered(&search), (Some(4), 7));
        assert_eq!(tab.at(), ("line".into(), "line 4".into()));
        // A selection that begins as a match does and is longer is the person's own.
        let mut own = tab.term.selection.clone().unwrap();
        let end = own.to_range(&tab.term).unwrap().end;
        own.update(Point::new(end.line, end.column + 1), Side::Right);
        tab.term.selection = Some(own);
        search.on_the_screen(&tab.term);
        assert_eq!(numbered(&search), (None, 7));
        tab.term.selection = None;
        search.on_the_screen(&tab.term);
        assert_eq!(numbered(&search), (None, 7));
    }

    /// AR-4: of a letter that is everywhere the newest matches are counted.
    #[test]
    fn u4_ui144_there_is_a_limit() {
        let row = "aaaaaaaaaa";
        let mut tab = Tab::new(&format!("b\r\n{}", row.repeat(LIMIT / 10 + 1)));
        let mut search = of("a");
        search.select_the_nearest(&mut tab.term);
        let count = search.count();
        assert!(count.is_cut);
        assert_eq!((count.current, count.matches), (Some(LIMIT - 1), LIMIT));
        let mut search = of("b");
        search.look(&tab.term);
        assert!(!search.count().is_cut);
        assert_eq!(numbered(&search), (None, 1));
    }
}
