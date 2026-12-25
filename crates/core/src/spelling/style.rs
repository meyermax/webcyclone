//! Grammar and style (L47, LG-108, docs/decisions/0211): the few rules that need no model and are seldom wrong — a word that
//! stands twice, the spaces around the signs, the English article, the comma before «который» and «чтобы». A text for
//! people is looked at, never a code.

use std::ops::Range;

/// What is wrong at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// `the the`.
    Twice,
    /// A space before a sign: `word ,`.
    SpaceBefore,
    /// None after it: `one,two`.
    NoSpaceAfter,
    /// `a apple`, `an user`.
    Article,
    /// Several spaces between two words.
    Spaces,
    /// «файл который лежит».
    Comma,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flaw {
    /// What is marked.
    pub range: Range<usize>,
    pub wrong: Wrong,
    /// What takes the place of the marked part.
    pub better: String,
}

/// The words that stand twice and are right.
const DOUBLES: [&str; 8] = ["had", "that", "ha", "bye", "да", "нет", "чуть", "еле"];
/// Before a vowel that sounds as a consonant, and before a consonant that is not heard.
const AS_A_CONSONANT: [&str; 9] = [
    "uni", "use", "usa", "usu", "util", "eu", "one", "once", "ubi",
];
/// They begin as `unique` does, and sound as `under`.
const AS_A_VOWEL: [&str; 3] = ["unin", "unim", "unident"];
const NOT_HEARD: [&str; 5] = ["hour", "honest", "honor", "honour", "heir"];
/// Between a comma and «который»: «файл, в котором».
const PREPOSITIONS: [&str; 24] = [
    "в",
    "во",
    "на",
    "с",
    "со",
    "к",
    "ко",
    "о",
    "об",
    "из",
    "от",
    "для",
    "по",
    "у",
    "за",
    "под",
    "над",
    "при",
    "без",
    "до",
    "через",
    "между",
    "после",
    "перед",
];
/// After these words «чтобы» needs no comma, or the comma stands before them.
const WITHOUT_A_COMMA: [&str; 12] = [
    "и",
    "а",
    "но",
    "или",
    "вместо",
    "лишь",
    "только",
    "не",
    "как",
    "того",
    "тем",
    "так",
];

/// A word with where it is.
#[derive(Clone, Copy)]
struct Word<'a> {
    text: &'a str,
    start: usize,
}

impl Word<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

/// The words of a line: runs of letters, with the apostrophes inside.
fn words(line: &str, start: usize) -> Vec<Word<'_>> {
    let is_of_a_word = |letter: char| letter.is_alphabetic() || matches!(letter, '\'' | '’');
    let mut words = Vec::new();
    let mut at = 0;
    while let Some(from) = line[at..].find(is_of_a_word).map(|from| at + from) {
        let length = line[from..].find(|letter| !is_of_a_word(letter));
        at = length.map_or(line.len(), |length| from + length);
        words.push(Word {
            text: &line[from..at],
            start: start + from,
        });
    }
    words
}

/// The flaws of a part of a text, line by line, in their order. `is_free`: a text that is not in a code, where nothing is
/// drawn with spaces.
pub fn flaws(text: &str, part: Range<usize>, is_free: bool) -> Vec<Flaw> {
    let mut flaws = Vec::new();
    let mut start = part.start;
    for line in text[part].split_inclusive('\n') {
        let at = start;
        start += line.len();
        let line = line.trim_end();
        // A row of a table and a line of a code that is commented out are no sentences.
        if line.trim_start().starts_with('|') || line.ends_with([';', '{', '}']) {
            continue;
        }
        of_a_line(text, line, at, is_free, &mut flaws);
    }
    flaws.sort_by_key(|flaw| flaw.range.start);
    flaws
}

fn of_a_line(text: &str, line: &str, start: usize, is_free: bool, flaws: &mut Vec<Flaw>) {
    let words = words(line, start);
    let mut say = |range: Range<usize>, wrong, better: &str| {
        flaws.push(Flaw {
            range,
            wrong,
            better: better.to_owned(),
        });
    };
    for (index, pair) in words.windows(2).enumerate() {
        let [one, two] = pair else {
            continue;
        };
        let between = &text[one.end()..two.start];
        if between.is_empty() || !between.chars().all(|letter| letter == ' ') {
            continue;
        }
        let (small, next) = (one.text.to_lowercase(), two.text.to_lowercase());
        // `a a` may be names of a code, and a letter before a sign belongs to it: `x-y`.
        let is_whole = |word: &Word<'_>| {
            let after = text[word.end()..].chars().next();
            let before = text[..word.start].chars().next_back();
            let is_of_a_code = |letter: Option<char>| {
                letter
                    .is_some_and(|it| it.is_alphanumeric() || "_-./()[]{}<>=$@#`*&|+".contains(it))
            };
            !is_of_a_code(before) && (!is_of_a_code(after) || after == Some('.'))
        };
        if !is_whole(one) || !is_whole(two) {
            continue;
        }
        if small == next && small.chars().count() > 1 && !DOUBLES.contains(&small.as_str()) {
            say(one.start..two.end(), Wrong::Twice, one.text);
            continue;
        }
        if is_free && between.len() > 1 {
            say(one.end()..two.start, Wrong::Spaces, " ");
        }
        if let Some(better) = article(one.text, two.text) {
            say(one.start..one.end(), Wrong::Article, better);
        }
        if let Some(at) = comma(text, &words[..=index], &next) {
            let word = words[at];
            say(
                word.start..word.end(),
                Wrong::Comma,
                &format!("{},", word.text),
            );
        }
    }
    signs(text, line, start, &mut say);
}

