//! The places of the tool windows around the editors (UI-2, UI-11, UI-16, docs/decisions/0090, 0142): which tool
//! windows each place has, which one is in front, whether the place is shown, how big it is, and where the focus is.
//! The rules are the ones of the window on GPUI in `main` (`crates/ui/src/main_window.rs`, `main_window/places.rs`
//! there), without its docks: a model of plain data the shell draws and its tests check without a window.
//!
//! - A place has the tool windows of its side in the order of the registry; one is in front of it, the others are
//!   reached by their buttons. A place without windows takes no room and keeps what it was for the windows that come
//!   into it again (docs/decisions/0090).
//! - A window that appears in the project for the first time opens its place when it says so (`open-at-start`); one
//!   the project has had finds its place as the person left it.
//! - Show brings a window to the front of its place and opens the place; toggle hides a window that has the focus
//!   and shows it otherwise; Hide Active Tool Window hides the one with the focus, else the one that had it last; Hide
//!   All Tool Windows hides the open places and, when none is open, opens again the ones it hid.
//! - The size of a place is kept while it is hidden; the keys and the edge change it, leaving the editors their room.

use webcyclone_core::api::tool_windows::Dock;

use crate::look;

/// How much a place grows or shrinks by one keystroke (UI-2).
pub const RESIZE_STEP: f32 = 24.;
/// What a place leaves to the editors at least when it is made bigger.
pub const EDITORS_AT_LEAST: f32 = 240.;
/// The smallest size of a place: smaller, its title and its rows would not show.
pub const SMALLEST: f32 = 100.;
/// How long a tool window that went while it was shown is waited for to come back under its id: its plugin registers
/// again (a reload).
pub const WENT_SHOWN_FOR: f64 = 5.;
/// How many ids of the tool windows a project has had the model keeps: the ones seen longest ago are forgotten first.
pub const KNOWN_WINDOWS: usize = 100;

/// The sides with places, in the order the stripes list them.
pub const SIDES: [Dock; 3] = [Dock::Left, Dock::Bottom, Dock::Right];

/// A tool window of the registry, as the places need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: String,
    pub dock: Dock,
    pub open_at_start: bool,
    /// Of a third-party plugin: after the line of its group on the stripe.
    pub third_party: bool,
}

/// A place around the editors as it is now, or as it was when it had windows last: what the next run would put back
/// (REL-3, docs/decisions/0041). The model of `main`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceState {
    pub location: Dock,
    /// Whether the place is shown.
    pub is_open: bool,
    /// Its width, or its height at the bottom, in points, with the band of half the gap around its card.
    pub size: f32,
    /// The id of the tool window in front of it.
    pub front: Option<String>,
}

/// One place.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    windows: Vec<Window>,
    front: Option<String>,
    open: bool,
    size: f32,
}

impl Place {
    fn new(dock: Dock) -> Self {
        Self {
            windows: Vec::new(),
            front: None,
            open: false,
            size: default_size(dock),
        }
    }
}

/// The size of a place before the person changes it: the ones of `main`.
pub fn default_size(dock: Dock) -> f32 {
    match dock {
        Dock::Bottom => look::BOTTOM_PLACE_HEIGHT,
        Dock::Left | Dock::Right => look::SIDE_PLACE_WIDTH,
    }
}

/// Where the focus of the window is, as far as the places are concerned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    /// Nowhere the shell knows of: a palette, the title bar, nothing.
    #[default]
    Elsewhere,
    /// In the editors, the central island.
    Editors,
    /// In a tool window, by its id.
    ToolWindow(String),
}

/// What the focus should do after a change of the places: the shell moves it with Rune.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveFocus {
    /// Into the tool window with the id.
    ToolWindow(String),
    /// To the editors: what had it went out of sight.
    Editors,
}

/// The room the places share: the width between the stripes and the height between the title bar and the status bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub width: f32,
    pub height: f32,
}

/// The places of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    /// Left, bottom, right: [`SIDES`].
    places: [Place; 3],
    /// The ids of the tool windows the project has had, the one seen last at the end (docs/decisions/0090).
    known: Vec<String>,
    /// What a place without windows was, kept until a window comes into it (docs/decisions/0090).
    left: Vec<PlaceState>,
    /// The places Hide All Tool Windows hid, which it opens again.
    hidden_by_all: Vec<Dock>,
    /// Windows that went while they were shown, with the time they went: shown again when they come back soon.
    went_shown: Vec<(String, f64)>,
    /// The tool window that had the focus last.
    last: Option<String>,
    /// Where the focus is.
    focus: Focus,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            places: SIDES.map(Place::new),
            known: Vec::new(),
            left: Vec::new(),
            hidden_by_all: Vec::new(),
            went_shown: Vec::new(),
            last: None,
            focus: Focus::Elsewhere,
        }
    }
}

