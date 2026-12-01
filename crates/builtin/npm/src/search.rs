//! The scripts in Search Everywhere (RUN-2): a source of the kind `actions` that finds a script by its name
//! and by the name of its package; choosing one runs it with the command of the window.
//!
//! It looks at the snapshot in memory, never at the disk, and gives its thread back between parts: a new
//! keystroke drops the search at its next `await` (AR-4).

use std::cmp::Reverse;

use webcyclone_plugin_api::{
    Host,
    commands::Argument,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    search::{CommandTarget, SearchQuery, SearchResult, SearchTarget},
    text::Span,
};

use crate::{RUN, package::directory_of, scan::Snapshot, tree::script_id};

/// Scripts scored between two looks at the cancellation.
const PART: usize = 2000;
/// Results added at once (`search.add` takes up to 1000).
const ADDED: usize = 200;

/// How well a script matches: the higher the better, and the spans of its name that match.
#[derive(Debug, PartialEq, Eq)]
pub struct Score {
    pub rank: i32,
    pub matches: Vec<Span>,
}

/// Every word of the query is in the name of the script or in the name of its package, its letters in this
/// order, in any case. A word in the name of the script counts more, at its start more still.
pub fn score(query: &str, script: &str, package: &str) -> Option<Score> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return None;
    }
    let mut rank = 0;
    let mut matches: Vec<Span> = Vec::new();
    for word in &words {
        if let Some((points, spans)) = find(word, script) {
            rank += points * 2;
            matches.extend(spans);
        } else if let Some((points, _)) = find(word, package) {
            rank += points;
        } else {
            return None;
        }
    }
    matches.sort_by_key(|span| span.start);
    // A shorter name with the same letters is the better match.
    rank = rank * 100 - script.chars().count().min(99) as i32;
    Some(Score { rank, matches })
}

/// Where the letters of a word are in a text, in order, and how good that is: a part of it as it is counts
/// more than letters apart, at the start more still. Spans are in UTF-16 code units (`text.wit`).
fn find(word: &str, text: &str) -> Option<(i32, Vec<Span>)> {
    let lower = text.to_lowercase();
    // A text whose lower case has other lengths is matched letter by letter, its spans are left out.
    let same_length = lower.chars().count() == text.chars().count();
    let units: Vec<u32> = text
        .chars()
        .scan(0, |at, character| {
            let start = *at;
            *at += character.len_utf16() as u32;
            Some(start)
        })
        .collect();
    let span = |from: usize, to: usize| match same_length {
        true => vec![Span {
            start: units[from],
            end: units
                .get(to)
                .copied()
                .unwrap_or_else(|| text.encode_utf16().count() as u32),
        }],
        false => Vec::new(),
    };
    let characters: Vec<char> = lower.chars().collect();
    let wanted: Vec<char> = word.chars().collect();
    if let Some(at) = position(&characters, &wanted) {
        let points = if at == 0 { 4 } else { 3 };
        return Some((points, span(at, at + wanted.len())));
    }
    let mut spans = Vec::new();
    let mut next = 0;
    for letter in &wanted {
        let at = next
            + characters[next..]
                .iter()
                .position(|character| character == letter)?;
        spans.extend(span(at, at + 1));
        next = at + 1;
    }
    Some((1, spans))
}

fn position(text: &[char], word: &[char]) -> Option<usize> {
    if word.len() > text.len() {
        return None;
    }
    (0..=text.len() - word.len()).find(|&at| text[at..at + word.len()] == *word)
}

/// Looks for the query in the scripts of the snapshot and adds what it finds, the best first.
pub async fn search(host: &Host, snapshot: Snapshot, query: SearchQuery) -> Result<(), ApiError> {
    let mut found: Vec<(Score, SearchResult)> = Vec::new();
    let mut scored = 0;
    for (path, package) in snapshot.packages.iter() {
        let directory = directory_of(path);
        let package_name = package.name.as_deref().unwrap_or(directory);
        for script in &package.scripts {
            scored += 1;
            if scored % PART == 0 {
                // Gives the thread back: a search that is not needed ends here.
                host.background.sleep(0).await;
            }
            let Some(score) = score(&query.text, &script.name, package_name) else {
                continue;
            };
            let detail = match directory {
                "" => package_name.to_owned(),
                directory => format!("{package_name} — {directory}"),
            };
            let result = SearchResult {
                label: script.name.clone(),
                matches: score.matches.clone(),
                detail: Some(detail),
                icon: Some(Icon::Action(ActionIcon::Script)),
                rank: score.rank,
                target: SearchTarget::Command(CommandTarget {
                    command: RUN.into(),
                    arguments: vec![Argument::new(crate::ELEMENT, script_id(path, &script.name))],
                }),
            };
            found.push((score, result));
        }
    }
    found.sort_by_key(|(score, _)| Reverse(score.rank));
    found.truncate(query.limit as usize);
    let results: Vec<SearchResult> = found.into_iter().map(|(_, result)| result).collect();
    for part in results.chunks(ADDED) {
        if !host.search.add(query.run, part.to_vec())? {
            return Ok(()); // cancelled, or there is enough
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32) -> Span {
        Span { start, end }
    }

    #[test]
    fn run2_a_script_is_found_by_its_name_and_by_its_package() {
        let build = score("build", "build", "web").unwrap();
        assert_eq!(build.matches, [span(0, 5)]);
        let inside = score("build", "prebuild", "web").unwrap();
        assert!(build.rank > inside.rank, "{build:?} {inside:?}");
        assert_eq!(inside.matches, [span(3, 8)]);
        let letters = score("bd", "build", "web").unwrap();
        assert_eq!(letters.matches, [span(0, 1), span(4, 5)]);
        assert!(inside.rank > letters.rank);
        // A word of the package and a word of the script.
        let both = score("web build", "build", "web").unwrap();
        assert_eq!(both.matches, [span(0, 5)]);
        assert!(both.rank > build.rank);
        assert_eq!(score("api build", "build", "web"), None);
        assert_eq!(score("   ", "build", "web"), None);
        // Any case, Cyrillic, and UTF-16 for what is outside the basic plane.
        assert_eq!(score("СБОР", "сборка", "x").unwrap().matches, [span(0, 4)]);
        assert_eq!(score("go", "😀go", "x").unwrap().matches, [span(2, 4)]);
        // The shorter name first when the letters are the same.
        let short = score("test", "test", "x").unwrap();
        let long = score("test", "test:watch", "x").unwrap();
        assert!(short.rank > long.rank);
    }
}
