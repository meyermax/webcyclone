//! Fuzzy matching of names and paths (NAV-6). The plugin has its own: the contract has none, and the one of
//! the core (Find Action) neither leaves the core nor gives the places of the match (docs/decisions/0028).
//!
//! A word of the query matches when its characters are in the text one after another, in any case. The best
//! of all the ways to find them counts: at the starts of words (`MyComponent`, `my-component`, `my/component`)
//! and side by side is better. The words of a query match in any order.

use webcyclone_plugin_api::text::Span;

/// How much of a text and of a query is looked at: a name may be of any length (REL-1).
pub(crate) const TEXT_LIMIT: usize = 200;
const QUERY_LIMIT: usize = 100;

/// For any matched character.
const MATCH: i32 = 1;
/// For a character that is the first one of a word.
const WORD_START: i32 = 8;
/// For the first character of the text.
const TEXT_START: i32 = 4;
/// For a character right after the previous match.
const CONSECUTIVE: i32 = 10;
/// For characters left out between two matches: the first one and each of the others. A tight match is
/// better: `idx` is rather `index` than `sidebar-x`.
const GAP_START: i32 = 3;
const GAP_EXTENSION: i32 = 1;
/// For an upper case letter of the query that is an upper case letter of the text: `MC` is rather
/// `MyComponent` than `mycomponent`.
const SAME_CASE: i32 = 1;

const NONE: i32 = i32::MIN;

/// A query, made once for all the texts.
#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    words: Vec<Vec<Wanted>>,
}

#[derive(Clone, Copy, Debug)]
struct Wanted {
    lower: char,
    is_upper: bool,
}

