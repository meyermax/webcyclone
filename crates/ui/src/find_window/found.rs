//! The places a search found, and their nodes in the tree of the tool window Find: a summary, the files, in each file
//! its places with their lines.

use std::collections::BTreeMap;

use rust_i18n::t;
use webcyclone_core::api::{
    icons::Icon,
    languages::Location,
    positions::{self, Lines},
    text::Span,
    tool_windows::TreeNode,
};

use crate::find_in_files::live::{self, Asked};

/// The ids of the nodes: what is shown and what an Enter opens.
const SUMMARY: &str = "summary";
const FILE: &str = "file:";
const USAGE: &str = "usage:";

/// What was looked for: enough to look for it again.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The usages of a name.
    Usages {
        name: String,
        /// The place of the caret when the person asked: an empty range.
        at: Option<Location>,
    },
    /// A text in the files.
    Text(Asked),
}

impl What {
    /// The title of the tab of the search.
    pub fn title(&self) -> String {
        match self {
            Self::Usages { name, .. } => t!("find_window.usages_title", name = name).into_owned(),
            Self::Text(asked) => t!("find_window.text_title", text = asked.query).into_owned(),
        }
    }
}

/// How far the search is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Progress {
    Searching,
    #[default]
    Ended,
}

/// A place that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub location: Location,
    /// Its line with the matches, when the search gave it; the line of a usage is read from its file.
    pub line: Option<(String, Vec<Span>)>,
}

impl Place {
    /// Whether the caret at `at` is on it.
    fn is_at(&self, at: &Location) -> bool {
        let (range, caret) = (self.location.range, at.range.start);
        self.location.path == at.path && range.start <= caret && caret <= range.end
    }
}

/// What one search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub what: What,
    pub places: Vec<Place>,
    pub progress: Progress,
    /// There may be more: the search stopped at its limit.
    pub is_cut: bool,
    /// A file with places changed since: the places and the lines are the ones of the search.
    pub is_outdated: bool,
    /// Why the search did not find everything.
    pub error: Option<String>,
}

impl Found {
    /// The usages of a name.
    pub fn of_usages(name: String, at: Option<Location>, locations: Vec<Location>) -> Self {
        Self::of(What::Usages { name, at }, locations)
    }

    /// The places of a search that has ended.
    pub fn of(what: What, locations: Vec<Location>) -> Self {
        let places = locations.into_iter().map(|location| Place {
            location,
            line: None,
        });
        Self {
            what,
            places: places.collect(),
            progress: Progress::Ended,
            is_cut: false,
            is_outdated: false,
            error: None,
        }
    }

    /// The lines of Find in Files.
    pub fn of_lines(asked: Asked, found: &live::Found) -> Self {
        let places = found.lines.iter().filter_map(|line| {
            Some(Place {
                location: live::place_of(line)?.clone(),
                line: Some((line.label.clone(), line.matches.clone())),
            })
        });
        Self {
            what: What::Text(asked),
            places: places.collect(),
            progress: match found.has_ended {
                true => Progress::Ended,
                false => Progress::Searching,
            },
            is_cut: found.is_cut,
            is_outdated: false,
            error: found.error.as_ref().map(|error| error.message.clone()),
        }
    }

    /// Whether the person looked for the same again: for the same text in the same way, or for the usages of the same
    /// name, whose places the caret may have been on.
    pub fn is_the_search_of(&self, other: &Self) -> bool {
        match (&self.what, &other.what) {
            (What::Text(asked), What::Text(before)) => asked == before,
            (
                What::Usages { name, at },
                What::Usages {
                    name: before,
                    at: from,
                },
            ) => {
                let has = |found: &Self, at: &Option<Location>| {
                    let at = at.as_ref();
                    at.is_some_and(|at| found.places.iter().any(|place| place.is_at(at)))
                };
                name == before && (at == from || has(self, from) || has(other, at))
            }
            _ => false,
        }
    }

    /// The places alone.
    pub fn locations(&self) -> Vec<Location> {
        let places = self.places.iter();
        places.map(|place| place.location.clone()).collect()
    }

