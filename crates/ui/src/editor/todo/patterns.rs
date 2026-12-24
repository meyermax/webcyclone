//! What a note is (N40, NV-97, NV-99, docs/decisions/0185): the patterns of the settings of the plugin `todo`. A pattern
//! is a regular expression that is looked for in the lines of the comments. After ` ;; ` stand its words, in any order:
//! `case` minds the case, `important` or `question` is its icon, `#rrggbb` is its color:
//!
//! ```toml
//! [todo]
//! patterns = ['\btodo\b.*', '\bfixme\b.*', '\bHACK\b.* ;; case important #e0a030']
//! filters = ["Urgent ;; fixme hack"]
//! ```
//!
//! A filter is a name and, after ` ;; `, parts of the patterns it shows.

use std::{ops::Range, sync::Arc};

use regex::{Regex, RegexBuilder};
use webcyclone_core::{
    SettingsStore,
    api::{settings::Settings as _, values::Value},
};

pub const PATTERNS: &str = "todo.patterns";
pub const FILTERS: &str = "todo.filters";
/// Whether the lines after a note that are indented deeper are a part of it.
pub const CONTINUED: &str = "todo.continued-lines";
/// The words the reference looks for, in any case.
pub const STANDARD: [&str; 2] = [r"\btodo\b.*", r"\bfixme\b.*"];

/// What stands between a pattern and its words.
const WORDS: &str = ";;";
/// More patterns are not looked for: each of them is tried on each line.
const MOST: usize = 50;
/// What the size of a compiled expression may be: a person may write anything.
const SIZE: usize = 1 << 20;

/// The icon of the notes of a pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sign {
    #[default]
    Note,
    Important,
    Question,
}

#[derive(Clone, Debug)]
pub struct Pattern {
    /// The expression as the person wrote it.
    pub source: String,
    expression: Regex,
    minds_case: bool,
    /// As `0xrrggbb`; `None`: the color of the theme.
    pub color: Option<u32>,
    pub sign: Sign,
}

impl Pattern {
    /// `None`: it is no regular expression.
    fn of(written: &str) -> Option<Self> {
        let (source, words) = written.rsplit_once(WORDS).unwrap_or((written, ""));
        let source = source.trim();
        let mut pattern = Self {
            source: source.to_owned(),
            expression: Regex::new("").ok()?,
            minds_case: false,
            color: None,
            sign: Sign::Note,
        };
        for word in words.split_whitespace() {
            match word {
                "case" => pattern.minds_case = true,
                "important" => pattern.sign = Sign::Important,
                "question" => pattern.sign = Sign::Question,
                color => pattern.color = Some(color_of(color)?),
            }
        }
        pattern.expression = RegexBuilder::new(source)
            .case_insensitive(!pattern.minds_case)
            .size_limit(SIZE)
            .dfa_size_limit(SIZE)
            .build()
            .ok()
            .filter(|_| !source.is_empty())?;
        Some(pattern)
    }
}

/// `#rrggbb`.
fn color_of(word: &str) -> Option<u32> {
    let digits = word.strip_prefix('#')?;
    let is_a_color = digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_a_color.then(|| u32::from_str_radix(digits, 16).ok())?
}

/// A name for some of the patterns.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Filter {
    name: String,
    /// In lower case.
    parts: Vec<String>,
}

/// The settings as they are written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Written {
    patterns: Vec<String>,
    filters: Vec<String>,
    is_continued: bool,
}

/// All that says what a note is.
#[derive(Clone, Debug)]
pub struct Patterns {
    all: Vec<Pattern>,
    filters: Vec<Filter>,
    /// The ones that cannot be used, as the person wrote them.
    wrong: Vec<String>,
    written: Written,
}

impl Default for Patterns {
    fn default() -> Self {
        Self::of(&STANDARD.map(str::to_owned), &[], true)
    }
}

impl Patterns {
    pub fn of(patterns: &[String], filters: &[String], is_continued: bool) -> Self {
        let mut all = Vec::new();
        let mut wrong = Vec::new();
        let written = patterns.iter().filter(|written| !written.trim().is_empty());
        for written in written.take(MOST) {
            match Pattern::of(written) {
                Some(pattern) => all.push(pattern),
                None => wrong.push(written.clone()),
            }
        }
        let named = filters.iter().filter_map(|written| {
            let (name, parts) = written.split_once(WORDS)?;
            let parts = parts.split_whitespace().map(str::to_lowercase);
            let filter = Filter {
                name: name.trim().to_owned(),
                parts: parts.collect(),
            };
            (!filter.name.is_empty()).then_some(filter)
        });
        Self {
            all,
            filters: named.collect(),
            wrong,
            written: Written {
                patterns: patterns.to_vec(),
                filters: filters.to_vec(),
                is_continued,
            },
        }
    }

    /// The patterns of the settings now: `last` when they are the same ones.
    pub fn now(settings: &SettingsStore, last: &Arc<Self>) -> Arc<Self> {
        let texts = |key: &str| match settings.get(key.into()) {
            Ok(Value::Texts(texts)) => Some(texts),
            _ => None,
        };
        let now = Written {
            patterns: texts(PATTERNS).unwrap_or_else(|| STANDARD.map(str::to_owned).into()),
            filters: texts(FILTERS).unwrap_or_default(),
            is_continued: !matches!(settings.get(CONTINUED.into()), Ok(Value::Boolean(false))),
        };
        match now == last.written {
            true => last.clone(),
            false => Arc::new(Self::of(&now.patterns, &now.filters, now.is_continued)),
        }
    }

