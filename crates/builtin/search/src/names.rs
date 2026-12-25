//! The source of the kind `files` (NAV-6): the names of the files of the project, the best first.
//!
//! A query without `/` is matched with the name of a file, one with `/` with its path. `main.ts:12` and
//! `main.ts:12:5` open the file at that line and column.

use std::{collections::HashSet, sync::Arc};

use webcyclone_plugin_api::{
    Host,
    errors::ApiError,
    icons::Icon,
    languages::Location,
    search::{SearchQuery, SearchResult, SearchTarget},
    text::{Position, Range},
};

use crate::{
    files::{Files, name, parent},
    fuzzy::{Matcher, Pattern, TEXT_LIMIT, lowercase, spans},
    tasks::yield_now,
};

/// The name is the query: nothing else gives as much.
const WHOLE: i32 = 30_000;
/// The name without its extension is the query.
const STEM: i32 = 20_000;
/// The name (the path, for a query with `/`) starts with the query; the path ends with it.
const START: i32 = 10_000;

/// Of equal matches the shorter path is better: the rank is the score times this, less the length.
const LENGTH_WEIGHT: i32 = 128;

/// At most this many results are added at once (`search.add`).
const AT_ONCE: usize = 1000;

/// Candidates matched before the thread is given back.
const BETWEEN_YIELDS: usize = 2048;

/// What the user looks for.
#[derive(Debug)]
pub(crate) struct NameQuery {
    pattern: Pattern,
    /// In lower case without spaces, for the tiers.
    whole: Vec<char>,
    is_path: bool,
    /// Where to open the file: `main.ts:12:5` is line 11, column 4.
    position: Option<Position>,
}

impl NameQuery {
    pub(crate) fn parse(text: &str) -> Self {
        let (text, position) = split_position(text.trim());
        let whole = text
            .chars()
            .filter(|character| !character.is_whitespace())
            .take(TEXT_LIMIT)
            .map(lowercase)
            .collect();
        Self {
            pattern: Pattern::new(text),
            whole,
            is_path: text.contains('/'),
            position,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pattern.is_empty()
    }

    /// Whether it says a line of a file.
    pub(crate) fn has_position(&self) -> bool {
        self.position.is_some()
    }

    /// How good a file is for the query; `None` if it does not match.
    pub(crate) fn rank(&self, matcher: &mut Matcher, path: &str) -> Option<i32> {
        let (text, _) = self.compared(path);
        let score = matcher.score(&self.pattern, text)?;
        Some(self.ranked(score, path))
    }

    fn ranked(&self, score: i32, path: &str) -> i32 {
        let tier = self.tier(path);
        let length = path.chars().count().min(LENGTH_WEIGHT as usize - 1) as i32;
        (tier + score)
            .saturating_mul(LENGTH_WEIGHT)
            .saturating_sub(length)
    }

    fn tier(&self, path: &str) -> i32 {
        if self.is_path {
            let ends = ends_with_in_any_case(path, &self.whole);
            return if ends { START } else { 0 };
        }
        let name = name(path);
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        if equal_in_any_case(name, &self.whole) {
            WHOLE
        } else if !stem.is_empty() && equal_in_any_case(stem, &self.whole) {
            STEM
        } else if starts_with_in_any_case(name, &self.whole) {
            START
        } else {
            0
        }
    }

    /// The text that is matched, and where the name starts in it, in characters.
    fn compared<'a>(&self, path: &'a str) -> (&'a str, usize) {
        if !self.is_path {
            return (name(path), 0);
        }
        // The end of a long path: the name is there.
        let characters = path.chars().count();
        let skipped = characters.saturating_sub(TEXT_LIMIT);
        let start = path.char_indices().nth(skipped).map_or(0, |(at, _)| at);
        let text = &path[start..];
        let name_start = text.chars().count() - name(path).chars().count();
        (text, name_start)
    }

    /// The result for a file that matches.
    pub(crate) fn result(&self, matcher: &mut Matcher, path: &str, rank: i32) -> SearchResult {
        let (text, name_start) = self.compared(path);
        let positions = matcher
            .positions(&self.pattern, text)
            .map(|(_, positions)| positions)
            .unwrap_or_default();
        let in_name: Vec<usize> = positions
            .into_iter()
            .filter_map(|at| at.checked_sub(name_start))
            .collect();
        let label = name(path);
        let directory = parent(path);
        let target = match self.position {
            Some(position) => SearchTarget::Location(Location {
                path: path.to_owned(),
                range: Range::new(position, position),
            }),
            None => SearchTarget::File(path.to_owned()),
        };
        SearchResult {
            label: label.to_owned(),
            matches: spans(label, &in_name),
            detail: (!directory.is_empty()).then(|| directory.to_owned()),
            icon: Some(Icon::File(label.to_owned())),
            rank,
            target,
        }
    }
}

