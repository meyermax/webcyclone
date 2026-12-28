//! The tree of the tests of a run (R14, docs/decisions/0204): the files, the suites in them and the tests, with how each
//! went. It grows with the events of the run; the window draws its rows.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use super::{
    events::{About, Attachment, Event, Failure, State},
    frameworks::Chosen,
    source::Part,
};

/// A file, a suite or a test.
#[derive(Clone, Debug)]
pub struct Node {
    pub file: PathBuf,
    /// Empty for a file.
    pub names: Vec<String>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// What was said of it itself; a suite may have nothing but its tests.
    state: Option<State>,
    milliseconds: Option<f64>,
    pub line: Option<u32>,
    pub failures: Vec<Failure>,
    pub output: String,
    pub attachments: Vec<Attachment>,
    pub snapshots: u32,
}

impl Node {
    pub fn is_file(&self) -> bool {
        self.names.is_empty()
    }

    /// Whether other tests are in it.
    pub fn is_group(&self) -> bool {
        self.is_file() || !self.children.is_empty()
    }
}

/// How many tests went how.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub stopped: usize,
    pub running: usize,
}

impl Counts {
    pub fn all(self) -> usize {
        self.passed + self.failed + self.ignored + self.stopped + self.running
    }
}

/// How the rows stand under each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Order {
    /// As they ran.
    #[default]
    Run,
    Name,
    /// The longest first.
    Duration,
}

/// What of the tree is shown (RN-73).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shows {
    pub passed: bool,
    pub ignored: bool,
    pub order: Order,
}

impl Default for Shows {
    fn default() -> Self {
        Self {
            passed: true,
            ignored: true,
            order: Order::Run,
        }
    }
}

/// A row of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: usize,
    pub depth: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Results {
    nodes: Vec<Node>,
    files: Vec<usize>,
    /// The last node of a name: two tests may have one.
    by_name: HashMap<(PathBuf, Vec<String>), usize>,
    /// What went wrong outside of the tests.
    pub failures: Vec<Failure>,
    is_over: bool,
}

