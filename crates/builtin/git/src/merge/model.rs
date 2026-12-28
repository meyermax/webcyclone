//! What the person decided about each chunk of a merge, and the text that comes of it (G21, docs/decisions/0198). Pure.
//!
//! A chunk waits for a word about each side that changed it. A side that is taken puts its lines into the result; the one
//! that is taken second puts them after the ones of the first. A side that is left out changes nothing. Until a word is
//! said, and when both sides are left out, the result has the lines of the base. The text of a chunk that the person
//! writes is its last word.

use std::{borrow::Cow, ops::Range, sync::Arc};

use super::chunks::{Chunk, Kind, Side, chunks, imports, simple};

/// The word about a side of a chunk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Word {
    #[default]
    None,
    /// The first or the second one that was taken.
    Taken(u8),
    Left,
}

/// What was decided about a chunk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Decided {
    yours: Word,
    theirs: Word,
    /// What the person wrote.
    text: Option<Arc<str>>,
}

impl Decided {
    fn word(&mut self, side: Side) -> &mut Word {
        match side {
            Side::Yours => &mut self.yours,
            Side::Theirs => &mut self.theirs,
        }
    }

    fn taken(&self) -> impl Iterator<Item = Side> {
        let mut taken: Vec<(u8, Side)> = [(self.yours, Side::Yours), (self.theirs, Side::Theirs)]
            .into_iter()
            .filter_map(|(word, side)| match word {
                Word::Taken(order) => Some((order, side)),
                Word::None | Word::Left => None,
            })
            .collect();
        taken.sort_by_key(|(order, _)| *order);
        taken.into_iter().map(|(_, side)| side)
    }
}

/// A text and where its lines begin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    text: Arc<str>,
    starts: Vec<usize>,
}

impl Text {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        let breaks = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n');
        starts.extend(breaks.map(|(at, _)| at + 1));
        if starts.last() != Some(&text.len()) {
            starts.push(text.len());
        }
        Self {
            text: text.into(),
            starts,
        }
    }

    /// The empty text after the last line break is no line.
    pub fn count(&self) -> usize {
        self.starts.len() - 1
    }

    /// Lines with their line breaks.
    pub fn lines(&self, lines: Range<usize>) -> &str {
        let last = self.starts.len() - 1;
        &self.text[self.starts[lines.start.min(last)]..self.starts[lines.end.min(last)]]
    }

    pub fn all(&self) -> &str {
        &self.text
    }

    fn each(&self) -> Vec<&str> {
        self.text.split_inclusive('\n').collect()
    }
}

/// How many chunks wait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub changes: usize,
    pub conflicts: usize,
}

/// A merge of three texts.
#[derive(Clone, Debug)]
pub struct Merge {
    pub base: Text,
    pub yours: Text,
    pub theirs: Text,
    chunks: Vec<Chunk>,
    decided: Vec<Decided>,
    /// What was decided before each word of the person, for Undo.
    before: Vec<Vec<Decided>>,
    after: Vec<Vec<Decided>>,
}

