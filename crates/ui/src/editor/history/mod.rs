//! Where the person was in the editors (NAV-7, UI-3, docs/decisions/0032, 0162): the places Back and Forward go to, the
//! files of Recent Files and of the Switcher, the tabs that were closed. The rules are the ones of `main`
//! (`crates/editor/src/history/mod.rs`).
//!
//! The history looks where the person is at the end of each frame that changed something ([`look`]), so the moves of
//! one frame — a tab that came to the front and its caret — are one. The edits of the documents move the places: the
//! history hears each event that the plugins hear ([`Told`]).

pub mod edits;
mod kept;
pub mod places;
pub mod recent;
pub mod spots;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, collections::BTreeSet, path::Path, rc::Rc};

use webcyclone_core::{
    Calls, DecorationsStore,
    api::{
        commands::Argument,
        documents::{ActiveEditor, DocumentEvent},
        errors::ApiError,
        languages::Location,
        text::{Position, Range},
    },
};

use super::{
    Editor, News,
    bookmarks::plugin::Shared,
    bring_to_front,
    files::tabs::{is_in, moved_name},
    follow_the_front,
    language::windows::open_arguments,
    plugin::{OPEN_FILE, PATH},
};
use edits::Edits;
pub(crate) use kept::{KeptHistory, is_of_the_project, put_back};
use places::{JUMP_LINES, Place, Places};
use recent::Recent;
use spots::{Spot, Spots};

/// How many closed tabs Reopen Closed Tab remembers.
const CLOSED_LIMIT: usize = 50;

/// A direction of the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Back,
    Forward,
}

/// Where the person was, without a window.
#[derive(Debug, Default)]
pub struct History {
    places: Places,
    recent: Recent,
    spots: Spots,
    edits: Edits,
    /// Where the person is, with the version of the document it is about.
    here: Option<(Place, u32)>,
    /// What the last look saw.
    seen: Option<Place>,
    /// The next move of the caret is a jump, however short.
    is_jump: bool,
    /// A closed document of the history that opens now: what the person does until it is there is no jump.
    opening: Option<Place>,
    /// The documents that were closed, the last one last.
    closed: Vec<String>,
    /// The bookmarks of the project go with the edits and the names of the files, as the places do (N39).
    bookmarks: Shared,
    /// So do its breakpoints (R8).
    breakpoints: crate::editor::debugger::plugin::Shared,
}

/// The history before a step, for a closed file that does not open.
#[derive(Clone, Debug)]
pub struct Before {
    places: Places,
    here: Option<(Place, u32)>,
}

/// Tells the plugins what happens to the documents, and the history with them.
#[derive(Clone)]
pub(super) struct Told {
    pub calls: Calls,
    /// It moves the marks a plugin sets for an earlier version, so it hears of an edit before the plugins do.
    pub decorations: DecorationsStore,
    pub history: Rc<RefCell<History>>,
}

impl Told {
    pub fn document_event(&self, language: &str, event: DocumentEvent) {
        self.history.borrow_mut().heard(&event);
        self.decorations.heard(&event);
        self.calls.document_event(language, event);
    }
}

impl History {
    /// The history of a project with these bookmarks and breakpoints.
    pub(super) fn with(
        bookmarks: Shared,
        breakpoints: crate::editor::debugger::plugin::Shared,
    ) -> Self {
        Self {
            bookmarks,
            breakpoints,
            ..Self::default()
        }
    }

    /// The breakpoints of the project, for a part that has the editors only.
    pub(in crate::editor) fn breakpoints(&self) -> &crate::editor::debugger::plugin::Shared {
        &self.breakpoints
    }

