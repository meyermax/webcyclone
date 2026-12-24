//! Cyclic Expand Word (E43, docs/decisions/0181): the letters before the caret become a word that begins with them and
//! is in the open files already; again, the next one. Alt+/ takes the nearest one before the caret first, Alt+Shift+/
//! the nearest one after it, and either goes back through the ones of the other.
//!
//! The words are looked for from the caret outwards and only until the next one, by a search for the letters: a long
//! file costs what is between the caret and the word.

use std::{ops::Range, sync::Arc};

use super::scan::{is_part_of_a_name, name_end, name_start};

/// The most words that are offered: more of them are not gone through by one key.
const MOST: usize = 200;

/// The letters that are expanded, and the words that were tried.
#[derive(Clone, Debug)]
pub struct Expanding {
    /// The letters before the caret, in bytes of the text without a word.
    pub letters: Range<usize>,
    /// The text without a word, and the open files after it.
    texts: Vec<Arc<str>>,
    /// What was found, in the order of Alt+/ or of Alt+Shift+/.
    found: Vec<String>,
    /// Which of `found` is in the text; `None`: the letters alone.
    shown: Option<usize>,
    /// The first was asked for by Alt+Shift+/.
    from_after: bool,
    /// There are no more words.
    ended: bool,
}

impl Expanding {
    /// `None`: there are no letters before the caret.
    pub fn new(text: Arc<str>, caret: usize, others: Vec<Arc<str>>, forward: bool) -> Option<Self> {
        let start = name_start(&text, caret);
        if start == caret {
            return None;
        }
        let mut texts = vec![text];
        texts.extend(others);
        Some(Self {
            letters: start..caret,
            texts,
            found: Vec::new(),
            shown: None,
            from_after: !forward,
            ended: false,
        })
    }

    /// The next word, or the one before; after the last one, and before the first, the letters alone. `None`: nothing
    /// begins with them.
    pub fn step(&mut self, forward: bool) -> Option<&str> {
        let onwards = forward != self.from_after;
        self.shown = match (self.shown, onwards) {
            (Some(0), false) => None,
            (Some(at), false) => Some(at - 1),
            (None, false) => {
                while self.find_one() {}
                self.found.len().checked_sub(1)
            }
            (shown, true) => {
                let next = shown.map_or(0, |at| at + 1);
                (next < self.found.len() || self.find_one()).then_some(next)
            }
        };
        if self.found.is_empty() {
            return None;
        }
        Some(match self.shown {
            Some(at) => &self.found[at],
            None => &self.texts[0][self.letters.clone()],
        })
    }

    /// Finds one more word. `false`: there is none.
    fn find_one(&mut self) -> bool {
        if self.ended || self.found.len() == MOST {
            return false;
        }
        let word = self.next_word().map(str::to_owned);
        self.ended = word.is_none();
        self.found.extend(word);
        !self.ended
    }

    fn next_word(&self) -> Option<&str> {
        let text: &str = &self.texts[0];
        let letters = &text[self.letters.clone()];
        let word_at = |text: &'_ str, start: usize| -> Option<Range<usize>> {
            let begins = !text[..start].ends_with(is_part_of_a_name);
            let end = name_end(text, start);
            (begins && end > start + letters.len()).then_some(start..end)
        };
        let is_new = |word: &str| !self.found.iter().any(|found| found == word);
        let first = |text: &'_ str, from: usize| {
            let places = text[from..].match_indices(letters);
            let mut words = places.filter_map(|(at, _)| word_at(text, from + at));
            words.find(|word| is_new(&text[word.clone()]))
        };
        let before = || {
            let places = text[..self.letters.start].rmatch_indices(letters);
            let mut words = places.filter_map(|(at, _)| word_at(text, at));
            words.find(|word| is_new(&text[word.clone()]))
        };
        // The word the caret is in is not one that is there already.
        let after = || first(text, name_end(text, self.letters.end));
        let here = match self.from_after {
            false => before().or_else(after),
            true => after(),
        };
        if let Some(word) = here {
            return Some(&text[word]);
        }
        let others = self.texts[1..].iter();
        let other = others
            .filter_map(|text| first(text, 0).map(|word| &text[word]))
            .next();
        match self.from_after {
            false => other,
            true => other.or_else(|| before().map(|word| &text[word])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(code: &str, others: &[&str], forward: bool) -> Expanding {
        let caret = code.find('|').expect("a caret");
        let others = others.iter().map(|text| Arc::from(*text)).collect();
        let text = Arc::from(code.replace('|', ""));
        Expanding::new(text, caret, others, forward).expect("letters")
    }

    fn steps(expanding: &mut Expanding, ways: &[bool]) -> Vec<String> {
        let mut words = Vec::new();
        for forward in ways {
            words.push(expanding.step(*forward).unwrap_or("nothing").to_owned());
        }
        words
    }

    /// E43: the nearest word before the caret first, each once, then the ones after it, then the other files; after the
    /// last one the letters, and round again.
    #[test]
    fn e43_the_words_come_from_the_nearest_before_the_caret() {
        let code = "counter count counter\nco|\ncook country";
        let mut expanding = at(code, &["cork x.cook", "icon color"], true);
        assert_eq!(
            steps(&mut expanding, &[true; 8]),
            [
                "counter", "count", "cook", "country", "cork", "color", "co", "counter"
            ]
        );
        assert_eq!(expanding.letters, 22..24);
    }

    /// E43: Alt+Shift+/ takes the nearest one after the caret first; the other key goes back.
    #[test]
    fn e43_backwards_the_words_after_the_caret_come_first() {
        let code = "count\nco|\ncook country";
        let mut expanding = at(code, &["cork"], false);
        assert_eq!(
            steps(
                &mut expanding,
                &[false, false, true, false, false, false, false]
            ),
            ["cook", "country", "cook", "country", "cork", "count", "co"]
        );
        let mut expanding = at(code, &[], true);
        assert_eq!(
            steps(&mut expanding, &[true, true, false, false, false]),
            ["count", "cook", "count", "co", "country"]
        );
    }

    /// E43: a word begins with the letters in their case, is longer than them and is not the one the caret is in; no
    /// letters, no word.
    #[test]
    fn e43_a_word_is_longer_and_in_the_same_case() {
        let mut expanding = at("Prix my_pri pri при pri|vate", &[], true);
        assert_eq!(expanding.step(true), None);
        assert_eq!(expanding.step(false), None);
        let mut expanding = at("привет при|", &[], true);
        assert_eq!(expanding.step(true), Some("привет"));
        assert!(Expanding::new(Arc::from("a "), 2, Vec::new(), true).is_none());
    }

    /// E43: a big file does not give words without end: after the most of them come the letters.
    #[test]
    fn e43_the_words_have_a_limit() {
        let words: String = (0..MOST + 50).map(|at| format!("wo{at} ")).collect();
        let mut expanding = at(&format!("{words}wo|"), &[], true);
        for _ in 0..MOST {
            assert_ne!(expanding.step(true), Some("wo"));
        }
        assert_eq!(expanding.step(true), Some("wo"));
    }
}
