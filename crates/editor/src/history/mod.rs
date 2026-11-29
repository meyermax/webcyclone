//! Where the user was in the documents of a window (NAV-7): Back and Forward, Recent Files, and the place
//! that File Structure and the window Structure follow (`docs/decisions/0032`).
//!
//! The window looks at where the caret is after anything that may move it: an edit, a move of the caret,
//! another tab. A look that finds the user in another document, or further than [`JUMP_LINES`] lines
//! away with the text unchanged, remembers where the user was: that is a jump. So is a place opened by
//! code (`editor.open-file` with a place, and what step 7 adds): [`mark_jump`] says so before the caret
//! moves. Typing and the arrows move the caret a little at a time and are not jumps.
//!
//! The look happens in a task of the window after the change, so the place opened in the same update as
//! its tab is what it sees; the commands look first themselves.

use std::{cell::RefCell, rc::Rc};

use async_channel::{Receiver, Sender};
use gpui_kit::{App, AppContext as _, Entity, WeakEntity, Window};
use webcyclone_core::{
    api::{
        commands::Argument, documents::DocumentEvent, errors::ApiError, text::Position,
        values::Value,
    },
    documents::DocumentStore,
};
use webcyclone_ui::{
    MainWindow,
    commands::add_window_command,
    navigation::{
        self, BACK, FILE_STRUCTURE, FORWARD, RECENT_FILES, REOPEN_CLOSED_TAB, RecentFile, SWITCHER,
        UserPlace,
    },
};

mod places;
mod recent;

pub use places::{BACK_LIMIT, JUMP_LINES, Place, Places};
pub use recent::{RECENT_LIMIT, Recent};

use crate::{document::Document, plugin::OPEN_FILE, rope, services::Services, tabs::EditorTabs};

/// What a window remembers about where the user was. It lives with the documents of the window.
pub(crate) struct Navigation {
    state: RefCell<State>,
    /// Asks for a look; one waiting is enough.
    looks: Sender<()>,
    looking: Receiver<()>,
}

impl Default for Navigation {
    fn default() -> Self {
        let (looks, looking) = async_channel::bounded(1);
        Self {
            state: RefCell::default(),
            looks,
            looking,
        }
    }
}

#[derive(Default)]
struct State {
    places: Places,
    recent: Recent,
    /// Where the user is, as far as the history knows, and the version of the text then.
    here: Option<(Place, u32)>,
    /// What the last look saw: a look that sees the same has nothing to do.
    seen: Option<Place>,
    /// The next move is a jump, however short.
    is_jump: bool,
    /// Back or Forward opens this closed file: until it is there, what the looks see is not a jump.
    opening: Option<Place>,
    /// The documents that were closed, the last one last, for Reopen Closed Tab.
    closed: Vec<String>,
}

/// How many closed tabs Reopen Closed Tab remembers.
const CLOSED_LIMIT: usize = 50;

impl Navigation {
    /// The caret may have moved, or the document: a look comes after this update.
    pub(crate) fn look_later(&self) {
        // Full when one is waiting already.
        let _ = self.looks.try_send(());
    }

    /// What the documents tell the plugins. Edits move the places, as they move the text.
    pub(crate) fn heard(&self, event: &DocumentEvent) {
        match event {
            DocumentEvent::Closed(path) => {
                let closed = &mut self.state.borrow_mut().closed;
                closed.retain(|other| other != path);
                closed.push(path.clone());
                if closed.len() > CLOSED_LIMIT {
                    closed.remove(0);
                }
            }
            DocumentEvent::Opened(document) => {
                let closed = &mut self.state.borrow_mut().closed;
                closed.retain(|other| *other != document.path);
            }
            _ => {}
        }
        if let DocumentEvent::Changed(change) = event
            && let Some(edits) = &change.edits
        {
            let state = &mut *self.state.borrow_mut();
            let path = change.path.as_str();
            state.places.edited(path, edits);
            state.recent.edited(path, edits);
            let here = state.here.iter_mut().map(|(place, _)| place);
            for place in here.chain(&mut state.opening) {
                for edit in edits.iter().filter(|_| place.path == path) {
                    place.position = places::moved(place.position, edit);
                }
            }
        }
        // A closed document may have been the active one.
        self.look_later();
    }

    /// The file of a document has another name.
    pub(crate) fn renamed(&self, old: &str, new: &str) {
        let state = &mut *self.state.borrow_mut();
        state.places.renamed(old, new);
        state.recent.renamed(old, new);
        let here = state.here.iter_mut().map(|(place, _)| place);
        let places = here.chain(&mut state.seen).chain(&mut state.opening);
        for place in places.filter(|place| place.path == old) {
            new.clone_into(&mut place.path);
        }
    }

