//! Search and replace in a file (ED-3): the engine, without a window. The panel is
//! [`FindPanel`](crate::find_panel::FindPanel).
//!
//! The query is a regular expression of the crate `regex` or a text that is matched as it is. Case is
//! folded by Unicode: `привет` finds `ПРИВЕТ`. A whole word is a match that has no letter, digit, `_` or
//! `$` right before or after it, the letters of every script. In a replacement of a regular expression
//! `$1`, `${1}` and `${name}` are groups, `$$` is a dollar, `\n` and `\t` are a line break and a tab.

use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

use regex::{Regex, RegexBuilder};

/// What is searched for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_words: bool,
    pub regex: bool,
}

/// Why a query finds nothing at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryError {
    Empty,
    /// The text of the error of the crate `regex`.
    BadRegex(String),
}

/// A query that can run.
#[derive(Clone, Debug)]
pub struct Matcher {
    regex: Regex,
    whole_words: bool,
    /// The replacement is a template with groups.
    is_regex: bool,
}

/// How often a long search looks whether it is still wanted.
const CANCEL_CHECK: usize = 4096;

/// A regular expression this large is refused rather than compiled for seconds.
const REGEX_SIZE_LIMIT: usize = 4 << 20;

impl Query {
    pub fn matcher(&self) -> Result<Matcher, QueryError> {
        if self.text.is_empty() {
            return Err(QueryError::Empty);
        }
        let pattern = match self.regex {
            true => self.text.clone(),
            false => regex::escape(&self.text),
        };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .multi_line(true)
            .size_limit(REGEX_SIZE_LIMIT)
            .build()
            .map_err(|error| QueryError::BadRegex(error.to_string()))?;
        Ok(Matcher {
            regex,
            whole_words: self.whole_words,
            is_regex: self.regex,
        })
    }
}

/// A letter of any script, a digit, `_` or `$`: what an identifier of JavaScript is made of.
pub fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

impl Matcher {
    /// The matches in `text` within `scope`, in order, without empty ones. `None` when `cancelled` became
    /// true meanwhile.
    pub fn find_all(
        &self,
        text: &str,
        scope: Option<Range<usize>>,
        cancelled: &AtomicBool,
    ) -> Option<Vec<Range<usize>>> {
        let scope = scope.unwrap_or(0..text.len());
        let mut found = Vec::new();
        let mut start = scope.start;
        let mut checked = 0;
        while start <= scope.end {
            let Some(matched) = self.regex.find_at(&text[..scope.end], start) else {
                break;
            };
            checked += 1;
            if checked % CANCEL_CHECK == 0 && cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let range = matched.range();
            if range.is_empty() {
                // An empty match moves on by one character.
                let next = text[range.end..].chars().next();
                start = range.end + next.map_or(1, char::len_utf8);
                continue;
            }
            start = range.end;
            if !self.whole_words || is_whole_word(text, &range) {
                found.push(range);
            }
        }
        Some(found)
    }

    /// Whether `range` of `text` is a match by itself: what a selection is when it was found.
    pub fn is_match(&self, text: &str, range: &Range<usize>) -> bool {
        let matched = self.regex.find_at(&text[..range.end], range.start);
        matched.is_some_and(|matched| matched.range() == *range)
            && (!self.whole_words || is_whole_word(text, range))
    }

    /// What replaces the match `range` of `text`.
    pub fn replacement(&self, text: &str, range: &Range<usize>, template: &str) -> String {
        if !self.is_regex {
            return template.to_owned();
        }
        let captures = self.regex.captures_at(&text[..range.end], range.start);
        let Some(captures) = captures.filter(|captures| captures.get_match().range() == *range)
        else {
            return template.to_owned();
        };
        let mut replaced = String::new();
        captures.expand(&unescape(template), &mut replaced);
        replaced
    }
}

fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    !before.is_some_and(is_word_character) && !after.is_some_and(is_word_character)
}

/// `\n`, `\t` and `\\` of a replacement; any other backslash stays.
fn unescape(template: &str) -> String {
    let mut unescaped = String::with_capacity(template.len());
    let mut characters = template.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            unescaped.push(character);
            continue;
        }
        match characters.next() {
            Some('n') => unescaped.push('\n'),
            Some('t') => unescaped.push('\t'),
            Some('\\') => unescaped.push('\\'),
            Some(other) => {
                unescaped.push('\\');
                unescaped.push(other);
            }
            None => unescaped.push('\\'),
        }
    }
    unescaped
}

/// The number of the match at or after `offset`, from the first one again after the last.
pub fn next_match(matches: &[Range<usize>], offset: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let after = matches.partition_point(|range| range.start < offset);
    Some(after % matches.len())
}

/// The number of the match before `offset`, from the last one again before the first.
pub fn previous_match(matches: &[Range<usize>], offset: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let before = matches.partition_point(|range| range.end <= offset);
    Some(before.checked_sub(1).unwrap_or(matches.len() - 1))
}

