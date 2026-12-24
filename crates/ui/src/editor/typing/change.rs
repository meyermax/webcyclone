//! What an edit of the person changes (docs/decisions/0178): the replaced ranges of the text and the carets after them.
//! The functions of this module's neighbours are pure — a text and its carets in, a [`Change`] out —, and [`apply`] is the
//! one place that writes it into the field: one step of undo, one splice however many lines it touches.

use std::ops::Range;

use rune::{Caret, TextEdit};

/// A range of the text before and what stands there after.
pub type Edit = (Range<usize>, String);

/// Edits of a text, in order and apart from each other, and the carets in the text after them, the main one first.
/// Without carets the ones there were stay on their text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub edits: Vec<Edit>,
    pub carets: Option<Vec<Caret>>,
}

impl Change {
    pub fn new(mut edits: Vec<Edit>, carets: Option<Vec<Caret>>) -> Self {
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        Self { edits, carets }
    }

    /// One edit and one caret after it.
    pub fn one(range: Range<usize>, new: impl Into<String>, caret: usize) -> Self {
        Self {
            edits: vec![(range, new.into())],
            carets: Some(vec![Caret::caret(caret)]),
        }
    }

    /// Whether neither the text nor a caret changes.
    pub fn is_nothing(&self) -> bool {
        self.edits.is_empty() && self.carets.is_none()
    }
}

/// Where a place of the text before `edits` is after them. What is inserted at the place itself goes after it, or before
/// it (`pushed`); a place inside a replaced range goes to the start of what replaced it.
pub fn moved(edits: &[Edit], at: usize, pushed: bool) -> usize {
    let mut shift = 0_isize;
    for (range, new) in edits {
        let is_inserted_here = range.is_empty() && range.start == at;
        if range.end <= at && (pushed || !is_inserted_here) {
            shift += new.len() as isize - range.len() as isize;
        } else if range.start < at {
            return range.start.saturating_add_signed(shift);
        } else {
            break;
        }
    }
    at.saturating_add_signed(shift)
}

/// The selection of a caret, from its start to its end.
pub fn range_of(caret: &Caret) -> Range<usize> {
    let (start, end) = caret.range();
    start..end
}

/// A selection of `range` with the caret at the side it was at in `like`.
pub fn selected(range: Range<usize>, like: &Caret) -> Caret {
    match like.focus < like.anchor {
        true => Caret::selection(range.end, range.start),
        false => Caret::selection(range.start, range.end),
    }
}

/// The start of the line of `at`.
pub fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |found| found + 1)
}

/// The end of the line of `at`, before its line break.
pub fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |found| at + found)
}

/// The blanks a line begins with.
pub fn indentation(line: &str) -> &str {
    let content = line.trim_start_matches([' ', '\t']);
    &line[..line.len() - content.len()]
}

/// The blanks the line of `at` begins with.
pub fn indentation_at(text: &str, at: usize) -> &str {
    indentation(&text[line_start(text, at)..line_end(text, at)])
}

/// The whole lines a range touches, without the last line break. A range that ends at the start of a line does not touch
/// that line.
pub fn lines_of(text: &str, range: &Range<usize>) -> Range<usize> {
    let ends_a_line = range.end > range.start && text.as_bytes()[range.end - 1] == b'\n';
    let last = range.end - usize::from(ends_a_line);
    line_start(text, range.start)..line_end(text, last)
}

/// The blocks of whole lines the carets touch, in order; the ones that touch each other are one.
pub fn blocks(text: &str, carets: &[Caret]) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = carets
        .iter()
        .map(|caret| lines_of(text, &range_of(caret)))
        .collect();
    found.sort_by_key(|block| block.start);
    let mut joined: Vec<Range<usize>> = Vec::new();
    for block in found {
        match joined.last_mut() {
            Some(last) if block.start <= last.end + 1 => last.end = last.end.max(block.end),
            _ => joined.push(block),
        }
    }
    joined
}

/// Each line of a block of whole lines: where it starts and its text.
pub fn each_line(text: &str, block: Range<usize>) -> impl Iterator<Item = (usize, &str)> {
    let mut at = block.start;
    text[block].split('\n').map(move |line| {
        let start = at;
        at += line.len() + 1;
        (start, line)
    })
}

/// The text after the edits.
pub fn edited(text: &str, edits: &[Edit]) -> String {
    let mut new = String::with_capacity(text.len());
    let mut from = 0;
    for (range, inserted) in edits {
        new.push_str(&text[from..range.start]);
        new.push_str(inserted);
        from = range.end;
    }
    new.push_str(&text[from..]);
    new
}

