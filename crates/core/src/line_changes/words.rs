//! What changed inside of changed lines: the words of the old lines that the new ones do not have (GT-134), and whether
//! there is nothing but other spaces (GT-135).

use std::ops::Range;

use gix_imara_diff::{Algorithm, Diff, InternedInput, TokenSource};

/// More words than this say nothing one by one.
const LARGEST: usize = 5_000;

/// The words of a text: a run of letters and digits, a run of spaces, any other sign alone.
fn words(text: &str) -> Vec<Range<usize>> {
    let kind = |sign: char| match sign {
        _ if sign.is_alphanumeric() || sign == '_' => 0,
        '\n' => 1,
        _ if sign.is_whitespace() => 2,
        _ => 3,
    };
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for (at, sign) in text.char_indices() {
        let end = at + sign.len_utf8();
        let kind = kind(sign);
        match words.last_mut() {
            Some(word) if last == Some(kind) && matches!(kind, 0 | 2) => word.end = end,
            _ => words.push(at..end),
        }
        last = Some(kind);
    }
    words
}

struct Texts<'a, 'b>(&'a str, &'b [Range<usize>]);

impl<'a> TokenSource for Texts<'a, '_> {
    type Token = &'a str;
    type Tokenizer = std::vec::IntoIter<&'a str>;

    fn tokenize(&self) -> Self::Tokenizer {
        let words = self.1.iter().map(|word| &self.0[word.clone()]);
        words.collect::<Vec<_>>().into_iter()
    }

    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.1.len()).unwrap_or(u32::MAX)
    }
}

/// The bytes of the old text whose words the new one does not have. Nothing when that would say nothing: the texts have
/// no word in common, or they are too long.
pub fn gone(old: &str, new: &str) -> Vec<Range<usize>> {
    let (before, after) = (words(old), words(new));
    if before.len() + after.len() > LARGEST {
        return Vec::new();
    }
    let input = InternedInput::new(Texts(old, &before), Texts(new, &after));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    let is_gone = |at: usize| diff.is_removed(u32::try_from(at).unwrap_or(u32::MAX));
    let is_letters = |word: &Range<usize>| old[word.clone()].starts_with(char::is_alphanumeric);
    let mut kept = before.iter().enumerate().filter(|(at, _)| !is_gone(*at));
    if !kept.any(|(_, word)| is_letters(word)) {
        return Vec::new();
    }
    let mut gone: Vec<Range<usize>> = Vec::new();
    for (at, word) in before.iter().enumerate() {
        if !is_gone(at) || &old[word.clone()] == "\n" {
            continue;
        }
        match gone.last_mut() {
            Some(last) if last.end == word.start => last.end = word.end,
            _ => gone.push(word.clone()),
        }
    }
    gone
}

/// Whether two texts differ in their spaces and line breaks only.
pub fn are_the_same_without_spaces(old: &str, new: &str) -> bool {
    fn signs(text: &str) -> impl Iterator<Item = char> {
        text.chars().filter(|sign| !sign.is_whitespace())
    }
    signs(old).eq(signs(new))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-134: the words that the new lines do not have; none when nothing is left of the line.
    #[test]
    fn g48_gt134_the_words_that_are_gone() {
        let gone = |old: &str, new: &str| -> Vec<String> {
            let gone = super::gone(old, new).into_iter();
            gone.map(|range| old[range].to_owned()).collect()
        };
        assert_eq!(gone("let total = 1;\n", "let sum = 1;\n"), ["total"]);
        assert_eq!(gone("f(a, b);\ng();\n", "f(a);\n"), [", b", "g();"]);
        assert_eq!(
            gone("let a = 1;\n", "let a = 1;\nlet b;\n"),
            Vec::<String>::new()
        );
        assert_eq!(gone("alpha();\n", "beta();\n"), Vec::<String>::new());
        assert_eq!(gone("имя = 1", "имя = 2"), ["1"]);
        let long = "a b ".repeat(LARGEST);
        assert_eq!(gone(&long, "a"), Vec::<String>::new());
    }

    /// GT-135: other spaces, tabs and line breaks are nothing but spaces.
    #[test]
    fn g48_gt135_only_the_spaces_are_other_ones() {
        assert!(are_the_same_without_spaces("a(b);\n", "  a( b );\n"));
        assert!(are_the_same_without_spaces("a(b);\n", "a(\n\tb\n);\n"));
        assert!(!are_the_same_without_spaces("a(b);\n", "a(c);\n"));
        assert!(!are_the_same_without_spaces("a\n", "a\nb\n"));
        assert!(are_the_same_without_spaces("", "\n\n"));
    }
}
