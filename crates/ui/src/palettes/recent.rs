//! The rows of Recent Files (NAV-7, docs/decisions/0032) and of the Switcher (UI-3): files by name, their directories
//! after it. Typing filters them and keeps their order; a closed file opens again where the caret was, an open one whose
//! file is gone is struck through as its tab is. Which files they are the editor knows (`crate::editor::history`).
//!
//! Search Everywhere shows them too (N8, docs/decisions/0185): all of them before anything is typed, and the ones that
//! fit the query well above the other files ([`found`]).

use webcyclone_core::{
    api::{icons::Icon, text::Position},
    fuzzy_score,
};

use super::{Decor, Row, Target, matched, starts_word};
use crate::editor::history::File;

/// The files that match a query, in their order; `edited_only`: the ones the person changed (NV-88).
pub fn rows(files: &[File], query: &str, edited_only: bool) -> Vec<Row> {
    let query = query.trim();
    let shown = files
        .iter()
        .filter(|file| file.is_edited || !edited_only)
        .filter(|file| query.is_empty() || fuzzy_score(query, &file.path).is_some());
    shown.map(|file| row(file, query)).collect()
}

/// The files that stand above what the search finds, the best match first, of equal ones the last one the person was in.
/// As the search does, a query with `/` is compared with the path and `name:line` opens the line. A file whose name has
/// the letters only here and there is left to the search: it would stand above a better one.
pub fn found(files: &[File], query: &str) -> Vec<Row> {
    let (query, place) = place_of(query.trim());
    // With `/` at its end it is about a directory (NV-63).
    if query.is_empty() || query.ends_with('/') {
        return Vec::new();
    }
    let mut found: Vec<(i32, Row)> = Vec::new();
    for file in files {
        let name = name_of(&file.path);
        let text = if query.contains('/') {
            &file.path
        } else {
            name
        };
        let Some(score) = fuzzy_score(query, text).filter(|_| fits_well(query, text)) else {
            continue;
        };
        let file = File {
            place: place.or(file.place),
            ..file.clone()
        };
        let mut row = row(&file, query);
        // What of the path is in the name.
        let before = text.len() - name.len();
        let ranges = matched(query, text).into_iter();
        let in_the_name = ranges.filter(|range| range.end > before);
        row.matches = in_the_name
            .map(|range| range.start.saturating_sub(before)..range.end - before)
            .collect();
        found.push((score, row));
    }
    // Stable: of equal ones the first is the last one the person was in.
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found.into_iter().map(|(_, row)| row).collect()
}

fn row(file: &File, query: &str) -> Row {
    let name = name_of(&file.path);
    let directory = file.path.strip_suffix(name).unwrap_or_default();
    let directory = directory.strip_suffix('/').map(str::to_owned);
    Row {
        matches: matched(query, name),
        label: name.to_owned(),
        detail: directory,
        keys: None,
        available: true,
        group: None,
        target: Target::Recent(file.clone()),
        decor: Decor {
            icon: Some(Icon::File(name.to_owned()).into()),
            struck: file.is_deleted,
            ..Decor::default()
        },
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether each word of the query is in the text in one piece, or only the starts of words are taken: `mm` of
/// `MainMenu.tsx`, not of `memory-form.ts`.
fn fits_well(query: &str, text: &str) -> bool {
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    let at_a_start = |at: usize| {
        let index = characters.iter().position(|(start, _)| *start == at);
        index.is_some_and(|index| starts_word(&characters, index))
    };
    query.split_whitespace().all(|word| {
        let ranges = matched(word, text);
        ranges.len() == 1 || ranges.iter().all(|range| at_a_start(range.start))
    })
}

/// The query without `:line` or `:line:column` at its end, and the place they say; both are counted from 1.
fn place_of(query: &str) -> (&str, Option<Position>) {
    let number = |text: &str| text.parse::<u32>().ok().filter(|number| *number > 0);
    let last = |query: &str| -> Option<(usize, u32)> {
        let (before, digits) = query.rsplit_once(':')?;
        Some((before.len(), number(digits)?))
    };
    let Some((end, first)) = last(query) else {
        return (query, None);
    };
    match last(&query[..end]) {
        Some((end, line)) => (&query[..end], Some(Position::new(line - 1, first - 1))),
        None => (&query[..end], Some(Position::new(first - 1, 0))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found_in(paths: &[&str], query: &str) -> Vec<String> {
        let files: Vec<File> = paths.iter().map(|path| File::closed(path)).collect();
        let rows = found(&files, query).into_iter();
        rows.map(|row| match row.target {
            Target::Recent(file) => file.path,
            _ => unreachable!(),
        })
        .collect()
    }

    /// N8, NV-62: the best match first, of equal ones the last one the person was in; a name that has the letters here and
    /// there only is left to the search, with a query of a path the path counts.
    #[test]
    fn n8_nv62_only_the_recent_files_that_fit_well_stand_above() {
        let files = ["src/memory-form.ts", "src/MainMenu.tsx", "lib/main.ts"];
        assert_eq!(
            found_in(&files, "main"),
            ["src/MainMenu.tsx", "lib/main.ts"]
        );
        assert_eq!(found_in(&files, "main.ts"), ["lib/main.ts"]);
        assert_eq!(found_in(&files, "mm"), ["src/MainMenu.tsx"]);
        assert_eq!(found_in(&files, "menu main"), ["src/MainMenu.tsx"]);
        assert_eq!(found_in(&files, "lib"), [""; 0], "a directory");
        assert_eq!(found_in(&files, "lib/ma"), ["lib/main.ts"]);
        assert_eq!(found_in(&files, "lib/"), [""; 0], "the search has it");
        let better_later = ["src/domain.ts", "lib/main.ts"];
        assert_eq!(
            found_in(&better_later, "main"),
            ["lib/main.ts", "src/domain.ts"]
        );
        assert_eq!(found_in(&files, "  "), [""; 0]);
    }

    /// N8, NAV-6: `name:line:column` opens the place, a file without one where its caret was; what matches of a path is
    /// shown in the name.
    #[test]
    fn n8_nav6_a_recent_file_opens_at_the_line_of_the_query() {
        let caret = Some(Position::new(7, 1));
        let files = [File {
            place: caret,
            ..File::closed("lib/main.ts")
        }];
        let place = |query: &str| match &found(&files, query)[0].target {
            Target::Recent(file) => file.place,
            _ => None,
        };
        assert_eq!(place("main"), caret);
        assert_eq!(place("main:12"), Some(Position::new(11, 0)));
        assert_eq!(place("main:12:3"), Some(Position::new(11, 2)));
        assert!(found(&files, "main:0").is_empty(), "there is no line 0");
        for query in ["lib/ma", "ma"] {
            let matches = &found(&files, query)[0].matches;
            assert_eq!(matches.first(), Some(&(0..2)), "{query}");
            assert_eq!(matches.len(), 1);
        }
    }
}