/// Writes a change into the field of a document as one step of undo. Whether there was anything to change.
///
/// The edits go in as one splice from the first to the last: a comment before each of 100 000 lines is one copy of them,
/// not 100 000 moves of the rest of the text.
pub fn apply(edit: &mut TextEdit, change: &Change) -> bool {
    let carets = match &change.carets {
        Some(carets) => carets.clone(),
        None if change.edits.is_empty() => return false,
        None => {
            let place = |at| moved(&change.edits, at, false);
            let old = edit.carets();
            let new = old.iter().map(|caret| Caret {
                anchor: place(caret.anchor),
                focus: place(caret.focus),
            });
            new.collect()
        }
    };
    let Some((main, others)) = carets.split_first() else {
        return false;
    };
    edit.break_history_group();
    if let (Some((first, _)), Some((last, _))) = (change.edits.first(), change.edits.last()) {
        let span = first.start..last.end;
        let inside: Vec<Edit> = change
            .edits
            .iter()
            .map(|(range, new)| {
                (
                    range.start - span.start..range.end - span.start,
                    new.clone(),
                )
            })
            .collect();
        let new = edited(&edit.text[span.clone()], &inside);
        edit.undo_group(|edit| {
            edit.set_selection(span.start, span.end);
            edit.insert(&new);
            edit.set_carets(*main, others.iter().copied());
        });
    } else {
        edit.set_carets(*main, others.iter().copied());
    }
    edit.break_history_group();
    true
}

/// For the tests: the marks of the carets in a text — `‸` is a caret, `«…»` a selection with the caret at its end.
#[cfg(test)]
pub mod marked {
    use super::*;

    /// The text without the marks, and the carets; the first mark is the main one.
    pub fn read(marked: &str) -> (String, Vec<Caret>) {
        let mut text = String::new();
        let mut carets = Vec::new();
        let mut start = None;
        for character in marked.chars() {
            match character {
                '‸' => carets.push(Caret::caret(text.len())),
                '«' => start = Some(text.len()),
                '»' => carets.push(Caret::selection(
                    start.take().expect("a selection starts before it ends"),
                    text.len(),
                )),
                other => text.push(other),
            }
        }
        (text, carets)
    }

    /// The text with the marks of the carets.
    pub fn show(text: &str, carets: &[Caret]) -> String {
        let mut marks: Vec<(usize, u8, char)> = Vec::new();
        for caret in carets {
            let range = range_of(caret);
            match range.is_empty() {
                true => marks.push((range.start, 1, '‸')),
                false => marks.extend([(range.start, 2, '«'), (range.end, 0, '»')]),
            }
        }
        marks.sort_unstable();
        let mut shown = text.to_owned();
        for (at, _, mark) in marks.into_iter().rev() {
            shown.insert(at, mark);
        }
        shown
    }

    /// What a function of this module makes of a marked text, written through a field: the text and the carets after it.
    /// Undo takes both back, whatever the change was.
    pub fn run(marked: &str, f: impl FnOnce(&str, &[Caret]) -> Change) -> String {
        let (text, carets) = read(marked);
        let change = f(&text, &carets);
        let mut field = TextEdit::new(text.clone());
        field.set_carets(carets[0], carets[1..].iter().copied());
        apply(&mut field, &change);
        let shown = show(&field.text, &field.carets());
        if !change.edits.is_empty() && field.text != text {
            field.undo();
            assert_eq!(field.text, text, "one step of undo takes it back");
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0178: a place goes with the text around it; what is inserted at it goes after it or before it as asked; inside a
    /// replaced range it goes to its start.
    #[test]
    fn e5_a_place_moves_with_the_text_around_it() {
        let edits = vec![
            (2..2, "abc".to_owned()),
            (4..6, String::new()),
            (8..9, "12345".to_owned()),
        ];
        assert_eq!(moved(&edits, 1, false), 1);
        assert_eq!(moved(&edits, 2, false), 2);
        assert_eq!(moved(&edits, 2, true), 5);
        assert_eq!(moved(&edits, 3, false), 6);
        assert_eq!(moved(&edits, 5, false), 7, "inside what went");
        assert_eq!(moved(&edits, 7, false), 8);
        assert_eq!(moved(&edits, 9, false), 14);
    }

    /// 0178: the edits of a change are one step of undo that brings the carets back too, and the carets without a place of
    /// their own stay on their text.
    #[test]
    fn e5_a_change_is_one_step_of_undo() {
        let (text, carets) = marked::read("one ‸two\nthr‸ee");
        let mut field = TextEdit::new(text.clone());
        field.set_carets(carets[0], carets[1..].iter().copied());
        let change = Change::new(vec![(8..8, "// ".into()), (0..0, "// ".into())], None);
        assert!(apply(&mut field, &change));
        assert_eq!(
            marked::show(&field.text, &field.carets()),
            "// one ‸two\n// thr‸ee"
        );
        field.undo();
        assert_eq!(
            marked::show(&field.text, &field.carets()),
            "one ‸two\nthr‸ee"
        );
        assert!(
            !field.has_history() || field.history_len().0 == 0,
            "one step"
        );
        assert!(!apply(&mut field, &Change::default()));
    }

    /// 0178: the lines of a selection; one that ends at the start of a line does not touch it.
    #[test]
    fn e5_the_lines_a_selection_touches() {
        let text = "one\ntwo\nthree";
        assert_eq!(lines_of(text, &(5..5)), 4..7);
        assert_eq!(lines_of(text, &(1..8)), 0..7);
        assert_eq!(lines_of(text, &(1..9)), 0..13);
        assert_eq!(lines_of(text, &(4..4)), 4..7);
        let carets = [Caret::caret(9), Caret::caret(1), Caret::caret(5)];
        assert_eq!(blocks(text, &carets), [0..13]);
        assert_eq!(
            blocks(text, &[Caret::caret(9), Caret::caret(1)]),
            [0..3, 8..13]
        );
    }
}
