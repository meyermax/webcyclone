//! Search and replace in a file (ED-3, E13, E14): the engine, without a window. It answers as the one of `main`
//! (`crates/editor/src/find.rs`), with the case of a match kept in its replacement.
//!
//! The query is a text that is matched as it is, of several lines too, or a regular expression of the crate `regex`, where
//! `^` and `$` are the ends of a line. Case is folded by Unicode: `привет` finds `ПРИВЕТ`. A whole word is a match that has
//! no letter, digit, `_` or `$` right before or after it, the letters of every script. What a replacement of an expression
//! says is read in [`super::template`].

use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};

use regex::{Regex, RegexBuilder};

use super::template::{self, BadTemplate, Template};
use crate::editor::{language::completion::is_part_of_a_name, text};

/// What is searched for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_words: bool,
    /// The text is a regular expression.
    pub is_regex: bool,
}

/// A regular expression that cannot be read, with what is wrong with it, in the words of the crate `regex`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadExpression(pub String);

/// A query that can run.
#[derive(Clone, Debug)]
pub struct Matcher {
    wanted: Wanted,
    whole_words: bool,
}

#[derive(Clone, Debug)]
enum Wanted {
    Exact(String),
    /// The characters after [`fold`].
    AnyCase(Vec<char>),
    Expression(Regex),
}

/// An expression larger than this is refused rather than compiled for seconds.
const EXPRESSION_SIZE: usize = 4 << 20;

/// How often a long search looks whether it is still wanted.
const CANCEL_CHECK: usize = 4096;

impl Query {
    /// A text in its case.
    pub fn exact(text: &str, whole_words: bool) -> Self {
        Self {
            text: text.to_owned(),
            match_case: true,
            whole_words,
            is_regex: false,
        }
    }

    /// The query that finds `text` as it is with the switches of this one.
    pub fn with_text(&self, text: &str) -> Self {
        Self {
            text: match self.is_regex {
                true => regex::escape(text),
                false => text.to_owned(),
            },
            ..self.clone()
        }
    }

    /// `None` when nothing is searched for.
    pub fn matcher(&self) -> Result<Option<Matcher>, BadExpression> {
        if self.text.is_empty() {
            return Ok(None);
        }
        let wanted = match (self.is_regex, self.match_case) {
            (true, _) => Wanted::Expression(self.expression()?),
            (_, true) => Wanted::Exact(self.text.clone()),
            (_, false) => Wanted::AnyCase(self.text.chars().map(fold).collect()),
        };
        Ok(Some(Matcher {
            wanted,
            whole_words: self.whole_words,
        }))
    }

    fn expression(&self) -> Result<Regex, BadExpression> {
        let built = RegexBuilder::new(&self.text)
            .case_insensitive(!self.match_case)
            .multi_line(true)
            .size_limit(EXPRESSION_SIZE)
            .dfa_size_limit(EXPRESSION_SIZE)
            .build();
        built.map_err(|error| {
            // The error shows the expression with a mark under the place, and says what is wrong last.
            let error = error.to_string();
            let says = error.lines().last().unwrap_or_default();
            BadExpression(says.trim_start_matches("error: ").to_owned())
        })
    }
}

/// The character that stands for all the cases of a letter: `σ` for `Σ`, `σ` and `ς`. A letter whose other case is
/// several characters is itself.
fn fold(character: char) -> char {
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    let mut upper = character.to_uppercase();
    let upper = match upper.len() {
        1 => upper.next().unwrap_or(character),
        _ => character,
    };
    let mut lower = upper.to_lowercase();
    match lower.len() {
        1 => lower.next().unwrap_or(upper),
        _ => upper,
    }
}

impl Matcher {
    /// The matches in `text`, in order: the ones that lie within one of `scopes`, which are in order and apart, or all of
    /// them when there are none. `None` when `cancelled` became true meanwhile.
    ///
    /// A match is one of the whole text: a whole word is one by what is around a scope too.
    pub fn find_all(
        &self,
        text: &str,
        scopes: &[Range<usize>],
        cancelled: &AtomicBool,
    ) -> Option<Vec<Range<usize>>> {
        let everywhere = 0..text.len();
        let scopes = match scopes.is_empty() {
            true => std::slice::from_ref(&everywhere),
            false => scopes,
        };
        let mut found = Vec::new();
        for scope in scopes {
            for range in self.find_in(text, scope.clone()) {
                found.push(range);
                if found.len() % CANCEL_CHECK == 0 && cancelled.load(Ordering::Relaxed) {
                    return None;
                }
            }
        }
        Some(found)
    }

