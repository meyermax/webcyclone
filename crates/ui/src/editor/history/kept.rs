//! The history between two runs (NV-16, N3, docs/decisions/0185): what the set of projects keeps of it and how the next
//! run gets it back. Only the files of the project are kept, by their names, with a line and a column each and no text.

use std::{
    collections::BTreeSet,
    path::{Component, Path},
};

use super::{
    Editor, History, look_on_the_disk,
    places::Place,
    recent::{Recent, RecentFile},
    spots::Spot,
};

/// The history as the set of projects keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeptHistory {
    /// The files of Recent Files, the last one first, each with its caret.
    pub recent: Vec<RecentFile>,
    /// Where Back and Forward go, the next place last.
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
    /// The places of Recent Locations, the last one last.
    pub spots: Vec<Spot>,
    /// Where the person was when no document was open any more: the first one they open is a jump from there.
    pub here: Option<Place>,
}

/// Whether a name is one of a file of the project: neither absolute nor one that leads out of it.
pub(crate) fn is_of_the_project(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    !name.is_empty() && parts.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

/// The history of the last run comes back. The files that went from the disk since then leave it: Back would stop at each.
pub(crate) fn put_back(editor: &Editor, kept: KeptHistory) {
    let places = kept.back.iter().chain(&kept.forward);
    let places = places.chain(kept.spots.iter().map(|spot| &spot.place));
    let names = places.map(|place| &place.path);
    let names = names.chain(kept.recent.iter().map(|file| &file.path));
    let names: BTreeSet<String> = names.cloned().collect();
    editor.history.borrow_mut().put_back(kept);
    look_on_the_disk(editor, names.into_iter().collect());
}

impl History {
    /// What the next run gets; `is_open`: a document is in front, which comes back with the tabs.
    pub(crate) fn kept(&self, is_open: bool) -> KeptHistory {
        let of_the_project = |places: &[Place]| -> Vec<Place> {
            let places = places.iter().filter(|place| is_of_the_project(&place.path));
            places.cloned().collect()
        };
        let recent = self.recent.files().iter();
        let recent = recent.filter(|file| is_of_the_project(&file.path));
        let spots = self.spots.all().iter();
        let spots = spots.filter(|spot| is_of_the_project(&spot.place.path));
        let here = self.here.as_ref().filter(|_| !is_open);
        KeptHistory {
            recent: recent.cloned().collect(),
            back: of_the_project(self.places.back()),
            forward: of_the_project(self.places.forward()),
            spots: spots.cloned().collect(),
            here: here
                .map(|(place, _)| place.clone())
                .filter(|place| is_of_the_project(&place.path)),
        }
    }

    /// The history of the last run. What the person did in this one already comes after it.
    pub(super) fn put_back(&mut self, kept: KeptHistory) {
        let mut recent = self.recent.files().to_vec();
        for old in kept.recent {
            match recent.iter_mut().find(|file| file.path == old.path) {
                Some(file) => file.is_edited |= old.is_edited,
                None => recent.push(old),
            }
        }
        self.recent = Recent::restore(recent);
        let edited = kept.spots.iter().filter(|spot| spot.is_edited);
        self.edits.put_back(edited.map(|spot| spot.place.clone()));
        self.spots.put_back(kept.spots);
        self.places.put_back(kept.back, kept.forward);
        if self.here.is_none() {
            self.here = kept.here.map(|place| (place, 0));
        }
    }
}