impl Merge {
    pub fn new(base: &str, yours: &str, theirs: &str) -> Self {
        let [base, yours, theirs] = [base, yours, theirs].map(Text::new);
        let chunks = chunks(&base.each(), &yours.each(), &theirs.each());
        Self {
            decided: vec![Decided::default(); chunks.len()],
            chunks,
            base,
            yours,
            theirs,
            before: Vec::new(),
            after: Vec::new(),
        }
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn side(&self, side: Side) -> &Text {
        match side {
            Side::Yours => &self.yours,
            Side::Theirs => &self.theirs,
        }
    }

    /// Whether nothing is left to say about a chunk.
    pub fn is_done(&self, chunk: usize) -> bool {
        let decided = &self.decided[chunk];
        let is_said =
            |side: Side, word: Word| word != Word::None || !self.chunks[chunk].is_changed_by(side);
        // What both did alike is one word.
        let is_alike = self.chunks[chunk].kind == Kind::Both
            && (decided.yours != Word::None || decided.theirs != Word::None);
        decided.text.is_some()
            || is_alike
            || (is_said(Side::Yours, decided.yours) && is_said(Side::Theirs, decided.theirs))
    }

    /// Whether a word about a side is still wanted.
    pub fn waits(&self, chunk: usize, side: Side) -> bool {
        let decided = &self.decided[chunk];
        let word = match side {
            Side::Yours => decided.yours,
            Side::Theirs => decided.theirs,
        };
        word == Word::None && !self.is_done(chunk) && self.chunks[chunk].is_changed_by(side)
    }

    pub fn waiting(&self) -> Waiting {
        let mut waiting = Waiting::default();
        for (at, chunk) in self.chunks.iter().enumerate() {
            if self.is_done(at) {
                continue;
            }
            match chunk.kind {
                Kind::Conflict => waiting.conflicts += 1,
                Kind::Yours | Kind::Theirs | Kind::Both => waiting.changes += 1,
            }
        }
        waiting
    }

    /// Every decision is a step of Undo.
    fn decide(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let before = self.decided.clone();
        change(self);
        if self.decided == before {
            return false;
        }
        self.before.push(before);
        self.after.clear();
        true
    }

    /// The lines of a side go into the result, after the ones that are there.
    pub fn take(&mut self, chunk: usize, side: Side) -> bool {
        if !self.waits(chunk, side) {
            return false;
        }
        self.decide(|merge| merge.taken(chunk, side))
    }

    fn taken(&mut self, chunk: usize, side: Side) {
        let decided = &mut self.decided[chunk];
        let order = u8::try_from(decided.taken().count()).unwrap_or(u8::MAX);
        *decided.word(side) = Word::Taken(order);
    }

    /// A side is left out.
    pub fn leave(&mut self, chunk: usize, side: Side) -> bool {
        if !self.waits(chunk, side) {
            return false;
        }
        self.decide(|merge| *merge.decided[chunk].word(side) = Word::Left)
    }

    /// The result of a chunk is a side as it is (Resolve Using Left, Resolve Using Right).
    pub fn use_side(&mut self, chunk: usize, side: Side) -> bool {
        self.decide(|merge| {
            let mut decided = Decided {
                yours: Word::Left,
                theirs: Word::Left,
                text: None,
            };
            *decided.word(side) = Word::Taken(0);
            merge.decided[chunk] = decided;
        })
    }

    /// The person wrote the result of a chunk.
    pub fn write(&mut self, chunk: usize, text: &str) -> bool {
        if self.lines_of(chunk) == text && self.is_done(chunk) {
            return false;
        }
        let text: Arc<str> = text.into();
        self.decide(|merge| merge.decided[chunk].text = Some(text))
    }

    /// Takes what only one side changed, and what both changed alike; of one side only when `of` names it.
    pub fn take_changes(&mut self, of: Option<Side>) -> bool {
        self.decide(|merge| {
            for at in 0..merge.chunks.len() {
                let side = match merge.chunks[at].kind {
                    Kind::Conflict => continue,
                    Kind::Theirs => Side::Theirs,
                    Kind::Yours => Side::Yours,
                    Kind::Both => of.unwrap_or(Side::Yours),
                };
                if of.is_none_or(|of| of == side) && merge.waits(at, side) {
                    merge.taken(at, side);
                }
            }
        })
    }

    /// Resolves the conflicts that need no word: other words of the same lines, and imports when `with_imports`.
    pub fn resolve_simple(&mut self, with_imports: bool) -> bool {
        self.decide(|merge| {
            for at in 0..merge.chunks.len() {
                let Some(text) = merge.simple(at, with_imports) else {
                    continue;
                };
                merge.decided[at].text = Some(text.into());
            }
        })
    }

    fn simple(&self, at: usize, with_imports: bool) -> Option<String> {
        let chunk = &self.chunks[at];
        if chunk.kind != Kind::Conflict || self.decided[at] != Decided::default() {
            return None;
        }
        let (base, yours, theirs) = (
            self.base.lines(chunk.base.clone()),
            self.yours.lines(chunk.yours.clone()),
            self.theirs.lines(chunk.theirs.clone()),
        );
        let imports = || with_imports.then(|| imports(base, yours, theirs)).flatten();
        simple(base, yours, theirs).or_else(imports)
    }

    /// How many conflicts [`Self::resolve_simple`] would resolve.
    pub fn count_simple(&self, with_imports: bool) -> usize {
        let chunks = 0..self.chunks.len();
        chunks
            .filter(|at| self.simple(*at, with_imports).is_some())
            .count()
    }

    pub fn undo(&mut self) -> bool {
        let Some(before) = self.before.pop() else {
            return false;
        };
        self.after
            .push(std::mem::replace(&mut self.decided, before));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(after) = self.after.pop() else {
            return false;
        };
        self.before
            .push(std::mem::replace(&mut self.decided, after));
        true
    }

    /// The text of a chunk in the result.
    pub fn lines_of(&self, chunk: usize) -> Cow<'_, str> {
        let (of, decided) = (&self.chunks[chunk], &self.decided[chunk]);
        if let Some(text) = &decided.text {
            return Cow::Borrowed(text);
        }
        let mut taken = decided
            .taken()
            .map(|side| self.side(side).lines(of.of(side).clone()));
        let Some(first) = taken.next() else {
            return Cow::Borrowed(self.base.lines(of.base.clone()));
        };
        match taken.next() {
            None => Cow::Borrowed(first),
            Some(second) => {
                // The last line of a file may have no line break.
                let has_break = first.is_empty() || first.ends_with('\n');
                let between = if has_break { "" } else { "\n" };
                Cow::Owned(format!("{first}{between}{second}"))
            }
        }
    }

