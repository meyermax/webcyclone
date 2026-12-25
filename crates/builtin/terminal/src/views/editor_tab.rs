//! A tab of the window as a tab of the editors (U28, UI-148, docs/decisions/0190). Its terminals go to a view of their own
//! there and come back with everything that runs in them: a tab changes its view and nothing of it starts again. The
//! window puts the tab among the ones on the way ([`Common`]) and asks the core for an `editor-view` with the number of the
//! tab; the view that the factory makes takes it.
//!
//! The two moves ask the window of the project for two things each, and the focus depends on which is done first. So the
//! second one is asked for when the first is seen: the window Terminal that lost its last tab hides, and then the tab of
//! the editors opens; the tab of the editors closes, and then the window Terminal is shown.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::{Arc, Mutex, PoisonError, atomic::Ordering},
};

use webcyclone_plugin_api::errors::ApiError;

use super::{Background, Event, Tab, Terminal, in_slot, panes::Group, texts};
use crate::{EDITOR_TAB, RUN_WINDOW, WINDOW, session::Behavior};

/// How many frames a tab waits for the window to hide: the terminals in it are in no view meanwhile.
const FRAMES_TO_HIDE: u32 = 60;

/// The key of an element of a tab of the editors, opened with `tab`: the window and other such tabs may be beside it.
pub fn in_editor_tab(key: &str, tab: &str) -> String {
    format!("{key}@{tab}")
}

/// Which view of the terminal it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Home {
    /// The window Terminal.
    Window,
    /// The window Run (R5).
    Runs,
    /// A tab of the editors, by what it was opened with.
    Editor(String),
}

/// The end of the keys of the elements of the window Run: the window Terminal may be beside it.
pub const OF_THE_RUNS: &str = "run";

/// What the views of the terminal have together: the windows and the tabs of the editors.
#[derive(Default)]
pub(super) struct Common {
    next_id: Cell<usize>,
    /// How many shells were opened: "Local (n)".
    pub(super) shells: Cell<usize>,
    views: Cell<usize>,
    moving: RefCell<Vec<Moving>>,
    /// What the window Terminal and its threads share, once it is made.
    window: RefCell<Option<Arc<Background>>>,
    /// The same of the window Run.
    runs: RefCell<Option<Arc<Background>>>,
    editors: RefCell<Vec<Weak<RefCell<Terminal>>>>,
}

/// A tab on its way to another view.
struct Moving {
    to: Home,
    group: Group,
    tabs: Vec<Tab>,
}

impl Common {
    /// The id of the next terminal, in whichever view.
    pub(super) fn id(&self) -> usize {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    /// The ids of the terminals that came back are taken.
    pub(super) fn ids_from(&self, id: usize) {
        self.next_id.set(id);
    }

    /// The number of a new view.
    pub(super) fn view(&self) -> usize {
        self.views.set(self.views.get() + 1);
        self.views.get()
    }

    pub(super) fn has_window(&self, background: &Arc<Background>) {
        *self.window.borrow_mut() = Some(background.clone());
    }

    pub(super) fn has_runs(&self, background: &Arc<Background>) {
        *self.runs.borrow_mut() = Some(background.clone());
    }

    pub(super) fn has_editor_tab(&self, view: &Rc<RefCell<Terminal>>) {
        let mut editors = self.editors.borrow_mut();
        editors.retain(|editor| editor.strong_count() > 0);
        editors.push(Rc::downgrade(view));
    }

    /// The tabs of the editors that are open.
    pub(super) fn editor_tabs(&self) -> Vec<Rc<RefCell<Terminal>>> {
        let editors = self.editors.borrow();
        editors.iter().filter_map(Weak::upgrade).collect()
    }

    /// Something that comes back in the next run is another one now: the window keeps it for all the views.
    pub(super) fn unkept(&self) {
        if let Some(window) = &*self.window.borrow() {
            window.unkept.open();
        }
    }

    /// The terminals that no view took: the project closes.
    pub(super) fn left_on_the_way(&self) -> Vec<Tab> {
        let moving = self.moving.take().into_iter();
        moving.flat_map(|moving| moving.tabs).collect()
    }
}

/// Who hears of a terminal from its threads: the view it is in now.
#[derive(Clone)]
pub(super) struct Hearer(Arc<Mutex<Arc<Background>>>);

impl Hearer {
    pub(super) fn new(background: &Arc<Background>) -> Self {
        Self(Arc::new(Mutex::new(background.clone())))
    }

    pub(super) fn tell(&self, event: Event) {
        let background = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        background.inbox.tell(event);
    }

    fn moves_to(&self, background: &Arc<Background>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = background.clone();
    }
}

impl Terminal {
    /// Whether the view is a tab of the editors and not the window.
    pub(super) fn is_in_the_editors(&self) -> bool {
        matches!(self.home, Home::Editor(_))
    }

    /// The tool window of the view; of a tab of the editors the one it goes back to.
    pub(super) fn window_id(&self) -> &'static str {
        match self.home_of_the_tabs() {
            Home::Runs => RUN_WINDOW,
            _ => WINDOW,
        }
    }

    /// The window that the tabs of the view belong to.
    fn home_of_the_tabs(&self) -> Home {
        let is_a_run = self.tabs.iter().any(|tab| tab.is_of_the_runs);
        match (&self.home, is_a_run) {
            (Home::Runs, _) | (Home::Editor(_), true) => Home::Runs,
            _ => Home::Window,
        }
    }

    /// The key of an element of this view.
    pub(super) fn key_of(&self, element: &str) -> String {
        match &self.home {
            Home::Editor(tab) => in_editor_tab(element, tab),
            Home::Runs => in_editor_tab(element, OF_THE_RUNS),
            Home::Window => element.to_owned(),
        }
    }

