//! The places a search found, and what the tool window Find says of them: a summary, the files they are in, the lines of
//! the places. Which row is in which one is in [`super::tree`].

use std::collections::{BTreeSet, HashSet};

use rust_i18n::t;
use webcyclone_core::api::{
    icons::Icon,
    languages::Location,
    positions::{self, Lines},
    text::Span,
    tool_windows::TreeNode,
};

use super::{
    options::Options,
    tree::{Key, id_of},
};
use crate::find_in_files::live::{self, Asked};

/// The id of the row with the summary.
pub const SUMMARY: &str = "summary";
/// The ids of the rows of files.
const FILE: &str = "file:";

/// The places that the summary counts apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Nothing is done with them (N33).
    pub excluded: usize,
    /// The switches leave them out (N32).
    pub hidden: usize,
}

/// The line of a place, with what was found in it.
pub type Line = (String, Vec<Span>);

/// What was looked for: enough to look for it again.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The usages of a name.
    Usages {
        name: String,
        /// The place of the caret when the person asked: an empty range.
        at: Option<Location>,
        /// What was looked for besides the usages, and where (N32).
        options: Options,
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
    pub line: Option<Line>,
}

impl Place {
    /// Its line out of the text of its file, with the place marked.
    pub fn line_in(&self, text: &str, lines: &Lines) -> Line {
        let range = self.location.range;
        let line = lines.line(text, range.start.line as usize);
        let line = &text[line.unwrap_or_default()];
        let end = match range.end.line == range.start.line {
            true => range.end.character,
            false => positions::utf16_len(line),
        };
        let start = range.start.character;
        (line.to_owned(), vec![Span { start, end }])
    }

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
    /// Why the search did not find everything.
    pub error: Option<String>,
}