#[cfg(test)]
// Single ranges are what is found.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn query(text: &str) -> Query {
        Query {
            text: text.into(),
            ..Query::default()
        }
    }

    fn found(query: &Query, text: &str) -> Vec<String> {
        let matcher = query.matcher().unwrap();
        let ranges = matcher
            .find_all(text, None, &AtomicBool::new(false))
            .unwrap();
        ranges
            .into_iter()
            .map(|range| text[range].to_owned())
            .collect()
    }

    /// ED-3, ED-7: case is folded in every script; a match of the case only when asked.
    #[test]
    fn ed3_case_is_folded_in_cyrillic_too() {
        let text = "Привет привет ПРИВЕТ hello HELLO";
        assert_eq!(
            found(&query("привет"), text),
            ["Привет", "привет", "ПРИВЕТ"]
        );
        let matching = Query {
            match_case: true,
            ..query("привет")
        };
        assert_eq!(found(&matching, text), ["привет"]);
        assert_eq!(found(&query("Hello"), text), ["hello", "HELLO"]);
    }

    /// ED-3: a whole word has no letter of any script, digit, `_` or `$` around it.
    #[test]
    fn ed3_a_whole_word_is_not_a_part_of_another() {
        let text = "cost costs $cost cost_1 цена-cost (cost) ценаcost cost🚀";
        let words = Query {
            whole_words: true,
            ..query("cost")
        };
        assert_eq!(found(&words, text), ["cost", "cost", "cost", "cost"]);
        assert_eq!(found(&query("cost"), text).len(), 8);
        let cyrillic = Query {
            whole_words: true,
            ..query("цена")
        };
        assert_eq!(found(&cyrillic, "цена ценам цена-x"), ["цена", "цена"]);
    }

    /// ED-3: a regular expression, its groups in the replacement; a text is matched as it is.
    #[test]
    fn ed3_regular_expressions_have_groups_in_the_replacement() {
        let text = "let a = 1;\nlet бета = 22;\n";
        let regex = Query {
            regex: true,
            ..query(r"let (\w+) = (?<n>\d+);")
        };
        let matcher = regex.matcher().unwrap();
        let ranges = matcher
            .find_all(text, None, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(ranges.len(), 2);
        let replaced: Vec<_> = ranges
            .iter()
            .map(|range| matcher.replacement(text, range, "const $1 = ${n}0; // $$\\t"))
            .collect();
        assert_eq!(
            replaced,
            ["const a = 10; // $\t", "const бета = 220; // $\t"]
        );
        // Not a regular expression: the dot is a dot, and `$1` is what it says.
        let literal = query("a.b");
        assert_eq!(found(&literal, "a.b axb"), ["a.b"]);
        let matcher = literal.matcher().unwrap();
        assert_eq!(matcher.replacement("a.b", &(0..3), "$1\\n"), "$1\\n");
        // `^` and `$` are the ones of lines.
        let lines = Query {
            regex: true,
            ..query("^let")
        };
        assert_eq!(found(&lines, text), ["let", "let"]);
    }

    /// ED-3, ED-7: emoji, ZWJ sequences and combining marks are matched as they are; an empty match is
    /// not a match.
    #[test]
    fn ed3_emoji_and_combining_marks_are_matched_whole() {
        let text = "a👩‍👩‍👧b 🚀 e\u{301} é";
        assert_eq!(found(&query("👩‍👩‍👧"), text), ["👩‍👩‍👧"]);
        assert_eq!(found(&query("e\u{301}"), text), ["e\u{301}"]);
        let empty = Query {
            regex: true,
            ..query("x*")
        };
        assert_eq!(found(&empty, text), [""; 0]);
        let any = Query {
            regex: true,
            ..query(".")
        };
        assert_eq!(found(&any, "🚀ё").len(), 2);
    }

    /// ED-3: what is wrong with a query is said.
    #[test]
    fn ed3_a_bad_query_says_why() {
        assert_eq!(query("").matcher().err(), Some(QueryError::Empty));
        let bad = Query {
            regex: true,
            ..query("(a")
        };
        assert!(matches!(bad.matcher(), Err(QueryError::BadRegex(_))));
        // The same text is fine when it is not a regular expression.
        assert!(query("(a").matcher().is_ok());
    }

    /// ED-3: the search stays within a part of the text; a cancelled one gives nothing.
    #[test]
    fn ed3_a_search_stays_in_its_scope_and_stops_when_cancelled() {
        let text = "ab ab ab ab";
        let matcher = query("ab").matcher().unwrap();
        let no = AtomicBool::new(false);
        assert_eq!(matcher.find_all(text, Some(3..7), &no), Some(vec![3..5]));
        assert_eq!(
            matcher.find_all(text, Some(3..8), &no),
            Some(vec![3..5, 6..8])
        );
        let many = "ab ".repeat(CANCEL_CHECK * 2);
        assert_eq!(matcher.find_all(&many, None, &AtomicBool::new(true)), None);
        assert!(matcher.is_match(text, &(3..5)));
        assert!(!matcher.is_match(text, &(3..4)));
    }

    /// ED-3: next and previous go round.
    #[test]
    fn ed3_next_and_previous_matches_go_round() {
        let matches = [2..4, 6..8, 10..12];
        assert_eq!(next_match(&matches, 0), Some(0));
        assert_eq!(next_match(&matches, 2), Some(0));
        assert_eq!(next_match(&matches, 3), Some(1));
        assert_eq!(next_match(&matches, 11), Some(0));
        assert_eq!(previous_match(&matches, 12), Some(2));
        assert_eq!(previous_match(&matches, 8), Some(1));
        assert_eq!(previous_match(&matches, 7), Some(0));
        assert_eq!(previous_match(&matches, 2), Some(2));
        assert_eq!(next_match(&[], 0), None);
        assert_eq!(previous_match(&[], 0), None);
    }
}