    /// Looks where the user is now. Returns the place for the window Structure; `None` when no document
    /// is open.
    fn look(&self, store: &DocumentStore) -> Option<UserPlace> {
        let active = store.active();
        let mut state = self.state.borrow_mut();
        let is_jump = std::mem::take(&mut state.is_jump);
        let active = active?;
        let document = store.get(&active.path)?.document;
        let place = UserPlace {
            document,
            caret: active.caret,
        };
        let seen = Place::new(active.path.clone(), active.caret);
        if state.seen.as_ref() == Some(&seen) {
            return Some(place);
        }
        state.seen = Some(seen.clone());
        state.recent.visited(&seen.path, seen.position);
        if let Some(opening) = &state.opening {
            if opening.path != seen.path {
                return Some(place); // still the document before
            }
            state.opening = None;
        } else if let Some((here, version)) = &state.here {
            let is_far = *version == active.version
                && here.position.line.abs_diff(seen.position.line) > JUMP_LINES;
            let is_moved = here.position != seen.position;
            if here.path != seen.path || is_far || (is_jump && is_moved) {
                let from = here.clone();
                state.places.jumped(from);
            }
        }
        state.here = Some((seen, active.version));
        Some(place)
    }

    /// A closed file did not open: the history is as it was before, without its places. Returns whether it
    /// was the one that was opening.
    fn failed(&self, target: &Place, (places, here): (Places, Option<(Place, u32)>)) -> bool {
        let mut state = self.state.borrow_mut();
        if state.opening.as_ref() != Some(target) {
            return false; // the user went on
        }
        state.places = places;
        state.places.forget(&target.path);
        state.recent.forget(&target.path);
        state.here = here;
        state.opening = None;
        true
    }

    /// The files of Recent Files: the one the user is in is not one of them.
    fn recent_files(&self, store: &DocumentStore) -> Vec<recent::RecentFile> {
        let active = store.active().map(|active| active.path);
        let state = self.state.borrow();
        let files = state.recent.files().iter();
        let files = files.filter(|file| Some(&file.path) != active.as_ref());
        files.cloned().collect()
    }
}

/// The next move of the caret in this document is a jump, however short: Back returns to where the caret
/// was. Call it before the caret is moved by code to a place the user asked for: a declaration, a usage,
/// a result of a search. `editor.open-file` with a place calls it.
pub fn mark_jump(document: &Entity<Document>, cx: &App) {
    let navigation = &document.read(cx).services().navigation;
    navigation.state.borrow_mut().is_jump = true;
    navigation.look_later();
}

/// Looks where the user is and tells the window Structure of the project.
fn look(services: &Services, cx: &mut App) {
    let place = services.navigation.look(&services.store);
    navigation::user_is_at(place, services.window, cx);
}

/// The looks of the window and the commands of navigation, as long as the window is there.
pub(crate) fn serve(
    services: &Rc<Services>,
    tabs: &Entity<EditorTabs>,
    main_window: &Entity<MainWindow>,
    window: &Window,
    cx: &mut App,
) {
    let looking = services.navigation.looking.clone();
    // Not the services themselves: they have the other end of the channel, so it would never close and the
    // project that is closed would stay (UI-8).
    let looked = Rc::downgrade(services);
    window
        .spawn(cx, async move |cx| {
            while looking.recv().await.is_ok() {
                let Some(looked) = looked.upgrade() else {
                    return; // the documents are gone
                };
                if cx.update(|_, cx| look(&looked, cx)).is_err() {
                    return; // the window is closed
                }
            }
        })
        .detach();
    // The commands of this window, with the places of its project (UI-8).
    let here = services.window;
    let window = NavigationCommands::new(services, tabs, main_window);
    for (id, direction) in [(BACK, Direction::Back), (FORWARD, Direction::Forward)] {
        let window = window.clone();
        let command = move |_, w: &mut Window, cx: &mut App| window.go(direction, w, cx);
        add_window_command(here, id, command, cx);
    }
    let recent = window.clone();
    let command = move |_, w: &mut Window, cx: &mut App| recent.recent_files(w, cx);
    add_window_command(here, RECENT_FILES, command, cx);
    let switcher = window.clone();
    let command = move |_, w: &mut Window, cx: &mut App| switcher.switcher(w, cx);
    add_window_command(here, SWITCHER, command, cx);
    let reopen = window.clone();
    let command = move |_, _: &mut Window, cx: &mut App| reopen.reopen_closed_tab(cx);
    add_window_command(here, REOPEN_CLOSED_TAB, command, cx);
    let structure = window;
    let command = move |_, w: &mut Window, cx: &mut App| structure.file_structure(w, cx);
    add_window_command(here, FILE_STRUCTURE, command, cx);
}