    /// Whether there is a place in the file.
    pub fn is_in(&self, path: &str) -> bool {
        self.places.iter().any(|place| place.location.path == path)
    }

    /// The number of the place that the window shows first: of its first file, or of the file `path`.
    pub fn first(&self, path: Option<&str>) -> Option<usize> {
        let paths = self.places.iter().map(|place| place.location.path.as_str());
        let path = path.or(paths.clone().min())?;
        paths.into_iter().position(|of| of == path)
    }

    /// The place an Enter on a node opens, with its number: the one of the node, the first one of a file.
    pub fn place_of(&self, node: &str) -> Option<(usize, &Location)> {
        let number = match path_of(node) {
            Some(path) => self.first(Some(path))?,
            None => node.strip_prefix(USAGE)?.parse().ok()?,
        };
        Some((number, &self.places.get(number)?.location))
    }

    /// The number of the place after the node, or before it, in the order of the window; a file stands before its places.
    pub fn next(&self, node: Option<&str>, forward: bool) -> Option<usize> {
        let mut order: Vec<usize> = (0..self.places.len()).collect();
        order.sort_by_key(|number| &self.places[*number].location.path);
        let node = node.and_then(|node| Some((path_of(node).is_some(), self.place_of(node)?.0)));
        let Some((is_file, number)) = node else {
            return match forward {
                true => order.first().copied(),
                false => order.last().copied(),
            };
        };
        let at = order.iter().position(|of| *of == number)?;
        let next = match (forward, is_file) {
            (true, true) => Some(at),
            (true, false) => Some(at + 1),
            (false, _) => at.checked_sub(1),
        };
        order.get(next?).copied()
    }

    /// How many places there are, as the search counts them: a line of Find in Files has one match at least.
    fn count(&self) -> usize {
        let counts = self.places.iter().map(|place| match &place.line {
            Some((_, matches)) => matches.len().max(1),
            None => 1,
        });
        counts.sum()
    }

    /// The nodes of the first level: the summary and the files.
    pub fn files(&self) -> Vec<TreeNode> {
        let mut counts = BTreeMap::<&str, usize>::new();
        for place in &self.places {
            *counts.entry(&place.location.path).or_default() += 1;
        }
        let summary = self.summary(counts.len());
        let mut nodes = vec![TreeNode::new(SUMMARY, summary.as_str())];
        nodes.extend(counts.into_iter().map(|(path, count)| TreeNode {
            detail: Some(count.to_string()),
            icon: Some(Icon::File(path.into())),
            expandable: true,
            expanded: true,
            ..TreeNode::new(format!("{FILE}{path}"), path)
        }));
        nodes
    }

    /// What was found, in a line.
    fn summary(&self, files: usize) -> String {
        let places = self.count();
        let summary = match &self.what {
            What::Usages { name, .. } if self.places.is_empty() => match &self.error {
                Some(error) => t!("find_window.failed", text = name, reason = error),
                None => t!("find_window.no_usages", name = name),
            },
            What::Usages { name, .. } => t!(
                "find_window.usages_summary",
                name = name,
                usages = usages(places),
                files = in_files(files)
            ),
            What::Text(Asked { query: text, .. }) if self.places.is_empty() => {
                match (&self.error, self.progress) {
                    (Some(error), _) => t!("find_window.failed", text = text, reason = error),
                    (None, Progress::Searching) => t!("find_window.looking", text = text),
                    (None, Progress::Ended) => t!("find_window.nothing", text = text),
                }
            }
            What::Text(Asked { query: text, .. }) => t!(
                "find_window.text_summary",
                text = text,
                matches = matches(places, self.is_cut),
                files = in_files(files)
            ),
        };
        let summary = match (self.progress, self.places.is_empty()) {
            (Progress::Searching, false) => t!("find_window.so_far", summary = summary),
            _ => summary,
        };
        let summary = match (self.is_outdated, &self.what) {
            (false, _) => summary,
            (true, What::Usages { .. }) => t!("find_window.usages_outdated", summary = summary),
            (true, What::Text(_)) => t!("find_window.text_outdated", summary = summary),
        };
        summary.into_owned()
    }

