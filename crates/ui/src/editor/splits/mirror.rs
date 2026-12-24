//! The second view of a document (E26, ED-29, docs/decisions/0177). A document has one text with one history of undo,
//! the field of the view where the person works. Another group of the splits that shows it has a mirror: a field of its
//! own with the same text, its own carets and its own scroll.
//!
//! What changes in the text goes to the mirrors as the same small edit, so a key costs them what it costs the text, and
//! their carets stay on what they stood on. When the person goes over to a mirror, the two views change places: the
//! text with its history comes there, so Undo takes back what was typed in either of them.

use std::{cell::Cell, ops::Range, rc::Rc};

use rune::{Caret, TextEdit};

use crate::editor::{guides::Near, tab, text};

/// What a view of a document has of its own, beside the text: where its carets are and what it shows.
pub struct Mirror {
    /// The same text as the document. Its history is empty: the history is the one of the document.
    pub edit: TextEdit,
    /// The line of the caret, from zero.
    pub caret_line: usize,
    /// How far the text is scrolled, as the last frame drew it.
    pub scroll: Rc<Cell<[f32; 2]>>,
    /// A line whose start is known, for the guides of the indentation.
    pub near: Near,
    /// A place whose line is known: the caret, as the mirror last looked.
    anchor: (usize, usize),
}

/// The parts of the document that belong to the view where the person works.
pub struct Home<'a> {
    pub edit: &'a mut TextEdit,
    pub caret_line: &'a mut usize,
    pub scroll: &'a mut Rc<Cell<[f32; 2]>>,
    pub near: &'a mut Near,
    pub anchor: &'a mut (usize, usize),
}

impl Mirror {
    /// Another view of the document, which shows what the first one does.
    pub fn of(home: &Home) -> Self {
        let mut edit = TextEdit::new(home.edit.text.as_str());
        edit.set_return_inserts_newline(true);
        edit.restore_carets(&home.edit.snapshot_carets());
        let mirror = Self {
            edit,
            caret_line: *home.caret_line,
            scroll: Rc::new(Cell::new(home.scroll.get())),
            near: Near::default(),
            anchor: *home.anchor,
        };
        mirror.look_near_the_caret();
        mirror
    }

    fn look_near_the_caret(&self) {
        let focus = self.edit.focus.min(self.edit.text.len());
        let text = &self.edit.text;
        self.near.text_changed(text, focus, self.caret_line);
    }

    /// The text of the document became `now` by one edit: `inserted` bytes in place of `replaced`, with `lines` more line
    /// breaks than before.
    pub fn follow(&mut self, now: &str, replaced: &Range<usize>, inserted: usize, lines: isize) {
        let new = &now[replaced.start..replaced.start + inserted];
        self.make(&[(replaced.clone(), new.to_owned())]);
        let (at, line) = self.anchor;
        if at >= replaced.end {
            let at = at - replaced.len() + inserted;
            self.anchor = (at, line.saturating_add_signed(lines));
        } else if at > replaced.start {
            // The line of a place inside of what went is counted from the start of the text.
            self.anchor = (0, 0);
        }
        self.find_the_caret();
    }

    /// The text of the document became `now` by many edits, or by ones nobody told of.
    pub fn follow_all(&mut self, now: &str) {
        let edits = text::line_edits(&self.edit.text, now);
        self.make(&edits);
        self.anchor = (0, 0);
        self.find_the_caret();
    }

    /// Makes edits of the text before, in the order of their places; every caret stays on its text.
    fn make(&mut self, edits: &[(Range<usize>, String)]) {
        if edits.is_empty() {
            return;
        }
        let carets = self.edit.carets();
        self.edit.undo_group(|edit| {
            for (range, new) in edits.iter().rev() {
                edit.set_selection(range.start, range.end);
                edit.insert(new);
            }
        });
        self.edit.clear_history();
        let mut moved = carets.into_iter().map(|caret| {
            let place = |offset| tab::moved(offset, edits);
            Caret::selection(place(caret.anchor), place(caret.focus))
        });
        if let Some(first) = moved.next() {
            self.edit.set_carets(first, moved);
        }
    }

    /// The caret of the mirror may be somewhere else: finds its line.
    pub fn find_the_caret(&mut self) {
        let focus = self.edit.focus.min(self.edit.text.len());
        self.caret_line = text::line_near(&self.edit.text, focus, self.anchor);
        self.anchor = (focus, self.caret_line);
        self.look_near_the_caret();
    }