#[derive(Clone, Copy, Debug)]
enum Direction {
    Back,
    Forward,
}

/// What the commands work with.
#[derive(Clone)]
struct NavigationCommands {
    services: Rc<Services>,
    tabs: WeakEntity<EditorTabs>,
    main_window: WeakEntity<MainWindow>,
}

impl NavigationCommands {
    fn new(
        services: &Rc<Services>,
        tabs: &Entity<EditorTabs>,
        main_window: &Entity<MainWindow>,
    ) -> Self {
        Self {
            services: services.clone(),
            tabs: tabs.downgrade(),
            main_window: main_window.downgrade(),
        }
    }

    /// Goes to the place before or after the one where the user is: the document, opened again if it was
    /// closed, and the caret.
    fn go(&self, direction: Direction, window: &mut Window, cx: &mut App) -> Result<(), ApiError> {
        look(&self.services, cx);
        let navigation = &self.services.navigation;
        let before = {
            let state = navigation.state.borrow();
            (state.places.clone(), state.here.clone())
        };
        let target = {
            let mut state = navigation.state.borrow_mut();
            let Some((here, _)) = state.here.clone() else {
                return Ok(()); // the user has been nowhere
            };
            let target = match direction {
                Direction::Back => state.places.go_back(here),
                Direction::Forward => state.places.go_forward(here),
            };
            let Some(target) = target else {
                return Ok(());
            };
            let version = self.services.store.get(&target.path);
            let version = version.map_or(0, |open| open.document.version);
            state.here = Some((target.clone(), version));
            target
        };
        let tabs = self.tabs.upgrade();
        let open = tabs.as_ref().and_then(|tabs| {
            let tabs = tabs.read(cx);
            Some((
                tabs.tab(&target.path)?.clone(),
                tabs.document(&target.path)?.clone(),
            ))
        });
        match open {
            Some((tab, document)) => {
                let panel = tab.entity_id();
                let _ = self.main_window.update(cx, |main_window, cx| {
                    main_window.select_tab(panel, window, cx);
                });
                document.update(cx, |document, cx| document.activate(cx));
                put_caret(&document, target.position, cx);
                Ok(())
            }
            None => self.open_again(target, before, cx),
        }
    }

    /// A closed document opens in the background. If it cannot, its places are forgotten and the history
    /// is as it was.
    fn open_again(
        &self,
        target: Place,
        before: (Places, Option<(Place, u32)>),
        cx: &mut App,
    ) -> Result<(), ApiError> {
        let navigation = &self.services.navigation;
        navigation.state.borrow_mut().opening = Some(target.clone());
        let arguments = vec![
            Argument::new("path", target.path.clone()),
            Argument::new("line", Value::Integer(target.position.line.into())),
            Argument::new(
                "character",
                Value::Integer(target.position.character.into()),
            ),
        ];
        let call = match self.services.calls.run_command(OPEN_FILE, arguments) {
            Ok(call) => call,
            Err(error) => {
                navigation.failed(&target, before);
                return Err(error);
            }
        };
        let services = Rc::downgrade(&self.services);
        cx.spawn(async move |cx| {
            let Err(error) = call.await else {
                return;
            };
            cx.update(|_| {
                let Some(services) = services.upgrade() else {
                    return;
                };
                if services.navigation.failed(&target, before) {
                    services.messages.command_failed(error);
                }
            });
        })
        .detach();
        Ok(())
    }

    /// Opens Recent Files. Closed files that are not on the disk any more leave the list: the disk is looked
    /// at in the background, and the palette loses them when that is known.
    fn recent_files(&self, window: &mut Window, cx: &mut App) -> Result<(), ApiError> {
        look(&self.services, cx);
        let files = self.services.navigation.recent_files(&self.services.store);
        let tabs = self.tabs.upgrade();
        let mut closed = Vec::new();
        let shown: Vec<RecentFile> = files
            .into_iter()
            .map(|file| {
                let document = tabs
                    .as_ref()
                    .and_then(|tabs| tabs.read(cx).document(&file.path));
                let is_deleted = document.is_some_and(|document| document.read(cx).is_deleted());
                if document.is_none()
                    && let Ok(absolute) = self.services.paths.absolute(&file.path)
                {
                    closed.push((file.path.clone(), absolute));
                }
                RecentFile {
                    place: document.is_none().then_some(file.caret),
                    path: file.path,
                    is_deleted,
                }
            })
            .collect();
        let palette = self.main_window.update(cx, |main_window, cx| {
            navigation::open_recent_files(main_window, shown, window, cx)
        });
        let Ok(palette) = palette else {
            return Ok(()); // the window is closing
        };
        if closed.is_empty() {
            return Ok(());
        }
        let gone = cx.background_spawn(async move {
            let gone = closed.into_iter().filter(|(_, file)| !file.exists());
            gone.map(|(path, _)| path).collect::<Vec<_>>()
        });
        let services = Rc::downgrade(&self.services);
        cx.spawn(async move |cx| {
            let gone = gone.await;
            if gone.is_empty() {
                return;
            }
            cx.update(|cx| {
                if let Some(services) = services.upgrade() {
                    let mut state = services.navigation.state.borrow_mut();
                    for path in &gone {
                        state.recent.forget(path);
                    }
                }
                palette.update(cx, |palette, cx| palette.forget(&gone, cx));
            });
        })
        .detach();
        Ok(())
    }

