//! Two tabs of one document (E26, ED-29, docs/decisions/0177). A document has one text with one history of undo: the
//! field of the tab where the person works. Another split that shows the document has a twin of that tab: a tab with a
//! number of its own and a field with the same text, its own carets and its own scroll.
//!
//! What changes in the text goes to the twins as the same small edit, so a key costs them what it costs the text, and
//! their carets stay on what they stood on. When the person goes over to a twin, the two change places: the text with
//! its history comes there, so Undo takes back what was typed in either of them.

use std::{
    cell::{Cell, OnceCell},
    ops::Range,
    rc::Rc,
};

use rune::{Caret, TextEdit};
use webcyclone_core::line_changes::{self, Group};

use crate::editor::{code_view::folding, guides::Near, text};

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

    /// The text of the document is `now`: the same change is made here, and every caret stays on its text. `None`: there
    /// was none.
    pub fn follow(&mut self, now: &str) -> Option<text::Change> {
        let change = text::change(&self.edit.text, now, *self.anchor)?;
        let (replaced, inserted) = (change.replaced.clone(), change.inserted);
        let moves = Moves {
            before: &self.edit.text,
            now,
            replaced: &replaced,
            inserted,
            groups: OnceCell::new(),
        };
        let carets = self.edit.carets().into_iter().map(|caret| {
            let (anchor, focus) = (moves.place(caret.anchor), moves.place(caret.focus));
            Caret::selection(anchor, focus)
        });
        let carets: Vec<Caret> = carets.collect();
        self.edit.set_selection(replaced.start, replaced.end);
        self.edit
            .insert(&now[replaced.start..replaced.start + inserted]);
        // The history is the one of the document.
        self.edit.clear_history();
        if let [first, others @ ..] = &*carets {
            self.edit.set_carets(*first, others.iter().copied());
        }
        *self.anchor = (replaced.start, change.edit.range.start.line as usize);
        self.find_the_caret();
        Some(change)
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
        folding::change_places(self.edit, twin.edit);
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

/// Where the places of a text are after a change of it.
struct Moves<'a> {
    before: &'a str,
    now: &'a str,
    replaced: &'a Range<usize>,
    /// How many bytes came in place of them.
    inserted: usize,
    /// The lines that differ in what was replaced, once a caret is there.
    groups: OnceCell<Vec<Group>>,
}

impl Moves<'_> {
    fn place(&self, offset: usize) -> usize {
        let Range { start, end } = *self.replaced;
        if offset >= end {
            offset - (end - start) + self.inserted
        } else if offset <= start {
            offset
        } else {
            self.inside(offset)
        }
    }

    /// Many edits at once — a rename, a file read again — are one change from the first to the last of them: a caret
    /// between them stays in its column of the line it was on, or of the one that came in its place. Where none came, it is
    /// at the start of what comes after.
    fn inside(&self, offset: usize) -> usize {
        let start = line_start(self.before, self.replaced.start);
        // With its break: without it the last line is another one than the same line elsewhere.
        let old_end = (line_end(self.before, self.replaced.end) + 1).min(self.before.len());
        let old = &self.before[start..old_end];
        let new_end = old_end - self.replaced.len() + self.inserted;
        let new = &self.now[start..new_end];
        let caret = offset - start;
        let of_line = line_start(old, caret);
        let line = text::count_line_feeds(&old.as_bytes()[..of_line]);

        let groups = self.groups.get_or_init(|| line_changes::compare(old, new));
        let column = caret - of_line;
        let (line, column) = match groups.iter().rfind(|group| group.old.start <= line) {
            Some(group) if line < group.old.end => {
                let in_its_place = group.new.start + line - group.old.start;
                match in_its_place < group.new.end {
                    true => (in_its_place, column),
                    false => (group.new.end, 0),
                }
            }
            Some(group) => (group.new.end + line - group.old.end, column),
            None => (line, column),
        };
        let at = text::line_start(new, 0, line);
        let place = (at + column).min(line_end(new, at));
        start + new.floor_char_boundary(place)
    }
}

/// The start of the line that `offset` is on, and its end, before its break.
fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |at| at + 1)
}

fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at)
}

#[cfg(test)]
mod tests {
    use rune::{Key, KeyEvent, Mods};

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
            self.edit.insert(new);
            self.tells(twin);
        }

        /// A letter by the keyboard: Rune joins such ones at one place into one step of undo.
        fn presses(&mut self, letter: &str, twin: &mut Self) {
            let typed = KeyEvent {
                key: Key::Text(letter.to_owned()),
                mods: Mods::NONE,
            };
            let _ = self.edit.key(&typed, None);
            self.tells(twin);
        }

        fn tells(&mut self, twin: &mut Self) {
            twin.view().follow(&self.edit.text);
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

    /// Many edits at once: the caret of the twin stays on its line, though the lines before and after it changed.
    #[test]
    fn e26_a_twin_takes_many_edits_at_once() {
        let caret = |before: &str, caret: usize, now: &str| {
            let mut twin = Tab::new(before).twin();
            twin.go(caret, caret);
            assert!(twin.view().follow(now).is_some());
            assert_eq!(twin.edit.text, now);
            let (place, _) = twin.caret();
            let start = line_start(now, place);
            (now[start..line_end(now, start)].to_owned(), place - start)
        };
        let before = "let a = 1;\nuse(b);\ncall(a);\n";
        let on = |line: &str, column: usize| before.find(line).unwrap() + column;
        // A line between two others that changed.
        let now = "let name = 1;\nuse(b);\ncall(name);\n";
        assert_eq!(caret(before, on("use", 4), now), ("use(b);".into(), 4));
        // Lines came before it, and it moves with its text.
        let now = "// 1\nlet a = 1;\n// 2\nuse(b);\ncall(b);\n";
        assert_eq!(caret(before, on("use", 4), now), ("use(b);".into(), 4));
        // The line itself changed: the same column, as far as it goes.
        let now = "let c = 1;\nдa\ncall(c);\n";
        assert_eq!(caret(before, on("use", 7), now), ("дa".into(), 3));
        assert_eq!(caret(before, on("use", 1), now), ("дa".into(), 0));
        // The line went: the caret is where it was, not in the middle of the next one.
        let now = "let c = 1;\ncall(a);\nd\n";
        assert_eq!(caret(before, on("use", 4), now), ("call(a);".into(), 0));
        // Nothing changed.
        assert!(Tab::new(before).twin().view().follow(before).is_none());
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

    #[test]
    fn e26_what_is_typed_at_one_place_in_two_tabs_is_two_steps_of_undo() {
        let mut tab = Tab::new("one\n");
        let mut twin = tab.twin();
        tab.presses("1", &mut twin);
        tab.presses("2", &mut twin);
        twin.go(2, 2);
        tab.view().change_places(&mut twin.view());
        tab.presses("3", &mut twin);
        assert_eq!(tab.edit.text, "123one\n");
        tab.edit.undo();
        assert_eq!(tab.edit.text, "12one\n");
        tab.edit.undo();
        assert_eq!(tab.edit.text, "one\n", "one step in one tab");
    }
}