impl Pattern {
    pub(crate) fn new(query: &str) -> Self {
        let mut left = QUERY_LIMIT;
        let mut words = Vec::new();
        for word in query.split_whitespace() {
            let word: Vec<Wanted> = word
                .chars()
                .take(left)
                .map(|character| Wanted {
                    lower: lowercase(character),
                    is_upper: character.is_uppercase(),
                })
                .collect();
            left -= word.len();
            if !word.is_empty() {
                words.push(word);
            }
        }
        Self { words }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// The places of a match: indices of characters of the text, in order.
pub(crate) type Positions = Vec<usize>;

/// Matches patterns with texts. It keeps its buffers between the texts: matching 100 thousand names
/// allocates nothing.
#[derive(Default)]
pub(crate) struct Matcher {
    lower: Vec<char>,
    is_upper: Vec<bool>,
    bonus: Vec<i32>,
    previous: Vec<i32>,
    current: Vec<i32>,
    /// For the places: where the match of the previous character of the word ends, per character of the
    /// word and of the text.
    from: Vec<u16>,
}

impl Matcher {
    /// How well the pattern matches the text, the greater the better. `None` if it does not.
    pub(crate) fn score(&mut self, pattern: &Pattern, text: &str) -> Option<i32> {
        if !pattern.words.iter().all(|word| is_subsequence(word, text)) {
            return None;
        }
        self.load(text);
        let mut score = 0;
        for word in &pattern.words {
            score += self.best(word, false)?.0;
        }
        Some(score)
    }

    /// The same and the places of the best match.
    pub(crate) fn positions(&mut self, pattern: &Pattern, text: &str) -> Option<(i32, Positions)> {
        if !pattern.words.iter().all(|word| is_subsequence(word, text)) {
            return None;
        }
        self.load(text);
        let mut score = 0;
        let mut positions = Vec::new();
        for word in &pattern.words {
            let (found, places) = self.best(word, true)?;
            score += found;
            positions.extend(places);
        }
        positions.sort_unstable();
        positions.dedup();
        Some((score, positions))
    }

    fn load(&mut self, text: &str) {
        self.lower.clear();
        self.is_upper.clear();
        self.bonus.clear();
        let mut characters = text.chars().take(TEXT_LIMIT).peekable();
        let mut previous: Option<char> = None;
        while let Some(character) = characters.next() {
            let is_start = match previous {
                None => true,
                Some(previous) if !previous.is_alphanumeric() => true,
                // `file2`, `v2Api`
                Some(previous) if previous.is_numeric() != character.is_numeric() => {
                    character.is_alphanumeric()
                }
                Some(_) if !character.is_uppercase() => false,
                // `closeTab`, `HTTPProxy`
                Some(previous) => {
                    let next = characters.peek();
                    previous.is_lowercase()
                        || previous.is_uppercase() && next.is_some_and(|next| next.is_lowercase())
                }
            };
            let mut bonus = MATCH;
            if is_start {
                bonus += WORD_START;
            }
            if previous.is_none() {
                bonus += TEXT_START;
            }
            self.lower.push(lowercase(character));
            self.is_upper.push(character.is_uppercase());
            self.bonus.push(bonus);
            previous = Some(character);
        }
    }

    /// The best way to find the word in the loaded text: its score and, if asked, its places.
    fn best(&mut self, word: &[Wanted], with_places: bool) -> Option<(i32, Positions)> {
        let length = self.lower.len();
        if word.is_empty() {
            return Some((0, Vec::new()));
        }
        if word.len() > length {
            return None;
        }
        self.previous.clear();
        self.previous.resize(length, NONE);
        self.current.clear();
        self.current.resize(length, NONE);
        if with_places {
            self.from.clear();
            self.from.resize(word.len() * length, u16::MAX);
        }
        for (index, wanted) in word.iter().enumerate() {
            // The best end of the part before that is not right before this character, less what the
            // characters between them cost.
            let mut best_before = NONE;
            let mut best_at = u16::MAX;
            for at in 0..length {
                if at >= 2 {
                    if best_before != NONE {
                        best_before -= GAP_EXTENSION;
                    }
                    let gap_of_one = match self.previous[at - 2] {
                        NONE => NONE,
                        score => score - GAP_START,
                    };
                    if gap_of_one > best_before {
                        best_before = gap_of_one;
                        best_at = (at - 2) as u16;
                    }
                }
                let adjacent = match at {
                    0 => NONE,
                    _ => self.previous[at - 1],
                };
                let (before, came_from) = match index {
                    0 => (0, u16::MAX),
                    _ => {
                        let consecutive = match adjacent {
                            NONE => NONE,
                            score => score + CONSECUTIVE,
                        };
                        if consecutive >= best_before {
                            (consecutive, (at as u16).wrapping_sub(1))
                        } else {
                            (best_before, best_at)
                        }
                    }
                };
                self.current[at] = if self.lower[at] == wanted.lower && before != NONE {
                    let same_case = wanted.is_upper && self.is_upper[at];
                    let mut bonus = self.bonus[at] + if same_case { SAME_CASE } else { 0 };
                    // The first character of a word of the query at the start of a word counts twice.
                    if index == 0 && self.bonus[at] > MATCH + TEXT_START {
                        bonus += WORD_START;
                    }
                    if with_places {
                        self.from[index * length + at] = came_from;
                    }
                    before + bonus
                } else {
                    NONE
                };
            }
            std::mem::swap(&mut self.previous, &mut self.current);
        }
        let (end, score) = self
            .previous
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, score)| score != NONE)
            // The first of the equal ones: the match nearer to the start.
            .max_by(|(at, score), (other_at, other)| score.cmp(other).then(other_at.cmp(at)))?;
        if !with_places {
            return Some((score, Vec::new()));
        }
        let mut places = vec![end];
        let mut at = end;
        for index in (1..word.len()).rev() {
            at = usize::from(self.from[index * length + at]);
            places.push(at);
        }
        // In any order: `positions` sorts them with the places of the other words.
        Some((score, places))
    }
}

/// Whether the characters of the word are in the text in their order. Cheap: most texts end here.
fn is_subsequence(word: &[Wanted], text: &str) -> bool {
    let mut wanted = word.iter().peekable();
    for character in text.chars().take(TEXT_LIMIT) {
        let Some(next) = wanted.peek() else {
            return true;
        };
        if lowercase(character) == next.lower {
            wanted.next();
        }
    }
    wanted.peek().is_none()
}

/// The first character of the lower case: one character of a text is one of its lower case, so the places
/// stay where they are (`İ` has two characters in lower case).
pub(crate) fn lowercase(character: char) -> char {
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    character.to_lowercase().next().unwrap_or(character)
}

