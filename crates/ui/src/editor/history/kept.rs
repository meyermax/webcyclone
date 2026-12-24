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
};

/// The history as the set of projects keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeptHistory {
    /// The files of Recent Files, the last one first, each with its caret.
    pub recent: Vec<Place>,
    /// Where Back and Forward go, the next place last.
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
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
    let places = kept.recent.iter().chain(&kept.back).chain(&kept.forward);
    let names: BTreeSet<String> = places.map(|place| place.path.clone()).collect();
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
        let recent: Vec<_> = recent
            .map(|file| Place::new(file.path.as_str(), file.caret))
            .collect();
        let here = self.here.as_ref().filter(|_| !is_open);
        KeptHistory {
            recent: of_the_project(&recent),
            back: of_the_project(self.places.back()),
            forward: of_the_project(self.places.forward()),
            here: here
                .map(|(place, _)| place.clone())
                .filter(|place| is_of_the_project(&place.path)),
        }
    }

    /// The history of the last run. What the person did in this one already comes after it.
    pub(super) fn put_back(&mut self, kept: KeptHistory) {
        let mut recent = self.recent.files().to_vec();
        for Place { path, position } in kept.recent {
            if !recent.iter().any(|file| file.path == path) {
                let caret = position;
                recent.push(RecentFile { path, caret });
            }
        }
        self.recent = Recent::restore(recent);
        self.places.put_back(kept.back, kept.forward);
        if self.here.is_none() {
            self.here = kept.here.map(|place| (place, 0));
        }
    }
}