fn index(dock: Dock) -> usize {
    match dock {
        Dock::Left => 0,
        Dock::Bottom => 1,
        Dock::Right => 2,
    }
}

impl Places {
    fn place(&self, dock: Dock) -> &Place {
        &self.places[index(dock)]
    }

    fn place_mut(&mut self, dock: Dock) -> &mut Place {
        &mut self.places[index(dock)]
    }

    /// The tool window with the id, if a place has it.
    pub fn window(&self, id: &str) -> Option<&Window> {
        let mut windows = self.places.iter().flat_map(|place| &place.windows);
        windows.find(|window| window.id == id)
    }

    /// The tool windows of a side, in the order of the registry.
    pub fn windows(&self, dock: Dock) -> &[Window] {
        &self.place(dock).windows
    }

    /// The tool window in front of a place, whether the place is shown or not.
    pub fn front(&self, dock: Dock) -> Option<&str> {
        self.place(dock).front.as_deref()
    }

    /// Whether a place is shown: it has windows and is open.
    pub fn is_open(&self, dock: Dock) -> bool {
        let place = self.place(dock);
        place.open && !place.windows.is_empty()
    }

    /// The size of a place as the person left it, whether it is shown or not.
    pub fn size(&self, dock: Dock) -> f32 {
        self.place(dock).size
    }

    /// The tool window a shown place shows.
    pub fn shown(&self, dock: Dock) -> Option<&str> {
        self.is_open(dock).then(|| self.front(dock)).flatten()
    }

    /// Whether the tool window is in front of a shown place.
    pub fn is_shown(&self, id: &str) -> bool {
        SIDES.iter().any(|dock| self.shown(*dock) == Some(id))
    }

    /// Where the focus is.
    pub fn focus(&self) -> &Focus {
        &self.focus
    }

    /// Whether the focus is in the tool window.
    pub fn has_focus(&self, id: &str) -> bool {
        self.focus == Focus::ToolWindow(id.to_owned())
    }

    /// The tool window that had the focus last.
    pub fn last(&self) -> Option<&str> {
        self.last.as_deref()
    }

    /// The ids of the tool windows the project has had, the one seen last at the end.
    pub fn known(&self) -> &[String] {
        &self.known
    }

    /// The focus moved, as Rune says: into a tool window, the editors, or elsewhere. A tool window that gets it is the
    /// last one to have had it.
    pub fn focus_moved(&mut self, focus: Focus) {
        if let Focus::ToolWindow(id) = &focus {
            self.last = Some(id.clone());
        }
        self.focus = focus;
    }

    /// Makes the places agree with the tool windows of the registry, `windows` in its order, at the time `now` in
    /// seconds. A window that went while it was shown and comes back within [`WENT_SHOWN_FOR`] is shown again. Returns
    /// where the focus has to go: out of a window that went.
    pub fn sync(&mut self, windows: &[Window], now: f64) -> Option<MoveFocus> {
        let before = self.place_states();
        let shown_before: Vec<String> = SIDES
            .iter()
            .filter_map(|dock| self.shown(*dock).map(str::to_owned))
            .collect();
        let mut focus = None;
        for dock in SIDES {
            let gone: Vec<Window> = {
                let place = self.place_mut(dock);
                let (gone, kept) = place
                    .windows
                    .drain(..)
                    .partition(|window| !windows.contains(window));
                place.windows = kept;
                gone
            };
            for window in gone {
                if shown_before.contains(&window.id) {
                    self.went_shown.push((window.id.clone(), now));
                }
                if self.has_focus(&window.id) {
                    focus = Some(MoveFocus::Editors);
                }
                let place = self.place_mut(dock);
                if place.front.as_deref() == Some(window.id.as_str()) {
                    place.front = place.windows.first().map(|window| window.id.clone());
                }
            }
        }
        // A place that has no windows any more keeps what it was for the windows that come into it again.
        for state in before {
            if self.place(state.location).windows.is_empty() {
                self.leave_place(state);
            }
        }
        self.went_shown
            .retain(|(_, went)| now - went < WENT_SHOWN_FOR);
        let mut back = Vec::new();
        for window in windows {
            if self.window(&window.id).is_some() {
                continue;
            }
            self.add(window.clone());
            if let Some(at) = self.went_shown.iter().position(|(id, _)| *id == window.id) {
                self.went_shown.remove(at);
                back.push(window.id.clone());
            }
        }
        for id in back {
            self.show(&id, false);
        }
        focus
    }

