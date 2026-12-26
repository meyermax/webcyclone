//! What the window Tests shows of a run (RN-73, RN-76, docs/decisions/0204): the rows of the tree and the lines beside it.
//! They are made again when the run or the choice of the person is another one.

use std::{collections::HashSet, rc::Rc, sync::Arc};

use webcyclone_core::test_runs::{
    Attachment, Counts, Failure, Order, Results, Row, Shows, State as Went,
};

use super::runs::{List, Phase, Run};

/// So many failed tests of a group say why, one under another.
const SAID: usize = 200;
/// So many lines of a value stand in the output; the difference has all of them.
const VALUE: usize = 12;

/// A line of the output.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The name of a test, over what it says.
    Title(String),
    Plain(Arc<str>),
    /// Why a test failed.
    Message(String),
    /// Before the lines of a value: the wanted one, the one that came.
    Expected,
    Actual,
    /// Opens the two values of a failure side by side.
    Difference(usize, usize),
    /// Makes the snapshots of a test anew.
    Snapshot(usize),
    /// Shows a file that a test left behind (R24).
    Attached(Attachment),
    Empty,
}

/// What the lines and the rows were made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MadeOf {
    run: u64,
    version: u64,
    shows: Shows,
    own: u64,
}

/// The state of the window.
#[derive(Default)]
pub struct Shown {
    /// The run that the choice is about.
    run: u64,
    pub selected: Option<usize>,
    pub closed: HashSet<usize>,
    /// The person chose a row: the end of the run does not choose another one.
    is_chosen: bool,
    /// The row that the next frame brings in sight.
    pub go: Option<usize>,
    pub rows: Rc<Vec<Row>>,
    pub lines: Rc<Vec<Line>>,
    made_of: Option<MadeOf>,
    /// Grows with every choice.
    own: u64,
    /// Grows whenever the rows or the lines are others.
    pub version: u64,
}

impl Shown {
    pub fn select(&mut self, node: Option<usize>) {
        self.is_chosen = true;
        self.choose(node);
    }

    fn choose(&mut self, node: Option<usize>) {
        if self.selected != node {
            self.selected = node;
            self.own += 1;
        }
    }

    pub fn toggle(&mut self, node: usize) {
        if !self.closed.remove(&node) {
            self.closed.insert(node);
        }
        self.own += 1;
    }

    pub fn close_all(&mut self, groups: HashSet<usize>) {
        self.closed = groups;
        self.own += 1;
    }

    pub fn row_of(&self, node: usize) -> Option<usize> {
        self.rows.iter().position(|row| row.node == node)
    }

    /// Chooses a node wherever it is: what it is in is opened, and its row comes in sight.
    pub fn show(&mut self, results: &Results, node: usize) {
        for above in results.above(node) {
            self.closed.remove(&above);
        }
        self.own += 1;
        self.select(Some(node));
        self.go = Some(node);
    }

    /// The row `by` rows from the selected one.
    pub fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1);
        let now = self.selected.and_then(|node| self.row_of(node));
        let to = now.map_or(0, |at| at.saturating_add_signed(by).min(last));
        if let Some(row) = self.rows.get(to) {
            let node = row.node;
            self.select(Some(node));
            self.go = Some(node);
        }
    }

    /// Makes the rows and the lines again when they are of something else. Whether they are others now.
    pub fn update(&mut self, list: &List, shows: Shows) -> bool {
        let Some(run) = list.shown() else {
            let was_there = self.made_of.take().is_some();
            if was_there {
                let version = self.version + 1;
                *self = Self {
                    version,
                    ..Self::default()
                };
            }
            return was_there;
        };
        if self.run != run.id {
            // The tab of another run: it is looked at from the top.
            let (own, version) = (self.own, self.version);
            *self = Self {
                run: run.id,
                own,
                version,
                ..Self::default()
            };
        }
        let mut of = MadeOf {
            run: run.id,
            version: list.version,
            shows,
            own: self.own,
        };
        if self.made_of == Some(of) {
            return false;
        }
        // The first test that failed is what the person wants to see.
        if run.is_over() && !self.is_chosen && self.selected.is_none() {
            let first = run.results.next_failed(shows, None, true);
            if let Some(first) = first {
                self.choose(Some(first));
                self.go = Some(first);
                of.own = self.own;
            }
        }
        self.made_of = Some(of);
        self.version += 1;
        self.rows = Rc::new(run.results.rows(shows, &self.closed));
        self.lines = Rc::new(lines(run, self.selected));
        true
    }
}

/// The lines beside the tree: what a test says, what the failed ones of a group say; without a choice what the program
/// wrote.
fn lines(run: &Run, selected: Option<usize>) -> Vec<Line> {
    let results = &run.results;
    let Some((at, node)) = selected.and_then(|at| Some((at, results.node(at)?))) else {
        let of_the_run = results.failures.iter().flat_map(|failure| {
            let mut lines = Vec::new();
            say(&mut lines, None, failure);
            lines
        });
        let written = run.output.lines.iter().cloned().map(Line::Plain);
        return of_the_run.chain(written).collect();
    };
    let mut lines = Vec::new();
    let mut failed = Vec::new();
    gather(results, at, &mut failed);
    for (place, of) in failed.iter().take(SAID).enumerate() {
        let Some(test) = results.node(*of) else {
            continue;
        };
        if *of != at {
            if place > 0 {
                lines.push(Line::Empty);
            }
            lines.push(Line::Title(name_of(test)));
        }
        for (number, failure) in test.failures.iter().enumerate() {
            say(&mut lines, Some((*of, number)), failure);
        }
        if is_about_a_snapshot(test.snapshots, &test.failures) {
            lines.push(Line::Snapshot(*of));
        }
    }
    if !node.attachments.is_empty() {
        if !lines.is_empty() {
            lines.push(Line::Empty);
        }
        lines.extend(node.attachments.iter().cloned().map(Line::Attached));
    }
    if !node.output.is_empty() {
        if !lines.is_empty() {
            lines.push(Line::Empty);
        }
        lines.extend(node.output.lines().map(|line| Line::Plain(line.into())));
    }
    lines
}

