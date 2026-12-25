//! Three versions of a text and what became of each part of it (G21, docs/decisions/0198): the version both sides began
//! with, the person's own and the other one. Pure: the window draws the chunks, the person decides about each of them, and
//! the result is made of the decisions.

use std::ops::Range;

use gix::diff::blob::{Algorithm, Diff, InternedInput};

use crate::diff::ignore::Texts;

/// Who changed a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Yours,
    Theirs,
    /// Both, and in the same way.
    Both,
    /// Both, each in its own way.
    Conflict,
}

/// Which side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Yours,
    Theirs,
}

/// The lines of a change on the three sides, from zero. An empty range is the place before its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub base: Range<usize>,
    pub yours: Range<usize>,
    pub theirs: Range<usize>,
    pub kind: Kind,
}

impl Chunk {
    pub fn of(&self, side: Side) -> &Range<usize> {
        match side {
            Side::Yours => &self.yours,
            Side::Theirs => &self.theirs,
        }
    }

    /// Whether a side changed something here.
    pub fn is_changed_by(&self, side: Side) -> bool {
        !matches!(
            (self.kind, side),
            (Kind::Yours, Side::Theirs) | (Kind::Theirs, Side::Yours)
        )
    }
}

/// A run of changed lines or words between two texts.
struct Hunk {
    old: Range<usize>,
    new: Range<usize>,
}

fn hunks(old: &[&str], new: &[&str]) -> Vec<Hunk> {
    let input = InternedInput::new(Texts(old), Texts(new));
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_no_heuristic(&input);
    let hunks = diff.hunks().map(|hunk| Hunk {
        old: hunk.before.start as usize..hunk.before.end as usize,
        new: hunk.after.start as usize..hunk.after.end as usize,
    });
    hunks.collect()
}

/// The changes of the two sides against the base. Changes that touch are one, as in git: what stands beside a change of the
/// other side is in the conflict with it.
pub fn chunks(base: &[&str], yours: &[&str], theirs: &[&str]) -> Vec<Chunk> {
    let sides = [(yours, hunks(base, yours)), (theirs, hunks(base, theirs))];
    let mut next = [0, 0];
    // How far the lines of a side are from the ones of the base before the next chunk.
    let mut shift = [0_isize, 0];
    let mut chunks = Vec::new();
    loop {
        let first = |side: usize| sides[side].1.get(next[side]).map(|hunk| hunk.old.start);
        let Some(start) = [first(0), first(1)].into_iter().flatten().min() else {
            return chunks;
        };
        let mut range = start..start;
        let mut is_changed = [false, false];
        let before = shift;
        loop {
            let mut has_more = false;
            for side in [0, 1] {
                while let Some(hunk) = sides[side].1.get(next[side])
                    && hunk.old.start <= range.end
                {
                    range.end = range.end.max(hunk.old.end);
                    shift[side] += hunk.new.len() as isize - hunk.old.len() as isize;
                    is_changed[side] = true;
                    has_more = true;
                    next[side] += 1;
                }
            }
            if !has_more {
                break;
            }
        }
        let of = |side: usize| {
            range.start.saturating_add_signed(before[side])
                ..range.end.saturating_add_signed(shift[side])
        };
        let (of_yours, of_theirs) = (of(0), of(1));
        let kind = match is_changed {
            [true, false] => Kind::Yours,
            [false, _] => Kind::Theirs,
            _ if yours[of_yours.clone()] == theirs[of_theirs.clone()] => Kind::Both,
            _ => Kind::Conflict,
        };
        chunks.push(Chunk {
            base: range,
            yours: of_yours,
            theirs: of_theirs,
            kind,
        });
    }
}

/// The words of a text, whole: a run of letters and digits, a run of spaces, any other sign alone.
fn words(text: &str) -> Vec<&str> {
    let kind = |sign: char| match sign {
        _ if sign.is_alphanumeric() || sign == '_' => 0,
        '\n' => 1,
        _ if sign.is_whitespace() => 2,
        _ => 3,
    };
    let mut words = Vec::new();
    let (mut start, mut last) = (0, None);
    for (at, sign) in text.char_indices() {
        let kind = kind(sign);
        if at > start && (last != Some(kind) || matches!(kind, 1 | 3)) {
            words.push(&text[start..at]);
            start = at;
        }
        last = Some(kind);
    }
    if start < text.len() {
        words.push(&text[start..]);
    }
    words
}

/// More words than this are no simple conflict.
const MOST_WORDS: usize = 5_000;

/// The result of a conflict whose sides changed other words of the same lines (GT-152, the magic wand); `None` when a word
/// was changed by both.
pub fn simple(base: &str, yours: &str, theirs: &str) -> Option<String> {
    let (base, yours, theirs) = (words(base), words(yours), words(theirs));
    if base.is_empty() || base.len() + yours.len() + theirs.len() > MOST_WORDS {
        return None;
    }
    let mut made = String::new();
    let mut at = 0;
    for chunk in chunks(&base, &yours, &theirs) {
        made.extend(base[at..chunk.base.start].iter().copied());
        let words = match chunk.kind {
            Kind::Conflict => return None,
            Kind::Theirs => &theirs[chunk.theirs.clone()],
            Kind::Yours | Kind::Both => &yours[chunk.yours.clone()],
        };
        made.extend(words.iter().copied());
        at = chunk.base.end;
    }
    made.extend(base[at..].iter().copied());
    Some(made)
}

