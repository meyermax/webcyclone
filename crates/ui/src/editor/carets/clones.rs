//! Carets one under another (E12): Clone Caret Above and Clone Caret Below, and Add Carets to Ends of Selected Lines.
//!
//! As in the reference, the presses of one gesture go on from the carets the last one added, over short lines too, whose
//! columns are kept; the arrow back takes the last ones away. A selection is cloned with its caret. The caret that was
//! added last is the primary one: the window scrolls to it.

use rune::Caret;

use super::{
    columns::{Place, Step},
    occurrences::Carets,
};

/// What the presses of Clone Caret added so far.
#[derive(Clone, Debug, Default)]
pub struct Clones {
    /// Whether they are above the carets the gesture began with.
    above: bool,
    /// The carets the gesture began with, and the ones each press added.
    levels: Vec<Vec<Cloned>>,
    /// The carets as the last press left them: any others mean that something else came in between.
    left: Carets,
}

/// A caret and its selection as places: they keep a column that the line does not have.
#[derive(Clone, Copy, Debug)]
struct Cloned {
    anchor: Place,
    focus: Place,
}

impl Cloned {
    fn of(text: &str, caret: &Caret, tab_size: usize) -> Self {
        Self {
            anchor: Place::of(text, caret.anchor, tab_size),
            focus: Place::of(text, caret.focus, tab_size),
        }
    }

    fn caret(&self, text: &str, tab_size: usize) -> Caret {
        let anchor = self.anchor.offset(text, tab_size);
        Caret::selection(anchor, self.focus.offset(text, tab_size))
    }

    /// One line above or below; `None` at the edge of the text.
    fn next(&self, text: &str, above: bool) -> Option<Self> {
        let step = if above { Step::Up } else { Step::Down };
        let next = Self {
            anchor: self.anchor.moved(text, step),
            focus: self.focus.moved(text, step),
        };
        let is_there = next.anchor != self.anchor && next.focus != self.focus;
        is_there.then_some(next)
    }
}

impl Clones {
    /// The carets after one more press, `None` when there is no line for another one. [`Self::left`] is to be told what
    /// the field made of them.
    pub fn press(
        &mut self,
        text: &str,
        carets: &[Caret],
        above: bool,
        tab_size: usize,
    ) -> Option<Carets> {
        if self.levels.is_empty() || self.left != carets {
            let first = carets.iter().map(|caret| Cloned::of(text, caret, tab_size));
            *self = Self {
                above,
                levels: vec![first.collect()],
                left: Vec::new(),
            };
        }
        if self.levels.len() == 1 {
            self.above = above;
        }
        if self.above != above {
            // Back: the last ones go.
            self.levels.pop();
        } else {
            let last = self.levels.last()?;
            let next: Vec<_> = last
                .iter()
                .filter_map(|cloned| cloned.next(text, above))
                .collect();
            if next.is_empty() {
                return None;
            }
            self.levels.push(next);
        }
        let newest_first = self.levels.iter().rev().flatten();
        let carets = newest_first.map(|cloned| cloned.caret(text, tab_size));
        Some(carets.collect())
    }

    /// The carets as the field has them after a press: it joins the ones at one place.
    pub fn left(&mut self, carets: Carets) {
        self.left = carets;
    }
}