    /// The window in front stays there. A place that has no other window is shown when its window is open at the start
    /// and appears in the project for the first time; a window the project has had finds the place as the person left
    /// it, hidden when nothing says that (docs/decisions/0090).
    fn add(&mut self, window: Window) {
        let dock = window.dock;
        let had_place = !self.place(dock).windows.is_empty();
        let left = if had_place {
            None
        } else {
            self.take_left_place(dock)
        };
        let first_time = !self.known.contains(&window.id);
        self.know(window.id.clone());
        let wanted = match (first_time, &left) {
            (true, _) => window.open_at_start,
            (false, Some(left)) => left.is_open,
            (false, None) => false,
        };
        let size = left.as_ref().and_then(|left| fitting(left.size));
        let place = self.place_mut(dock);
        if !had_place {
            place.front = Some(window.id.clone());
            place.open = wanted;
            if let Some(size) = size {
                place.size = size;
            }
        }
        place.windows.push(window);
    }

    fn know(&mut self, id: String) {
        self.known.retain(|known| *known != id);
        self.known.push(id);
        let over = self.known.len().saturating_sub(KNOWN_WINDOWS);
        self.known.drain(..over);
    }

    fn leave_place(&mut self, state: PlaceState) {
        self.left.retain(|left| left.location != state.location);
        self.left.push(state);
    }

    fn take_left_place(&mut self, dock: Dock) -> Option<PlaceState> {
        let at = self.left.iter().position(|left| left.location == dock)?;
        Some(self.left.remove(at))
    }

    /// Brings a tool window to the front of its place and shows the place; with `focus` the focus goes into it.
    pub fn show(&mut self, id: &str, focus: bool) -> Option<MoveFocus> {
        let dock = self.window(id)?.dock;
        let place = self.place_mut(dock);
        place.front = Some(id.to_owned());
        place.open = true;
        self.hidden_by_all.retain(|hidden| *hidden != dock);
        focus.then(|| {
            self.last = Some(id.to_owned());
            MoveFocus::ToolWindow(id.to_owned())
        })
    }

    /// Hides a tool window that is shown with the focus in it, else shows it; with `focus` the focus goes into it when
    /// it is shown (a third-party plugin moves it only while a person waits for it, docs/decisions/0087).
    pub fn toggle(&mut self, id: &str, focus: bool) -> Option<MoveFocus> {
        let dock = self.window(id)?.dock;
        let hide = self.is_shown(id) && self.has_focus(id);
        if !hide {
            return self.show(id, focus);
        }
        self.place_mut(dock).open = false;
        Some(MoveFocus::Editors)
    }

    /// Hide Active Tool Window: the tool window with the focus, else the one that had it last, if it is shown, is
    /// hidden; the focus goes to the editors if it was there.
    pub fn hide_active(&mut self) -> Option<MoveFocus> {
        let id = self.last.clone()?;
        if !self.is_shown(&id) {
            return None;
        }
        let dock = self.window(&id)?.dock;
        self.place_mut(dock).open = false;
        self.has_focus(&id).then_some(MoveFocus::Editors)
    }

    /// Hides a place, as its edge dragged to the stripe does. Returns whether it was shown.
    pub fn hide_place(&mut self, dock: Dock) -> bool {
        let was = self.is_open(dock);
        self.place_mut(dock).open = false;
        was
    }

    /// Hide All Tool Windows: hides the places that are shown; when none is, shows the ones it hid.
    pub fn hide_all(&mut self) -> Option<MoveFocus> {
        let open: Vec<Dock> = SIDES
            .into_iter()
            .filter(|dock| self.is_open(*dock))
            .collect();
        if open.is_empty() {
            for dock in std::mem::take(&mut self.hidden_by_all) {
                if !self.place(dock).windows.is_empty() {
                    self.place_mut(dock).open = true;
                }
            }
            return None;
        }
        let had_focus = matches!(self.focus, Focus::ToolWindow(_));
        for dock in &open {
            self.place_mut(*dock).open = false;
        }
        self.hidden_by_all = open;
        had_focus.then_some(MoveFocus::Editors)
    }

    /// Jump to Last Tool Window: the tool window that had the focus last gets it again, shown if it was hidden.
    pub fn jump_to_last(&mut self) -> Option<MoveFocus> {
        let id = self.last.clone()?;
        self.show(&id, true)
    }