    /// Opens the Switcher with the open documents, the last one the user was in first (UI-3).
    fn switcher(&self, window: &mut Window, cx: &mut App) -> Result<(), ApiError> {
        look(&self.services, cx);
        // The current one first, the one before it highlighted.
        let active = self.services.store.active().map(|active| active.path);
        let files = self.services.navigation.recent_files(&self.services.store);
        let paths = active
            .into_iter()
            .chain(files.into_iter().map(|file| file.path));
        let Some(tabs) = self.tabs.upgrade() else {
            return Ok(());
        };
        let open = paths.filter_map(|path| {
            let document = tabs.read(cx).document(&path)?;
            Some(RecentFile {
                is_deleted: document.read(cx).is_deleted(),
                path,
                place: None,
            })
        });
        let mut shown: Vec<RecentFile> = open.collect();
        // Every open document has been visited; a document the history does not know comes last.
        for (path, document) in tabs.read(cx).documents() {
            if !shown.iter().any(|file| file.path == path) {
                shown.push(RecentFile {
                    path: path.to_owned(),
                    place: None,
                    is_deleted: document.read(cx).is_deleted(),
                });
            }
        }
        let _ = self.main_window.update(cx, |main_window, cx| {
            navigation::open_switcher(main_window, shown, window, cx);
        });
        Ok(())
    }

    /// Opens the document that was closed last and is not open, where its caret was (UI-3).
    fn reopen_closed_tab(&self, cx: &mut App) -> Result<(), ApiError> {
        let tabs = self.tabs.upgrade();
        let is_open = |path: &str| {
            let tabs = tabs.as_ref();
            tabs.is_some_and(|tabs| tabs.read(cx).document(path).is_some())
        };
        let navigation = &self.services.navigation;
        let path = {
            let mut state = navigation.state.borrow_mut();
            loop {
                match state.closed.pop() {
                    Some(path) if is_open(&path) => continue,
                    other => break other,
                }
            }
        };
        let Some(path) = path else {
            return Ok(()); // nothing was closed
        };
        let files = navigation.recent_files(&self.services.store);
        let caret = files.iter().find(|file| file.path == path);
        let mut arguments = vec![Argument::new("path", path.clone())];
        if let Some(file) = caret {
            arguments.push(Argument::new(
                "line",
                Value::Integer(file.caret.line.into()),
            ));
            let character = Value::Integer(file.caret.character.into());
            arguments.push(Argument::new("character", character));
        }
        let call = self.services.calls.run_command(OPEN_FILE, arguments)?;
        let messages = self.services.messages.clone();
        cx.spawn(async move |_| {
            if let Err(error) = call.await {
                messages.command_failed(error);
            }
        })
        .detach();
        Ok(())
    }

    /// Opens File Structure for the document where the user is.
    fn file_structure(&self, window: &mut Window, cx: &mut App) -> Result<(), ApiError> {
        let place = self.services.navigation.look(&self.services.store);
        navigation::user_is_at(place.clone(), self.services.window, cx);
        let _ = self.main_window.update(cx, |main_window, cx| {
            navigation::open_file_structure(main_window, place, window, cx);
        });
        Ok(())
    }
}

/// Puts the caret of a document at a position; one past the end is the end.
fn put_caret(document: &Entity<Document>, position: Position, cx: &mut App) {
    let editor = document.read(cx).editor().clone();
    let offset = {
        let text = editor.read(cx).text();
        let has_carriage_return = rope::carriage_returns(text, 0..text.len()) > 0;
        rope::offset(text, position, has_carriage_return)
    };
    editor.update(cx, |editor, cx| {
        editor.set_selected_range(offset..offset, cx)
    });
}