    /// What the documents tell the plugins. Edits move the places, as they move the text.
    pub fn heard(&mut self, event: &DocumentEvent) {
        match event {
            DocumentEvent::Closed(path) => {
                self.closed.retain(|other| other != path);
                self.closed.push(path.clone());
                if self.closed.len() > CLOSED_LIMIT {
                    self.closed.remove(0);
                }
            }
            DocumentEvent::Opened(document) => {
                self.closed.retain(|other| *other != document.path);
            }
            DocumentEvent::Changed(change) => {
                let edits = change.edits.as_deref().unwrap_or_default();
                let path = change.path.as_str();
                self.places.edited(path, edits);
                self.recent.edited(path, edits);
                self.spots.edited(path, edits);
                self.edits.edited(path, edits);
                self.bookmarks.lock().edited(path, edits);
                self.breakpoints.lock().edited(path, edits);
                let here = self.here.iter_mut().map(|(place, _)| place);
                for place in here.chain(&mut self.opening) {
                    for edit in edits.iter().filter(|_| place.path == path) {
                        place.position = places::moved(place.position, edit);
                    }
                }
            }
            _ => {}
        }
    }

    /// A file is about to come anew from the disk, maybe with another branch: the bookmarks remember their lines (NV-96).
    pub fn from_the_disk(&self, path: &str) {
        let now = std::time::Instant::now();
        self.bookmarks.lock().from_the_disk(path, now);
    }

    /// The next move of the caret is a jump, however short: Back returns to where the caret was. For the places the
    /// person asks for: a declaration, a usage, a result of a search, a line.
    pub fn mark_jump(&mut self) {
        self.is_jump = true;
    }

    /// The person changed the text here.
    pub fn changed(&mut self, place: Place) {
        self.recent.changed(&place.path);
        self.edits.changed(place.clone());
        self.spots.passed(place, true);
    }

    /// The places of Recent Locations, the last one last.
    pub fn spots(&self) -> &[Spot] {
        self.spots.all()
    }

    /// The person took a place out of Recent Locations.
    pub fn remove_spot(&mut self, place: &Place) {
        self.spots.remove(place);
    }

    /// The person took a file out of Recent Files.
    pub fn remove_recent(&mut self, path: &str) {
        self.recent.forget(path);
    }

    /// Looks where the person is now: `None` when no document is open.
    pub fn look(&mut self, active: Option<ActiveEditor>) {
        let is_jump = std::mem::take(&mut self.is_jump);
        let Some(active) = active else {
            return;
        };
        let seen = Place::new(active.path, active.caret);
        if self.seen.as_ref() == Some(&seen) {
            return;
        }
        self.seen = Some(seen.clone());
        self.recent.visited(&seen.path, seen.position);
        if let Some(opening) = &self.opening {
            if opening.path != seen.path {
                return; // still the document before
            }
            self.opening = None;
        } else if let Some((here, version)) = &self.here {
            let is_far = *version == active.version
                && here.position.line.abs_diff(seen.position.line) > JUMP_LINES;
            let is_moved = here.position != seen.position;
            if here.path != seen.path || is_far || (is_jump && is_moved) {
                self.places.jumped(here.clone());
                self.spots.passed(here.clone(), false);
            }
        }
        self.here = Some((seen, active.version));
    }

    /// The place before or after the one where the person is, which is there from now on; `version_of` says the version
    /// of an open document.
    fn step(
        &mut self,
        direction: Direction,
        version_of: impl Fn(&str) -> Option<u32>,
    ) -> Option<(Place, Before)> {
        let before = Before {
            places: self.places.clone(),
            here: self.here.clone(),
        };
        let (here, _) = self.here.clone()?;
        let target = match direction {
            Direction::Back => self.places.go_back(here),
            Direction::Forward => self.places.go_forward(here),
        }?;
        if let Some((here, _)) = &self.here {
            self.spots.passed(here.clone(), false);
        }
        let version = version_of(&target.path);
        self.here = Some((target.clone(), version.unwrap_or_default()));
        if version.is_none() {
            self.opening = Some(target.clone());
        }
        Some((target, before))
    }

    /// A closed file did not open: the history is as it was before, without its places. Whether it was the one that
    /// was opening.
    fn failed(&mut self, target: &Place, before: Before) -> bool {
        if self.opening.as_ref() != Some(target) {
            return false; // the person went on
        }
        self.places = before.places;
        self.places.forget(&target.path);
        self.recent.forget(&target.path);
        self.spots.forget(&target.path);
        self.edits.forget(&target.path);
        self.here = before.here;
        self.opening = None;
        true
    }