    /// Stretch or shrink the place of the tool window with the focus by `by` points: not bigger than leaves the
    /// editors [`EDITORS_AT_LEAST`] of `room` (a place that is bigger already stays), not smaller than [`SMALLEST`].
    /// Returns whether a place changed.
    pub fn resize_focused(&mut self, by: f32, room: Room) -> bool {
        let Focus::ToolWindow(id) = &self.focus else {
            return false;
        };
        let Some(dock) = self.window(id).map(|window| window.dock) else {
            return false;
        };
        if !self.is_open(dock) {
            return false;
        }
        let now = self.size(dock);
        let wanted = if by > 0. {
            (now + by).min(self.most(dock, room)).max(now)
        } else {
            (now + by).max(SMALLEST).min(now)
        };
        self.place_mut(dock).size = wanted;
        wanted != now
    }

    /// The biggest a place may be in `room`: the editors keep [`EDITORS_AT_LEAST`], beside the other side place when it
    /// is shown.
    pub fn most(&self, dock: Dock, room: Room) -> f32 {
        let (all, other) = match dock {
            Dock::Bottom => (room.height, 0.),
            Dock::Left => (room.width, self.open_size(Dock::Right)),
            Dock::Right => (room.width, self.open_size(Dock::Left)),
        };
        (all - other - EDITORS_AT_LEAST).max(SMALLEST)
    }

    fn open_size(&self, dock: Dock) -> f32 {
        if self.is_open(dock) {
            self.size(dock)
        } else {
            0.
        }
    }

    /// The size of a place as it is drawn in `room`: as the person left it, smaller when the window is too small for
    /// it.
    pub fn drawn_size(&self, dock: Dock, room: Room) -> f32 {
        self.size(dock).min(self.most(dock, room))
    }

    /// The edge of a place was dragged to `size`: the place takes it within its bounds in `room`.
    pub fn drag_to(&mut self, dock: Dock, size: f32, room: Room) -> bool {
        if !self.is_open(dock) || !size.is_finite() {
            return false;
        }
        let size = size.clamp(SMALLEST, self.most(dock, room));
        let place = self.place_mut(dock);
        let changed = place.size != size;
        place.size = size;
        changed
    }

    /// The places that have tool windows now, on the left, on the right and at the bottom; a place that has none as it
    /// was when it had them last (docs/decisions/0090).
    pub fn place_states(&self) -> Vec<PlaceState> {
        let locations = [Dock::Left, Dock::Right, Dock::Bottom];
        let states = locations.into_iter().filter_map(|location| {
            let place = self.place(location);
            if place.windows.is_empty() {
                let left = self.left.iter().find(|left| left.location == location);
                return left.cloned();
            }
            Some(PlaceState {
                location,
                is_open: place.open,
                size: place.size,
                front: place.front.clone(),
            })
        });
        states.collect()
    }

    /// Puts the places back as `places` says, as far as the tool windows are there: a window that is gone, or that is
    /// in another place now, is not brought to the front. A place without windows yet keeps what `places` says of it
    /// for the windows that come into it later. A size that is not one is not taken. `known` are the tool windows the
    /// project had: they are not new to it. Returns where the focus goes: out of a place that is hidden now.
    pub fn restore(&mut self, places: &[PlaceState], known: &[String]) -> Option<MoveFocus> {
        let now = std::mem::take(&mut self.known);
        let mut all: Vec<String> = known
            .iter()
            .filter(|id| !now.contains(id))
            .cloned()
            .collect();
        all.extend(now);
        all.drain(..all.len().saturating_sub(KNOWN_WINDOWS));
        self.known = all;
        let mut focus = None;
        for state in places {
            let dock = state.location;
            if self.place(dock).windows.is_empty() {
                self.leave_place(state.clone());
                continue;
            }
            let front = state
                .front
                .as_deref()
                .filter(|id| self.window(id).is_some_and(|window| window.dock == dock))
                .map(str::to_owned);
            let place = self.place_mut(dock);
            if let Some(front) = front {
                place.front = Some(front);
            }
            if let Some(size) = fitting(state.size) {
                place.size = size;
            }
            place.open = state.is_open;
            let hidden_focus = match &self.focus {
                Focus::ToolWindow(id) => {
                    !state.is_open && self.window(id).is_some_and(|window| window.dock == dock)
                }
                _ => false,
            };
            if hidden_focus {
                focus = Some(MoveFocus::Editors);
            }
        }
        focus
    }
}

/// A size that is one: finite and above nothing, and not smaller than [`SMALLEST`].
fn fitting(size: f32) -> Option<f32> {
    (size.is_finite() && size > 0.).then(|| size.max(SMALLEST))
}

#[cfg(test)]
mod tests;
