//! Fuzzy matching of titles, for palettes.

/// How much of a text and of a query is looked at: a title of a plugin may be of any length (REL-1).
const TEXT_LIMIT: usize = 200;
const QUERY_LIMIT: usize = 100;

/// For a character that is the first one of a word and for one right after the previous match.
const WORD_START: i32 = 8;
const CONSECUTIVE: i32 = 4;
/// For any matched character.
const MATCH: i32 = 1;

/// How well a query matches a text, the greater the better. `None` if it does not.
///
/// The words of the query may come in any order. A word matches when all its characters are in the text
/// one after another, not necessarily side by side: `tpt` finds `Toggle Project Tree`. Case does not
/// matter. An empty query matches everything.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let text = Text::new(text);
    let mut left = QUERY_LIMIT;
    let mut score = 0;
    for word in query.split_whitespace() {
        let word: Vec<char> = word.chars().take(left).map(lowercase).collect();
        left -= word.len();
        score += text.score(&word)?;
    }
    Some(score)
}

/// The characters in lower case, and what it gives to match each of them.
struct Text(Vec<(char, i32)>);

impl Text {
    fn new(text: &str) -> Self {
        let mut previous = None;
        let characters = text.chars().take(TEXT_LIMIT).map(|character| {
            let is_start = match previous.replace(character) {
                None => true,
                Some(previous) => {
                    !previous.is_alphanumeric()
                        || previous.is_lowercase() && character.is_uppercase()
                }
            };
            let bonus = if is_start { MATCH + WORD_START } else { MATCH };
            (lowercase(character), bonus)
        });
        Self(characters.collect())
    }

    /// The best of all the ways to find the word in the text.
    fn score(&self, word: &[char]) -> Option<i32> {
        // The best score when the part of the word seen so far ends at a character of the text.
        let mut ends: Vec<Option<i32>> = Vec::new();
        for (index, wanted) in word.iter().enumerate() {
            let mut next = Vec::with_capacity(self.0.len());
            // Of the ends before the previous character.
            let mut best: Option<i32> = None;
            for (at, (character, bonus)) in self.0.iter().enumerate() {
                let adjacent = at.checked_sub(1).and_then(|previous| *ends.get(previous)?);
                let before = match index {
                    0 => Some(0),
                    _ => adjacent.map(|score| score + CONSECUTIVE).max(best),
                };
                best = best.max(adjacent);
                let is_match = character == wanted;
                next.push(before.filter(|_| is_match).map(|score| score + bonus));
            }
            ends = next;
        }
        match word {
            [] => Some(0),
            _ => ends.into_iter().flatten().max(),
        }
    }
}

fn lowercase(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, text: &str) -> bool {
        fuzzy_score(query, text).is_some()
    }

    #[test]
    fn ui4_a_query_matches_characters_in_their_order() {
        for (query, text) in [
            ("", "Quit"),
            ("  ", "Quit"),
            ("quit", "Quit"),
            ("QUIT", "quit"),
            ("qt", "Quit"),
            ("tpt", "Toggle Project Tree"),
            ("togtree", "Toggle Project Tree"),
            ("tree toggle", "Toggle Project Tree"),
            (" project  tree ", "Toggle Project Tree"),
            ("дерево", "Показать Дерево"),
            ("2", "Level 2"),
        ] {
            assert!(matches(query, text), "`{query}` finds `{text}`");
        }
        for (query, text) in [
            ("a", ""),
            ("tiuq", "Quit"),
            ("quitt", "Quit"),
            ("toggle quit", "Toggle Project Tree"),
            ("ttt", "Toggle Tree"),
        ] {
            assert!(!matches(query, text), "`{query}` does not find `{text}`");
        }
    }

    #[test]
    fn ui4_a_better_match_has_a_greater_score() {
        for (query, better, worse) in [
            ("tree", "Toggle Project Tree", "Toggle Terrible Edge"),
            ("tog", "Toggle Tree", "Stop Logging"),
            ("pt", "Project Tree", "Open Tab"),
            ("ct", "closeTab", "closetab"),
            ("theme", "Select Theme", "The Home"),
            ("find", "Find Action", "Unfinished"),
        ] {
            let score = |text| fuzzy_score(query, text).expect(text);
            assert!(
                score(better) > score(worse),
                "`{query}`: `{better}` is better than `{worse}`"
            );
        }
        // Not the first way to match, but the best one.
        assert_eq!(
            fuzzy_score("tree", "toggle retry tree"),
            fuzzy_score("tree", "x tree")
        );
    }

    /// The work does not grow with what a plugin or the user wrote.
    #[test]
    fn rel1_long_texts_are_cut() {
        let text = format!("{}end", "x".repeat(TEXT_LIMIT));
        assert!(!matches("end", &text));
        assert!(matches(&"x".repeat(10 * TEXT_LIMIT), &text));
        let words = "x ".repeat(QUERY_LIMIT) + "end";
        assert!(matches(&words, &text), "the rest is not looked at");
    }
}