    /// The matches within the bytes `scope`, one after another: none overlaps the one before. An expression may match
    /// between two characters, such as `^`; not right after another match.
    pub fn find_in<'t>(
        &'t self,
        text: &'t str,
        scope: Range<usize>,
    ) -> impl Iterator<Item = Range<usize>> + 't {
        let text_before_the_end = &text[..scope.end];
        // `None` after the last character: an empty match may be there too.
        let after = move |at: usize| {
            let next = text_before_the_end[at..].chars().next();
            next.map(|next| at + next.len_utf8())
        };
        let (mut at, mut last_end) = (Some(scope.start), None);
        std::iter::from_fn(move || {
            loop {
                let range = self.wanted.find(text_before_the_end, at?)?;
                if range.is_empty() && last_end == Some(range.start) {
                    at = after(range.start);
                    continue;
                }
                if !self.whole_words || is_whole_word(text, &range) {
                    at = Some(range.end);
                    last_end = at;
                    return Some(range);
                }
                // A whole word may begin inside of what is none: `a a` in `xa a a`.
                at = after(range.start);
            }
        })
    }

    /// Reads what is put in the place of the matches: for an expression it may have groups.
    pub fn read(&self, new: &str) -> Result<Template, BadTemplate> {
        match &self.wanted {
            Wanted::Expression(expression) => {
                let groups: Vec<_> = expression.capture_names().collect();
                template::parse(new, &groups)
            }
            _ => Ok(Template::of(new)),
        }
    }

    /// What replaces the match `range` of `text`, found within one of `scopes`: `new`, with `keep_case` in the case of the
    /// match.
    pub fn replacement(
        &self,
        text: &str,
        scopes: &[Range<usize>],
        range: &Range<usize>,
        new: &Template,
        keep_case: bool,
    ) -> String {
        let groups = match &self.wanted {
            Wanted::Expression(expression) => {
                // The text as it was searched: up to the end of the scope.
                let is_around = |scope: &&Range<usize>| scope.end >= range.end;
                let end = scopes.iter().find(is_around).map(|scope| scope.end);
                let text = &text[..end.unwrap_or(text.len())];
                expression.captures_at(text, range.start)
            }
            _ => None,
        };
        let new = new.expand(|number| Some(groups.as_ref()?.get(number)?.as_str()));
        match keep_case {
            true => template::in_the_case_of(&text[range.clone()], &new),
            false => new,
        }
    }
}

impl Wanted {
    /// The first match at or after the byte `from`.
    fn find(&self, text: &str, from: usize) -> Option<Range<usize>> {
        match self {
            // With the text before it: `^` and `\b` are about that too.
            Self::Expression(expression) => {
                expression.find_at(text, from).map(|found| found.range())
            }
            Self::Exact(wanted) => {
                let at = from + text[from..].find(wanted)?;
                Some(at..at + wanted.len())
            }
            Self::AnyCase(wanted) => {
                let (first, rest) = wanted.split_first()?;
                text[from..].char_indices().find_map(|(at, character)| {
                    if fold(character) != *first {
                        return None;
                    }
                    let at = from + at;
                    let mut after = text[at + character.len_utf8()..].chars();
                    let is_here = rest
                        .iter()
                        .all(|wanted| after.next().map(fold) == Some(*wanted));
                    is_here.then(|| at..text.len() - after.as_str().len())
                })
            }
        }
    }
}

/// Whether a match is not a part of a longer word: a side of it that is a sign, such as the dot of `.name`, may stand
/// right after a word. The search in the project has the same rule (`crates/builtin/search/src/text.rs`).
fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    let found = &text[range.clone()];
    let ends = |inside: Option<char>, outside: Option<char>| {
        !inside.is_none_or(is_part_of_a_name) || !outside.is_some_and(is_part_of_a_name)
    };
    let before = text[..range.start].chars().next_back();
    let after = text[range.end..].chars().next();
    ends(found.chars().next(), before) && ends(found.chars().next_back(), after)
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

/// The number of the match that is exactly `range`: the one that is selected.
pub fn number_of(matches: &[Range<usize>], range: &Range<usize>) -> Option<usize> {
    let number = matches
        .binary_search_by_key(&range.start, |range| range.start)
        .ok()?;
    (matches[number] == *range).then_some(number)
}