/// The nodes with words of their own about a failure, from a node down.
fn gather(results: &Results, at: usize, failed: &mut Vec<usize>) {
    let Some(node) = results.node(at) else {
        return;
    };
    if !node.failures.is_empty() && results.state(at) == Went::Failed {
        failed.push(at);
    }
    for child in &node.children {
        gather(results, *child, failed);
    }
}

fn name_of(node: &webcyclone_core::test_runs::results::Node) -> String {
    match node.names.is_empty() {
        true => {
            let name = node.file.file_name();
            name.map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        }
        false => node.names.join(" › "),
    }
}

/// The message, the values and the stack of a failure. `of`: the node and the number of the failure, for the difference.
fn say(lines: &mut Vec<Line>, of: Option<(usize, usize)>, failure: &Failure) {
    let message = failure.message.trim_end();
    lines.extend(message.lines().map(|line| Line::Message(line.to_owned())));
    if let Some(values) = &failure.values {
        for (title, value) in [
            (Line::Expected, &values.expected),
            (Line::Actual, &values.actual),
        ] {
            lines.push(title);
            let shown = value.lines().take(VALUE);
            lines.extend(shown.map(|line| Line::Plain(format!("  {line}").into())));
            if value.lines().nth(VALUE).is_some() {
                lines.push(Line::Plain("  …".into()));
            }
        }
        if let Some((node, number)) = of {
            lines.push(Line::Difference(node, number));
        }
    }
    // A stack begins with the message once more.
    let is_a_frame = |line: &&str| {
        let line = line.trim_start();
        line.starts_with("at ") || line.starts_with('❯')
    };
    let frames = failure.stack.lines().skip_while(|line| !is_a_frame(line));
    lines.extend(frames.map(|line| Line::Plain(line.into())));
}

/// Whether a test failed because its snapshot is an old one, or there is none.
pub fn is_about_a_snapshot(count: u32, failures: &[Failure]) -> bool {
    let is_said = |failure: &Failure| {
        let message = failure.message.to_lowercase();
        message.contains("snapshot")
    };
    count > 0 || failures.iter().any(is_said)
}

/// How a run goes, for the words over the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    Running(Counts),
    Over(Counts),
    Stopped(Counts),
    /// The program ended and told of no tests.
    Nothing(Option<i32>),
}

pub fn status_of(run: &Run) -> Status {
    let counts = run.results.counts(None);
    match run.phase {
        Phase::Starting => Status::Starting,
        Phase::Running => Status::Running(counts),
        Phase::Over(_) if run.is_stopped => Status::Stopped(counts),
        Phase::Over(code) if counts.all() == 0 => Status::Nothing(code),
        Phase::Over(_) => Status::Over(counts),
    }
}

/// The order that a setting names.
pub fn order_of(word: &str) -> Order {
    match word {
        super::plugin::BY_NAME => Order::Name,
        super::plugin::BY_DURATION => Order::Duration,
        _ => Order::Run,
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::test_runs::Values;

    use super::*;

    /// RN-76: a failure says its message once, its values with their difference, and its frames.
    #[test]
    fn r14_rn76_the_lines_of_a_failure() {
        let failure = Failure {
            message: "no\nway".into(),
            stack: "Error: no\nway\n    at a (/p/a.ts:1:2)\n    at b (/p/b.ts:3:4)".into(),
            values: Some(Values {
                expected: "1".into(),
                actual: (0..20).map(|line| format!("{line}\n")).collect(),
            }),
        };
        let mut lines = Vec::new();
        say(&mut lines, Some((3, 0)), &failure);
        let plain = |line: &str| Line::Plain(line.into());
        assert_eq!(
            lines[..5],
            [
                Line::Message("no".into()),
                Line::Message("way".into()),
                Line::Expected,
                plain("  1"),
                Line::Actual,
            ]
        );
        assert_eq!(
            lines[17..],
            [
                plain("  …"),
                Line::Difference(3, 0),
                plain("    at a (/p/a.ts:1:2)"),
                plain("    at b (/p/b.ts:3:4)"),
            ]
        );
    }

    /// RN-78: which failures an update of the snapshots takes away.
    #[test]
    fn r23_rn78_a_failure_about_a_snapshot() {
        let of = |message: &str| {
            let failure = Failure {
                message: message.into(),
                ..Failure::default()
            };
            is_about_a_snapshot(0, &[failure])
        };
        assert!(of("Snapshot `Shop 1` mismatched") && !of("expected 1 to be 2"));
        assert!(is_about_a_snapshot(1, &[]));
    }
}
