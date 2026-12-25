//! The places that Back and Forward go to (NAV-7), without a window: the window says where the user jumped
//! from, the places say where to go. Positions are the ones of the contract, UTF-16 lines and columns
//! (`text.wit`), so the edits that plugins hear move them in the same units.

use webcyclone_core::api::{
    positions,
    text::{Position, TextEdit},
};

/// A move of the caret over more lines than this, with no edit, is a jump; two places of one file that
/// are closer than this are one place.
pub const JUMP_LINES: u32 = 10;

/// How many places Back can go to; the oldest ones are forgotten.
pub const BACK_LIMIT: usize = 100;

/// A document and a position in it. The document is named as the documents name it: relative to the root
/// of the project or absolute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub position: Position,
}

impl Place {
    pub fn new(path: impl Into<String>, position: Position) -> Self {
        Self {
            path: path.into(),
            position,
        }
    }

    /// The same file, closer than a jump.
    pub fn is_near(&self, other: &Self) -> bool {
        self.path == other.path && self.position.line.abs_diff(other.position.line) < JUMP_LINES
    }

    fn is_on_the_line_of(&self, other: &Self) -> bool {
        self.path == other.path && self.position.line == other.position.line
    }

    /// Where the place is after an edit of its document.
    fn edit(&mut self, path: &str, edit: &TextEdit) {
        if self.path == path {
            self.position = moved(self.position, edit);
        }
    }
}

/// The way back and the way forward. The place where the user is now is in neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    back: Vec<Place>,
    forward: Vec<Place>,
}

impl Places {
    /// The places Back goes to, the next one last.
    pub fn back(&self) -> &[Place] {
        &self.back
    }

    /// The places Forward goes to, the next one last.
    pub fn forward(&self) -> &[Place] {
        &self.forward
    }

    /// The user jumped from `from` somewhere else: Back returns there, and the way forward is gone. A place
    /// next to the last one takes its place.
    pub fn jumped(&mut self, from: Place) {
        self.forward.clear();
        match self.back.last_mut() {
            Some(last) if last.is_near(&from) => *last = from,
            _ => self.back.push(from),
        }
        if self.back.len() > BACK_LIMIT {
            self.back.remove(0);
        }
    }

    /// Where Back goes from `here`; Forward returns to `here` then. A place on the line of `here` is
    /// skipped: going there would change nothing.
    pub fn go_back(&mut self, here: Place) -> Option<Place> {
        let target = next(&mut self.back, &here)?;
        self.forward.push(here);
        Some(target)
    }

    /// Where Forward goes from `here`; Back returns to `here` then.
    pub fn go_forward(&mut self, here: Place) -> Option<Place> {
        let target = next(&mut self.forward, &here)?;
        self.back.push(here);
        Some(target)
    }

    /// The edits of a document, one after another, as the event `changed` tells them.
    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        for place in self.back.iter_mut().chain(&mut self.forward) {
            for edit in edits {
                place.edit(path, edit);
            }
        }
    }

    /// The file of a document has another name.
    pub fn renamed(&mut self, old: &str, new: &str) {
        for place in self.back.iter_mut().chain(&mut self.forward) {
            if place.path == old {
                new.clone_into(&mut place.path);
            }
        }
    }

    /// The places of the last run: older than the ones of this run, whose first jump cut the way forward.
    pub fn put_back(&mut self, back: Vec<Place>, forward: Vec<Place>) {
        if self.back.is_empty() && self.forward.is_empty() {
            self.forward = forward;
        }
        self.back.splice(0..0, back);
        for places in [&mut self.back, &mut self.forward] {
            places.drain(..places.len().saturating_sub(BACK_LIMIT));
        }
    }

    /// The file is gone: its places are forgotten.
    pub fn forget(&mut self, path: &str) {
        self.back.retain(|place| place.path != path);
        self.forward.retain(|place| place.path != path);
    }
}

fn next(places: &mut Vec<Place>, here: &Place) -> Option<Place> {
    while let Some(place) = places.pop() {
        if !place.is_on_the_line_of(here) {
            return Some(place);
        }
    }
    None
}

