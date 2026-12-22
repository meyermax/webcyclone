//! The changed words of the changed lines (RS-2, docs/decisions/0163): the lines of a group that go are compared with
//! the ones that come word by word, with the algorithm the lines are compared with (`gix::diff::blob`).

use std::ops::Range;

use gix::diff::blob::{Algorithm, Diff, InternedInput, TokenSource};

/// The most words of the two sides of a group that are compared: a bigger group is a text of its own, in which the
/// changed words say nothing, and the comparison of two such texts takes seconds.
const LARGEST: usize = 20_000;

/// The bytes of the changed words of each line of a side of a group, in order and apart.
pub type Marks = Vec<Vec<Range<usize>>>;

/// The changed words of a group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub old: Marks,
    pub new: Marks,
}

/// The words of some lines: a run of letters and digits, a run of spaces, any other sign alone, the end of a line.
struct Tokens<'a> {
    words: Vec<&'a str>,
    /// Where each word is: its line and its first byte.
    places: Vec<(usize, usize)>,
}

impl<'a> Tokens<'a> {
    fn of(lines: &[&'a str]) -> Self {
        let mut tokens = Self {
            words: Vec::new(),
            places: Vec::new(),
        };
        for (line, text) in lines.iter().enumerate() {
            let mut start = 0;
            let mut last = None;
            for (at, sign) in text.char_indices() {
                let kind = Kind::of(sign);
                if at > start && (last != Some(kind) || kind == Kind::Sign) {
                    tokens.push(line, start, &text[start..at]);
                    start = at;
                }
                last = Some(kind);
            }
            if start < text.len() {
                tokens.push(line, start, &text[start..]);
            }
            tokens.push(line, text.len(), "\n");
        }
        tokens
    }

    fn push(&mut self, line: usize, start: usize, word: &'a str) {
        self.words.push(word);
        self.places.push((line, start));
    }

    fn is_word(&self, at: usize) -> bool {
        self.words[at].starts_with(|sign| Kind::of(sign) == Kind::Letter)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Letter,
    Space,
    Sign,
}

impl Kind {
    fn of(sign: char) -> Self {
        match sign {
            _ if sign.is_alphanumeric() || sign == '_' => Self::Letter,
            _ if sign.is_whitespace() => Self::Space,
            _ => Self::Sign,
        }
    }
}

struct Source<'a, 'b>(&'b [&'a str]);

impl<'a, 'b> TokenSource for Source<'a, 'b> {
    type Token = &'a str;
    type Tokenizer = std::iter::Copied<std::slice::Iter<'b, &'a str>>;

    fn tokenize(&self) -> Self::Tokenizer {
        self.0.iter().copied()
    }

    fn estimate_tokens(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }
}

/// The changed words of the lines `old` that go and `new` that come. Nothing when the marks would say nothing: a side
/// is empty, the sides have no word in common, or they are too big ([`LARGEST`]).
pub fn changed(old: &[&str], new: &[&str]) -> Option<Words> {
    if old.is_empty() || new.is_empty() {
        return None;
    }
    let (before, after) = (Tokens::of(old), Tokens::of(new));
    if before.words.len() + after.words.len() > LARGEST {
        return None;
    }
    let input = InternedInput::new(Source(&before.words), Source(&after.words));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    let common = (0..before.words.len())
        .any(|at| before.is_word(at) && !diff.is_removed(u32::try_from(at).unwrap_or(u32::MAX)));
    if !common {
        return None;
    }
    let mut words = Words {
        old: vec![Vec::new(); old.len()],
        new: vec![Vec::new(); new.len()],
    };
    for hunk in diff.hunks() {
        mark(&mut words.old, &before, hunk.before);
        mark(&mut words.new, &after, hunk.after);
    }
    Some(words)
}

/// Marks a run of words, on each line it is on.
fn mark(marks: &mut Marks, tokens: &Tokens<'_>, run: Range<u32>) {
    for at in run {
        let at = at as usize;
        let ((line, start), word) = (tokens.places[at], tokens.words[at]);
        if word == "\n" {
            continue;
        }
        let end = start + word.len();
        match marks[line].last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => marks[line].push(start..end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marked words of the lines, in brackets.
    fn marked(lines: &[&str], marks: &Marks) -> Vec<String> {
        let line = |(line, marks): (&&str, &Vec<Range<usize>>)| {
            let mut shown = String::new();
            let mut at = 0;
            for mark in marks {
                shown += &format!("{}[{}]", &line[at..mark.start], &line[mark.clone()]);
                at = mark.end;
            }
            shown + &line[at..]
        };
        lines.iter().zip(marks).map(line).collect()
    }

    fn both(old: &[&str], new: &[&str]) -> (Vec<String>, Vec<String>) {
        let words = changed(old, new).expect("marks");
        (marked(old, &words.old), marked(new, &words.new))
    }

    /// RS-2: the words that changed are marked, the rest of the line is not; a word is marked whole, a sign alone.
    #[test]
    fn rs2_the_changed_words_of_a_line_are_marked() {
        let (old, new) = both(&["const total = add(1, 2);"], &["const sum = add(1, 3);"]);
        assert_eq!(old, ["const [total] = add(1, [2]);"]);
        assert_eq!(new, ["const [sum] = add(1, [3]);"]);
        let (old, new) = both(&["имя_один = 1"], &["имя_два = 1"]);
        assert_eq!(
            (old[0].as_str(), new[0].as_str()),
            ("[имя_один] = 1", "[имя_два] = 1")
        );
        // Words next to each other are one mark.
        let (_, new) = both(&["f();"], &["f(a, b);"]);
        assert_eq!(new, ["f([a, b]);"]);
    }

    /// RS-2: a line that moved to another place of the group is found there: only what is new is marked.
    #[test]
    fn rs2_the_words_are_compared_over_the_lines_of_the_group() {
        let (old, new) = both(&["return value;"], &["log(value);", "return value;"]);
        assert_eq!(old, ["return value;"]);
        assert_eq!(new, ["[log(value);]", "return value;"]);
    }

    /// RS-2: no marks where they would say nothing: lines that only come or only go, lines without a word in common,
    /// two texts too big to compare.
    #[test]
    fn rs2_no_marks_where_they_say_nothing() {
        assert_eq!(changed(&[], &["a"]), None);
        assert_eq!(changed(&["a"], &[]), None);
        assert_eq!(changed(&["alpha(1);"], &["beta(2);"]), None);
        let big = vec!["a b c d e"; LARGEST / 16];
        assert_eq!(changed(&big, &big), None);
        assert!(changed(&big[..10], &big[..10]).is_some());
    }
}