/// `name:12` and `name:12:5`, counted from one.
fn split_position(text: &str) -> (&str, Option<Position>) {
    let number = |part: &str| -> Option<u32> {
        let is_number = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        is_number.then(|| part.parse::<u32>().ok()).flatten()
    };
    let Some((rest, last)) = text.rsplit_once(':') else {
        return (text, None);
    };
    let Some(last) = number(last) else {
        return (text, None);
    };
    let (name, line, column) = match rest.rsplit_once(':') {
        Some((name, line)) if number(line).is_some() => (name, number(line), Some(last)),
        _ => (rest, Some(last), None),
    };
    if name.trim().is_empty() {
        return (text, None);
    }
    let position = line.map(|line| {
        let column = column.unwrap_or(1);
        Position::new(line.saturating_sub(1), column.saturating_sub(1))
    });
    (name, position)
}

fn equal_in_any_case(text: &str, wanted: &[char]) -> bool {
    let mut characters = text.chars().map(lowercase);
    wanted
        .iter()
        .all(|&wanted| characters.next() == Some(wanted))
        && characters.next().is_none()
}

fn starts_with_in_any_case(text: &str, wanted: &[char]) -> bool {
    let mut characters = text.chars().map(lowercase);
    wanted
        .iter()
        .all(|&wanted| characters.next() == Some(wanted))
}

fn ends_with_in_any_case(text: &str, wanted: &[char]) -> bool {
    let mut characters = text.chars().rev().map(lowercase);
    wanted
        .iter()
        .rev()
        .all(|&wanted| characters.next() == Some(wanted))
}

/// Looks for the query in the list of files and adds the best ones first. While the list is built, it looks
/// at what is there, then at what comes, until the list is complete.
pub(crate) async fn search(files: &Files, host: &Host, query: SearchQuery) -> Result<(), ApiError> {
    let wanted = NameQuery::parse(&query.text);
    if wanted.is_empty() {
        return Ok(());
    }
    let limit = (query.limit as usize).max(1);
    let mut matcher = Matcher::default();
    let mut seen = 0;
    let mut epoch = None;
    // After the list was made anew, the files that were added are not added again.
    let mut added: HashSet<Arc<str>> = HashSet::new();
    loop {
        let snapshot = files.snapshot();
        if epoch != Some(snapshot.epoch) {
            epoch = Some(snapshot.epoch);
            seen = 0;
        }
        let fresh = &snapshot.list[seen.min(snapshot.list.len())..];
        seen = snapshot.list.len();
        let mut found: Vec<(i32, &Arc<str>)> = Vec::new();
        for (index, path) in fresh.iter().enumerate() {
            if let Some(rank) = wanted.rank(&mut matcher, path)
                && !added.contains(path)
            {
                found.push((rank, path));
            }
            if index % BETWEEN_YIELDS == BETWEEN_YIELDS - 1 {
                yield_now().await;
            }
        }
        let best_first = |(rank, path): &(i32, &Arc<str>),
                          (other_rank, other): &(i32, &Arc<str>)| {
            other_rank.cmp(rank).then_with(|| path.cmp(other))
        };
        if found.len() > limit {
            found.select_nth_unstable_by(limit - 1, best_first);
            found.truncate(limit);
        }
        found.sort_unstable_by(best_first);
        for part in found.chunks(AT_ONCE) {
            let results = part
                .iter()
                .map(|&(rank, path)| wanted.result(&mut matcher, path, rank))
                .collect();
            added.extend(part.iter().map(|&(_, path)| path.clone()));
            if !host.search.add(query.run, results)? {
                return Ok(()); // cancelled, or there are enough
            }
        }
        if snapshot.complete {
            return Ok(());
        }
        // Not held while it waits: the list grows meanwhile, and a list that is held is copied.
        let generation = snapshot.generation;
        drop(snapshot);
        files.changed(generation).await;
    }
}