    /// The key of an element of a terminal, by its slot in this view.
    pub(super) fn key_in(&self, element: &str, slot: usize) -> String {
        self.key_of(&in_slot(element, slot))
    }

    /// What a view says when its code failed (REL-1), and what to do then.
    pub(super) fn failed_text(&self) -> String {
        texts::text(match self.is_in_the_editors() {
            true => "window.failed_in_the_editors",
            false => "window.failed",
        })
    }

    /// The tab in front goes to the editors. The window hides without tabs, as when the last one is closed.
    pub(super) fn open_in_the_editors(&mut self) -> Result<(), ApiError> {
        let Some(at) = self.front() else {
            return Ok(());
        };
        let key = self.groups[at].id.to_string();
        self.send(at, Home::Editor(key.clone()));
        if self.tabs.is_empty() {
            self.opens = Some((key, 0));
            return self.host.tool_windows.toggle(self.window_id().into());
        }
        self.open_the_editor_tab(key)
    }

    fn open_the_editor_tab(&mut self, key: String) -> Result<(), ApiError> {
        let opened = (self.host.native_views).open(EDITOR_TAB.into(), key.clone(), true);
        if opened.is_err() {
            // Nobody will take it: it stays here.
            let mut moving = self.common.moving.borrow_mut();
            let there = Home::Editor(key);
            for moving in moving.iter_mut().filter(|it| it.to == there) {
                moving.to = self.home.clone();
            }
            drop(moving);
            self.take_in();
            self.asks_focus = true;
        }
        opened
    }

    /// The tab of the editors goes back into the window.
    pub(super) fn return_to_the_window(&mut self) {
        if self.groups.is_empty() {
            return;
        }
        let home = self.home_of_the_tabs();
        self.returns = Some(self.window_id());
        self.send(0, home.clone());
        let window = match home {
            Home::Runs => &self.common.runs,
            _ => &self.common.window,
        };
        if let Some(window) = &*window.borrow() {
            window.inbox.ring();
        }
    }

    /// Takes a tab out of the view, on its way to another one.
    fn send(&mut self, at: usize, to: Home) {
        self.keep_tab();
        self.find.is_open = false;
        self.follow_the_tab();
        let front = self.active_tab().map(|tab| tab.id);
        let group = self.groups.remove(at);
        let panes = group.place.panes();
        let tabs = std::mem::take(&mut self.tabs).into_iter();
        let (tabs, left): (Vec<Tab>, Vec<Tab>) = tabs.partition(|tab| panes.contains(&tab.id));
        self.tabs = left;
        let after = self.groups.get(at).or(self.groups.last());
        let after = after.map(|group| group.last);
        let front = front.filter(|id| !panes.contains(id)).or(after);
        self.active = front.and_then(|id| self.index_of(id)).unwrap_or(0);
        self.held.clear();
        self.selecting = false;
        self.marked = None;
        // The focus goes with the tab.
        self.focused = false;
        self.background.focused.store(false, Ordering::Release);
        self.draw_the_shown_again();
        self.look_again();
        self.unkept();
        self.changed = true;
        let moving = Moving { to, group, tabs };
        self.common.moving.borrow_mut().push(moving);
    }

    /// The tabs that are on their way to this view. One that closes takes nothing more: the tab of the editors that opens
    /// after it does.
    pub(super) fn take_in(&mut self) {
        if self.closes {
            return;
        }
        let mut moving = std::mem::take(&mut *self.common.moving.borrow_mut());
        let come = moving.extract_if(.., |moving| moving.to == self.home);
        let come: Vec<Moving> = come.collect();
        *self.common.moving.borrow_mut() = moving;
        for moving in come {
            self.receive(moving);
        }
    }

    fn receive(&mut self, moving: Moving) {
        let Moving { group, tabs, .. } = moving;
        // There is something to show again.
        self.failed = false;
        let behavior = Behavior::from(&self.shared.settings());
        let ids: Vec<usize> = tabs.iter().map(|tab| tab.id).collect();
        for mut tab in tabs {
            tab.hearer.moves_to(&self.background);
            if let Some(palette) = &self.palette {
                tab.session.set_palette(palette.table());
            }
            tab.session.behave(behavior);
            tab.fresh = true;
            tab.unkept = true;
            self.tabs.push(tab);
        }
        let last = group.last;
        self.groups.push(group);
        self.bring(last);
        self.draw_the_shown_again();
        // What it told on its way.
        for id in ids {
            self.heard(id);
        }
        self.look_again();
        self.unkept();
        self.changed = true;
    }

    /// What waits for the first half of a move, in every poll of the view.
    pub(super) fn go_on_with_the_move(&mut self) {
        self.take_in();
        let is_shown = std::mem::take(&mut self.is_shown);
        let Some((key, frames)) = self.opens.take() else {
            return;
        };
        if is_shown && frames < FRAMES_TO_HIDE {
            self.opens = Some((key, frames + 1));
            return self.background.inbox.ring();
        }
        // The command is over: with an error the tab is in the window again, and that is all there is to say.
        let _ = self.open_the_editor_tab(key);
        // It is shown still, as when it was hidden and an agent asked: a window without tabs has a shell.
        if is_shown && self.tabs.is_empty() && self.home == Home::Window {
            self.new_tab();
        }
    }

    /// A tab of the editors whose terminals ended or went back closes.
    pub(super) fn close_the_empty_tab(&mut self) {
        if self.tabs.is_empty()
            && !self.failed
            && let Home::Editor(tab) = &self.home
            && !std::mem::replace(&mut self.closes, true)
        {
            let _ = (self.host.native_views).close(EDITOR_TAB.into(), tab.clone());
        }
    }
}
