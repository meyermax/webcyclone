//! The places the person changed something at, in the order of time, and the one Last Edit Location went to (NV-11, N27,
//! docs/decisions/0185). They are apart from the places of Recent Locations ([`super::spots`]): those change their order
//! when the person goes to one, and a way into the past must not.

use webcyclone_core::api::text::TextEdit;

use super::places::{Place, moved};

/// How many places are remembered; the oldest ones are forgotten.
pub const EDITS_LIMIT: usize = 100;

/// The places, the last one last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edits {
    places: Vec<Place>,
    /// The one the person went to; `None` after a change: the way starts from the last one.
    at: Option<usize>,
}

impl Edits {
    /// The person changed something here. The places near it are the same one.
    pub fn changed(&mut self, place: Place) {
        self.places.retain(|other| !other.is_near(&place));
        self.places.push(place);
        let old = self.places.len().saturating_sub(EDITS_LIMIT);
        self.places.drain(..old);
        self.at = None;
    }

    /// The places of the last run: older than the ones of this run.
    pub fn put_back(&mut self, places: impl Iterator<Item = Place>) {
        let now = std::mem::take(&mut self.places);
        for place in places.chain(now) {
            self.changed(place);
        }
    }

    /// The last place, or the one before the place the person went to.
    pub fn go_back(&mut self) -> Option<Place> {
        let before = self.at.unwrap_or(self.places.len()).checked_sub(1)?;
        self.at = Some(before);
        self.places.get(before).cloned()
    }

    /// The place after the one the person went to.
    pub fn go_forward(&mut self) -> Option<Place> {
        let after = self.at? + 1;
        let place = self.places.get(after)?.clone();
        self.at = Some(after);
        Some(place)
    }

    /// The edits of a document move the places in it.
    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        for place in self.places.iter_mut().filter(|place| place.path == path) {
            for edit in edits {
                place.position = moved(place.position, edit);
            }
        }
    }

    pub fn renamed(&mut self, old: &str, new: &str) {
        for place in self.places.iter_mut().filter(|place| place.path == old) {
            new.clone_into(&mut place.path);
        }
    }

    /// The file is gone from the disk. The way goes on from where it was.
    pub fn forget(&mut self, path: &str) {
        let stays = |place: &Place| place.path != path;
        let before = |at: usize| self.places[..at].iter().filter(|it| stays(it)).count();
        self.at = self.at.map(before);
        self.places.retain(stays);
    }

    pub fn paths(&self) -> impl Iterator<Item = &String> {
        self.places.iter().map(|place| &place.path)
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn at(path: &str, line: u32) -> Place {
        Place::new(path, Position::new(line, 0))
    }

    /// The places at the lines 10, 50 and 90 of a file, changed in this order.
    fn three() -> Edits {
        let mut edits = Edits::default();
        for line in [10, 50, 90] {
            edits.changed(at("a.ts", line));
        }
        edits
    }

    /// N27, NV-11: each step goes further into the past and back again; a change starts the way anew, and a place near
    /// one of the list is that one.
    #[test]
    fn n27_nv11_the_way_goes_into_the_past_and_back() {
        let mut edits = three();
        assert_eq!(edits.go_forward(), None);
        for line in [90, 50, 10] {
            assert_eq!(edits.go_back(), Some(at("a.ts", line)));
        }
        assert_eq!(edits.go_back(), None);
        assert_eq!(edits.go_forward(), Some(at("a.ts", 50)));
        assert_eq!(edits.go_forward(), Some(at("a.ts", 90)));
        assert_eq!(edits.go_forward(), None);
        assert_eq!(edits.go_back(), Some(at("a.ts", 50)));
        edits.changed(at("a.ts", 13));
        for line in [13, 90, 50] {
            assert_eq!(edits.go_back(), Some(at("a.ts", line)));
        }
        assert_eq!(edits.go_back(), None);
        for line in 0..=EDITS_LIMIT as u32 {
            edits.changed(at("b.ts", 20 * line));
        }
        assert_eq!(edits.places.len(), EDITS_LIMIT);
        assert_eq!(edits.places[0], at("b.ts", 20));
    }

    /// N27, NV-11: the places follow the edits and the name of their file and go with it; the way goes on.
    #[test]
    fn n27_nv11_the_places_follow_their_file() {
        let mut edits = three();
        edits.changed(at("b.ts", 30));
        edits.changed(at("a.ts", 130));
        let edit = TextEdit {
            range: Range::at(Position::new(20, 0)),
            new_text: "\n\n".into(),
        };
        edits.edited("a.ts", &[edit]);
        edits.renamed("a.ts", "c.ts");
        for (path, line) in [("c.ts", 132), ("b.ts", 30), ("c.ts", 92)] {
            assert_eq!(edits.go_back(), Some(at(path, line)));
        }
        edits.forget("b.ts");
        assert_eq!(edits.go_back(), Some(at("c.ts", 52)));
        assert_eq!(edits.go_back(), Some(at("c.ts", 10)));
        let paths: Vec<&String> = edits.paths().collect();
        assert_eq!(paths, ["c.ts"; 4]);

        // A file that is gone stood before the place where the person is.
        let mut edits = Edits::default();
        for place in [at("b.ts", 1), at("a.ts", 10), at("a.ts", 50)] {
            edits.changed(place);
        }
        assert_eq!(edits.go_back(), Some(at("a.ts", 50)));
        assert_eq!(edits.go_back(), Some(at("a.ts", 10)));
        edits.forget("b.ts");
        assert_eq!(edits.go_forward(), Some(at("a.ts", 50)));
    }

    /// N27, NV-11: the places of the run before are older than the ones of this run.
    #[test]
    fn n27_nv11_the_places_of_the_run_before_are_older() {
        let mut edits = Edits::default();
        edits.changed(at("a.ts", 10));
        edits.put_back([at("a.ts", 12), at("b.ts", 3)].into_iter());
        assert_eq!(edits.go_back(), Some(at("a.ts", 10)));
        assert_eq!(edits.go_back(), Some(at("b.ts", 3)));
        assert_eq!(edits.go_back(), None);
    }
}
