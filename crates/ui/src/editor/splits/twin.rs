//! Two tabs of one document (E26, ED-29, docs/decisions/0177). A document has one text with one history of undo: the
//! field of the tab where the person works. Another split that shows the document has a twin of that tab: a tab with a
//! number of its own and a field with the same text, its own carets and its own scroll.
//!
//! What changes in the text goes to the twins as the same small edit, so a key costs them what it costs the text, and
//! their carets stay on what they stood on. When the person goes over to a twin, the two change places: the text with
//! its history comes there, so Undo takes back what was typed in either of them.

use std::{cell::Cell, ops::Range, rc::Rc};

use rune::{Caret, TextEdit};

use crate::editor::{guides::Near, tab, text};

/// What each of the tabs of a document has of its own: where its carets are and what it shows.
pub struct View<'a> {
    pub edit: &'a mut TextEdit,
    /// The line of the caret, from zero.
    pub caret_line: &'a mut usize,
    /// How far the text is scrolled, as the last frame drew it.
    pub scroll: &'a mut Rc<Cell<[f32; 2]>>,
    /// A line whose start is known, for the guides of the indentation.
    pub near: &'a mut Near,
    /// A place whose line is known: the caret, as the tab last looked.
    pub anchor: &'a mut (usize, usize),
}

