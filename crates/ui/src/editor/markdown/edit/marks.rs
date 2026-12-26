//! The marks around words: bold, italic, struck out, code (L27, LG-078, ED-147), and the brackets of a link and of a picture.
//! A mark goes around what is selected or around the word at the caret; where it is already, it goes away.

use std::ops::Range;

use rune::Caret;

use super::lists::prefix_of;
use crate::editor::typing::change::{Change, Edit, moved, range_of, selected};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Struck,
    Code,
}

/// Around words, as they are in the text.
struct Around {
    /// The marks before the words and after them, inside of the range or outside of it.
    before: Range<usize>,
    after: Range<usize>,
}

fn is_of_a_word(sign: char) -> bool {
    sign.is_alphanumeric() || matches!(sign, '\'' | '’')
}

impl Mark {
    /// The signs it may be written with.
    fn signs(self) -> &'static [char] {
        match self {
            Self::Bold | Self::Italic => &['*', '_'],
            Self::Struck => &['~'],
            Self::Code => &['`'],
        }
    }

    fn length(self) -> usize {
        match self {
            Self::Bold | Self::Struck => 2,
            Self::Italic | Self::Code => 1,
        }
    }

    /// Whether so many signs in a row are this mark: three stars are bold and italic.
    fn is_in(self, count: usize) -> bool {
        match self {
            Self::Bold => count == 2 || count == 3,
            Self::Italic => count == 1 || count == 3,
            Self::Struck => count == 2,
            Self::Code => count == 1,
        }
    }

    /// What is written: `_a_` is italic, but not in the middle of a word.
    fn written(self, text: &str, words: &Range<usize>) -> String {
        match self {
            Self::Bold => "**".into(),
            Self::Struck => "~~".into(),
            Self::Italic => {
                let is_in_a_word = text[..words.start].ends_with(is_of_a_word)
                    || text[words.end..].starts_with(is_of_a_word);
                if is_in_a_word { "*" } else { "_" }.into()
            }
            Self::Code => {
                // A code with its own signs has one more around it.
                let runs = text[words.clone()].split(|sign| sign != '`');
                let longest = runs.map(str::len).max().unwrap_or(0);
                "`".repeat(longest + 1)
            }
        }
    }

    /// The marks around some words, if they have this one.
    fn around(self, text: &str, words: &Range<usize>) -> Option<Around> {
        let count = |run: &str, sign: char, is_at_the_end: bool| {
            let without = match is_at_the_end {
                true => run.trim_end_matches(sign),
                false => run.trim_start_matches(sign),
            };
            run.len() - without.len()
        };
        let length = self.length();
        self.signs().iter().find_map(|&sign| {
            let (before, after) = (&text[..words.start], &text[words.end..]);
            let outside = count(before, sign, true).min(count(after, sign, false));
            if self.is_in(outside) {
                return Some(Around {
                    before: words.start - length..words.start,
                    after: words.end..words.end + length,
                });
            }
            let inside = &text[words.clone()];
            let marks = count(inside, sign, false).min(count(inside, sign, true));
            (self.is_in(marks) && inside.len() > 2 * marks).then(|| Around {
                before: words.start..words.start + length,
                after: words.end - length..words.end,
            })
        })
    }
}

/// The word at a place; `None`: there is none.
fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let start = text[..at].trim_end_matches(is_of_a_word).len();
    let end = text.len() - text[at..].trim_start_matches(is_of_a_word).len();
    (start < end).then_some(start..end)
}

/// The words of a selection, a range for each line: a mark does not go over the end of a paragraph, and the sign of a list
/// stays before it.
fn words_of(text: &str, chosen: &Range<usize>) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = chosen.start;
    for line in text[chosen.clone()].split_inclusive('\n') {
        let is_whole = start == 0 || text[..start].ends_with('\n');
        let first = start + if is_whole { prefix_of(line) } else { 0 };
        let inside = &text[first..start + line.len()];
        let from = first + inside.len() - inside.trim_start().len();
        let to = from + inside.trim().len();
        if from < to {
            words.push(from..to);
        }
        start += line.len();
    }
    words
}

/// Whether all that is chosen has a mark.
pub fn has(text: &str, chosen: &Range<usize>, mark: Mark) -> bool {
    let words = words_of(text, chosen);
    !words.is_empty() && words.iter().all(|it| mark.around(text, it).is_some())
}

/// Puts a mark around what each caret has chosen, or takes it away where all of it has the mark.
pub fn toggle(text: &str, carets: &[Caret], mark: Mark) -> Change {
    let mut edits: Vec<Edit> = Vec::new();
    let mut between: Vec<usize> = Vec::new();
    for caret in carets {
        let chosen = range_of(caret);
        let words = match chosen.is_empty() {
            true => word_at(text, chosen.start).into_iter().collect(),
            false => words_of(text, &chosen),
        };
        if words.is_empty() {
            let signs = mark.written(text, &chosen);
            between.push(chosen.start);
            edits.push((chosen.start..chosen.start, format!("{signs}{signs}")));
            continue;
        }
        let around: Vec<Option<Around>> = words.iter().map(|it| mark.around(text, it)).collect();
        let is_marked = around.iter().all(Option::is_some);
        for (words, around) in words.iter().zip(around) {
            match around {
                Some(around) if is_marked => {
                    edits.push((around.before, String::new()));
                    edits.push((around.after, String::new()));
                }
                Some(_) => {}
                None => {
                    let signs = mark.written(text, words);
                    edits.push((words.start..words.start, signs.clone()));
                    edits.push((words.end..words.end, signs));
                }
            }
        }
    }
    let mut change = Change::new(edits, None);
    // Two carets in one word mean it once.
    change.edits.dedup();
    let carets = carets.iter().map(|caret| {
        let chosen = range_of(caret);
        let at = |place: usize, pushed: bool| moved(&change.edits, place, pushed);
        if between.contains(&chosen.start) && chosen.is_empty() {
            let signs = mark.written(text, &chosen).len();
            return Caret::caret(at(chosen.start, false) + signs);
        }
        if chosen.is_empty() {
            let is_first = !text[..chosen.start].ends_with(is_of_a_word);
            return Caret::caret(at(chosen.start, is_first));
        }
        selected(at(chosen.start, true)..at(chosen.end, false), caret)
    });
    Change {
        carets: Some(carets.collect()),
        edits: change.edits,
    }
}