    /// The places of a file with their lines, what was found marked. `text` is the one of the file, for the places
    /// whose lines the search did not give.
    pub fn places_in(&self, path: &str, text: &str) -> Vec<TreeNode> {
        let lines = Lines::new(text);
        let numbered = self.places.iter().enumerate();
        let in_file = numbered.filter(|(_, place)| place.location.path == path);
        let nodes = in_file.map(|(number, place)| {
            let range = place.location.range;
            let (label, matches) = match &place.line {
                Some((line, matches)) => (line.as_str(), matches.clone()),
                None => {
                    let line = lines.line(text, range.start.line as usize);
                    let line = &text[line.unwrap_or_default()];
                    let end = match range.end.line == range.start.line {
                        true => range.end.character,
                        false => positions::utf16_len(line),
                    };
                    let start = range.start.character;
                    (line, vec![Span { start, end }])
                }
            };
            let (label, gone) = trimmed(label);
            let matches = matches.into_iter().map(|part| Span {
                start: part.start.saturating_sub(gone),
                end: part.end.saturating_sub(gone),
            });
            TreeNode {
                matches: matches.collect(),
                detail: Some(format!(
                    "{}:{}",
                    range.start.line + 1,
                    range.start.character + 1
                )),
                ..TreeNode::new(id_of(number), label)
            }
        });
        nodes.collect()
    }

    /// Whether the search gave the lines of its places.
    pub fn has_lines(&self) -> bool {
        matches!(self.what, What::Text(_))
    }
}

/// The id of the node of a place.
pub fn id_of(number: usize) -> String {
    format!("{USAGE}{number}")
}

/// The path of the file of a node, when it is the one of a file.
pub fn path_of(node: &str) -> Option<&str> {
    node.strip_prefix(FILE)
}

/// A line without the indentation before it and the line break after it, and how many UTF-16 units went.
fn trimmed(line: &str) -> (&str, u32) {
    let line = line.trim_end_matches(['\n', '\r']);
    let label = line.trim_start();
    (
        label,
        positions::utf16_len(&line[..line.len() - label.len()]),
    )
}

// QA-4: the English text of one is not the one of many.

fn usages(count: usize) -> String {
    match count {
        1 => t!("find_window.usages_one").into_owned(),
        count => t!("find_window.usages_other", count = count).into_owned(),
    }
}

fn matches(count: usize, is_cut: bool) -> String {
    match (count, is_cut) {
        (1, false) => t!("find_window.matches_one").into_owned(),
        (count, true) => t!("find_window.matches_other", count = count, more = "+").into_owned(),
        (count, false) => t!("find_window.matches_other", count = count, more = "").into_owned(),
    }
}