/// Add Carets to Ends of Selected Lines: a caret at the end of each line that has something selected, and of the line of
/// a caret that selects nothing. The last one of the primary selection is the primary caret.
pub fn ends_of_lines(text: &str, carets: &[Caret]) -> Carets {
    let mut ends = Vec::new();
    for caret in carets {
        let (start, end) = caret.range();
        // The break of the last line is selected, not the line after it.
        let end = match text[start..end].ends_with('\n') {
            true => end - 1,
            false => end,
        };
        let inside = text[start..end].match_indices('\n');
        let mut lines: Vec<usize> = inside.map(|(at, _)| start + at).collect();
        let rest = &text[end..];
        lines.push(end + rest.find('\n').unwrap_or(rest.len()));
        // Before the whole break, which may be of two characters.
        let before = |at: usize| match text[..at].ends_with('\r') {
            true => at - 1,
            false => at,
        };
        ends.extend(lines.iter().rev().map(|at| Caret::caret(before(*at))));
    }
    ends
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The carets of a text with `|` at them, in the order of the text.
    fn marked(marked: &str) -> (String, Carets) {
        let (mut text, mut carets) = (String::new(), Vec::new());
        for character in marked.chars() {
            match character {
                '|' => carets.push(Caret::caret(text.len())),
                other => text.push(other),
            }
        }
        (text, carets)
    }

    fn shown(text: &str, carets: &[Caret]) -> String {
        let mut places: Vec<_> = carets.iter().map(|caret| caret.focus).collect();
        places.sort_unstable();
        places.dedup();
        let mut shown = text.to_owned();
        for place in places.iter().rev() {
            shown.insert(*place, '|');
        }
        shown
    }

    /// What the presses make of the carets: `^` above, `v` below.
    fn after(start: &str, presses: &str) -> String {
        let (text, mut carets) = marked(start);
        let mut clones = Clones::default();
        for press in presses.chars() {
            if let Some(more) = clones.press(&text, &carets, press == '^', 4) {
                carets = more;
                clones.left(carets.clone());
            }
        }
        shown(&text, &carets)
    }

    /// E12, ED-61: each press adds a caret on the next line, in the column the first one has, over a short line too.
    #[test]
    fn e12_a_caret_is_cloned_line_by_line_in_its_column() {
        let start = "abcd\nab|cd\na\n\nabcd";
        assert_eq!(after(start, "v"), "abcd\nab|cd\na|\n\nabcd");
        assert_eq!(after(start, "vvv"), "abcd\nab|cd\na|\n|\nab|cd");
        assert_eq!(after(start, "vvvv"), "abcd\nab|cd\na|\n|\nab|cd", "the end");
        assert_eq!(after(start, "^"), "ab|cd\nab|cd\na\n\nabcd");
        assert_eq!(after(start, "^^"), "ab|cd\nab|cd\na\n\nabcd", "the start");
        assert_eq!(after("цен|а\n👩‍👩‍👧bcd", "v"), "цен|а\n👩‍👩‍👧bc|d");
    }

    /// E12, ED-61: the arrow back takes the last carets away, then goes to the other side.
    #[test]
    fn e12_the_arrow_back_takes_the_last_carets_away() {
        let start = "ab\nab\na|b\nab\nab";
        assert_eq!(after(start, "vv^"), "ab\nab\na|b\na|b\nab");
        assert_eq!(after(start, "v^"), "ab\nab\na|b\nab\nab");
        assert_eq!(after(start, "v^^"), "ab\na|b\na|b\nab\nab");
        // At the edge of the text a press that adds nothing does not count.
        assert_eq!(after(start, "vvv^"), "ab\nab\na|b\na|b\nab");
    }

    /// E12: every caret is cloned; carets that something else moved since are the start of a new gesture.
    #[test]
    fn e12_every_caret_is_cloned() {
        assert_eq!(after("|a|b\nab\nab", "vv"), "|a|b\n|a|b\n|a|b");
        let (text, carets) = marked("a|b\nab\nab");
        let mut clones = Clones::default();
        let two = clones.press(&text, &carets, false, 4).unwrap();
        assert_eq!(two[0], Caret::caret(4), "the new one is the primary one");
        clones.left(two);
        let moved = [Caret::caret(3)];
        let carets = clones.press(&text, &moved, false, 4).unwrap();
        assert_eq!(shown(&text, &carets), "ab\n|ab\n|ab");
        let up = clones.press(&text, &moved, true, 4).unwrap();
        assert_eq!(shown(&text, &up), "|ab\n|ab\nab", "not back, but up");
    }

    /// E12: a selection is cloned with its caret, in its direction.
    #[test]
    fn e12_a_selection_is_cloned_with_its_caret() {
        let text = "abcd\nabcd";
        let clones = &mut Clones::default();
        let carets = clones.press(text, &[Caret::selection(3, 1)], false, 4);
        let expected = [Caret::selection(8, 6), Caret::selection(3, 1)];
        assert_eq!(carets.unwrap(), expected);
    }

    /// E12, ED-62: a caret at the end of each selected line; the line after a selected break is not one of them.
    #[test]
    fn e12_a_caret_at_the_end_of_each_selected_line() {
        let text = "one\ntwo\r\nthree\nfour";
        let ends = |anchor: usize, focus: usize| {
            let carets = ends_of_lines(text, &[Caret::selection(anchor, focus)]);
            assert!(carets.iter().all(|caret| caret.is_empty()));
            assert!(carets[0].focus >= carets.last().unwrap().focus);
            shown(text, &carets)
        };
        assert_eq!(ends(1, 11), "one|\ntwo|\r\nthree|\nfour");
        assert_eq!(ends(11, 1), "one|\ntwo|\r\nthree|\nfour");
        assert_eq!(ends(1, 9), "one|\ntwo|\r\nthree\nfour", "with the break");
        assert_eq!(ends(16, 16), "one\ntwo\r\nthree\nfour|", "nothing selected");
        assert_eq!(ends(0, text.len()), "one|\ntwo|\r\nthree|\nfour|");
    }
}
