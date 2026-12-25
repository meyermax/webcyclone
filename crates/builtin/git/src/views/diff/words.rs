//! The changed words of the changed lines (RS-2, docs/decisions/0163): the lines of a group that go are compared with
//! the ones that come word by word, with the algorithm the lines are compared with (`gix::diff::blob`).

use std::ops::Range;

use gix::diff::blob::{Algorithm, Diff, InternedInput};

use crate::diff::{Group, Highlighting, Ignore, Options, ignore::Texts};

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

/// What is compared of the lines (GT-138).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Precision {
    /// Each sign alone, not the words.
    pub signs: bool,
    /// Other spaces are no change of a line.
    pub spaces: bool,
}

impl Precision {
    /// What a person chose; `None`: only the lines are painted.
    pub fn of(options: &Options) -> Option<Self> {
        let signs = match options.highlighting {
            Highlighting::Words | Highlighting::Split => false,
            Highlighting::Characters => true,
            Highlighting::Lines | Highlighting::Nothing => return None,
        };
        Some(Self {
            signs,
            spaces: options.ignore == Ignore::Nothing,
        })
    }
}

/// The words of some lines: a run of letters and digits, a run of spaces, any other sign alone, the end of a line.
struct Tokens<'a> {
    words: Vec<&'a str>,
    /// Where each word is: its line and its first byte.
    places: Vec<(usize, usize)>,
}

impl<'a> Tokens<'a> {
    fn of(lines: &[&'a str], signs: bool) -> Self {
        let mut tokens = Self {
            words: Vec::new(),
            places: Vec::new(),
        };
        for (line, text) in lines.iter().enumerate() {
            let mut start = 0;
            let mut last = None;
            for (at, sign) in text.char_indices() {
                let kind = Kind::of(sign);
                if at > start && (signs || last != Some(kind) || kind == Kind::Sign) {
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

/// The words of the two sides and what is another one between them. Nothing when it would say nothing: a side is empty,
/// the sides have no word in common, or they are too big ([`LARGEST`]).
struct Between<'a> {
    old: Tokens<'a>,
    new: Tokens<'a>,
    diff: Diff,
}

impl<'a> Between<'a> {
    fn of(old: &[&'a str], new: &[&'a str], signs: bool) -> Option<Self> {
        if old.is_empty() || new.is_empty() {
            return None;
        }
        let (before, after) = (Tokens::of(old, signs), Tokens::of(new, signs));
        if before.words.len() + after.words.len() > LARGEST {
            return None;
        }
        let input = InternedInput::new(Texts(&before.words), Texts(&after.words));
        let mut diff = Diff::compute(Algorithm::Histogram, &input);
        diff.postprocess_no_heuristic(&input);
        let between = Self {
            old: before,
            new: after,
            diff,
        };
        let has_common = (0..between.old.words.len())
            .any(|at| between.old.is_word(at) && !between.is_removed(at));
        has_common.then_some(between)
    }

    fn is_removed(&self, at: usize) -> bool {
        self.diff.is_removed(u32::try_from(at).unwrap_or(u32::MAX))
    }
}

/// The changed words of the lines `old` that go and `new` that come. Nothing when the marks would say nothing: a side
/// is empty, the sides have no word in common, or they are too big ([`LARGEST`]).
pub fn changed(old: &[&str], new: &[&str], precision: Precision) -> Option<Words> {
    let between = Between::of(old, new, precision.signs)?;
    let mut words = Words {
        old: vec![Vec::new(); old.len()],
        new: vec![Vec::new(); new.len()],
    };
    for hunk in between.diff.hunks() {
        mark(&mut words.old, &between.old, hunk.before);
        mark(&mut words.new, &between.new, hunk.after);
    }
    if !precision.spaces {
        for (marks, lines) in [(&mut words.old, old), (&mut words.new, new)] {
            for (marks, line) in marks.iter_mut().zip(lines) {
                marks.retain(|mark| !line[mark.clone()].trim().is_empty());
            }
        }
    }
    Some(words)
}

/// The changes of the lines cut where the ends of two lines match: a line that changed beside a line that came is two
/// changes (GT-138, Split Changes). The lines are counted from the start.
pub fn cut(old: &[&str], new: &[&str]) -> Vec<Group> {
    let whole = Group {
        old: 0..old.len(),
        new: 0..new.len(),
    };
    let Some(between) = Between::of(old, new, false) else {
        return vec![whole];
    };
    let ends = |tokens: &Tokens<'_>, is_other: &dyn Fn(u32) -> bool| -> Vec<usize> {
        let ends = tokens.words.iter().zip(&tokens.places).zip(0..);
        let ends = ends.filter(|((word, _), at)| **word == "\n" && !is_other(*at));
        ends.map(|((_, (line, _)), _)| line + 1).collect()
    };
    // The ends that match are as many on both sides, in the same order: what is not in a change is the same.
    let mut before = ends(&between.old, &|at| between.diff.is_removed(at));
    let mut after = ends(&between.new, &|at| between.diff.is_added(at));
    if before.len() != after.len() {
        return vec![whole];
    }
    before.push(old.len());
    after.push(new.len());
    let (mut start, mut pieces) = ((0, 0), Vec::new());
    for end in before.into_iter().zip(after) {
        if end != start {
            pieces.push(Group {
                old: start.0..end.0,
                new: start.1..end.1,
            });
            start = end;
        }
    }
    pieces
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

    const WORDS: Precision = Precision {
        signs: false,
        spaces: true,
    };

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
        let words = changed(old, new, WORDS).expect("marks");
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
        assert_eq!(changed(&[], &["a"], WORDS), None);
        assert_eq!(changed(&["a"], &[], WORDS), None);
        assert_eq!(changed(&["alpha(1);"], &["beta(2);"], WORDS), None);
        let big = vec!["a b c d e"; LARGEST / 16];
        assert_eq!(changed(&big, &big, WORDS), None);
        assert!(changed(&big[..10], &big[..10], WORDS).is_some());
    }
    /// GT-138, GT-137: by the signs only the letters that changed are marked; other spaces are none when they are
    /// ignored.
    #[test]
    fn g48_gt138_the_signs_of_a_word_and_the_spaces() {
        let (old, new) = (["total = add(1);"], ["totals = add( 1 );"]);
        let marks = |precision: Precision| {
            let words = changed(&old, &new, precision).unwrap();
            (marked(&old, &words.old), marked(&new, &words.new))
        };
        let words = marks(WORDS);
        assert_eq!(words.0, ["[total] = add(1);"]);
        assert_eq!(words.1, ["[totals] = add([ ]1[ ]);"]);
        let signs = Precision {
            signs: true,
            spaces: false,
        };
        assert_eq!(marks(signs).0, ["total = add(1);"]);
        assert_eq!(marks(signs).1, ["total[s] = add( 1 );"]);
    }

    /// GT-138, Split Changes: a changed line and the lines that came after it are changes of their own.
    #[test]
    fn g48_gt138_a_change_is_cut_where_its_lines_match() {
        let written = |old: &[&str], new: &[&str]| -> Vec<String> {
            let pieces = cut(old, new).into_iter();
            pieces
                .map(|piece| format!("{:?} {:?}", piece.old, piece.new))
                .collect()
        };
        assert_eq!(
            written(&["f(1);", "g(1);"], &["f(2);", "g(2);"]),
            ["0..1 0..1", "1..2 1..2"]
        );
        assert_eq!(written(&["alpha();"], &["beta[1]"]), ["0..1 0..1"]);
        assert_eq!(written(&[], &["a", "b"]), ["0..0 0..2"]);
    }
}