/// Where a position is after an edit, in the units of the contract. Before the edit it stays, after it
/// it moves with the text; inside of what is replaced it goes to the start of the edit. A position at an
/// insertion moves after what is inserted.
pub fn moved(position: Position, edit: &TextEdit) -> Position {
    let range = edit.range;
    if position < range.start {
        return position;
    }
    if position < range.end {
        return range.start;
    }
    // Where the new text ends: its line breaks are the ones of `text.wit`.
    let inserted = positions::position(&edit.new_text, edit.new_text.len());
    let end = match inserted.line {
        0 => Position::new(range.start.line, range.start.character + inserted.character),
        lines => Position::new(range.start.line + lines, inserted.character),
    };
    match position.line == range.end.line {
        true => Position::new(
            end.line,
            end.character + (position.character - range.end.character),
        ),
        false => Position::new(
            position.line - range.end.line + end.line,
            position.character,
        ),
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::Range;

    use super::*;

    fn at(path: &str, line: u32, character: u32) -> Place {
        Place::new(path, Position::new(line, character))
    }

    fn edit(start: (u32, u32), end: (u32, u32), text: &str) -> TextEdit {
        let range = Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1));
        TextEdit::new(range, text)
    }

    #[test]
    fn rs1_nav7_back_goes_to_where_the_user_jumped_from_and_forward_returns() {
        let mut places = Places::default();
        places.jumped(at("a.ts", 3, 1));
        places.jumped(at("b.ts", 40, 0));
        // The user is in c.ts now.
        let back = places.go_back(at("c.ts", 7, 2));
        assert_eq!(back, Some(at("b.ts", 40, 0)));
        assert_eq!(places.go_back(at("b.ts", 40, 0)), Some(at("a.ts", 3, 1)));
        assert_eq!(places.go_back(at("a.ts", 3, 1)), None, "nothing is left");
        assert_eq!(places.go_forward(at("a.ts", 3, 1)), Some(at("b.ts", 40, 0)));
        assert_eq!(places.go_forward(at("b.ts", 40, 0)), Some(at("c.ts", 7, 2)));
        assert_eq!(places.go_forward(at("c.ts", 7, 2)), None);
        assert_eq!(places.go_back(at("c.ts", 7, 2)), Some(at("b.ts", 40, 0)));
    }

    #[test]
    fn rs1_nav7_places_next_to_each_other_are_one_place() {
        let mut places = Places::default();
        places.jumped(at("a.ts", 10, 0));
        places.jumped(at("a.ts", 12, 4));
        places.jumped(at("a.ts", 12 + JUMP_LINES - 1, 0));
        assert_eq!(places.back(), [at("a.ts", 21, 0)], "the newer one stays");
        places.jumped(at("a.ts", 21 + JUMP_LINES, 0));
        places.jumped(at("b.ts", 31, 0));
        assert_eq!(
            places.back(),
            [at("a.ts", 21, 0), at("a.ts", 31, 0), at("b.ts", 31, 0)],
            "a jump away and another file are other places"
        );
    }

    #[test]
    fn rs1_nav7_a_jump_after_back_cuts_the_way_forward() {
        let mut places = Places::default();
        places.jumped(at("a.ts", 0, 0));
        places.jumped(at("b.ts", 0, 0));
        places.go_back(at("c.ts", 0, 0));
        assert_eq!(places.forward(), [at("c.ts", 0, 0)]);
        places.jumped(at("b.ts", 0, 0));
        assert_eq!(places.forward(), [] as [Place; 0]);
        assert_eq!(places.go_forward(at("d.ts", 0, 0)), None);
    }

    /// N3, NV-16: the places of the last run are older than the ones of this run, in their order.
    #[test]
    fn n3_nv16_the_places_of_the_last_run_are_older() {
        let mut places = Places::default();
        places.jumped(at("c.ts", 3, 0));
        places.put_back(
            vec![at("a.ts", 1, 0), at("b.ts", 2, 0)],
            vec![at("d.ts", 4, 0)],
        );
        let mut here = at("e.ts", 5, 0);
        for (path, line) in [("c.ts", 3), ("b.ts", 2), ("a.ts", 1)] {
            let place = places.go_back(here).unwrap();
            assert_eq!(place, at(path, line, 0));
            here = place;
        }
        assert_eq!(places.go_back(here), None);
    }

    #[test]
    fn rs1_nav7_a_place_on_the_line_of_the_user_is_skipped() {
        let mut places = Places::default();
        places.jumped(at("a.ts", 1, 0));
        places.jumped(at("b.ts", 5, 0));
        assert_eq!(places.go_back(at("b.ts", 5, 9)), Some(at("a.ts", 1, 0)));
    }

    #[test]
    fn rs1_nav7_the_oldest_places_are_forgotten() {
        let mut places = Places::default();
        for line in 0..BACK_LIMIT as u32 + 5 {
            places.jumped(at(&format!("{line}.ts"), 0, 0));
        }
        assert_eq!(places.back().len(), BACK_LIMIT);
        assert_eq!(places.back()[0], at("5.ts", 0, 0));
    }

    #[test]
    fn rs1_nav7_edits_move_the_places_after_them_and_leave_the_ones_before() {
        let mut places = Places::default();
        places.jumped(at("a.ts", 2, 5));
        places.jumped(at("b.ts", 9, 0));
        places.jumped(at("a.ts", 30, 3));
        places.go_back(at("a.ts", 50, 0));
        // Two lines inserted at the start; then, in the text after that, the end of line 4 is joined with
        // what follows the first character of line 5.
        let edits = [edit((0, 0), (0, 0), "x\ny\n"), edit((4, 2), (5, 1), "")];
        places.edited("a.ts", &edits);
        assert_eq!(
            places.back(),
            [at("a.ts", 4, 2), at("b.ts", 9, 0)],
            "2:5 is 4:5 after the insertion, inside what the second edit takes"
        );
        assert_eq!(places.forward(), [at("a.ts", 51, 0)]);
        places.edited("b.ts", &[edit((0, 0), (20, 0), "")]);
        assert_eq!(places.back()[1], at("b.ts", 0, 0));
    }

    #[test]
    fn rs1_nav7_a_place_inside_what_is_replaced_goes_to_its_start() {
        let replaced = edit((1, 2), (3, 0), "new");
        assert_eq!(moved(Position::new(2, 7), &replaced), Position::new(1, 2));
        assert_eq!(moved(Position::new(3, 0), &replaced), Position::new(1, 5));
        assert_eq!(moved(Position::new(3, 4), &replaced), Position::new(1, 9));
        assert_eq!(moved(Position::new(1, 1), &replaced), Position::new(1, 1));
        assert_eq!(moved(Position::new(9, 1), &replaced), Position::new(7, 1));
        let inserted = edit((1, 2), (1, 2), "a\r\nbc\rdéf");
        assert_eq!(moved(Position::new(1, 2), &inserted), Position::new(3, 3));
        assert_eq!(moved(Position::new(1, 4), &inserted), Position::new(3, 5));
    }

    /// ED-7: the units are the ones of UTF-16, as the events of the editor count them.
    #[test]
    fn rs1_nav7_positions_after_cyrillic_and_emoji_are_counted_in_utf16() {
        // `👋` is two units, `мир` three.
        let typed = edit((0, 4), (0, 4), "👋 мир ");
        assert_eq!(moved(Position::new(0, 10), &typed), Position::new(0, 17));
        let deleted = edit((0, 0), (0, 3), "");
        assert_eq!(moved(Position::new(0, 17), &deleted), Position::new(0, 14));
        let mut places = Places::default();
        places.jumped(at("я.ts", 0, 10));
        places.edited("я.ts", &[typed, deleted]);
        assert_eq!(places.back(), [at("я.ts", 0, 14)]);
    }

    #[test]
    fn rs1_nav7_renamed_and_deleted_files_are_followed() {
        let mut places = Places::default();
        places.jumped(at("old.ts", 1, 0));
        places.jumped(at("other.ts", 1, 0));
        places.jumped(at("old.ts", 40, 0));
        assert_eq!(
            places.go_back(at("gone.ts", 1, 0)),
            Some(at("old.ts", 40, 0))
        );
        places.renamed("old.ts", "new.ts");
        assert_eq!(places.back(), [at("new.ts", 1, 0), at("other.ts", 1, 0)]);
        assert_eq!(places.forward(), [at("gone.ts", 1, 0)]);
        places.forget("gone.ts");
        places.forget("other.ts");
        assert_eq!(places.back(), [at("new.ts", 1, 0)]);
        assert_eq!(places.forward(), [] as [Place; 0]);
    }
}