    /// The whole result.
    pub fn result(&self) -> String {
        let mut result = String::with_capacity(self.base.all().len());
        let mut at = 0;
        for (index, chunk) in self.chunks.iter().enumerate() {
            result.push_str(self.base.lines(at..chunk.base.start));
            let lines = self.lines_of(index);
            // What comes after a last line without a line break is on a line of its own.
            if !result.is_empty() && !result.ends_with('\n') && !lines.is_empty() {
                result.push('\n');
            }
            result.push_str(&lines);
            at = chunk.base.end;
        }
        let rest = self.base.lines(at..self.base.count());
        if !result.is_empty() && !result.ends_with('\n') && !rest.is_empty() {
            result.push('\n');
        }
        result.push_str(rest);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "one\ntwo\nthree\nfour\nfive\n";
    /// The first line is of yours, the fifth of theirs, the third of both.
    const YOURS: &str = "ONE\ntwo\nmine\nfour\nfive\n";
    const THEIRS: &str = "one\ntwo\nother\nfour\nFIVE\n";

    fn merge() -> Merge {
        Merge::new(BASE, YOURS, THEIRS)
    }

    fn waiting(merge: &Merge) -> (usize, usize) {
        let Waiting { changes, conflicts } = merge.waiting();
        (changes, conflicts)
    }

    /// GT-151: the result is the base until something is taken; a side that is taken second comes after the first one; a
    /// side that is left out changes nothing.
    #[test]
    fn g21_gt151_the_result_is_made_of_the_words() {
        let mut merge = merge();
        assert_eq!((merge.result().as_str(), waiting(&merge)), (BASE, (2, 1)));
        assert!(merge.take(1, Side::Theirs));
        assert_eq!(waiting(&merge), (2, 1), "a word about yours is wanted");
        assert!(!merge.waits(1, Side::Theirs) && merge.waits(1, Side::Yours));
        assert!(!merge.take(1, Side::Theirs), "once");
        assert!(merge.take(1, Side::Yours));
        assert_eq!(merge.result(), "one\ntwo\nother\nmine\nfour\nfive\n");
        assert!(merge.take(0, Side::Yours) && merge.leave(2, Side::Theirs));
        assert!(!merge.take(0, Side::Theirs), "it changed nothing there");
        assert_eq!(waiting(&merge), (0, 0));
        assert_eq!(merge.result(), "ONE\ntwo\nother\nmine\nfour\nfive\n");
        assert!(merge.use_side(1, Side::Yours));
        assert_eq!(merge.result(), YOURS);
    }

    /// GT-152: Apply Non-Conflicting Changes takes the ones of one side or of both and leaves the conflicts.
    #[test]
    fn g21_gt152_what_does_not_conflict_is_taken_at_once() {
        let mut all = merge();
        assert!(all.take_changes(None));
        assert_eq!(all.result(), "ONE\ntwo\nthree\nfour\nFIVE\n");
        assert_eq!(waiting(&all), (0, 1));
        assert!(!all.take_changes(None), "nothing is left");
        let mut of_theirs = merge();
        assert!(of_theirs.take_changes(Some(Side::Theirs)));
        assert_eq!(of_theirs.result(), "one\ntwo\nthree\nfour\nFIVE\n");
        let mut alike = Merge::new("a\n", "b\n", "b\n");
        assert!(alike.take_changes(Some(Side::Theirs)));
        assert_eq!((alike.result().as_str(), waiting(&alike)), ("b\n", (0, 0)));
    }

    /// GT-152: the wand resolves what it can, once; the imports when the person wants it.
    #[test]
    fn g21_gt152_the_wand_resolves_the_simple_conflicts() {
        let mut merge = Merge::new("f(a, b);\nx\n1\n", "f(A, b);\nx\n2\n", "f(a, B);\nx\n3\n");
        assert_eq!(merge.count_simple(true), 1);
        assert!(merge.resolve_simple(false));
        assert_eq!(merge.result(), "f(A, B);\nx\n1\n");
        assert_eq!(waiting(&merge), (0, 1));
        assert!(!merge.resolve_simple(false));
        let imports = || Merge::new("", "import a from 'a';\n", "import b from 'b';\n");
        assert_eq!(imports().count_simple(false), 0);
        let mut both = imports();
        assert!(both.resolve_simple(true));
        assert_eq!(both.result(), "import a from 'a';\nimport b from 'b';\n");
    }

    /// GT-151: what the person writes is the result of a chunk; every word is taken back by Undo and comes again by Redo.
    #[test]
    fn g21_gt151_the_person_writes_and_takes_back() {
        let mut merge = merge();
        assert!(merge.write(1, "both\n"));
        assert_eq!(waiting(&merge), (2, 0));
        assert!(merge.take_changes(None));
        let done = merge.result();
        assert_eq!(done, "ONE\ntwo\nboth\nfour\nFIVE\n");
        assert!(merge.undo() && merge.undo() && !merge.undo());
        assert_eq!(merge.result(), BASE);
        assert!(merge.redo() && merge.redo() && !merge.redo());
        assert_eq!(merge.result(), done);
        assert!(merge.undo() && merge.write(0, "1\n"));
        assert!(!merge.redo(), "another way was taken");
        // What is there already is an answer too, once.
        let mut kept = self::merge();
        assert!(kept.write(1, "three\n"));
        assert_eq!(waiting(&kept), (2, 0));
        assert!(!kept.write(1, "three\n"));
    }

    /// GT-151: a last line without a line break does not run into the one after it.
    #[test]
    fn g21_gt151_a_last_line_without_a_break() {
        let mut merge = Merge::new("a", "b", "c");
        assert!(merge.take(0, Side::Yours) && merge.take(0, Side::Theirs));
        assert_eq!(merge.result(), "b\nc");
        let mut added = Merge::new("a\n", "a\nb", "a\nc\n");
        assert!(added.take(0, Side::Yours) && added.take(0, Side::Theirs));
        assert_eq!(added.result(), "a\nb\nc\n");
        let empty = Merge::new("", "", "");
        assert_eq!((empty.result().as_str(), empty.chunks().len()), ("", 0));
    }
}