    /// The files the person was in, the last one first, without the one where they are.
    pub fn recent_files(&self, current: Option<&str>) -> Vec<recent::RecentFile> {
        let files = self.recent.files().iter();
        let files = files.filter(|file| Some(file.path.as_str()) != current);
        files.cloned().collect()
    }

    /// A closed file is gone from the disk: neither Recent Files nor Back shows it.
    pub fn forget(&mut self, path: &str) {
        self.recent.forget(path);
        self.places.forget(path);
        self.spots.forget(path);
        self.edits.forget(path);
    }

    /// A file or a directory of the project is somewhere else (`editor.move-file`): the places, the recent files and the
    /// closed tabs follow it.
    pub fn moved(&mut self, from: &str, to: &str) {
        self.bookmarks
            .lock()
            .renamed(|path| moved_name(path, from, to));
        self.breakpoints
            .lock()
            .renamed(|path| moved_name(path, from, to));
        let places = self.places.back().iter().chain(self.places.forward());
        let here = self.here.iter().map(|(place, _)| place);
        let places = places.chain(here).chain(&self.seen).chain(&self.opening);
        let spots = self.spots.all().iter().map(|spot| &spot.place);
        let known = places.chain(spots).map(|place| &place.path);
        let known = known.chain(self.recent.files().iter().map(|file| &file.path));
        let known = known.chain(self.edits.paths());
        let known: BTreeSet<String> = known.chain(&self.closed).cloned().collect();
        for old in known {
            if let Some(new) = moved_name(&old, from, to) {
                self.renamed(&old, &new);
            }
        }
    }

    fn renamed(&mut self, old: &str, new: &str) {
        self.places.renamed(old, new);
        self.recent.renamed(old, new);
        self.spots.renamed(old, new);
        self.edits.renamed(old, new);
        let here = self.here.iter_mut().map(|(place, _)| place);
        let places = here.chain(&mut self.seen).chain(&mut self.opening);
        for place in places.filter(|place| place.path == old) {
            new.clone_into(&mut place.path);
        }
        for path in self.closed.iter_mut().filter(|path| *path == old) {
            new.clone_into(path);
        }
    }

    /// The person deleted a file or a directory: neither Reopen Closed Tab nor Back nor Recent Files opens it.
    pub fn deleted(&mut self, name: &str) {
        self.bookmarks.lock().deleted(|path| is_in(path, name));
        self.breakpoints.lock().deleted(|path| is_in(path, name));
        self.closed.retain(|path| !is_in(path, name));
        let places = self.places.back().iter().chain(self.places.forward());
        let spots = self.spots.all().iter().map(|spot| &spot.place);
        let known = places.chain(spots).map(|place| &place.path);
        let known = known.chain(self.recent.files().iter().map(|file| &file.path));
        let known = known.chain(self.edits.paths());
        let known: BTreeSet<String> = known.cloned().collect();
        for path in known.iter().filter(|path| is_in(path, name)) {
            self.forget(path);
        }
        self.here.take_if(|(place, _)| is_in(&place.path, name));
        self.seen.take_if(|place| is_in(&place.path, name));
        self.opening.take_if(|place| is_in(&place.path, name));
    }

    /// The document that was closed last and is not open, with the place of its caret. It is not asked for twice.
    fn last_closed(
        &mut self,
        is_open: impl Fn(&str) -> bool,
    ) -> Option<(String, Option<Position>)> {
        let path = loop {
            let path = self.closed.pop()?;
            if !is_open(&path) {
                break path;
            }
        };
        let mut files = self.recent.files().iter();
        let caret = files.find(|file| file.path == path).map(|file| file.caret);
        Some((path, caret))
    }
}

/// The history looks where the person is.
pub(super) fn look(editor: &Editor) {
    let active = editor.link.as_ref().and_then(|link| link.store.active());
    editor.history.borrow_mut().look(active);
}

