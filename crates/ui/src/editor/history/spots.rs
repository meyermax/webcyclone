//! The places the person was at or changed something at, in the order of time (NV-90, N38, docs/decisions/0185): what
//! Recent Locations shows. Back and Forward ([`super::places`]) lose the way forward with each jump; these stay.

use webcyclone_core::api::text::TextEdit;

use super::places::{Place, moved};

/// How many places are remembered; the oldest ones are forgotten.
pub const SPOTS_LIMIT: usize = 100;

/// A place the person was at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub place: Place,
    /// They changed the text there.
    pub is_edited: bool,
}

/// The places, the last one last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spots(Vec<Spot>);

impl Spots {
    pub fn all(&self) -> &[Spot] {
        &self.0
    }

    /// The places of the last run: older than the ones of this run.
    pub fn put_back(&mut self, spots: Vec<Spot>) {
        let now = std::mem::replace(&mut self.0, spots);
        for spot in now {
            self.passed(spot.place, spot.is_edited);
        }
        self.keep_the_last();
    }

    /// The person was at a place, or changed something there. The places near it are the same one, which stays an edited
    /// one.
    pub fn passed(&mut self, place: Place, is_edited: bool) {
        let mut is_edited = is_edited;
        self.0.retain(|spot| {
            let is_same = spot.place.is_near(&place);
            is_edited |= is_same && spot.is_edited;
            !is_same
        });
        self.0.push(Spot { place, is_edited });
        self.keep_the_last();
    }

    fn keep_the_last(&mut self) {
        self.0.drain(..self.0.len().saturating_sub(SPOTS_LIMIT));
    }

    /// The edits of a document move the places in it.
    pub fn edited(&mut self, path: &str, edits: &[TextEdit]) {
        for spot in self.0.iter_mut().filter(|spot| spot.place.path == path) {
            for edit in edits {
                spot.place.position = moved(spot.place.position, edit);
            }
        }
    }

    pub fn renamed(&mut self, old: &str, new: &str) {
        for spot in self.0.iter_mut().filter(|spot| spot.place.path == old) {
            new.clone_into(&mut spot.place.path);
        }
    }

    /// The file is gone from the disk.
    pub fn forget(&mut self, path: &str) {
        self.0.retain(|spot| spot.place.path != path);
    }

    /// The person took a place out of the list.
    pub fn remove(&mut self, place: &Place) {
        self.0.retain(|spot| spot.place != *place);
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::text::{Position, Range};

    use super::*;

    fn at(path: &str, line: u32) -> Place {
        Place::new(path, Position::new(line, 0))
    }

    fn lines(spots: &Spots) -> Vec<(u32, bool)> {
        let spots = spots.all().iter();
        spots
            .map(|spot| (spot.place.position.line, spot.is_edited))
            .collect()
    }

    /// N38, NV-90: a place near one of the list takes its place at the end and stays an edited one; the oldest ones are
    /// forgotten.
    #[test]
    fn n38_nv90_the_places_near_each_other_are_one() {
        let mut spots = Spots::default();
        spots.passed(at("a.ts", 5), true);
        spots.passed(at("a.ts", 40), false);
        assert_eq!(lines(&spots), [(5, true), (40, false)]);
        spots.passed(at("a.ts", 8), false);
        assert_eq!(lines(&spots), [(40, false), (8, true)]);
        spots.passed(at("b.ts", 8), false);
        assert_eq!(lines(&spots), [(40, false), (8, true), (8, false)]);
        spots.remove(&at("a.ts", 8));
        assert_eq!(lines(&spots), [(40, false), (8, false)]);
        for line in 0..SPOTS_LIMIT as u32 {
            spots.passed(at("c.ts", 20 * line), false);
        }
        assert_eq!(spots.all().len(), SPOTS_LIMIT);
        assert_eq!(spots.all()[0].place, at("c.ts", 0));
    }

    /// N38, NV-90: the places follow the edits of their document and its name, and go with the file.
    #[test]
    fn n38_nv90_the_places_follow_their_file() {
        let mut spots = Spots::default();
        spots.passed(at("a.ts", 5), true);
        spots.passed(at("b.ts", 5), false);
        let edit = TextEdit {
            range: Range::at(Position::new(0, 0)),
            new_text: "\n\n".into(),
        };
        spots.edited("a.ts", &[edit]);
        assert_eq!(lines(&spots), [(7, true), (5, false)]);
        spots.renamed("a.ts", "c.ts");
        spots.forget("b.ts");
        assert_eq!(spots.all()[0].place, at("c.ts", 7));
        assert_eq!(spots.all().len(), 1);
    }

    /// N38, NV-90: the places of the run before stand before the ones of this run, a near one is not there twice.
    #[test]
    fn n38_nv90_the_places_of_the_run_before_are_older() {
        let mut spots = Spots::default();
        spots.passed(at("a.ts", 5), false);
        let spot = |line, is_edited| Spot {
            place: at("a.ts", line),
            is_edited,
        };
        spots.put_back(vec![spot(3, true), spot(60, false)]);
        assert_eq!(lines(&spots), [(60, false), (5, true)]);
    }
}