impl View<'_> {
    /// A new twin shows what `other` does.
    pub fn show_as(&mut self, other: &View) {
        *self.edit = TextEdit::new(other.edit.text.as_str());
        self.edit.set_return_inserts_newline(true);
        self.edit.restore_carets(&other.edit.snapshot_carets());
        *self.caret_line = *other.caret_line;
        *self.scroll = Rc::new(Cell::new(other.scroll.get()));
        *self.anchor = *other.anchor;
        self.look_near_the_caret();
    }

    fn look_near_the_caret(&self) {
        let text = &self.edit.text;
        let focus = self.edit.focus.min(text.len());
        self.near.text_changed(text, focus, *self.caret_line);
    }

    /// The text of the document became `now` by one edit: `inserted` bytes in place of `replaced`, with `lines` more line
    /// breaks than before.
    pub fn follow(&mut self, now: &str, replaced: &Range<usize>, inserted: usize, lines: isize) {
        let new = &now[replaced.start..replaced.start + inserted];
        self.make(&[(replaced.clone(), new.to_owned())]);
        let (at, line) = *self.anchor;
        if at >= replaced.end {
            let at = at - replaced.len() + inserted;
            *self.anchor = (at, line.saturating_add_signed(lines));
        } else if at > replaced.start {
            // The line of a place inside of what went is counted from the start of the text.
            *self.anchor = (0, 0);
        }
        self.find_the_caret();
    }

    /// The text of the document became `now` by many edits, or by ones nobody told of.
    pub fn follow_all(&mut self, now: &str) {
        let edits = text::line_edits(&self.edit.text, now);
        self.make(&edits);
        *self.anchor = (0, 0);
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
        // The history is the one of the document.
        self.edit.clear_history();
        let mut moved = carets.into_iter().map(|caret| {
            let place = |offset| tab::moved(offset, edits);
            Caret::selection(place(caret.anchor), place(caret.focus))
        });
        if let Some(first) = moved.next() {
            self.edit.set_carets(first, moved);
        }
    }

    /// The caret may be somewhere else: finds its line.
    pub fn find_the_caret(&mut self) {
        let focus = self.edit.focus.min(self.edit.text.len());
        *self.caret_line = text::line_near(&self.edit.text, focus, *self.anchor);
        *self.anchor = (focus, *self.caret_line);
        self.look_near_the_caret();
    }

    /// The person goes over from this tab, which has the document, to its twin: the text with its history stays with the
    /// document and takes the carets and the scroll of the twin, and the twin keeps the ones of the tab the person
    /// leaves. Both have the same text.
    pub fn change_places(&mut self, twin: &mut View) {
        let (left, entered) = (self.edit.snapshot_carets(), twin.edit.snapshot_carets());
        self.edit.restore_carets(&entered);
        twin.edit.restore_carets(&left);
        // What is typed here is a step of undo of its own.
        self.edit.break_history_group();
        std::mem::swap(self.caret_line, twin.caret_line);
        std::mem::swap(self.scroll, twin.scroll);
        std::mem::swap(self.near, twin.near);
        std::mem::swap(self.anchor, twin.anchor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a tab keeps of its view.
    #[derive(Default)]
    struct Tab {
        edit: TextEdit,
        caret_line: usize,
        scroll: Rc<Cell<[f32; 2]>>,
        near: Near,
        anchor: (usize, usize),
    }

    impl Tab {
        fn new(text: &str) -> Self {
            let mut edit = TextEdit::new(text);
            edit.set_caret(0);
            Self {
                edit,
                ..Self::default()
            }
        }

        fn view(&mut self) -> View<'_> {
            View {
                edit: &mut self.edit,
                caret_line: &mut self.caret_line,
                scroll: &mut self.scroll,
                near: &mut self.near,
                anchor: &mut self.anchor,
            }
        }

        fn twin(&mut self) -> Self {
            let mut twin = Self::default();
            twin.view().show_as(&self.view());
            twin
        }

        fn go(&mut self, anchor: usize, focus: usize) {
            self.edit.set_selection(anchor, focus);
            self.view().find_the_caret();
        }

        /// Types at the caret, and the twin hears of it.
        fn types(&mut self, new: &str, twin: &mut Self) {
            let before = self.edit.text.clone();
            let (start, end) = self.edit.range();
            self.edit.insert(new);
            let breaks = |text: &str| text.matches('\n').count() as isize;
            let lines = breaks(new) - breaks(&before[start..end]);
            let replaced = start..end;
            twin.view()
                .follow(&self.edit.text, &replaced, new.len(), lines);
            assert_eq!(twin.edit.text, self.edit.text);
            self.anchor = (0, 0);
            self.view().find_the_caret();
        }

        /// Where the caret is, and its line: the one the tab keeps, which is the one the text says.
        fn caret(&self) -> (usize, usize) {
            let line = self.edit.text[..self.edit.focus].matches('\n').count();
            assert_eq!(self.caret_line, line);
            (self.edit.focus, line)
        }
    }

    #[test]
    fn e26_a_twin_shows_what_the_first_tab_does() {
        let mut tab = Tab::new("a\nb\nc\n");
        tab.go(2, 2);
        tab.scroll.set([0., 40.]);
        let twin = tab.twin();
        assert_eq!(twin.edit.text, "a\nb\nc\n");
        assert_eq!(twin.caret(), (2, 1));
        assert_eq!(twin.scroll.get(), [0., 40.]);
        // They scroll apart from now on.
        twin.scroll.set([0., 0.]);
        assert_eq!(tab.scroll.get(), [0., 40.]);
    }

    #[test]
    fn e26_the_carets_of_a_twin_stay_on_their_text() {
        let mut tab = Tab::new("one\ntwo\nthree\n");
        let mut twin = tab.twin();
        twin.go(8, 13);
        assert_eq!(twin.edit.selected(), "three");
        // Before the caret of the twin: the caret moves with the text, and so does its line.
        tab.types("x\ny\n", &mut twin);
        assert_eq!(twin.edit.selected(), "three");
        assert_eq!(twin.caret(), (17, 4));
        // After it: nothing moves.
        let end = tab.edit.text.len();
        tab.go(end, end);
        tab.types("end\n", &mut twin);
        assert_eq!(twin.edit.selected(), "three");
        assert_eq!(twin.caret(), (17, 4));
        // The text around the caret goes: the caret is where it was.
        tab.go(4, end);
        tab.types("", &mut twin);
        assert_eq!(twin.caret(), (4, 2));
    }

    #[test]
    fn e26_every_caret_of_a_twin_follows_the_text() {
        let mut tab = Tab::new("a\nb\nc\n");
        let mut twin = tab.twin();
        twin.edit.set_carets(Caret::caret(2), [Caret::caret(4)]);
        twin.view().find_the_caret();
        tab.types("++", &mut twin);
        assert_eq!(twin.edit.carets(), [Caret::caret(4), Caret::caret(6)]);
    }

    #[test]
    fn e26_a_twin_takes_a_text_that_changed_as_a_whole() {
        let mut twin = Tab::new("a\nb\nc\nd\n").twin();
        twin.go(6, 6);
        twin.view().follow_all("a\nnew\nb\nc\nd\nlast\n");
        assert_eq!(twin.edit.text, "a\nnew\nb\nc\nd\nlast\n");
        assert_eq!(twin.caret(), (10, 4));
    }

    #[test]
    fn e26_undo_takes_back_what_was_typed_in_either_tab() {
        let mut tab = Tab::new("one\ntwo\n");
        let mut twin = tab.twin();
        twin.go(7, 7);
        tab.scroll.set([0., 10.]);
        twin.scroll.set([0., 20.]);
        tab.types("1", &mut twin);

        // The person goes over to the twin and types there.
        tab.view().change_places(&mut twin.view());
        assert_eq!(tab.caret(), (8, 1));
        assert_eq!(twin.caret(), (1, 0));
        assert_eq!(tab.scroll.get(), [0., 20.]);
        assert_eq!(twin.scroll.get(), [0., 10.]);
        tab.types("2", &mut twin);
        assert_eq!(tab.edit.text, "1one\ntwo2\n");

        tab.edit.undo();
        assert_eq!(tab.edit.text, "1one\ntwo\n", "a step of its own");
        tab.edit.undo();
        assert_eq!(tab.edit.text, "one\ntwo\n", "typed in the first tab");
        // The twin has no history of its own.
        let before = twin.edit.text.clone();
        twin.edit.undo();
        assert_eq!(twin.edit.text, before);
    }
}