/// Goes to the place before or after the one where the person is: the document, opened again if it was closed, and the
/// caret. A history without such a place does nothing.
pub fn go(editor: &mut Editor, direction: Direction) -> Result<(), ApiError> {
    // What was typed since the last frame moves the places first.
    follow_the_front(editor);
    look(editor);
    let step = editor
        .history
        .borrow_mut()
        .step(direction, |path| editor.named(path).map(|tab| tab.version));
    let Some((target, before)) = step else {
        return Ok(());
    };
    match editor.named(&target.path).map(|tab| tab.id) {
        Some(id) => {
            bring_to_front(editor, id);
            super::place_the_caret(editor, id, Range::at(target.position));
            Ok(())
        }
        None => open_again(editor, target, before),
    }
}

/// Goes to the place the person changed something at last; again, to the one before it; forward, back to the later ones
/// (NV-11). Back returns to where they were. Without such a place nothing happens.
pub fn go_to_edit(editor: &mut Editor, direction: Direction) -> Result<(), ApiError> {
    look_now(editor);
    let target = {
        let mut history = editor.history.borrow_mut();
        match direction {
            Direction::Back => history.edits.go_back(),
            Direction::Forward => history.edits.go_forward(),
        }
    };
    target.map_or(Ok(()), |target| go_to(editor, &target))
}

/// Goes to a place the person asked for, in a document that opens for it when it is closed. Back returns to where they
/// were.
pub fn go_to(editor: &mut Editor, target: &Place) -> Result<(), ApiError> {
    match editor.named(&target.path).map(|tab| tab.id) {
        Some(id) => {
            editor.history.borrow_mut().mark_jump();
            bring_to_front(editor, id);
            super::place_the_caret(editor, id, Range::at(target.position));
            Ok(())
        }
        None => open_at(editor, &target.path, Some(target.position)),
    }
}

/// What was typed and where the caret went since the last frame is known to the history and to the documents.
pub fn look_now(editor: &mut Editor) {
    follow_the_front(editor);
    look(editor);
}

/// Puts the caret at a place of the document in front, in sight.
pub fn go_in_front(editor: &mut Editor, position: Position) {
    if let Some(id) = editor.front {
        super::place_the_caret(editor, id, Range::at(position));
    }
}

/// The arguments of `editor.open-file` for a closed document, with the place of its caret if it is known.
fn arguments(path: &str, caret: Option<Position>) -> Vec<Argument> {
    match caret {
        Some(caret) => open_arguments(&Location {
            path: path.to_owned(),
            range: Range::at(caret),
        }),
        None => vec![Argument::new(PATH, path)],
    }
}

/// A closed document opens in the background. If it cannot, its places are forgotten and the history is as it was.
fn open_again(editor: &mut Editor, target: Place, before: Before) -> Result<(), ApiError> {
    let Some(link) = &editor.link else {
        return Ok(());
    };
    let arguments = arguments(&target.path, Some(target.position));
    let call = match link.told.calls.run_command(OPEN_FILE, arguments) {
        Ok(call) => call,
        Err(error) => {
            editor.history.borrow_mut().failed(&target, before);
            return Err(error);
        }
    };
    let send = link.send.clone();
    link.runtime.spawn(Box::pin(async move {
        if let Err(error) = call.await {
            let _ = send.try_send(News::NotOpened {
                target,
                before: Box::new(before),
                error,
            });
        }
    }));
    Ok(())
}

/// A closed document of the history did not open: the person is told, unless they went on.
pub(super) fn not_opened(editor: &Editor, target: &Place, before: Before, error: ApiError) {
    if editor.history.borrow_mut().failed(target, before)
        && let Some(link) = &editor.link
    {
        link.messages.command_failed(error);
    }
}

/// Opens the document that was closed last and is not open, where its caret was (UI-3).
pub fn reopen_closed_tab(editor: &mut Editor) -> Result<(), ApiError> {
    let found = {
        let mut history = editor.history.borrow_mut();
        history.last_closed(|path| editor.named(path).is_some())
    };
    match found {
        Some((path, caret)) => open_at(editor, &path, caret),
        None => Ok(()), // nothing was closed
    }
}