    /// The person goes over to this view: the text with its history comes here with the carets and the scroll of the
    /// mirror, and the mirror keeps the ones of the view the person leaves. Both have the same text.
    pub fn change_places(&mut self, home: &mut Home) {
        let (here, there) = (self.edit.snapshot_carets(), home.edit.snapshot_carets());
        home.edit.restore_carets(&here);
        self.edit.restore_carets(&there);
        // What is typed here is a step of undo of its own.
        home.edit.break_history_group();
        std::mem::swap(&mut self.caret_line, home.caret_line);
        std::mem::swap(&mut self.scroll, home.scroll);
        std::mem::swap(&mut self.near, home.near);
        std::mem::swap(&mut self.anchor, home.anchor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document in one view, as the tab keeps it.
    struct Document {
        edit: TextEdit,
        caret_line: usize,
        scroll: Rc<Cell<[f32; 2]>>,
        near: Near,
        anchor: (usize, usize),
    }

    impl Document {
        fn new(text: &str) -> Self {
            let mut edit = TextEdit::new(text);
            edit.set_caret(0);
            Self {
                edit,
                caret_line: 0,
                scroll: Rc::default(),
                near: Near::default(),
                anchor: (0, 0),
            }
        }

        fn home(&mut self) -> Home<'_> {
            Home {
                edit: &mut self.edit,
                caret_line: &mut self.caret_line,
                scroll: &mut self.scroll,
                near: &mut self.near,
                anchor: &mut self.anchor,
            }
        }

        fn go(&mut self, place: usize) {
            self.edit.set_caret(place);
            self.caret_line = self.edit.text[..place].matches('\n').count();
            self.anchor = (place, self.caret_line);
        }

        /// Types at the caret, and the mirror hears of it.
        fn types(&mut self, new: &str, mirror: &mut Mirror) {
            let before = self.edit.text.clone();
            let (start, end) = self.edit.range();
            self.edit.insert(new);
            let lines = new.matches('\n').count() as isize
                - before[start..end].matches('\n').count() as isize;
            mirror.follow(&self.edit.text, &(start..end), new.len(), lines);
            assert_eq!(mirror.edit.text, self.edit.text);
            self.go(start + new.len());
        }
    }

    fn line_of(mirror: &Mirror) -> usize {
        let caret = mirror.edit.focus;
        mirror.edit.text[..caret].matches('\n').count()
    }

    #[test]
    fn e26_a_mirror_shows_what_the_first_view_does() {
        let mut document = Document::new("a\nb\nc\n");
        document.go(2);
        document.scroll.set([0., 40.]);
        let mirror = Mirror::of(&document.home());
        assert_eq!(mirror.edit.text, "a\nb\nc\n");
        assert_eq!((mirror.edit.focus, mirror.caret_line), (2, 1));
        assert_eq!(mirror.scroll.get(), [0., 40.]);
        // They scroll apart from now on.
        mirror.scroll.set([0., 0.]);
        assert_eq!(document.scroll.get(), [0., 40.]);
    }

    #[test]
    fn e26_the_carets_of_a_mirror_stay_on_their_text() {
        let mut document = Document::new("one\ntwo\nthree\n");
        let mut mirror = Mirror::of(&document.home());
        mirror.edit.set_selection(8, 13);
        mirror.find_the_caret();
        assert_eq!(mirror.edit.selected(), "three");
        // Before the caret of the mirror: the caret moves with the text, and so does its line.
        document.types("x\ny\n", &mut mirror);
        assert_eq!(mirror.edit.selected(), "three");
        assert_eq!((mirror.caret_line, line_of(&mirror)), (4, 4));
        // After it: nothing moves.
        document.go(document.edit.text.len());
        document.types("end\n", &mut mirror);
        assert_eq!(mirror.edit.selected(), "three");
        assert_eq!(mirror.caret_line, 4);
        // The text around the caret goes: the caret is where it was.
        document.edit.set_selection(4, document.edit.text.len());
        document.types("", &mut mirror);
        assert_eq!(mirror.edit.focus, 4);
        assert_eq!((mirror.caret_line, line_of(&mirror)), (2, 2));
    }

    #[test]
    fn e26_every_caret_of_a_mirror_follows_the_text() {
        let mut document = Document::new("a\nb\nc\n");
        let mut mirror = Mirror::of(&document.home());
        mirror.edit.set_carets(Caret::caret(2), [Caret::caret(4)]);
        document.types("++", &mut mirror);
        let carets = mirror.edit.carets();
        assert_eq!(carets, [Caret::caret(4), Caret::caret(6)]);
    }

    #[test]
    fn e26_a_mirror_takes_a_text_that_changed_as_a_whole() {
        let mut document = Document::new("a\nb\nc\nd\n");
        let mut mirror = Mirror::of(&document.home());
        mirror.edit.set_caret(6);
        mirror.find_the_caret();
        mirror.follow_all("a\nnew\nb\nc\nd\nlast\n");
        assert_eq!(mirror.edit.text, "a\nnew\nb\nc\nd\nlast\n");
        assert_eq!((mirror.edit.focus, mirror.caret_line), (10, 4));
    }

    #[test]
    fn e26_undo_takes_back_what_was_typed_in_either_view() {
        let mut document = Document::new("one\ntwo\n");
        let mut mirror = Mirror::of(&document.home());
        mirror.edit.set_caret(7);
        mirror.find_the_caret();
        document.scroll.set([0., 10.]);
        mirror.scroll.set([0., 20.]);
        document.types("1", &mut mirror);

        // The person goes over to the other view and types there.
        mirror.change_places(&mut document.home());
        assert_eq!((document.edit.focus, document.caret_line), (8, 1));
        assert_eq!((mirror.edit.focus, mirror.caret_line), (1, 0));
        assert_eq!(document.scroll.get(), [0., 20.]);
        assert_eq!(mirror.scroll.get(), [0., 10.]);
        document.types("2", &mut mirror);
        assert_eq!(document.edit.text, "1one\ntwo2\n");

        document.edit.undo();
        assert_eq!(document.edit.text, "1one\ntwo\n", "a step of its own");
        document.edit.undo();
        assert_eq!(document.edit.text, "one\ntwo\n", "typed in the first view");
        // The mirror has no history of its own.
        let before = mirror.edit.text.clone();
        mirror.edit.undo();
        assert_eq!(mirror.edit.text, before);
    }
}