impl Results {
    pub fn node(&self, at: usize) -> Option<&Node> {
        self.nodes.get(at)
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// Takes what the reporter said.
    pub fn take(&mut self, event: Event) {
        let at = match event.about {
            About::End => {
                self.failures.extend(event.failures);
                return;
            }
            About::File => self.place(&event.file, &[]),
            About::Suite | About::Test if event.names.is_empty() => return,
            About::Suite | About::Test => self.place(&event.file, &event.names),
        };
        let has_ended = |state: Option<State>| state.is_some_and(|state| state != State::Running);
        // Another test of the same name: neither may hide how the other one went.
        let is_another = event.about == About::Test
            && !event.is_again
            && has_ended(self.nodes[at].state)
            && self.nodes[at].children.is_empty();
        let at = match is_another {
            true => {
                let parent = self.nodes[at].parent;
                self.add(event.file, event.names, parent)
            }
            false => at,
        };
        let node = &mut self.nodes[at];
        if event.is_again || event.state == State::Running {
            node.failures.clear();
        }
        node.state = Some(event.state);
        node.milliseconds = event.milliseconds.or(node.milliseconds);
        node.line = event.line.or(node.line);
        if !event.failures.is_empty() {
            node.failures = event.failures;
        }
        if !event.output.is_empty() {
            node.output = event.output;
        }
        if !event.attachments.is_empty() || event.is_again {
            node.attachments = event.attachments;
        }
        node.snapshots = event.snapshots;
    }

    /// The run is over: what still ran did not end.
    pub fn end(&mut self) {
        self.is_over = true;
        for node in &mut self.nodes {
            if node.state == Some(State::Running) {
                node.state = Some(State::Stopped);
            }
        }
    }

    /// The node of a name, with the ones it is in.
    fn place(&mut self, file: &Path, names: &[String]) -> usize {
        let key = (file.to_owned(), names.to_vec());
        if let Some(at) = self.by_name.get(&key) {
            return *at;
        }
        let parent = names.split_last().map(|(_, above)| self.place(file, above));
        self.add(key.0, key.1, parent)
    }

    fn add(&mut self, file: PathBuf, names: Vec<String>, parent: Option<usize>) -> usize {
        let at = self.nodes.len();
        self.by_name.insert((file.clone(), names.clone()), at);
        self.nodes.push(Node {
            file,
            names,
            parent,
            children: Vec::new(),
            state: None,
            milliseconds: None,
            line: None,
            failures: Vec::new(),
            output: String::new(),
            attachments: Vec::new(),
            snapshots: 0,
        });
        match parent {
            Some(parent) => self.nodes[parent].children.push(at),
            None => self.files.push(at),
        }
        at
    }

    /// How a node went: a group by what is in it, and by what was said of it itself.
    pub fn state(&self, at: usize) -> State {
        let node = &self.nodes[at];
        let own = node.state.filter(|own| match node.children.is_empty() {
            true => true,
            // A group that is over is what its tests are.
            false => matches!(own, State::Failed | State::Running),
        });
        let below = node.children.iter().map(|child| self.state(*child));
        let nothing = match self.is_over {
            true => State::Stopped,
            false => State::Running,
        };
        below.chain(own).reduce(worse).unwrap_or(nothing)
    }

    /// How long a node took; `None`: it is not known yet.
    pub fn milliseconds(&self, at: usize) -> Option<f64> {
        let node = &self.nodes[at];
        node.milliseconds.or_else(|| {
            let below = node.children.iter();
            below
                .filter_map(|child| self.milliseconds(*child))
                .reduce(|one, other| one + other)
        })
    }

    /// The tests in a node, or all of them; a file that did not begin is one that failed.
    pub fn counts(&self, of: Option<usize>) -> Counts {
        let mut counts = Counts::default();
        let mut left: Vec<usize> = match of {
            Some(at) => vec![at],
            None => self.files.clone(),
        };
        while let Some(at) = left.pop() {
            let node = &self.nodes[at];
            if !node.children.is_empty() {
                left.extend(&node.children);
                continue;
            }
            let state = self.state(at);
            if node.is_file() && state != State::Failed {
                continue;
            }
            *match state {
                State::Running => &mut counts.running,
                State::Passed => &mut counts.passed,
                State::Failed => &mut counts.failed,
                State::Skipped | State::Todo => &mut counts.ignored,
                State::Stopped => &mut counts.stopped,
            } += 1;
        }
        counts
    }

    /// The time of all the files together.
    pub fn whole_time(&self) -> f64 {
        let files = self.files.iter();
        files.filter_map(|file| self.milliseconds(*file)).sum()
    }

    /// The rows from the top: without the groups the person closed, and without what the person does not want to see.
    pub fn rows(&self, shows: Shows, closed: &HashSet<usize>) -> Vec<Row> {
        let mut rows = Vec::new();
        self.add_rows(&self.files, 0, shows, Some(closed), &mut rows);
        rows
    }

    fn add_rows(
        &self,
        nodes: &[usize],
        depth: usize,
        shows: Shows,
        closed: Option<&HashSet<usize>>,
        rows: &mut Vec<Row>,
    ) {
        let is_shown = |at: &usize| match self.state(*at) {
            State::Passed => shows.passed,
            State::Skipped | State::Todo => shows.ignored,
            _ => true,
        };
        let mut nodes: Vec<usize> = nodes.iter().copied().filter(is_shown).collect();
        match shows.order {
            Order::Run => {}
            Order::Name => nodes.sort_by(|one, other| {
                let name = |at: usize| (&self.nodes[at].names, &self.nodes[at].file);
                name(*one).cmp(&name(*other))
            }),
            Order::Duration => nodes.sort_by(|one, other| {
                let time = |at: usize| self.milliseconds(at).unwrap_or(0.);
                let longer = time(*other).partial_cmp(&time(*one));
                longer.unwrap_or(Ordering::Equal)
            }),
        }
        for node in nodes {
            rows.push(Row { node, depth });
            if closed.is_none_or(|closed| !closed.contains(&node)) {
                self.add_rows(&self.nodes[node].children, depth + 1, shows, closed, rows);
            }
        }
    }

    /// The groups, for the button that closes all of them.
    pub fn groups(&self) -> HashSet<usize> {
        let all = self.nodes.iter().enumerate();
        let groups = all.filter(|(_, node)| !node.children.is_empty());
        groups.map(|(at, _)| at).collect()
    }

    /// The tests that failed, in the order of the rows, whatever is closed.
    pub fn failed(&self, shows: Shows) -> Vec<usize> {
        let mut rows = Vec::new();
        self.add_rows(&self.files, 0, shows, None, &mut rows);
        let failed = rows
            .into_iter()
            .map(|row| row.node)
            .filter(|at| self.nodes[*at].children.is_empty() && self.state(*at) == State::Failed);
        failed.collect()
    }

    /// The failed test after a node, or before it; round.
    pub fn next_failed(&self, shows: Shows, from: Option<usize>, forward: bool) -> Option<usize> {
        let mut rows = Vec::new();
        self.add_rows(&self.files, 0, shows, None, &mut rows);
        let place = |at: usize| rows.iter().position(|row| row.node == at);
        let from = from.and_then(place);
        let failed: Vec<(usize, usize)> = self
            .failed(shows)
            .into_iter()
            .filter_map(|at| Some((place(at)?, at)))
            .collect();
        let next = match (from, forward) {
            (Some(from), true) => failed.iter().find(|(place, _)| *place > from),
            (Some(from), false) => failed.iter().rev().find(|(place, _)| *place < from),
            (None, _) => None,
        };
        let next = next.or(match forward {
            true => failed.first(),
            false => failed.last(),
        });
        next.map(|(_, at)| *at)
    }

    /// The nodes as what a run asks for: a file that did not begin is asked for whole.
    pub fn chosen(&self, nodes: &[usize]) -> Vec<Chosen> {
        let nodes = nodes.iter().filter_map(|at| self.nodes.get(*at));
        let chosen = nodes.map(|node| Chosen {
            file: node.file.clone(),
            names: node.names.clone(),
            line: node.line,
        });
        chosen.collect()
    }

    /// How the tests of a name in the text of a file went; `None`: none of them ran.
    pub fn state_of(&self, file: &Path, names: &[Vec<Part>]) -> Option<State> {
        let there = self.nodes.iter().enumerate().filter(|(_, node)| {
            node.names.len() >= names.len() && node.file == file && ends_with(&node.names, names)
        });
        there.map(|(at, _)| self.state(at)).reduce(worse)
    }

    /// The first node of a name in the text of a file.
    pub fn find(&self, file: &Path, names: &[Vec<Part>]) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| node.file == file && ends_with(&node.names, names))
    }

    /// The nodes that a node is in, the outermost first.
    pub fn above(&self, at: usize) -> Vec<usize> {
        let mut above = Vec::new();
        let mut next = self.nodes.get(at).and_then(|node| node.parent);
        while let Some(at) = next {
            above.push(at);
            next = self.nodes[at].parent;
        }
        above.reverse();
        above
    }
}