/// Makes a link of what is chosen, or a picture: the caret goes where something is missing yet, into the address or into the
/// words.
pub fn link(text: &str, caret: &Caret, is_a_picture: bool) -> Change {
    let chosen = range_of(caret);
    let words = &text[chosen.clone()];
    let mark = if is_a_picture { "![" } else { "[" };
    let is_an_address = ["https://", "http://"]
        .iter()
        .any(|it| words.starts_with(it))
        && !words.contains(char::is_whitespace);
    let (new, at) = match (words.is_empty(), is_an_address) {
        (_, true) => (format!("{mark}]({words})"), mark.len()),
        (true, _) => (format!("{mark}]()"), mark.len()),
        (false, _) => {
            let new = format!("{mark}{words}]()");
            let at = new.len() - 1;
            (new, at)
        }
    };
    let start = chosen.start;
    Change::one(chosen, new, start + at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::marked;

    fn with(mark: Mark, text: &str) -> String {
        marked::run(text, |text, carets| toggle(text, carets, mark))
    }

    /// L27, LG-078, ED-147: a mark goes around a selection or the word at the caret, and a second time away.
    #[test]
    fn l27_lg078_ed147_a_mark_comes_and_goes() {
        for (mark, plain, marked) in [
            (Mark::Bold, "a «bc» d", "a **«bc»** d"),
            (Mark::Bold, "a b‸c d", "a **b‸c** d"),
            (Mark::Italic, "a «bc» d", "a _«bc»_ d"),
            (Mark::Struck, "«bc»", "~~«bc»~~"),
            (Mark::Code, "a «b c»", "a `«b c»`"),
            (Mark::Bold, "сло‸во", "**сло‸во**"),
        ] {
            assert_eq!(with(mark, plain), marked, "{plain}");
            assert_eq!(with(mark, marked), plain, "{marked}");
        }
        // The caret stays at its side of the word.
        assert_eq!(with(Mark::Bold, "‸ab"), "**‸ab**");
        assert_eq!(with(Mark::Bold, "ab‸"), "**ab‸**");
        // In the middle of a word `_` would be a sign of the name.
        assert_eq!(with(Mark::Italic, "a«b»c"), "a*«b»*c");
        assert_eq!(with(Mark::Code, "«a`b»"), "``«a`b»``");
        // Nothing to mark: the caret stands between the signs.
        assert_eq!(with(Mark::Bold, "a ‸ b"), "a **‸** b");
    }

    /// L27: the marks may be chosen too, written the other way, or stand with another mark.
    #[test]
    fn l27_the_marks_that_are_there() {
        assert_eq!(with(Mark::Bold, "«**ab**»"), "«ab»");
        assert_eq!(with(Mark::Bold, "__«ab»__"), "«ab»");
        assert_eq!(with(Mark::Italic, "*«ab»*"), "«ab»");
        assert_eq!(with(Mark::Italic, "***«ab»***"), "**«ab»**");
        assert_eq!(with(Mark::Bold, "***«ab»***"), "*«ab»*");
        assert_eq!(with(Mark::Italic, "**«ab»**"), "**_«ab»_**");
        assert_eq!(with(Mark::Bold, "_«ab»_"), "_**«ab»**_");
    }

    /// L27: blanks at the edges stay outside; each line has its own marks, after the sign of its list.
    #[test]
    fn l27_a_mark_around_several_lines() {
        assert_eq!(with(Mark::Bold, "a« bc »d"), "a« **bc** »d");
        assert_eq!(
            with(Mark::Bold, "«- ab\n\n1. [ ] cd\n> ef»"),
            "«- **ab**\n\n1. [ ] **cd**\n> **ef»**"
        );
        assert_eq!(with(Mark::Bold, "«- **ab**\n- cd»"), "«- **ab**\n- **cd»**");
        assert_eq!(with(Mark::Bold, "«- **ab**\n- **cd**»"), "«- ab\n- cd»");
        assert_eq!(with(Mark::Bold, "«ab» «cd»"), "**«ab»** **«cd»**");
        assert_eq!(with(Mark::Bold, "a‸b‸"), "**a‸b‸**");
        let text = "- **ab**\n- cd";
        assert!(has(text, &(0..8), Mark::Bold) && !has(text, &(0..8), Mark::Italic));
        assert!(!has(text, &(0..text.len()), Mark::Bold) && !has(text, &(8..9), Mark::Bold));
    }

    /// L27, LG-078, ED-147: a link and a picture of what is chosen, with the caret where something is missing.
    #[test]
    fn l27_lg078_ed147_a_link_and_a_picture() {
        let linked = |text: &str, is_a_picture: bool| {
            marked::run(text, |text, carets| link(text, &carets[0], is_a_picture))
        };
        assert_eq!(linked("a «b c»", false), "a [b c](‸)");
        assert_eq!(linked("a ‸", false), "a [‸]()");
        assert_eq!(linked("«https://a.b/c»", false), "[‸](https://a.b/c)");
        assert_eq!(linked("«b»", true), "![b](‸)");
        assert_eq!(linked("‸", true), "![‸]()");
    }
}