/// What became of the text since it was searched, as one edit: the bytes `start..old_end` of the text of the search are
/// the bytes `start..new_end` of the text now. The matches around it move with the text until the next search, whatever
/// their number: nothing is counted before one is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    edit: Option<(usize, usize, usize)>,
}

impl Moved {
    pub fn between(before: &str, after: &str) -> Self {
        let edit = text::difference(before, after);
        Self {
            edit: edit.map(|(old, new)| (old.start, old.end, old.start + new.len())),
        }
    }

    /// Where a part of the text is now, such as the one that is searched in: it grows with what is typed inside of it.
    pub fn part(&self, part: &Range<usize>) -> Range<usize> {
        let Some((start, old_end, new_end)) = self.edit else {
            return part.clone();
        };
        let moved = |at: usize, inside: usize| match at {
            at if at < start => at,
            at if at >= old_end => at - old_end + new_end,
            _ => inside,
        };
        let from = match part.start == start {
            true => start,
            false => moved(part.start, start),
        };
        from..moved(part.end, new_end).max(from)
    }

    /// Where a match of the search is now; `None` when the text of it changed.
    pub fn place(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let Some((start, old_end, new_end)) = self.edit else {
            return Some(range.clone());
        };
        if range.end <= start {
            return Some(range.clone());
        }
        (range.start >= old_end)
            .then(|| range.start - old_end + new_end..range.end - old_end + new_end)
    }

    /// The matches of the search that are within the bytes `seen` of the text now, where they are now.
    pub fn within(&self, matches: &[Range<usize>], seen: &Range<usize>) -> Vec<Range<usize>> {
        // Both ends of the part in the text of the search, wide enough: `place` has the last word.
        let (first, last) = match self.edit {
            None => (seen.start, seen.end),
            Some((start, old_end, new_end)) => {
                let back = |at: usize| match at {
                    at if at < start => at,
                    at if at >= new_end => at - new_end + old_end,
                    _ => start,
                };
                let last = if (start..new_end).contains(&seen.end) {
                    old_end
                } else {
                    back(seen.end)
                };
                (back(seen.start), last)
            }
        };
        let from = matches.partition_point(|range| range.end <= first);
        matches[from..]
            .iter()
            .take_while(|range| range.start < last)
            .filter_map(|range| self.place(range))
            .collect()
    }
}

/// Many edits as one, from the first of them to the end of the last: a long text is written once, not once for each
/// match. The edits are in the order of the text and apart.
pub fn joined(text: &str, edits: &[(Range<usize>, String)]) -> Option<(Range<usize>, String)> {
    let start = edits.first()?.0.start;
    let end = edits.last()?.0.end;
    let mut new = String::with_capacity(end - start);
    let mut at = start;
    for (range, by) in edits {
        new.push_str(&text[at..range.start]);
        new.push_str(by);
        at = range.end;
    }
    Some((start..end, new))
}