fn in_files(count: usize) -> String {
    match count {
        1 => t!("find_window.files_one").into_owned(),
        count => t!("find_window.files_other", count = count).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        search::{SearchOptions, SearchResult, SearchTarget},
        text::{Position, Range},
        texts::Label,
    };

    use super::*;

    fn at(line: u32, start: u32, end: u32, path: &str) -> Location {
        Location {
            path: path.into(),
            range: Range::new(Position::new(line, start), Position::new(line, end)),
        }
    }

    fn needle() -> Asked {
        Asked {
            query: "needle".into(),
            options: SearchOptions {
                directory: None,
                match_case: false,
                whole_word: false,
                regular_expression: false,
                files: Vec::new(),
            },
        }
    }

    /// N6: the same search again is known by its place: the caret may be on another usage of the name; another name with
    /// the same text elsewhere is another search.
    #[test]
    fn n6_the_same_search_is_known_again() {
        let caret = |line, path: &str| Some(at(line, 2, 2, path));
        let places = || vec![at(1, 0, 4, "a.ts"), at(5, 0, 4, "b.ts")];
        let first = Found::of_usages("name".into(), caret(9, "a.ts"), places());
        let from_a_usage = Found::of_usages("name".into(), caret(5, "b.ts"), places());
        assert!(from_a_usage.is_the_search_of(&first));
        assert!(first.is_the_search_of(&from_a_usage));
        let other = Found::of_usages("name".into(), caret(3, "c.ts"), vec![at(4, 0, 4, "c.ts")]);
        assert!(!other.is_the_search_of(&first));
        let text = Found::of_lines(needle(), &live::Found::default());
        assert!(text.is_the_search_of(&text.clone()));
        assert!(!text.is_the_search_of(&first));
    }

    #[test]
    fn rs1_nav3_a_usage_is_its_line_with_the_match_marked_in_utf16() {
        let text = "const 😀 = 1;\n    приветствовать(😀);\n";
        let places = vec![at(1, 4, 18, "a.ts"), at(0, 0, 5, "b.ts")];
        let found = Found::of_usages("приветствовать".into(), None, places);
        let nodes = found.places_in("a.ts", text);
        let [node] = &nodes[..] else {
            panic!("{nodes:?}");
        };
        assert_eq!(node.label, Label::from("приветствовать(😀);"));
        assert_eq!(
            node.matches,
            [Span { start: 0, end: 14 }],
            "after the indentation"
        );
        assert_eq!(node.detail.as_deref(), Some("2:5"));
        assert_eq!(node.id, "usage:0");
        let files = found.files();
        let ids: Vec<&str> = files.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(ids, ["summary", "file:a.ts", "file:b.ts"]);
        let nothing = Found::of_usages("x".into(), None, Vec::new()).files();
        assert_eq!(nothing[0].label, Label::from("No usages of x"));
    }

    /// QA-4 (finding 8 of the review of stage 2): the English text of one is not the one of many.
    #[test]
    fn rs1_qa4_the_summaries_say_one_and_many_in_english() {
        let usages = |count: usize, files: usize| {
            let places =
                (0..count).map(|line| at(line as u32, 0, 1, &format!("{}.ts", line % files)));
            let found = Found::of_usages("x".into(), None, places.collect());
            found.files()[0].label.clone()
        };
        assert_eq!(usages(1, 1), Label::from("1 usage of x in 1 file"));
        assert_eq!(usages(3, 2), Label::from("3 usages of x in 2 files"));
    }

    /// N9, UI-21: the lines of Find in Files are the ones it found, without their indentation; the summary counts the
    /// matches and says whether the search goes on, stopped at its limit or found nothing.
    #[test]
    fn n9_the_lines_of_a_search_in_files_have_their_own_nodes() {
        let line = |path: &str, matches: &[(u32, u32)]| SearchResult {
            label: "  a needle, a needle".into(),
            matches: matches
                .iter()
                .map(|&(start, end)| Span { start, end })
                .collect(),
            detail: None,
            icon: None,
            rank: 0,
            target: SearchTarget::Location(at(4, 4, 10, path)),
        };
        let mut found = live::Found {
            lines: vec![line("b.ts", &[(4, 10), (14, 20)]), line("a.ts", &[(4, 10)])],
            ..live::Found::default()
        };
        let summary = |found: &live::Found| {
            let nodes = Found::of_lines(needle(), found).files();
            nodes[0].label.clone()
        };
        let said = |text: &str| Label::from(text);
        assert_eq!(
            summary(&found),
            said("3 matches of “needle” in 2 files so far…")
        );
        found.has_ended = true;
        assert_eq!(summary(&found), said("3 matches of “needle” in 2 files"));
        found.is_cut = true;
        assert_eq!(summary(&found), said("3+ matches of “needle” in 2 files"));

        let shown = Found::of_lines(needle(), &found);
        // The text of the file is not asked for.
        let nodes = shown.places_in("b.ts", "");
        assert_eq!(nodes[0].label, said("a needle, a needle"));
        assert_eq!(
            nodes[0].matches,
            [Span { start: 2, end: 8 }, Span { start: 12, end: 18 }]
        );
        assert_eq!(nodes[0].detail.as_deref(), Some("5:5"));
        assert_eq!(shown.first(None), Some(1), "the first file by its path");
        assert_eq!(
            shown.place_of("file:b.ts").map(|(number, _)| number),
            Some(0)
        );

        found.lines.clear();
        assert_eq!(summary(&found), said("Nothing found for “needle”"));
        found.has_ended = false;
        assert_eq!(summary(&found), said("Looking for “needle”…"));
    }
}