/// Whether the names of a node are these; the browser of Playwright may stand before them.
fn ends_with(names: &[String], parts: &[Vec<Part>]) -> bool {
    let Some(more) = names.len().checked_sub(parts.len()) else {
        return false;
    };
    let has_only_a_browser = match &names[..more] {
        [] => true,
        [browser] => browser.starts_with('[') && browser.ends_with(']'),
        _ => false,
    };
    let mut pairs = names[more..].iter().zip(parts);
    has_only_a_browser && pairs.all(|(name, parts)| is_named(name, parts))
}

/// Whether a name is one that a text of the source gives.
fn is_named(name: &str, parts: &[Part]) -> bool {
    match parts {
        [] => name.is_empty(),
        [Part::Text(text), rest @ ..] => match name.strip_prefix(text.as_str()) {
            Some(after) => is_named(after, rest),
            None => false,
        },
        [Part::Any] => true,
        [Part::Any, rest @ ..] => {
            let mut places = name.char_indices().map(|(at, _)| at).chain([name.len()]);
            places.any(|at| is_named(&name[at..], rest))
        }
    }
}

/// Of two states the one a group of both has.
fn worse(one: State, other: State) -> State {
    let weight = |state: State| match state {
        State::Running => 5,
        State::Failed => 4,
        State::Stopped => 3,
        State::Passed => 2,
        State::Skipped => 1,
        State::Todo => 0,
    };
    match weight(one) >= weight(other) {
        true => one,
        false => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_runs::events;

    fn take(results: &mut Results, is: &str, names: &[&str], state: &str, more: &str) {
        let names = serde_json::to_string(names).unwrap();
        let line =
            format!(r#"{{"is":"{is}","file":"/p/a.ts","names":{names},"state":"{state}"{more}}}"#);
        results.take(events::read(&line).unwrap());
    }

    /// The rows as the window has them: the depth, the name, how it went.
    fn shown(results: &Results, shows: Shows) -> Vec<String> {
        let rows = results.rows(shows, &HashSet::new());
        let rows = rows.iter().map(|row| {
            let node = results.node(row.node).unwrap();
            let name = node.names.last().map_or("a.ts", String::as_str);
            let depth = "  ".repeat(row.depth);
            format!("{depth}{name} {:?}", results.state(row.node))
        });
        rows.collect()
    }

    fn a_run() -> Results {
        let mut results = Results::default();
        take(&mut results, "file", &[], "running", "");
        take(
            &mut results,
            "test",
            &["Shop", "adds"],
            "passed",
            r#","ms":30"#,
        );
        take(
            &mut results,
            "test",
            &["Shop", "fails"],
            "failed",
            r#","ms":5,"line":7,"failures":[{"message":"no"}]"#,
        );
        take(&mut results, "test", &["Shop", "later"], "skipped", "");
        take(&mut results, "test", &["alone"], "running", "");
        results
    }

    /// RN-73: a file that its reporter calls passed is what its tests are.
    #[test]
    fn r14_rn73_a_file_of_skipped_tests_is_skipped() {
        let mut results = Results::default();
        take(&mut results, "file", &[], "running", "");
        take(&mut results, "test", &["later"], "skipped", "");
        take(&mut results, "file", &[], "passed", "");
        assert_eq!(
            shown(&results, Shows::default()),
            ["a.ts Skipped", "  later Skipped"]
        );
    }

    /// RN-73: a suite and a file go as what is in them; a filter leaves rows out, an order moves them; what still ran when
    /// the run ended was stopped.
    #[test]
    fn r14_rn73_the_tree_of_a_run() {
        let mut results = a_run();
        let all = Shows::default();
        assert_eq!(
            shown(&results, all),
            [
                "a.ts Running",
                "  Shop Failed",
                "    adds Passed",
                "    fails Failed",
                "    later Skipped",
                "  alone Running"
            ]
        );
        results.end();
        assert_eq!(shown(&results, all)[0], "a.ts Failed");
        assert_eq!(shown(&results, all)[5], "  alone Stopped");
        let counts = Counts {
            passed: 1,
            failed: 1,
            ignored: 1,
            stopped: 1,
            running: 0,
        };
        assert_eq!((results.counts(None), counts.all()), (counts, 4));
        let few = Shows {
            passed: false,
            ignored: false,
            ..all
        };
        let rows = shown(&results, few);
        assert_eq!(
            rows[1..],
            ["  Shop Failed", "    fails Failed", "  alone Stopped"]
        );
        let by = |order| shown(&results, Shows { order, ..all })[1..].to_vec();
        assert_eq!(by(Order::Name)[4], "  alone Stopped");
        assert_eq!(by(Order::Duration)[1], "    adds Passed");
        let closed = results.groups();
        assert_eq!(results.rows(all, &closed).len(), 1);
        assert_eq!(results.milliseconds(0), Some(35.));
        assert_eq!(results.whole_time(), 35.);
    }

    /// RN-73: two tests of one name are two rows, so neither hides that the other failed; one that is tried again is the
    /// same row, and has no old words.
    #[test]
    fn r14_rn73_two_tests_of_one_name() {
        let mut results = Results::default();
        take(
            &mut results,
            "test",
            &["twice"],
            "failed",
            r#","failures":[{"message":"no"}]"#,
        );
        take(&mut results, "test", &["twice"], "running", "");
        take(&mut results, "test", &["twice"], "passed", "");
        assert_eq!(
            shown(&results, Shows::default()),
            ["a.ts Failed", "  twice Failed", "  twice Passed"]
        );
        let mut results = Results::default();
        take(
            &mut results,
            "test",
            &["shaky"],
            "failed",
            r#","failures":[{"message":"no"}]"#,
        );
        take(
            &mut results,
            "test",
            &["shaky"],
            "running",
            r#","again":true"#,
        );
        take(&mut results, "test", &["shaky"], "passed", "");
        assert_eq!(
            shown(&results, Shows::default()),
            ["a.ts Passed", "  shaky Passed"]
        );
        assert!(results.node(1).unwrap().failures.is_empty());
    }

    /// RN-73, RN-74: from one failed test to the next, round, also inside of a closed group; the failed ones are what the
    /// next run asks for, a file that did not begin among them.
    #[test]
    fn r14_rn74_the_failed_tests() {
        let mut results = a_run();
        take(&mut results, "test", &["alone"], "failed", "");
        results.take(
            events::read(
                r#"{"is":"file","file":"/p/b.ts","state":"failed","failures":[{"message":"no"}]}"#,
            )
            .unwrap(),
        );
        results.end();
        let shows = Shows::default();
        let failed = results.failed(shows);
        let names: Vec<_> = results
            .chosen(&failed)
            .into_iter()
            .map(|one| (one.names.join(" "), one.line))
            .collect();
        assert_eq!(
            names,
            [
                ("Shop fails".to_owned(), Some(7)),
                ("alone".to_owned(), None),
                (String::new(), None)
            ]
        );
        assert_eq!(results.counts(None).failed, 3);
        let next = |from, forward| results.next_failed(shows, from, forward);
        assert_eq!(next(None, true), Some(failed[0]));
        assert_eq!(next(Some(failed[0]), true), Some(failed[1]));
        assert_eq!(next(Some(failed[2]), true), Some(failed[0]));
        assert_eq!(next(Some(failed[0]), false), Some(failed[2]));
        assert_eq!(next(Some(0), true), Some(failed[0]));
        assert_eq!(results.above(failed[0]).len(), 2);
    }

    /// RN-75: the tests of a name in the text, also of one that only the run knows, and behind the name of a browser.
    #[test]
    fn r14_rn75_how_the_tests_of_a_name_went() {
        let mut results = a_run();
        take(&mut results, "test", &["adds 1 to 2"], "passed", "");
        take(&mut results, "test", &["adds 3 to 4"], "failed", "");
        take(&mut results, "test", &["[chromium]", "opens"], "passed", "");
        let text = |text: &str| vec![Part::Text(text.into())];
        let state = |names: &[Vec<Part>]| results.state_of(Path::new("/p/a.ts"), names);
        assert_eq!(state(&[text("Shop"), text("adds")]), Some(State::Passed));
        assert_eq!(state(&[text("Shop")]), Some(State::Failed));
        assert_eq!(state(&[text("adds")]), None, "it is in no suite");
        assert_eq!(state(&[text("opens")]), Some(State::Passed));
        let adds = vec![
            Part::Text("adds ".into()),
            Part::Any,
            Part::Text(" to ".into()),
            Part::Any,
        ];
        assert_eq!(state(&[adds]), Some(State::Failed));
        assert_eq!(
            results.state_of(Path::new("/p/b.ts"), &[text("Shop")]),
            None
        );
        assert!(
            results
                .find(Path::new("/p/a.ts"), &[text("alone")])
                .is_some()
        );
    }
}