    pub fn get(&self, pattern: usize) -> Option<&Pattern> {
        self.all.get(pattern)
    }

    pub fn wrong(&self) -> &[String] {
        &self.wrong
    }

    pub fn is_continued(&self) -> bool {
        self.written.is_continued
    }

    /// The first note in a line: its pattern and where it is. Of two that begin at one place the first pattern has it.
    pub fn find(&self, line: &str) -> Option<(usize, Range<usize>)> {
        let found = self.all.iter().enumerate().filter_map(|(index, pattern)| {
            let mut found = pattern.expression.find_iter(line);
            let found = found.find(|found| !found.is_empty())?;
            Some((index, found.range()))
        });
        found.min_by_key(|(_, range)| range.start)
    }

    /// One expression that finds the lines with any of the patterns, for a search in the files that minds the case.
    /// `None`: there is nothing to look for.
    pub fn as_one(&self) -> Option<String> {
        let all = self.all.iter().map(|pattern| {
            let flag = if pattern.minds_case { "-i" } else { "i" };
            format!("(?{flag}:{})", pattern.source)
        });
        let all: Vec<String> = all.collect();
        (!all.is_empty()).then(|| all.join("|"))
    }

    /// What the notes can be filtered by: the filters of the person, then each pattern alone.
    pub fn filters(&self) -> Vec<&str> {
        let named = self.filters.iter().map(|filter| filter.name.as_str());
        let alone = self.all.iter().map(|pattern| pattern.source.as_str());
        named.chain(alone).collect()
    }

    /// Whether the notes of a pattern are shown with a filter. A filter that is gone shows all of them.
    pub fn shows(&self, filter: Option<&str>, pattern: usize) -> bool {
        let (Some(filter), Some(pattern)) = (filter, self.all.get(pattern)) else {
            return true;
        };
        if let Some(named) = self.filters.iter().find(|named| named.name == filter) {
            let source = pattern.source.to_lowercase();
            return named.parts.iter().any(|part| source.contains(part));
        }
        let is_one = self.all.iter().any(|pattern| pattern.source == filter);
        !is_one || pattern.source == filter
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patterns(written: &[&str], filters: &[&str]) -> Patterns {
        let own = |texts: &[&str]| texts.iter().map(|text| (*text).to_owned()).collect();
        let (written, filters): (Vec<String>, Vec<String>) = (own(written), own(filters));
        Patterns::of(&written, &filters, true)
    }

    /// N40, NV-99: a pattern has its case, its icon and its color; the first one of a line is its note.
    #[test]
    fn n40_nv99_the_words_of_a_pattern() {
        let all = patterns(
            &[
                r"\btodo\b.*",
                r"\bHACK\b.* ;; important case #E0a030",
                "why ;; question",
            ],
            &[],
        );
        assert!(all.wrong().is_empty());
        let said = |index: usize| {
            all.get(index)
                .map(|it| (it.source.as_str(), it.sign, it.color))
        };
        assert_eq!(said(0), Some((r"\btodo\b.*", Sign::Note, None)));
        let hack = (r"\bHACK\b.*", Sign::Important, Some(0xe0_a0_30));
        assert_eq!(said(1), Some(hack));
        assert_eq!(said(2), Some(("why", Sign::Question, None)));
        assert_eq!(all.find("a ToDo HACK"), Some((0, 2..11)));
        assert_eq!(all.find("a hack"), None);
        assert_eq!(all.find("a HACK todo"), Some((1, 2..11)));
        assert_eq!(all.find("Why not"), Some((2, 0..3)));
        assert_eq!(all.find("todos"), None);
    }

    /// N40, NV-99: what is no expression or has an unknown word is told, and the others work.
    #[test]
    fn n40_nv99_a_wrong_pattern_leaves_the_others() {
        let wrong = ["(", "a ;; blue", "b ;; #12345", " ;; case"];
        let all = patterns(&[wrong[0], wrong[1], "todo", wrong[2], wrong[3], " "], &[]);
        assert_eq!(all.wrong(), wrong);
        assert_eq!(all.find("todo"), Some((0, 0..4)));
        assert_eq!(all.as_one().as_deref(), Some("(?i:todo)"));
        assert_eq!(patterns(&[], &[]).as_one(), None);
    }

    /// N40: one expression finds what any of them does, with the case each of them minds.
    #[test]
    fn n40_one_expression_for_the_files() {
        let all = patterns(&["a|b", "C ;; case"], &[]);
        let one = Regex::new(&all.as_one().unwrap()).unwrap();
        let found = |text: &str| one.is_match(text);
        assert_eq!(
            [found("A"), found("b"), found("C"), found("c")],
            [true, true, true, false]
        );
    }

    /// N40, NV-99: a filter shows the patterns with one of its parts, a pattern shows itself, one that is gone shows all.
    #[test]
    fn n40_nv99_the_filters() {
        let all = patterns(
            &[r"\btodo\b.*", r"\bFIXME\b.*", "hack"],
            &["Urgent ;; fixme Hack", "no parts", " ;; todo"],
        );
        assert_eq!(
            all.filters(),
            ["Urgent", r"\btodo\b.*", r"\bFIXME\b.*", "hack"]
        );
        let shown = |filter| [0, 1, 2].map(|pattern| all.shows(filter, pattern));
        assert_eq!(shown(None), [true, true, true]);
        assert_eq!(shown(Some("Urgent")), [false, true, true]);
        assert_eq!(shown(Some("hack")), [false, false, true]);
        assert_eq!(shown(Some("gone")), [true, true, true]);
    }
}