/// The other article, when this one does not go with the word.
fn article(article: &str, word: &str) -> Option<&'static str> {
    let small = word.to_lowercase();
    // An abbreviation is read by its letters, each its own way; a letter alone is a name.
    if word.chars().count() < 2 || word.chars().all(char::is_uppercase) || !small.is_ascii() {
        return None;
    }
    let is_vowel = small.starts_with(['a', 'e', 'i', 'o', 'u']);
    let sounds_as_one = match is_vowel {
        true => {
            let begins = |begin: &&str| small.starts_with(*begin);
            AS_A_VOWEL.iter().any(begins) || !AS_A_CONSONANT.iter().any(begins)
        }
        false => NOT_HEARD.iter().any(|begin| small.starts_with(begin)),
    };
    match (article, sounds_as_one) {
        ("a", true) => Some("an"),
        ("A", true) => Some("An"),
        ("an", false) => Some("a"),
        ("An", false) => Some("A"),
        _ => None,
    }
}

/// The word that needs a comma after it, by its place in `before`, when `next` begins a part of a sentence.
fn comma(text: &str, before: &[Word<'_>], next: &str) -> Option<usize> {
    let last = before.last()?;
    let last_small = last.text.to_lowercase();
    if next == "чтобы" {
        let is_needed = !WITHOUT_A_COMMA.contains(&last_small.as_str());
        return is_needed.then_some(before.len() - 1);
    }
    // «которому» too, and not «которых» after «некоторых».
    if !next.starts_with("котор") {
        return None;
    }
    if !PREPOSITIONS.contains(&last_small.as_str()) {
        let is_needed = !WITHOUT_A_COMMA.contains(&last_small.as_str());
        return is_needed.then_some(before.len() - 1);
    }
    // The comma stands before the preposition; at the beginning there is none.
    let at = before.len().checked_sub(2)?;
    let between = &text[before[at].end()..last.start];
    let is_joined = WITHOUT_A_COMMA.contains(&before[at].text.to_lowercase().as_str());
    (between.trim().is_empty() && !is_joined).then_some(at)
}

/// The spaces around the signs of a sentence.
fn signs(text: &str, line: &str, start: usize, say: &mut impl FnMut(Range<usize>, Wrong, &str)) {
    for (at, sign) in line.char_indices() {
        if !matches!(sign, ',' | ';' | '!' | '?' | '.' | ':') {
            continue;
        }
        let at = start + at;
        let after = text[at + 1..].chars().next();
        let ends = after.is_none_or(char::is_whitespace);
        let before = text[start..at].trim_end_matches(' ');
        let spaces = at - start - before.len();
        let is_after_a_word = before.ends_with(char::is_alphabetic);
        // `word , word`, and not ` :key` nor ` .class`.
        if spaces > 0 && ends && is_after_a_word {
            say(at - spaces..at, Wrong::SpaceBefore, "");
        }
        // Only a comma: a dot and a colon join the names of a code.
        let word = text[..at]
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default();
        let next = text[at + 1..]
            .split(char::is_whitespace)
            .next()
            .unwrap_or_default();
        let is_of_letters =
            |word: &str| word.chars().all(char::is_alphabetic) && word.chars().count() > 1;
        let next = next.trim_end_matches([',', '.', '!', '?', ';', ':']);
        if sign == ',' && spaces == 0 && is_of_letters(word) && is_of_letters(next) {
            say(at..at + 1, Wrong::NoSpaceAfter, ", ");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with every flaw put right, and what they were.
    fn right(text: &str) -> (String, Vec<Wrong>) {
        let flaws = flaws(text, 0..text.len(), true);
        let mut better = text.to_owned();
        for flaw in flaws.iter().rev() {
            better.replace_range(flaw.range.clone(), &flaw.better);
        }
        (better, flaws.iter().map(|flaw| flaw.wrong).collect())
    }

    fn is_fine(text: &str) {
        assert_eq!(right(text), (text.to_owned(), Vec::new()));
    }

    /// L47, LG-108: a word that stands twice, the spaces and the signs.
    #[test]
    fn l47_lg108_the_words_and_the_signs() {
        let (text, wrong) = right("The the file ,which is  here ,and one,two more .");
        assert_eq!(text, "The file ,which is here ,and one, two more.");
        let expected = [
            Wrong::Twice,
            Wrong::Spaces,
            Wrong::NoSpaceAfter,
            Wrong::SpaceBefore,
        ];
        assert_eq!(wrong, expected);
        assert_eq!(right("слово , слово").0, "слово, слово");
        is_fine("He said that that had had no effect, e.g. f(a,b) :key .class 1,5.");
        is_fine("let x  = the the;");
        is_fine("| a a  | b b |");
        is_fine("x-the the-y foo_the the_bar");
    }

    /// L47, LG-108: the English article by the sound of the next word.
    #[test]
    fn l47_lg108_the_article() {
        assert_eq!(
            right("It is a apple and an file.").0,
            "It is an apple and a file."
        );
        assert_eq!(right("A error, An box").0, "An error, A box");
        is_fine(
            "a user, a unique, an uninstalled, an hour, a European, an SQL query, a URL, an MR, a one, a x",
        );
    }

    /// L47, LG-108: the comma before «который» and «чтобы», also before a preposition.
    #[test]
    fn l47_lg108_the_russian_comma() {
        assert_eq!(
            right("Файл который лежит рядом").0,
            "Файл, который лежит рядом"
        );
        assert_eq!(
            right("место в котором он лежит").0,
            "место, в котором он лежит"
        );
        assert_eq!(right("Нажмите чтобы открыть").0, "Нажмите, чтобы открыть");
        is_fine("Файл, который лежит, и место, в котором он лежит");
        is_fine("Который час? В котором часу?");
        is_fine("Того, чтобы открыть, и чтобы закрыть, вместо того чтобы ждать");
    }
}