impl Found {
    /// The usages of a name.
    pub fn of_usages(name: String, at: Option<Location>, locations: Vec<Location>) -> Self {
        let options = Options::default();
        Self::of(What::Usages { name, at, options }, locations)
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
            error: found.error.as_ref().map(|error| error.message.clone()),
        }
    }

    /// The usages with the lines that have the name as a text (N32), but for the ones with a usage. The numbers of the
    /// places stay while more lines come.
    pub fn with_texts(&self, found: &live::Found) -> Self {
        let line = |place: &Location| (place.path.clone(), place.range.start.line);
        let usages: HashSet<_> = self.places.iter().map(|it| line(&it.location)).collect();
        let texts = found.lines.iter().filter_map(|text| {
            let location = live::place_of(text)?;
            (!usages.contains(&line(location))).then(|| Place {
                location: location.clone(),
                line: Some((text.label.clone(), text.matches.clone())),
            })
        });
        let error = found.error.as_ref().map(|error| error.message.clone());
        Self {
            what: self.what.clone(),
            places: self.places.iter().cloned().chain(texts).collect(),
            progress: match found.has_ended {
                true => Progress::Ended,
                false => Progress::Searching,
            },
            is_cut: found.is_cut,
            error: self.error.clone().or(error),
        }
    }

    /// Whether the person looked for the same again: for the same text in the same way, or for the usages of the same
    /// name, whose places the caret may have been on.
    pub fn is_the_search_of(&self, other: &Self) -> bool {
        match (&self.what, &other.what) {
            (What::Text(asked), What::Text(before)) => asked == before,
            (
                What::Usages { name, at, .. },
                What::Usages {
                    name: before,
                    at: from,
                    ..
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

    /// How many of the places there are, as the search counts them: a line of Find in Files has one match at least.
    pub fn count(&self, places: &[usize]) -> usize {
        let places = places.iter().filter_map(|number| self.places.get(*number));
        let counts = places.map(|place| match &place.line {
            Some((_, matches)) => matches.len().max(1),
            None => 1,
        });
        counts.sum()
    }

    /// The row of a file.
    pub fn key_of_file(path: &str) -> Key {
        Key {
            id: format!("{FILE}{path}"),
            label: path.to_owned(),
            icon: Some(Icon::File(path.into())),
        }
    }

    /// The row before the others: what was found, in a line. The numbers are the ones of the places that are `shown`.
    pub fn summary(&self, shown: &[usize], counts: Counts, is_outdated: bool) -> TreeNode {
        let places = self.count(shown);
        let paths = shown.iter().map(|it| &self.places[*it].location.path);
        let files = paths.collect::<BTreeSet<_>>().len();
        let summary = match &self.what {
            _ if shown.is_empty() && !self.places.is_empty() => t!("find_window.nothing_left"),
            What::Usages { name, .. } if shown.is_empty() => match (&self.error, self.progress) {
                (Some(error), _) => t!("find_window.failed", text = name, reason = error),
                (None, Progress::Searching) => t!("find_window.looking", text = name),
                (None, Progress::Ended) => t!("find_window.no_usages", name = name),
            },
            What::Usages { name, .. } => t!(
                "find_window.usages_summary",
                name = name,
                usages = usages(places),
                files = in_files(files)
            ),
            What::Text(Asked { query: text, .. }) if shown.is_empty() => {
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
        let summary = match counts.excluded {
            0 => summary,
            count => t!("find_window.excluded", summary = summary, count = count),
        };
        let summary = match counts.hidden {
            0 => summary,
            count => t!("find_window.hidden", summary = summary, count = count),
        };
        let summary = match (self.progress, shown.is_empty()) {
            (Progress::Searching, false) => t!("find_window.so_far", summary = summary),
            _ => summary,
        };
        let summary = match (is_outdated, &self.what) {
            (false, _) => summary,
            (true, What::Usages { .. }) => t!("find_window.usages_outdated", summary = summary),
            (true, What::Text(_)) => t!("find_window.text_outdated", summary = summary),
        };
        TreeNode::new(SUMMARY, &*summary)
    }

    /// The row of a place with its line, what was found marked in it.
    pub fn row_of(&self, number: usize, (line, matches): &Line) -> TreeNode {
        let start = self.places[number].location.range.start;
        let (label, gone) = trimmed(line);
        let matches = matches.iter().map(|part| Span {
            start: part.start.saturating_sub(gone),
            end: part.end.saturating_sub(gone),
        });
        TreeNode {
            matches: matches.collect(),
            detail: Some(format!("{}:{}", start.line + 1, start.character + 1)),
            ..TreeNode::new(id_of(number), label)
        }
    }
}

/// A line without the indentation before it and the line break after it, and how many UTF-16 units went.
pub fn trimmed(line: &str) -> (&str, u32) {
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
        let options = SearchOptions {
            directory: None,
            match_case: false,
            whole_word: false,
            regular_expression: false,
            files: Vec::new(),
        };
        Asked::of("needle".into(), options)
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
        let node = found.row_of(0, &found.places[0].line_in(text, &Lines::new(text)));
        assert_eq!(node.label, Label::from("приветствовать(😀);"));
        assert_eq!(
            node.matches,
            [Span { start: 0, end: 14 }],
            "after the indentation"
        );
        assert_eq!(node.detail.as_deref(), Some("2:5"));
        assert_eq!(node.id, "usage:0");
        let nothing =
            Found::of_usages("x".into(), None, Vec::new()).summary(&[], Counts::default(), false);
        assert_eq!(nothing.label, Label::from("No usages of x"));
    }

    /// QA-4 (finding 8 of the review of stage 2): the English text of one is not the one of many.
    #[test]
    fn rs1_qa4_the_summaries_say_one_and_many_in_english() {
        let usages = |count: usize, files: usize| {
            let places =
                (0..count).map(|line| at(line as u32, 0, 1, &format!("{}.ts", line % files)));
            let found = Found::of_usages("x".into(), None, places.collect());
            let all: Vec<usize> = (0..count).collect();
            found.summary(&all, Counts::default(), false).label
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
            let found = Found::of_lines(needle(), found);
            let all: Vec<usize> = (0..found.places.len()).collect();
            found.summary(&all, Counts::default(), false).label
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
        let node = shown.row_of(0, shown.places[0].line.as_ref().unwrap());
        assert_eq!(node.label, said("a needle, a needle"));
        assert_eq!(
            node.matches,
            [Span { start: 2, end: 8 }, Span { start: 12, end: 18 }]
        );
        assert_eq!(node.detail.as_deref(), Some("5:5"));

        // N33: what the person took out is not counted, and what they left alone is said.
        let one = Counts {
            excluded: 1,
            hidden: 0,
        };
        let left = shown.summary(&[1], one, true).label;
        let says = "1+ matches of “needle” in 1 file, 1 excluded: outdated, the files changed since. \
                    Search again for the new places";
        assert_eq!(left, said(says));
        let nothing = shown.summary(&[], Counts::default(), false).label;
        assert_eq!(nothing, said("No places are left"));

        found.lines.clear();
        assert_eq!(summary(&found), said("Nothing found for “needle”"));
        found.has_ended = false;
        assert_eq!(summary(&found), said("Looking for “needle”…"));
    }
}