/// Opens a closed document in the background; the person is told when it does not open.
fn open_at(editor: &Editor, path: &str, caret: Option<Position>) -> Result<(), ApiError> {
    let Some(link) = &editor.link else {
        return Ok(());
    };
    let call = link
        .told
        .calls
        .run_command(OPEN_FILE, arguments(path, caret))?;
    let messages = link.messages.clone();
    link.runtime.spawn(Box::pin(async move {
        if let Err(error) = call.await {
            messages.command_failed(error);
        }
    }));
    Ok(())
}

/// A file of Recent Files or of the Switcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// As the documents name it.
    pub path: String,
    /// Where the caret goes when it is opened again; `None` for an open document, which keeps its own.
    pub place: Option<Position>,
    /// It is open, and its file is not on the disk any more.
    pub is_deleted: bool,
    /// The person changed it (NV-88).
    pub is_edited: bool,
}

impl File {
    /// A closed file, for a scene.
    pub fn closed(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            place: None,
            is_deleted: false,
            is_edited: false,
        }
    }
}

/// The files of Recent Files, the one before the current one first. Closed files that are not on the disk any more
/// leave the list: the disk is looked at in the background ([`News::Gone`]).
pub fn recent_files(editor: &mut Editor) -> Vec<File> {
    follow_the_front(editor);
    look(editor);
    let current = editor.current().map(|tab| tab.name.clone());
    let files = editor.history.borrow().recent_files(current.as_deref());
    let mut closed = Vec::new();
    let shown = files
        .into_iter()
        .map(|file| match editor.named(&file.path) {
            Some(tab) => File {
                path: file.path,
                place: None,
                is_deleted: tab.is_deleted(),
                is_edited: file.is_edited,
            },
            None => {
                closed.push(file.path.clone());
                File {
                    path: file.path,
                    place: Some(file.caret),
                    is_deleted: false,
                    is_edited: file.is_edited,
                }
            }
        });
    let shown = shown.collect();
    look_on_the_disk(editor, closed);
    shown
}

/// The places of Recent Locations, the last one last.
pub fn spots(editor: &mut Editor) -> Vec<Spot> {
    follow_the_front(editor);
    look(editor);
    editor.history.borrow().spots().to_vec()
}

/// Looks in the background which of these files are gone from the disk ([`News::Gone`]). None is while the project itself
/// cannot be reached.
fn look_on_the_disk(editor: &Editor, names: Vec<String>) {
    let Some(link) = editor.link.as_ref().filter(|_| !names.is_empty()) else {
        return;
    };
    let (paths, send) = (link.paths.clone(), link.send.clone());
    link.runtime.spawn(Box::pin(async move {
        let is_gone = |file: &Path| file.try_exists().is_ok_and(|exists| !exists);
        let gone = names.into_iter().filter(|name| {
            let file = paths.absolute(name);
            file.is_ok_and(|file| is_gone(&file))
        });
        let gone: Vec<String> = gone.collect();
        if !gone.is_empty() && paths.root().is_dir() {
            let _ = send.try_send(News::Gone(gone));
        }
    }));
}

/// The open documents for the Switcher: the current one first, then the last ones the person was in, then the ones the
/// history does not know.
pub fn open_files(editor: &mut Editor) -> Vec<File> {
    follow_the_front(editor);
    look(editor);
    let current = editor.current().map(|tab| tab.name.clone());
    let recent = editor.history.borrow().recent_files(current.as_deref());
    let known = current
        .into_iter()
        .chain(recent.into_iter().map(|file| file.path));
    let mut tabs: Vec<_> = known.filter_map(|path| editor.named(&path)).collect();
    for tab in &editor.tabs {
        if !tabs.iter().any(|known| known.id == tab.id) {
            tabs.push(tab);
        }
    }
    let files = tabs.into_iter().map(|tab| File {
        path: tab.name.clone(),
        place: None,
        is_deleted: tab.is_deleted(),
        is_edited: false,
    });
    files.collect()
}