/// Where a place of the text is after the edits; one inside of an edit is at the end of what is new.
pub fn after(offset: usize, edits: &[(Range<usize>, String)]) -> usize {
    let before = edits.partition_point(|(range, _)| range.start < offset);
    let mut at = offset;
    for (range, new) in edits[..before].iter().rev() {
        // What is left of the place after the edit it is in counts from its end.
        at = at.max(range.end) - range.len() + new.len();
    }
    at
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

    fn expression(text: &str) -> Query {
        Query {
            is_regex: true,
            ..query(text)
        }
    }

    fn matcher(query: &Query) -> Matcher {
        query.matcher().unwrap().unwrap()
    }

    fn ranges(query: &Query, text: &str) -> Vec<Range<usize>> {
        let matcher = matcher(query);
        matcher
            .find_all(text, &[], &AtomicBool::new(false))
            .unwrap()
    }

    fn found(query: &Query, text: &str) -> Vec<String> {
        let ranges = ranges(query, text).into_iter();
        ranges.map(|range| text[range].to_owned()).collect()
    }

    /// ED-3, ED-7: case is folded in every script; a match of the case only when asked.
    #[test]
    fn e13_ed3_case_is_folded_in_cyrillic_too() {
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
        assert_eq!(found(&Query::exact("Привет", false), text), ["Привет"]);
        assert_eq!(found(&Query::exact("a.b", false), "axb a.b"), ["a.b"]);
    }

    /// ED-3: a whole word has no letter of any script, digit, `_` or `$` around it.
    #[test]
    fn e13_ed3_a_whole_word_is_not_a_part_of_another() {
        let text = "cost costs $cost cost_1 цена-cost (cost) ценаcost cost🚀";
        let words = Query {
            whole_words: true,
            ..query("cost")
        };
        assert_eq!(found(&words, text), ["cost", "cost", "cost", "cost"]);
        assert_eq!(found(&query("cost"), text).len(), 8);
        // A whole word that begins inside of a match that is none.
        let words = Query::exact("a a", true);
        assert_eq!(ranges(&words, "xa a a"), [3..6]);
        assert_eq!(
            found(&Query::exact("цена", true), "цена ценам цена-x"),
            ["цена", "цена"]
        );
        // A sign at the end of the match is no part of a word: what stands beside it does not matter.
        let member = Query::exact(".name", true);
        assert_eq!(found(&member, "a.name a.names .name"), [".name", ".name"]);
    }

    /// ED-3: a text is matched as it is, over the ends of lines too; a query of nothing finds nothing.
    #[test]
    fn e13_ed3_a_text_is_matched_as_it_is() {
        assert_eq!(found(&query("a.b"), "a.b axb"), ["a.b"]);
        assert_eq!(found(&query("(a"), "(a"), ["(a"]);
        assert_eq!(found(&query("a\nb"), "a\nb a b A\nB"), ["a\nb", "A\nB"]);
        assert_eq!(ranges(&query("aa"), "aaaaa"), [0..2, 2..4]);
        assert!(query("").matcher().unwrap().is_none());
        assert!(expression("").matcher().unwrap().is_none());
    }

    /// ED-3: the letters with several small forms are one letter, one whose capital is two characters is itself.
    #[test]
    fn e13_ed3_the_cases_of_a_letter_are_one_letter() {
        assert_eq!(found(&query("ΟΔΟΣ"), "οδος οδοσ"), ["οδος", "οδοσ"]);
        assert_eq!(found(&query("straße"), "STRAẞE strasse"), ["STRAẞE"]);
        // The match is as long as it is in the text, not in the query: `K` of Kelvin has three bytes.
        assert_eq!(ranges(&query("k!"), "\u{212a}!k!"), [0..4, 4..6]);
    }

    /// ED-3, ED-7: emoji, ZWJ sequences and combining marks are matched as they are.
    #[test]
    fn e13_ed3_emoji_and_combining_marks_are_matched_whole() {
        let text = "a👩‍👩‍👧b 🚀 e\u{301} é";
        assert_eq!(found(&query("👩‍👩‍👧"), text), ["👩‍👩‍👧"]);
        assert_eq!(found(&query("e\u{301}"), text), ["e\u{301}"]);
    }

    /// ED-3, E34: the search stays within the parts of the text it is given and sees what is around them; a cancelled one
    /// gives nothing.
    #[test]
    fn e34_ed3_a_search_stays_in_its_scopes_and_stops_when_cancelled() {
        let text = "ab ab ab ab";
        let matcher = matcher(&query("ab"));
        let no = AtomicBool::new(false);
        let within = |scopes: &[Range<usize>]| matcher.find_all(text, scopes, &no).unwrap();
        assert_eq!(within(&[3..7]), [3..5]);
        assert_eq!(within(&[3..8]), [3..5, 6..8]);
        assert_eq!(within(&[0..2, 6..11]), [0..2, 6..8, 9..11]);
        // The word goes on after the scope: not a whole one.
        let words = Query::exact("ab", true).matcher().unwrap().unwrap();
        assert_eq!(words.find_all("abc", &[0..2], &no), Some(vec![]));
        assert_eq!(words.find_all("ab c", &[0..2], &no), Some(vec![0..2]));
        let many = "ab ".repeat(CANCEL_CHECK * 2);
        assert_eq!(matcher.find_all(&many, &[], &AtomicBool::new(true)), None);
    }

    /// ED-69: an expression is matched line by line, in any case unless it is asked for, and as a whole word when it is.
    #[test]
    fn e13_ed69_a_regular_expression_is_searched_for() {
        let text = "let a1 = B22;\nlet b = c3;";
        assert_eq!(found(&expression(r"\b[a-c]\d+"), text), ["a1", "B22", "c3"]);
        let matching = Query {
            match_case: true,
            ..expression(r"\b[a-c]\d+")
        };
        assert_eq!(found(&matching, text), ["a1", "c3"]);
        assert_eq!(
            found(&expression("^let .*"), text),
            ["let a1 = B22;", "let b = c3;"]
        );
        assert_eq!(found(&expression(r";\nlet"), text), [";\nlet"]);
        let words = Query {
            whole_words: true,
            ..expression(r"[a-z]\d")
        };
        assert_eq!(found(&words, text), ["a1", "c3"]);
        assert_eq!(found(&expression("ПРИ.ет"), "привет"), ["привет"]);
    }

    /// ED-69: an expression may match between two characters: at the start of each line, at its end; not where another
    /// match just ended.
    #[test]
    fn e13_ed69_an_expression_matches_the_ends_of_lines() {
        assert_eq!(ranges(&expression("^"), "я\n\nb"), [0..0, 3..3, 4..4]);
        assert_eq!(ranges(&expression("$"), "я\n\nb"), [2..2, 3..3, 5..5]);
        assert_eq!(ranges(&expression("a*"), "aaяa"), [0..2, 4..5]);
        assert_eq!(ranges(&expression("a*"), "яb"), [0..0, 2..2, 3..3]);
        assert_eq!(ranges(&expression("^"), ""), [0..0]);
    }

    /// ED-69, ED-72: an expression in a part of the text ends with it, and sees what is before it.
    #[test]
    fn e34_an_expression_stays_in_its_scope() {
        let no = AtomicBool::new(false);
        let within = |text: &str, scopes: &[Range<usize>]| {
            let matcher = matcher(&expression(text));
            matcher.find_all("aab aab", scopes, &no).unwrap()
        };
        assert_eq!(within("a.*", &[0..2, 5..7]), [0..2, 5..7]);
        assert_eq!(within("^a", &[1..7]), Vec::<Range<usize>>::new());
        assert_eq!(within(r"\ba", &[1..7]), [4..5]);
    }

    /// ED-69: what is wrong with an expression is said, without the picture of the place; one that is too large is
    /// refused.
    #[test]
    fn e13_ed69_a_wrong_expression_says_why() {
        let why = |text: &str| expression(text).matcher().unwrap_err().0;
        assert_eq!(why("a(b"), "unclosed group");
        assert!(why(r"\w{150}").contains("size limit"));
        assert!(query("a(b").matcher().is_ok());
    }

    /// ED-69: a text from elsewhere is found as it is, also while expressions are searched for.
    #[test]
    fn e13_a_selected_text_is_escaped_in_an_expression() {
        let text = "a.b axb";
        assert_eq!(found(&expression("x").with_text("a.b"), text), ["a.b"]);
        assert_eq!(query("x").with_text("a.b"), query("a.b"));
        assert!(expression("x").with_text("a").is_regex);
    }

    /// E14, ED-71: the groups of the match go into its replacement, by their numbers and names, in another case too; a
    /// group that is not there is refused, and a text that is no expression has none.
    #[test]
    fn e14_ed71_a_replacement_has_the_groups_of_the_match() {
        let text = "on(click) on(key)";
        let query = expression(r"on\((?<event>\w+)\)");
        let replaced = |new: &str, keeps| {
            let matcher = matcher(&query);
            let new = matcher.read(new).unwrap();
            let ranges = ranges(&query, text).into_iter();
            ranges
                .map(|range| matcher.replacement(text, &[], &range, &new, keeps))
                .collect::<Vec<_>>()
        };
        assert_eq!(replaced("off($1)", false), ["off(click)", "off(key)"]);
        assert_eq!(replaced(r"on\u${event}", false), ["onClick", "onKey"]);
        assert_eq!(replaced("ON", true), ["on", "on"]);
        assert_eq!(matcher(&query).read("$2"), Err(BadTemplate));
        // The match as it was found: the scope ends it, and what is before it counts.
        let greedy = matcher(&expression("(o.*)"));
        let new = greedy.read("<$1>").unwrap();
        assert_eq!(
            greedy.replacement(text, &[0..2, 10..12], &(10..12), &new, false),
            "<on>"
        );
        let second = matcher(&expression(r"\B(n)"));
        let new = second.read("<$1>").unwrap();
        // The `o` before it makes it a match.
        assert_eq!(second.replacement(text, &[], &(11..12), &new, false), "<n>");
    }

    /// ED-3: next and previous go round.
    #[test]
    fn e13_ed3_next_and_previous_matches_go_round() {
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
        assert_eq!(number_of(&matches, &(6..8)), Some(1));
        assert_eq!(number_of(&matches, &(6..9)), None);
        assert_eq!(number_of(&matches, &(7..8)), None);
    }

    /// E14: a match is replaced by the text as it is written, or in the case of the match.
    #[test]
    fn e14_ed3_a_match_is_replaced_in_its_case_when_asked() {
        let matcher = matcher(&query("user"));
        let text = "User USER";
        let new = matcher.read("client$1").unwrap();
        let replaced = |range, keeps| matcher.replacement(text, &[], &range, &new, keeps);
        assert_eq!(replaced(0..4, false), "client$1");
        assert_eq!(replaced(0..4, true), "Client$1");
        assert_eq!(replaced(5..9, true), "CLIENT$1");
    }

    /// E13: until the next search the matches move with the text around the edits; one that was edited is none.
    #[test]
    fn e13_the_matches_move_with_the_edits_until_the_next_search() {
        // `ab ab ab ab`: every match, and what is left of them after each edit of the text.
        let before = "ab ab ab ab".to_owned();
        let matches = ranges(&query("ab"), &before);
        for edits in [
            vec![(3..3, "xyz")],
            vec![(4..4, "x")],
            vec![(0..3, "")],
            vec![(9..11, "q"), (0..0, "--")],
            vec![(0..0, "--"), (11..13, "q")],
            vec![(3..5, "ab!"), (4..6, "")],
            vec![(6..6, "abc"), (6..9, "")],
            vec![(5..6, ""), (2..3, ""), (0..0, "\n")],
        ] {
            let mut text = before.clone();
            for (range, new) in edits.clone() {
                text.replace_range(range, new);
            }
            let moved = Moved::between(&before, &text);
            let places = moved.within(&matches, &(0..text.len()));
            assert!(
                places.iter().all(|place| text[place.clone()] == *"ab"),
                "{edits:?}: {places:?} of {text:?}"
            );
            let kept: Vec<_> = matches.iter().filter_map(|m| moved.place(m)).collect();
            assert_eq!(places, kept, "{edits:?}: all of them are within the text");
        }
        let moved = Moved::between(&before, "ab axb ab ab");
        assert_eq!(moved.within(&matches, &(0..12)), [0..2, 7..9, 10..12]);
        // Only the ones that are asked for.
        assert_eq!(moved.within(&matches, &(3..8)), [7..9]);
        assert_eq!(moved.within(&matches, &(0..3)), [0..2]);
        assert_eq!(Moved::default().within(&matches, &(4..7)), [3..5, 6..8]);
    }

    /// E34: the part that is searched in goes with the edits: before it, inside of it, over its edges.
    #[test]
    fn e34_the_part_that_is_searched_goes_with_the_edits() {
        let before = "one [two] three";
        let part = 4..9;
        for (after, expected) in [
            (before, "[two]"),
            ("o [two] three", "[two]"),
            ("one [two] 3", "[two]"),
            ("one [t--wo] three", "[t--wo]"),
            ("one [] three", "[]"),
            ("on-[two] three", "[two]"),
            ("one [tX", "[tX"),
            ("one <two> three", "<two>"),
            ("one (t three", "(t"),
        ] {
            let moved = Moved::between(before, after).part(&part);
            assert_eq!(&after[moved], expected, "{after}");
        }
    }

    /// E14: many edits are written as one, and a place of the text is found after them.
    #[test]
    fn e14_many_edits_are_one() {
        let text = "ab cd ab ef ab!";
        let edits = [
            (0..2, "x".to_owned()),
            (6..8, "long".to_owned()),
            (12..14, String::new()),
        ];
        let mut one_by_one = text.to_owned();
        for (range, new) in edits.iter().rev() {
            one_by_one.replace_range(range.clone(), new);
        }
        let (range, new) = joined(text, &edits).unwrap();
        assert_eq!(range, 0..14);
        let mut at_once = text.to_owned();
        at_once.replace_range(range, &new);
        assert_eq!(at_once, one_by_one);
        assert_eq!(joined(text, &[]), None);
        // Each letter that stays is found where it is.
        for letter in ["c", "d", "e", "f", "!"] {
            let place = after(text.find(letter).unwrap(), &edits);
            assert_eq!(&one_by_one[place..place + 1], letter);
        }
        assert_eq!(after(7, &edits), 9, "inside: after what is new");
        assert_eq!(after(0, &edits), 0);
    }
}