/// The result of a conflict of imports only (GT-152): the ones both sides have now, the ones of `yours` first. `None` when
/// a line is no import of one line.
pub fn imports(base: &str, yours: &str, theirs: &str) -> Option<String> {
    let is_import = |line: &str| {
        let line = line.trim();
        line.is_empty()
            || (line.starts_with("import ") && line.contains(['\'', '"']))
            || (line.starts_with("use ") && line.ends_with(';'))
            || (line.starts_with("from ") && line.contains(" import "))
    };
    let all = [base, yours, theirs];
    if !all.iter().all(|text| text.lines().all(is_import)) {
        return None;
    }
    let mut made: Vec<&str> = Vec::new();
    // What one side took out stays out.
    let is_kept = |line: &str, other: &str| {
        let has = |text: &str| text.lines().any(|of| of == line);
        has(other) || !has(base)
    };
    for (text, other) in [(yours, theirs), (theirs, yours)] {
        for line in text.split_inclusive('\n') {
            let line = line.trim_end_matches('\n');
            if !made.contains(&line) && is_kept(line, other) {
                made.push(line);
            }
        }
    }
    let has_break = yours.is_empty() || yours.ends_with('\n');
    let mut text = made.join("\n");
    if !text.is_empty() && has_break {
        text.push('\n');
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<&str> {
        text.split_inclusive('\n').collect()
    }

    /// The chunks, `kind base yours theirs`.
    fn told(base: &str, yours: &str, theirs: &str) -> Vec<String> {
        let chunks = chunks(&lines(base), &lines(yours), &lines(theirs));
        let chunk = |chunk: Chunk| {
            format!(
                "{:?} {:?} {:?} {:?}",
                chunk.kind, chunk.base, chunk.yours, chunk.theirs
            )
        };
        chunks.into_iter().map(chunk).collect()
    }

    /// GT-151: what one side changed, what both changed in the same way and what they changed each in its own way.
    #[test]
    fn g21_gt151_who_changed_what() {
        let base = "a\nb\nc\nd\ne\nf\ng\nh\ni\n";
        let yours = "A\nb\nc\nd\nE1\nf\nnew\ng\nh\nI\n";
        let theirs = "a\nb\nd\ne2\nf\ng\nh\nI\n";
        assert_eq!(
            told(base, yours, theirs),
            [
                "Yours 0..1 0..1 0..1",
                "Theirs 2..3 2..3 2..2",
                "Conflict 4..5 4..5 3..4",
                "Yours 6..6 6..7 5..5",
                "Both 8..9 9..10 7..8",
            ]
        );
        assert!(told(base, base, base).is_empty());
        assert_eq!(told("", "a\n", "b\n"), ["Conflict 0..0 0..1 0..1"]);
        assert_eq!(told("a\n", "", "a\nb\n"), ["Conflict 0..1 0..0 0..2"]);
    }

    /// GT-151: changes that touch are one conflict, as git has them; a chunk goes on while the sides overlap in turn.
    #[test]
    fn g21_gt151_changes_that_touch_are_one() {
        assert_eq!(
            told("a\nb\nc\n", "A\nb\nc\n", "a\nB\nc\n"),
            ["Conflict 0..2 0..2 0..2"]
        );
        assert_eq!(
            told(
                "1\n2\n3\n4\n5\n6\n",
                "1\nx\ny\n4\n5\n6\n",
                "1\n2\nz\nw\n5\nq\n"
            ),
            ["Conflict 1..4 1..4 1..4", "Theirs 5..6 5..6 5..6"]
        );
        // The range of a chunk is of whole sides: the lines a side left alone are in it.
        assert_eq!(
            told("a\nb\nc\nd\n", "a\nb\nd\n", "a\nx\nx\nd\n"),
            ["Conflict 1..3 1..2 1..3"]
        );
    }

    /// GT-152: the wand takes what each side did when they touched other words of a line, and nothing else.
    #[test]
    fn g21_gt152_other_words_of_the_same_line_are_simple() {
        let base = "call(first, second);\n";
        assert_eq!(
            simple(base, "call(one, second);\n", "call(first, two);\n").as_deref(),
            Some("call(one, two);\n")
        );
        assert_eq!(
            simple(
                base,
                "await call(first, second);\n",
                "call(first, second, third);\n"
            )
            .as_deref(),
            Some("await call(first, second, third);\n")
        );
        assert_eq!(
            simple(base, "call(one, second);\n", "call(uno, second);\n"),
            None
        );
        assert_eq!(simple("", "a\n", "b\n"), None);
        assert_eq!(
            simple("имя = 1;\n", "имя = 1; //\n", "ИМЯ = 1;\n").as_deref(),
            Some("ИМЯ = 1; //\n")
        );
    }

    /// GT-152: the imports of both sides are there once, without the ones that a side took out; anything else than an
    /// import is no conflict of imports.
    #[test]
    fn g21_gt152_the_imports_of_both_sides() {
        let base = "import a from 'a';\nimport b from 'b';\n";
        let yours = "import a from 'a';\nimport b from 'b';\nimport c from 'c';\n";
        let theirs = "import a from 'a';\nimport d from 'd';\nimport c from 'c';\n";
        assert_eq!(
            imports(base, yours, theirs).as_deref(),
            Some("import a from 'a';\nimport c from 'c';\nimport d from 'd';\n")
        );
        assert_eq!(imports(base, yours, "import a from 'a';\nrun();\n"), None);
        assert_eq!(
            imports("", "use a::b;\n", "use a::c;\n").as_deref(),
            Some("use a::b;\nuse a::c;\n")
        );
    }
}
