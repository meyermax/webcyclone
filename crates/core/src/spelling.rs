//! The words of a code that a dictionary may know (L31, LG-106, docs/decisions/0211): the parts of its names and the words
//! of its comments and texts, without what is no word — addresses, paths, numbers, abbreviations — and the words that
//! programmers have and no dictionary does ([`is_known`]). Who knows the others is asked elsewhere.

pub mod style;

use std::{collections::HashSet, ops::Range, sync::OnceLock};

/// Shorter ones are abbreviations more often than mistakes.
const SHORTEST: usize = 4;

/// The words of the trade, in small letters.
pub fn is_known(word: &str) -> bool {
    static KNOWN: OnceLock<HashSet<&str>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        include_str!("spelling/known.txt")
            .split_whitespace()
            .collect()
    });
    let small = word.to_lowercase();
    known.contains(small.as_str())
}

/// The words of a part of a text, in their order. A name such as `userNmae` has the ones it is put together of.
pub fn words(text: &str, part: Range<usize>) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = part.start;
    for piece in text[part].split_inclusive(char::is_whitespace) {
        let at = start;
        start += piece.len();
        if !is_an_address(piece.trim_end()) {
            of_a_piece(piece, at, &mut words);
        }
    }
    words
}

/// What is written together and is no word: `https://…`, `me@example.com`, `src/index.ts`, `#ff00aa`, `list.map(it)`.
fn is_an_address(piece: &str) -> bool {
    let core = piece.trim_matches(|letter: char| !letter.is_alphanumeric());
    let has_a_dot = core
        .split('.')
        .skip(1)
        .any(|rest| rest.starts_with(char::is_alphanumeric));
    let is_a_color = piece.trim_start_matches(['"', '\'', '(']).starts_with('#')
        && core.chars().all(|letter| letter.is_ascii_hexdigit());
    core.contains("://")
        || core.contains(['/', '\\', '@', '=', '<', '>', '%'])
        || has_a_dot
        || is_a_color
}

/// The words of a piece without spaces: `getUserNmae`, `parse-options`, `don't`.
fn of_a_piece(piece: &str, start: usize, words: &mut Vec<Range<usize>>) {
    let is_of_a_run = |letter: char| letter.is_alphanumeric() || matches!(letter, '\'' | '’');
    let mut at = 0;
    while let Some(from) = piece[at..].find(is_of_a_run).map(|from| at + from) {
        let length = piece[from..].find(|letter| !is_of_a_run(letter));
        let end = length.map_or(piece.len(), |length| from + length);
        at = end;
        let run = &piece[from..end];
        // `utf8`, `0x1f`, `a11y`: the letters around a number are no words.
        if run.contains(|letter: char| letter.is_numeric()) {
            continue;
        }
        for part in parts(run) {
            let word = &run[part.clone()];
            let own = word.trim_matches(['\'', '’']);
            let from = from + part.start + (own.as_ptr() as usize - word.as_ptr() as usize);
            let is_an_abbreviation = own.chars().all(char::is_uppercase);
            if own.chars().count() >= SHORTEST && !is_an_abbreviation {
                words.push(start + from..start + from + own.len());
            }
        }
    }
}

/// `HTTPServerName` is `HTTP`, `Server` and `Name`.
fn parts(run: &str) -> Vec<Range<usize>> {
    let letters: Vec<(usize, char)> = run.char_indices().collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for index in 1..letters.len() {
        let (at, letter) = letters[index];
        let before = letters[index - 1].1;
        let next = letters.get(index + 1).map(|(_, next)| *next);
        let begins = letter.is_uppercase()
            && (before.is_lowercase()
                || next.is_some_and(char::is_lowercase) && before.is_uppercase());
        if begins {
            parts.push(start..at);
            start = at;
        }
    }
    parts.push(start..run.len());
    parts
}

/// The word in the case of the one it stands for: `Recieve` becomes `Receive`.
pub fn in_the_case_of(suggested: &str, word: &str) -> String {
    let mut letters = word.chars();
    let is_big = letters.next().is_some_and(char::is_uppercase);
    let is_all_big = is_big && letters.clone().next().is_some() && letters.all(char::is_uppercase);
    let mut own = suggested.chars();
    match (is_all_big, is_big, own.next()) {
        (true, ..) => suggested.to_uppercase(),
        (_, true, Some(first)) => first.to_uppercase().chain(own).collect(),
        // A dictionary has some words with a capital: a name in a code keeps its small one.
        (_, false, Some(first)) => first.to_lowercase().chain(own).collect(),
        (.., None) => String::new(),
    }
}

/// The words of a file of a dictionary: a word in a line, as Hunspell has them, `word/flags` with the count of them in the
/// first line, or as the dictionaries of the reference.
pub fn read_dictionary(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim);
    let words = lines.map(|line| line.split(['/', '\t']).next().unwrap_or_default());
    let words = words.filter(|word| word.starts_with(char::is_alphabetic));
    words.map(str::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Vec<&str> {
        let words = words(text, 0..text.len()).into_iter();
        words.map(|range| &text[range]).collect()
    }

    /// L31, LG-106: the parts of a name, in every way of writing one; what has a number in it and what is short is none.
    #[test]
    fn l31_lg106_the_words_of_a_name() {
        assert_eq!(of("getUserNmae"), ["User", "Nmae"]);
        assert_eq!(of("HTTPServerError"), ["Server", "Error"]);
        assert_eq!(
            of("snake_case_name parse-options"),
            ["snake", "case", "name", "parse", "options"]
        );
        assert_eq!(
            of("utf8Decoder MAX_LENGTH имяПользователя"),
            ["Пользователя"]
        );
        assert!(of("a11y id x").is_empty());
    }

    /// L31, LG-106: the words of a comment; addresses, paths, calls and colors are none.
    #[test]
    fn l31_lg106_the_words_of_a_text() {
        let text =
            "// Don't recieve 'quoted' words, see https://example.com/some/path and src/index.ts.";
        assert_eq!(of(text), ["Don't", "recieve", "quoted", "words"]);
        assert_eq!(
            of("mail anna@example.com or list.filter(item) #ffeeaa done."),
            ["mail", "done"]
        );
        assert_eq!(of("Привет, мир! Ёлка"), ["Привет", "Ёлка"]);
        let part = words("one three five", 4..9);
        assert_eq!((part.len(), &part[0]), (1, &(4..9)));
    }

    /// L31: a suggestion is written as the word it takes the place of.
    #[test]
    fn l31_the_case_of_a_suggestion() {
        assert_eq!(in_the_case_of("receive", "Recieve"), "Receive");
        assert_eq!(in_the_case_of("receive", "RECIEVE"), "RECEIVE");
        assert_eq!(in_the_case_of("English", "englsh"), "english");
        assert_eq!(in_the_case_of("", "x"), "");
    }

    /// L31, LG-107: the words of the trade are known, and the ones of a file of a dictionary.
    #[test]
    fn l31_lg107_the_dictionaries() {
        assert!(is_known("Middleware") && is_known("tsconfig") && !is_known("recieve"));
        let words = read_dictionary("3\nПример/AB\nword\ttab\n\n# no\nLast\n");
        assert_eq!(words, ["пример", "word", "last"]);
    }
}