/// The places of characters as parts of the text in UTF-16 code units, side by side ones joined.
pub(crate) fn spans(text: &str, positions: &[usize]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut wanted = positions.iter().peekable();
    let mut unit = 0;
    for (index, character) in text.chars().enumerate() {
        let Some(&&next) = wanted.peek() else {
            break;
        };
        let width = character.len_utf16() as u32;
        if index == next {
            wanted.next();
            match spans.last_mut() {
                Some(last) if last.end == unit => last.end += width,
                _ => spans.push(Span {
                    start: unit,
                    end: unit + width,
                }),
            }
        }
        unit += width;
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(query: &str, text: &str) -> Option<i32> {
        Matcher::default().score(&Pattern::new(query), text)
    }

    /// What the places of a match are, as text.
    fn matched(query: &str, text: &str) -> String {
        let (_, positions) = Matcher::default()
            .positions(&Pattern::new(query), text)
            .unwrap_or_else(|| panic!("`{query}` finds `{text}`"));
        let characters: Vec<char> = text.chars().collect();
        positions.iter().map(|&at| characters[at]).collect()
    }

    #[test]
    fn nav6_a_query_matches_characters_in_their_order_in_any_case() {
        for (query, text) in [
            ("main", "main.ts"),
            ("MAIN", "main.ts"),
            ("mts", "main.ts"),
            ("mc", "MyComponent.tsx"),
            ("my comp", "MyComponent.tsx"),
            ("comp my", "MyComponent.tsx"),
            ("главн", "Главная.ts"),
            ("ГЛАВН", "главная.ts"),
            ("я", "İя.ts"),
            ("i", "İя.ts"),
            ("👋", "👋-hello.ts"),
            ("aß", "Straße.md"),
        ] {
            assert!(score(query, text).is_some(), "`{query}` finds `{text}`");
        }
        for (query, text) in [
            ("a", ""),
            ("niam", "main.ts"),
            ("mainn", "main.ts"),
            ("x", "main.ts"),
            ("главная2", "главная.ts"),
        ] {
            assert_eq!(score(query, text), None, "`{query}` does not find `{text}`");
        }
        assert_eq!(score("", "main.ts"), Some(0));
        assert!(Pattern::new(" \t ").is_empty());
    }

    #[test]
    fn nav6_a_better_match_has_a_greater_score() {
        for (query, better, worse) in [
            ("mc", "MyComponent.tsx", "music.ts"),
            ("comp", "Component.tsx", "uncompiled.ts"),
            ("comp", "my-component.ts", "mycomponent.ts"),
            ("ut", "user-table.ts", "output.ts"),
            ("app", "App.tsx", "wrapper.tsx"),
            ("MC", "MyComponent.tsx", "mycomponent.tsx"),
            ("idx", "index.ts", "sidebar-x.ts"),
            ("v2", "api-v2.ts", "very2.ts"),
            ("гл", "главная.ts", "углы.ts"),
        ] {
            let score = |text| score(query, text).unwrap_or_else(|| panic!("{text}"));
            assert!(
                score(better) > score(worse),
                "`{query}`: `{better}` is better than `{worse}`"
            );
        }
    }

    /// Not the first way to find the characters, but the best one.
    #[test]
    fn nav6_the_places_are_the_best_way_to_find_the_query() {
        for (query, text, places) in [
            ("comp", "computer/component.ts", "comp"),
            ("mc", "MyComponent.tsx", "MC"),
            ("ts", "test/tools.ts", "ts"),
            ("main", "domain-main.ts", "main"),
            ("я", "İя.ts", "я"),
            ("gl", "главная.ts", ""),
        ] {
            if places.is_empty() {
                assert_eq!(score(query, text), None);
                continue;
            }
            assert_eq!(matched(query, text), places, "`{query}` in `{text}`");
        }
        // Side by side at the start of a word is better than two starts of words.
        let (_, positions) = Matcher::default()
            .positions(&Pattern::new("ts"), "test/tools.ts")
            .unwrap();
        assert_eq!(positions, [11, 12]);
    }

    #[test]
    fn nav6_places_are_parts_of_the_text_in_utf16_units() {
        let text = "👋İя-main.ts";
        let (_, positions) = Matcher::default()
            .positions(&Pattern::new("я main"), text)
            .unwrap();
        // 👋 is two units, İ one.
        assert_eq!(
            spans(text, &positions),
            [Span { start: 3, end: 4 }, Span { start: 5, end: 9 }]
        );
        assert_eq!(spans(text, &[]), []);
    }

    /// The work does not grow with what the user typed or a name has (REL-1).
    #[test]
    fn rel1_long_texts_and_queries_are_cut() {
        let text = format!("{}end", "x".repeat(TEXT_LIMIT));
        assert_eq!(score("end", &text), None);
        assert!(score(&"x".repeat(10 * TEXT_LIMIT), &text).is_some());
        let long = "й".repeat(10_000);
        assert!(score(&long, &long).is_some());
    }

    /// One matcher for many texts gives what a new one gives.
    #[test]
    fn nav6_the_buffers_do_not_leak_from_one_text_to_the_next() {
        let mut matcher = Matcher::default();
        let pattern = Pattern::new("ab");
        for text in ["a-b-c-d-e-f-g", "ab", "", "xaxb", "b a"] {
            assert_eq!(
                matcher.positions(&pattern, text),
                Matcher::default().positions(&pattern, text),
                "{text}"
            );
            assert_eq!(matcher.score(&pattern, text), score("ab", text), "{text}");
        }
    }
}