/// For the tests: the order of results that are added at once.
#[cfg(test)]
fn order(query: &str, paths: &[&str]) -> Vec<String> {
    use std::cmp::Ordering;

    let wanted = NameQuery::parse(query);
    let mut matcher = Matcher::default();
    let mut found: Vec<(i32, &str)> = paths
        .iter()
        .filter_map(|path| Some((wanted.rank(&mut matcher, path)?, *path)))
        .collect();
    found.sort_by(
        |(rank, path), (other_rank, other)| match other_rank.cmp(rank) {
            Ordering::Equal => path.cmp(other),
            unequal => unequal,
        },
    );
    found.into_iter().map(|(_, path)| path.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::text::Span;

    use super::*;

    #[test]
    fn nav6_a_name_that_is_typed_to_its_end_comes_first() {
        let paths = [
            "src/components/MainMenu.tsx",
            "src/main.ts",
            "src/domain.ts",
            "packages/app/src/main.tsx",
            "main.ts.bak",
            "test/main.test.ts",
            "very/deep/directory/of/the/project/main.ts",
        ];
        assert_eq!(
            order("main.ts", &paths)[..3],
            [
                "src/main.ts",
                "very/deep/directory/of/the/project/main.ts",
                "main.ts.bak"
            ]
        );
        // The name without the extension, the shorter path first.
        assert_eq!(
            order("main", &paths)[..3],
            [
                "src/main.ts",
                "packages/app/src/main.tsx",
                "very/deep/directory/of/the/project/main.ts"
            ]
        );
        assert_eq!(order("MAIN.TS", &paths)[0], "src/main.ts");
    }

    #[test]
    fn nav6_the_starts_of_words_find_a_name() {
        let paths = [
            "src/MyComponent.tsx",
            "src/music.ts",
            "src/my-component.scss",
            "src/mycomponent.json",
        ];
        assert_eq!(
            order("mc", &paths),
            [
                "src/MyComponent.tsx",
                "src/my-component.scss",
                "src/mycomponent.json",
                "src/music.ts",
            ]
        );
        assert_eq!(order("MyCo", &paths)[0], "src/MyComponent.tsx");
    }

    /// Cyrillic, an emoji and a name whose lower case is longer, without a panic (М-12 of the review).
    #[test]
    fn nav6_names_in_any_alphabet_and_case() {
        let paths = [
            "docs/Главная.md",
            "İя.ts",
            "👋/привет-мир.ts",
            "lib/УЗЕР-user.ts",
        ];
        assert_eq!(order("главная", &paths), ["docs/Главная.md"]);
        assert_eq!(order("Я", &paths), ["İя.ts", "docs/Главная.md"]);
        assert_eq!(order("пм", &paths), ["👋/привет-мир.ts"]);
        assert_eq!(order("узер", &paths), ["lib/УЗЕР-user.ts"]);

        let wanted = NameQuery::parse("я");
        let mut matcher = Matcher::default();
        let rank = wanted.rank(&mut matcher, "İя.ts").unwrap();
        let result = wanted.result(&mut matcher, "İя.ts", rank);
        assert_eq!(result.matches, [Span { start: 1, end: 2 }]);
        assert_eq!(result.detail, None);

        let wanted = NameQuery::parse("мир");
        let rank = wanted.rank(&mut matcher, "👋/привет-мир.ts").unwrap();
        let result = wanted.result(&mut matcher, "👋/привет-мир.ts", rank);
        assert_eq!(result.label, "привет-мир.ts");
        assert_eq!(result.matches, [Span { start: 7, end: 10 }]);
        assert_eq!(result.detail.as_deref(), Some("👋"));
        assert_eq!(result.icon, Some(Icon::File("привет-мир.ts".into())));
        assert_eq!(result.target, SearchTarget::File("👋/привет-мир.ts".into()));
    }

    #[test]
    fn nav6_a_query_with_a_slash_matches_the_path() {
        let paths = [
            "src/app/main.ts",
            "lib/main.ts",
            "src/application.ts",
            "test/src-app/main.ts",
        ];
        assert_eq!(order("src/app", &paths)[0], "src/app/main.ts");
        assert_eq!(
            order("app/main", &paths),
            ["src/app/main.ts", "test/src-app/main.ts"]
        );
        // A name alone does not look at the directories.
        assert_eq!(order("lib", &paths), Vec::<String>::new());
        assert_eq!(order("lib/", &paths), ["lib/main.ts"]);
        // The match in the name is shown, the one in the directory is not a part of the label.
        let wanted = NameQuery::parse("app/main");
        let mut matcher = Matcher::default();
        let rank = wanted.rank(&mut matcher, "src/app/main.ts").unwrap();
        let result = wanted.result(&mut matcher, "src/app/main.ts", rank);
        assert_eq!(result.matches, [Span { start: 0, end: 4 }]);
    }

    #[test]
    fn nav6_a_line_after_the_name_opens_the_file_there() {
        for (text, name, position) in [
            ("main.ts:12", "main.ts", Some(Position::new(11, 0))),
            ("main.ts:12:5", "main.ts", Some(Position::new(11, 4))),
            ("main.ts:0", "main.ts", Some(Position::new(0, 0))),
            ("main.ts:", "main.ts:", None),
            ("main.ts:x", "main.ts:x", None),
            (":12", ":12", None),
            ("a:b:12", "a:b", Some(Position::new(11, 0))),
            ("main.ts:99999999999", "main.ts:99999999999", None),
        ] {
            assert_eq!(split_position(text), (name, position), "{text}");
        }
        let wanted = NameQuery::parse(" main:3:2 ");
        let mut matcher = Matcher::default();
        let rank = wanted.rank(&mut matcher, "src/main.ts").unwrap();
        let result = wanted.result(&mut matcher, "src/main.ts", rank);
        let place = Position::new(2, 1);
        assert_eq!(
            result.target,
            SearchTarget::Location(Location {
                path: "src/main.ts".into(),
                range: Range::new(place, place),
            })
        );
    }

    /// REL-1: a name of any length.
    #[test]
    fn rel1_a_long_path_is_matched_by_its_end() {
        let directory = "d/".repeat(500);
        let path = format!("{directory}главная-страница.ts");
        let wanted = NameQuery::parse("d/главная");
        let mut matcher = Matcher::default();
        let rank = wanted
            .rank(&mut matcher, &path)
            .expect("the end of the path");
        let result = wanted.result(&mut matcher, &path, rank);
        assert_eq!(result.matches, [Span { start: 0, end: 7 }]);
        assert!(
            NameQuery::parse(&"x".repeat(10_000))
                .rank(&mut matcher, &path)
                .is_none()
        );
    }
}
