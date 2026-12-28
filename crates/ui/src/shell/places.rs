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
//! - A side has two halves (U1, U2, docs/decisions/0188): the upper and the lower one at the left and at the right, the
//!   left and the right one at the bottom. Each half is a place with its own windows and its own front, so two windows of
//!   a side are seen at once; the size is of the side, and a share says where the line between the halves is.
//! - A plugin says only on which side its window begins, in the first half. Where the person moved it, and in which
//!   order, is an [`Arrangement`]: the windows of a half by their ids. A window that is in none stands where its plugin
//!   put it, after the ones the person ordered.

use webcyclone_core::api::tool_windows::Dock;

use super::options::Options;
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

/// A half of a side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Half {
    /// The upper one at the left and at the right, the left one at the bottom: where the windows of plugins begin.
    First,
    Second,
}

/// A place for tool windows: a half of a side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub dock: Dock,
    pub half: Half,
}

impl Slot {
    pub const fn new(dock: Dock, half: Half) -> Self {
        Self { dock, half }
    }

    pub const fn first(dock: Dock) -> Self {
        Self::new(dock, Half::First)
    }

    pub const fn second(dock: Dock) -> Self {
        Self::new(dock, Half::Second)
    }
}

/// Every place, side by side in the order of [`SIDES`]: the order of the menu Move To.
pub const SLOTS: [Slot; 6] = [
    Slot::first(Dock::Left),
    Slot::second(Dock::Left),
    Slot::first(Dock::Bottom),
    Slot::second(Dock::Bottom),
    Slot::first(Dock::Right),
    Slot::second(Dock::Right),
];

/// How much of a side its first half takes while both are shown, before the person moves the line between them.
pub const HALF: f32 = 0.5;
/// The least a half takes of its side.
pub const SMALLEST_SHARE: f32 = 0.15;

/// A tool window of the registry, as the places need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub id: String,
    /// The side it is on: in the registry the one its plugin wants, in the places the one it has.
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

/// The second half of a side as it is now, or as it was when it had windows last.
#[derive(Clone, Debug, PartialEq)]
pub struct HalfState {
    pub slot: Slot,
    pub is_open: bool,
    pub front: Option<String>,
}

/// What the person changed in the places of the tool windows, for the next run and for a layout with a name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    /// The windows of the places the person moved windows into or put in order, by their ids.
    pub orders: Vec<(Slot, Vec<String>)>,
    /// The second halves; the first ones are the [`PlaceState`]s.
    pub seconds: Vec<HalfState>,
    /// How much of a side its first half takes, where the person moved the line.
    pub shares: Vec<(Dock, f32)>,
    /// The windows that are shown otherwise than docked and pinned.
    pub modes: Vec<Shown>,
    /// The sizes of the windows the person changed while each had one of its own (UI-31).
    pub sizes: Vec<(String, f32)>,
    /// How wide the columns of buttons with names are, when the person moved their edge (UI-33).
    pub names_width: Option<f32>,
}

/// How a tool window is shown (UI-25, UI-26, UI-27, docs/decisions/0188): the View Mode of WebStorm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// In its place, beside the editors, until the person hides it.
    #[default]
    Pinned,
    /// The same, and it hides when the focus goes elsewhere.
    Unpinned,
    /// Over the editors, which keep their room; it hides when the focus goes elsewhere.
    Undocked,
    /// In a window of the system over the other ones.
    Float,
    /// In a window of the system like any other.
    Window,
}

impl ViewMode {
    /// It has a window of the system of its own.
    pub fn is_away(self) -> bool {
        matches!(self, Self::Float | Self::Window)
    }

    /// It hides by itself.
    fn is_shy(self) -> bool {
        matches!(self, Self::Unpinned | Self::Undocked)
    }
}

/// A window that is shown otherwise than docked and pinned.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: String,
    pub mode: ViewMode,
    /// Whether the window of the system is open, when it has one.
    pub is_open: bool,
    /// Where that window was last: the left and the top edge, the width and the height, in points of the screen.
    pub bounds: Option<[f32; 4]>,
}

/// Where the windows stand, how big the places are and what is shown in them, for a layout with a name (U26).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub arrangement: Arrangement,
    pub places: Vec<PlaceState>,
}

/// One place: a half of a side.
#[derive(Clone, Debug, Default, PartialEq)]
struct Place {
    windows: Vec<Window>,
    front: Option<String>,
    open: bool,
    /// The window that was in front when the place was left, and whether the place was open, until it comes: its plugin may
    /// register after others.
    awaited: Option<(String, bool)>,
    /// Something was said of the place: the person or a plugin showed a window of it, or it is as the last run left it. Until
    /// then a window that is open at the start opens it, though others came before.
    is_settled: bool,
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

/// How wide a column of buttons with names is before the person moves its edge, and its bounds (UI-33).
pub const NAMES_WIDTH: f32 = 64.;
const NAMES_WIDTHS: (f32, f32) = (48., 160.);

/// The places of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    /// What the person chose for all of them (U54).
    pub options: Options,
    /// The halves of the sides: [`SLOTS`].
    places: [Place; 6],
    /// The sizes of the sides: [`SIDES`].
    sizes: [f32; 3],
    /// The sizes of the windows that have one of their own (UI-31).
    own_sizes: Vec<(String, f32)>,
    /// How wide the columns of buttons with names are.
    names_width: f32,
    /// How much of a side its first half takes: [`SIDES`].
    shares: [f32; 3],
    /// The windows of the registry as they came last, each on the side its plugin wants.
    registry: Vec<Window>,
    /// The places the person moved windows into or put in order: the ids of their windows.
    orders: Vec<(Slot, Vec<String>)>,
    /// The ids of the tool windows the project has had, the one seen last at the end (docs/decisions/0090).
    known: Vec<String>,
    /// What a place without windows was, kept until a window comes into it (docs/decisions/0090).
    left: Vec<HalfState>,
    /// The places Hide All Tool Windows hid, which it opens again.
    hidden_by_all: Vec<Slot>,
    /// Windows that went while they were shown, with the time they went: shown again when they come back soon.
    went_shown: Vec<(String, f64)>,
    /// The windows that are shown otherwise than docked and pinned (U25, U54).
    modes: Vec<Shown>,
    /// The tool window that has all the room, while it is shown (U3): not kept for the next run.
    maximized: Option<String>,
    /// The tool window that had the focus last.
    last: Option<String>,
    /// Where the focus is.
    focus: Focus,
    /// The tool window the focus left when it went elsewhere: to a menu or a palette over it, or on its way to the text.
    left_for_elsewhere: Option<String>,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            places: SLOTS.map(|_| Place::default()),
            options: Options::default(),
            sizes: SIDES.map(default_size),
            own_sizes: Vec::new(),
            names_width: NAMES_WIDTH,
            shares: [HALF; 3],
            registry: Vec::new(),
            orders: Vec::new(),
            known: Vec::new(),
            left: Vec::new(),
            hidden_by_all: Vec::new(),
            went_shown: Vec::new(),
            modes: Vec::new(),
            maximized: None,
            last: None,
            focus: Focus::Elsewhere,
            left_for_elsewhere: None,
        }
    }
}

fn side(dock: Dock) -> usize {
    match dock {
        Dock::Left => 0,
        Dock::Bottom => 1,
        Dock::Right => 2,
    }
}

fn index(slot: Slot) -> usize {
    side(slot.dock) * 2 + usize::from(slot.half == Half::Second)
}

fn halves(dock: Dock) -> [Slot; 2] {
    [Slot::first(dock), Slot::second(dock)]
}

impl Places {
    fn place(&self, slot: Slot) -> &Place {
        &self.places[index(slot)]
    }

    fn place_mut(&mut self, slot: Slot) -> &mut Place {
        &mut self.places[index(slot)]
    }

    /// The tool window with the id, if a place has it.
    pub fn window(&self, id: &str) -> Option<&Window> {
        let mut windows = self.places.iter().flat_map(|place| &place.windows);
        windows.find(|window| window.id == id)
    }

    /// The place that has the tool window.
    pub fn slot_of(&self, id: &str) -> Option<Slot> {
        let has = |slot: &Slot| self.windows(*slot).iter().any(|window| window.id == id);
        SLOTS.into_iter().find(has)
    }

    /// The tool windows of a place: the ones the person ordered, then the others in the order of the registry.
    pub fn windows(&self, slot: Slot) -> &[Window] {
        &self.place(slot).windows
    }

    /// Whether a side has a tool window, shown or not.
    pub fn has_windows(&self, dock: Dock) -> bool {
        halves(dock)
            .iter()
            .any(|slot| !self.windows(*slot).is_empty())
    }

    /// The tool window in front of a place, whether the place is shown or not.
    pub fn front(&self, slot: Slot) -> Option<&str> {
        self.place(slot).front.as_deref()
    }

    /// Whether a place is shown: it is open and has a window to show, one that is not in a window of the system.
    pub fn is_open(&self, slot: Slot) -> bool {
        let place = self.place(slot);
        place.open && place.front.is_some()
    }

    /// How a tool window is shown.
    pub fn mode(&self, id: &str) -> ViewMode {
        self.shown_as(id).map_or(ViewMode::Pinned, |it| it.mode)
    }

    fn shown_as(&self, id: &str) -> Option<&Shown> {
        self.modes.iter().find(|it| it.id == id)
    }

    /// Whether the window has a window of the system, open or not.
    pub fn is_away(&self, id: &str) -> bool {
        self.mode(id).is_away()
    }

    /// The tool windows whose windows of the system are open, the ones the registry has.
    pub fn away(&self) -> impl Iterator<Item = &Shown> {
        let open = self
            .modes
            .iter()
            .filter(|it| it.mode.is_away() && it.is_open);
        open.filter(|it| self.window(&it.id).is_some())
    }

    /// The window of the system of a tool window was moved or resized. Returns whether it changed.
    pub fn moved_away_to(&mut self, id: &str, bounds: [f32; 4]) -> bool {
        let shown = self.modes.iter_mut().find(|it| it.id == id);
        shown.is_some_and(|it| it.bounds.replace(bounds) != Some(bounds))
    }

    /// Whether a side lies over the editors: a window it shows is undocked.
    pub fn is_over(&self, dock: Dock) -> bool {
        let shown = halves(dock).into_iter().filter_map(|slot| self.shown(slot));
        shown
            .into_iter()
            .any(|id| self.mode(id) == ViewMode::Undocked)
    }

    /// The first window of a place that can be in front of it.
    fn first_docked(&self, slot: Slot) -> Option<String> {
        let mut windows = self.windows(slot).iter();
        let docked = windows.find(|window| !self.is_away(&window.id));
        docked.map(|window| window.id.clone())
    }

    /// View Mode: a window that is seen is seen the new way, one that is hidden stays hidden. Returns where the focus goes:
    /// with the window that has it.
    pub fn set_mode(&mut self, id: &str, mode: ViewMode) -> Option<MoveFocus> {
        let slot = self.slot_of(id)?;
        let (was_shown, had_focus) = (self.is_shown(id), self.has_focus(id));
        let (was_away, bounds) = match self.shown_as(id) {
            Some(shown) => (shown.mode.is_away(), shown.bounds),
            None => (false, None),
        };
        self.maximized.take_if(|maximized| maximized == id);
        self.modes.retain(|it| it.id != id);
        // Where its window was is kept: it opens there once more.
        if mode != ViewMode::Pinned || bounds.is_some() {
            self.modes.push(Shown {
                id: id.to_owned(),
                mode,
                is_open: mode.is_away() && was_shown,
                bounds,
            });
        }
        if mode.is_away() && !was_away {
            self.leave_the_front(slot, id);
        } else if was_away && !mode.is_away() {
            if self.place(slot).front.is_none() {
                self.place_mut(slot).front = Some(id.to_owned());
                self.place_mut(slot).open = false;
            }
            if was_shown {
                self.show(id, false);
            }
        }
        had_focus.then(|| MoveFocus::ToolWindow(id.to_owned()))
    }

    /// The window goes out of the front of its place: the place closes and does not show another one nobody asked for.
    fn leave_the_front(&mut self, slot: Slot, id: &str) {
        if self.front(slot) != Some(id) {
            return;
        }
        let next = self.first_docked(slot);
        let place = self.place_mut(slot);
        place.front = next;
        place.open = false;
    }

    /// Whether a side is shown: one of its halves is.
    pub fn is_side_open(&self, dock: Dock) -> bool {
        halves(dock).iter().any(|slot| self.is_open(*slot))
    }

    /// The size of a side as the person left it, whether it is shown or not.
    pub fn size(&self, dock: Dock) -> f32 {
        let own = self.own_size(dock);
        own.unwrap_or(self.sizes[side(dock)])
    }

    /// The size of the window a side shows, when the person gave it one of its own (UI-31).
    fn own_size(&self, dock: Dock) -> Option<f32> {
        if !self.options.has_own_sizes {
            return None;
        }
        let mut shown = halves(dock).into_iter().filter_map(|slot| self.shown(slot));
        let id = shown.next()?;
        let mut sizes = self.own_sizes.iter();
        sizes.find(|(known, _)| known == id).map(|(_, size)| *size)
    }

    /// The person gave a side that is shown a size. Returns whether it changed.
    fn set_size(&mut self, dock: Dock, size: f32) -> bool {
        let before = self.size(dock);
        if !self.options.has_own_sizes {
            self.sizes[side(dock)] = size;
            return before != size;
        }
        let shown = halves(dock).into_iter().filter_map(|slot| self.shown(slot));
        let shown: Vec<String> = shown.map(str::to_owned).collect();
        self.own_sizes.retain(|(id, _)| !shown.contains(id));
        self.own_sizes
            .extend(shown.into_iter().map(|id| (id, size)));
        let over = self.own_sizes.len().saturating_sub(KNOWN_WINDOWS);
        self.own_sizes.drain(..over);
        before != size
    }

    /// Whether the two halves of a side stand beside one another; the ones of the bottom always do.
    pub fn is_in_a_row(&self, dock: Dock) -> bool {
        match dock {
            Dock::Bottom => true,
            Dock::Left => self.options.is_beside_left,
            Dock::Right => self.options.is_beside_right,
        }
    }

    /// How many windows as wide as the size of the side it shows now: two that stand beside one another are not half as wide
    /// each.
    fn columns(&self, dock: Dock) -> f32 {
        let are_both = halves(dock).iter().all(|slot| self.is_open(*slot));
        match dock != Dock::Bottom && self.is_in_a_row(dock) && are_both {
            true => 2.,
            false => 1.,
        }
    }

    /// How wide the columns of buttons with names are.
    pub fn names_width(&self) -> f32 {
        self.names_width
    }

    /// The edge of a column of buttons with names was dragged.
    pub fn names_width_to(&mut self, width: f32) {
        if width.is_finite() {
            self.names_width = width.clamp(NAMES_WIDTHS.0, NAMES_WIDTHS.1);
        }
    }

    /// How much of a side its first half takes while both are shown.
    pub fn share(&self, dock: Dock) -> f32 {
        self.shares[side(dock)]
    }

    /// The line between the halves of a side was dragged: the first half takes `share` of it, within its bounds. Returns
    /// whether it changed.
    pub fn share_to(&mut self, dock: Dock, share: f32) -> bool {
        if !share.is_finite() {
            return false;
        }
        let share = share.clamp(SMALLEST_SHARE, 1. - SMALLEST_SHARE);
        std::mem::replace(&mut self.shares[side(dock)], share) != share
    }

    /// The tool window a shown place shows.
    pub fn shown(&self, slot: Slot) -> Option<&str> {
        self.is_open(slot).then(|| self.front(slot)).flatten()
    }

    /// The tool windows that are seen now, in the order of [`SLOTS`], then the ones in windows of the system.
    pub fn all_shown(&self) -> impl Iterator<Item = &str> {
        let away = self.away().map(|it| it.id.as_str());
        self.shown_in_places().chain(away)
    }

    /// The tool windows that are seen in the window of the project, in the order of [`SLOTS`].
    pub fn shown_in_places(&self) -> impl Iterator<Item = &str> {
        SLOTS.into_iter().filter_map(|slot| self.shown(slot))
    }

    /// Whether the tool window is in front of a shown place, or its window of the system is open.
    pub fn is_shown(&self, id: &str) -> bool {
        self.all_shown().any(|shown| shown == id)
    }

    /// Where the focus is.
    pub fn focus(&self) -> &Focus {
        &self.focus
    }

    /// Whether the focus is in the tool window.
    pub fn has_focus(&self, id: &str) -> bool {
        self.focus == Focus::ToolWindow(id.to_owned())
    }

    /// Whether the person works in the tool window: the focus is there, or in a menu or a palette over it.
    pub fn is_used(&self, id: &str) -> bool {
        self.has_focus(id)
            || self.focus == Focus::Elsewhere && self.left_for_elsewhere.as_deref() == Some(id)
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
        // What hides by itself does so when the person goes to something else, not for a menu or a palette over it.
        let left = match &self.focus {
            Focus::ToolWindow(id) => Some(id.clone()),
            Focus::Elsewhere => self.left_for_elsewhere.take(),
            Focus::Editors => None,
        };
        if focus == Focus::Elsewhere {
            self.left_for_elsewhere = left;
        } else if let Some(left) = left
            && focus != Focus::ToolWindow(left.clone())
        {
            self.left_the_focus(left);
        }
        match &focus {
            Focus::ToolWindow(id) => self.last = Some(id.clone()),
            // The person went to the text: it is seen again.
            Focus::Editors => self.maximized = None,
            Focus::Elsewhere => {}
        }
        self.focus = focus;
    }

    fn left_the_focus(&mut self, id: String) {
        if self.mode(&id).is_shy()
            && self.is_shown(&id)
            && let Some(slot) = self.slot_of(&id)
        {
            self.place_mut(slot).open = false;
            self.maximized.take_if(|maximized| *maximized == id);
        }
    }

    /// The tool window that has all the room: the other places and the editors are under it.
    pub fn maximized(&self) -> Option<&str> {
        self.maximized.as_deref().filter(|id| self.is_shown(id))
    }

    /// The tool windows a person sees now: the ones that are shown, or the one that has all the room.
    pub fn seen(&self) -> Vec<String> {
        match self.maximized() {
            Some(id) => {
                let away = self.away().map(|it| it.id.clone());
                std::iter::once(id.to_owned()).chain(away).collect()
            }
            None => self.all_shown().map(str::to_owned).collect(),
        }
    }

    /// Maximize Tool Window: the window with the focus, or the one that had it last, gets all the room, and the focus; once
    /// more, everything is as it was. A window that is hidden stays so.
    pub fn toggle_maximized(&mut self) -> Option<MoveFocus> {
        if self.maximized().is_some() {
            self.maximized = None;
            return None;
        }
        let docked = |id: &String| self.is_shown(id) && !self.is_away(id);
        let id = self.last.clone().filter(docked)?;
        self.maximized = Some(id.clone());
        Some(MoveFocus::ToolWindow(id))
    }

    /// Makes the places agree with the tool windows of the registry, `windows` in its order, at the time `now` in
    /// seconds. A window that went while it was shown and comes back within [`WENT_SHOWN_FOR`] is shown again. Returns
    /// where the focus has to go: out of a window that went.
    pub fn sync(&mut self, windows: &[Window], now: f64) -> Option<MoveFocus> {
        self.registry = windows.to_vec();
        let placed: Vec<(Slot, Window)> = windows.iter().map(|it| self.placed(it)).collect();
        let before = SLOTS.map(|slot| self.half_state(slot));
        let shown_before: Vec<String> = self.all_shown().map(str::to_owned).collect();
        let mut focus = None;
        for slot in SLOTS {
            let stays = |window: &Window| {
                let mut placed = placed.iter();
                placed.any(|(at, other)| *at == slot && other == window)
            };
            let place = self.place_mut(slot);
            let (kept, gone): (Vec<_>, Vec<_>) = place.windows.drain(..).partition(stays);
            place.windows = kept;
            for window in gone {
                if shown_before.contains(&window.id) {
                    self.went_shown.push((window.id.clone(), now));
                }
                if self.has_focus(&window.id) {
                    focus = Some(MoveFocus::Editors);
                }
                if self.front(slot) == Some(window.id.as_str()) {
                    self.place_mut(slot).front = self.first_docked(slot);
                }
            }
        }
        // A place that has no windows any more keeps what it was for the windows that come into it again.
        for state in before.into_iter().flatten() {
            if self.windows(state.slot).is_empty() {
                self.leave_place(state);
            }
        }
        self.went_shown
            .retain(|(_, went)| now - went < WENT_SHOWN_FOR);
        let mut back = Vec::new();
        for (slot, window) in placed {
            if self.window(&window.id).is_some() {
                continue;
            }
            if let Some(at) = self.went_shown.iter().position(|(id, _)| *id == window.id) {
                self.went_shown.remove(at);
                back.push(window.id.clone());
            }
            self.add(slot, window);
        }
        for slot in SLOTS {
            self.put_in_order(slot);
        }
        for id in back {
            self.show(&id, false);
        }
        if self.maximized().is_none() {
            self.maximized = None;
        }
        focus
    }

    /// Where a window of the registry stands: where the person put it, else in the first half of the side its plugin
    /// wants.
    fn placed(&self, window: &Window) -> (Slot, Window) {
        let mut orders = self.orders.iter();
        let own = orders.find(|(_, ids)| ids.contains(&window.id));
        let slot = own.map_or(Slot::first(window.dock), |(slot, _)| *slot);
        let dock = slot.dock;
        (
            slot,
            Window {
                dock,
                ..window.clone()
            },
        )
    }

    /// The windows of a place as the person ordered them; the others stay after them, in the order of the registry.
    fn put_in_order(&mut self, slot: Slot) {
        let ids = self.orders.iter().find(|(at, _)| *at == slot);
        let ids = ids.map(|(_, ids)| ids.clone()).unwrap_or_default();
        let registry: Vec<String> = self.registry.iter().map(|it| it.id.clone()).collect();
        let at = |ids: &[String], id: &str| ids.iter().position(|it| it == id).unwrap_or(ids.len());
        let windows = &mut self.place_mut(slot).windows;
        windows.sort_by_key(|window| (at(&ids, &window.id), at(&registry, &window.id)));
    }

    /// The person moves a tool window to a place, before the window `before` of it, else after its last one. A window that
    /// is seen is seen there, in front; the place it leaves closes, as in WebStorm, and does not show another window
    /// nobody asked for. One that is hidden stays hidden. Returns where the focus goes: with the window that has it.
    pub fn move_to(&mut self, id: &str, slot: Slot, before: Option<&str>) -> Option<MoveFocus> {
        let from = self.slot_of(id)?;
        if before == Some(id) {
            return None;
        }
        let (was_shown, had_focus) = (self.is_shown(id), self.has_focus(id));
        self.maximized = None;
        let mut ids: Vec<String> = self.windows(slot).iter().map(|it| it.id.clone()).collect();
        // The windows of plugins that are not there now keep their places in the order.
        let known = self.orders.iter().find(|(at, _)| *at == slot);
        let away = known.map(|(_, ids)| ids.clone()).unwrap_or_default();
        ids.extend(away.into_iter().filter(|it| self.window(it).is_none()));
        ids.retain(|it| it != id);
        let at = before.and_then(|before| ids.iter().position(|it| it == before));
        let last = self.windows(slot).iter().filter(|it| it.id != id).count();
        ids.insert(at.unwrap_or(last), id.to_owned());
        for (_, ids) in &mut self.orders {
            ids.retain(|it| it != id);
        }
        self.orders
            .retain(|(at, ids)| *at != slot && !ids.is_empty());
        self.orders.push((slot, ids));
        if from == slot {
            self.put_in_order(slot);
            return None;
        }
        let state = self.half_state(from);
        let place = self.place_mut(from);
        let at = place.windows.iter().position(|window| window.id == id)?;
        let mut window = place.windows.remove(at);
        self.leave_the_front(from, id);
        if self.windows(from).is_empty() {
            self.left.extend(state.map(|state| HalfState {
                is_open: false,
                front: None,
                ..state
            }));
        }
        window.dock = slot.dock;
        // What the place was for windows that went says nothing of the one the person puts there now.
        self.take_left_place(slot);
        let is_away = self.is_away(id);
        let place = self.place_mut(slot);
        if place.front.is_none() && !is_away {
            place.front = Some(id.to_owned());
            place.open = false;
            place.is_settled = true;
        }
        place.windows.push(window);
        self.put_in_order(slot);
        if was_shown {
            self.show(id, false);
        }
        had_focus.then(|| MoveFocus::ToolWindow(id.to_owned()))
    }

    /// What the person changed, for the next run.
    pub fn arrangement(&self) -> Arrangement {
        let seconds = SIDES.into_iter().map(Slot::second);
        let shares = SIDES.into_iter().map(|dock| (dock, self.share(dock)));
        Arrangement {
            orders: self.orders.clone(),
            seconds: seconds.filter_map(|slot| self.half_state(slot)).collect(),
            shares: shares.filter(|(_, share)| *share != HALF).collect(),
            sizes: self.own_sizes.clone(),
            names_width: (self.names_width != NAMES_WIDTH).then_some(self.names_width),
            modes: self.modes.clone(),
        }
    }

    /// The places where nobody changed anything: every window where its plugin wants it, the ones that are open at the start
    /// are shown, and the sizes are the usual ones.
    pub fn stock(&self) -> Layout {
        let places = SIDES.map(|dock| {
            let mut windows = self.registry.iter().filter(|window| window.dock == dock);
            let front = windows.find(|window| window.open_at_start);
            PlaceState {
                location: dock,
                is_open: front.is_some(),
                size: default_size(dock),
                front: front.map(|window| window.id.clone()),
            }
        });
        Layout {
            arrangement: Arrangement::default(),
            places: places.into(),
        }
    }

    /// Puts the windows where `arrangement` has them, the ones that come later too. Called before [`Places::restore`],
    /// which says what the first halves show. A window that is named twice stands where it is named first.
    pub fn arrange(&mut self, arrangement: &Arrangement) {
        let mut seen: Vec<&String> = Vec::new();
        let mut orders: Vec<(Slot, Vec<String>)> = Vec::new();
        for (slot, ids) in &arrangement.orders {
            let mut own = Vec::new();
            for id in ids {
                if seen.len() < KNOWN_WINDOWS && !seen.contains(&id) {
                    seen.push(id);
                    own.push(id.clone());
                }
            }
            if !own.is_empty() && orders.iter().all(|(at, _)| at != slot) {
                orders.push((*slot, own));
            }
        }
        self.orders = orders;
        let sizes = arrangement.sizes.iter().take(KNOWN_WINDOWS);
        let sizes = sizes.filter_map(|(id, size)| Some((id.clone(), fitting(*size)?)));
        self.own_sizes = sizes.collect();
        self.names_width = NAMES_WIDTH;
        self.names_width_to(arrangement.names_width.unwrap_or(NAMES_WIDTH));
        self.shares = [HALF; 3];
        for (dock, share) in &arrangement.shares {
            self.share_to(*dock, *share);
        }
        // Each window goes to its place anew; one that is seen is seen there, but for the ones in windows of the system:
        // the arrangement says which of them are open.
        let shown: Vec<String> = self.shown_in_places().map(str::to_owned).collect();
        self.modes.clear();
        for shown in &arrangement.modes {
            if self.modes.len() < KNOWN_WINDOWS && self.shown_as(&shown.id).is_none() {
                self.modes.push(shown.clone());
            }
        }
        let registry = std::mem::take(&mut self.registry);
        self.places = SLOTS.map(|_| Place::default());
        for window in &registry {
            let (slot, window) = self.placed(window);
            self.know(window.id.clone());
            self.take_left_place(slot);
            self.place_mut(slot).windows.push(window);
        }
        self.registry = registry;
        for slot in SLOTS {
            self.put_in_order(slot);
            self.place_mut(slot).front = self.first_docked(slot);
        }
        for id in shown {
            if !self.is_away(&id) {
                self.show(&id, false);
            }
        }
        for state in &arrangement.seconds {
            self.put_back(state);
        }
    }

    /// The window in front stays there. A place of which nothing was said yet is shown when a window that is open at the
    /// start appears in the project for the first time, whatever hidden windows came before it (docs/decisions/0188); a
    /// window the project has had finds the place as the person left it, hidden when nothing says that
    /// (docs/decisions/0090).
    fn add(&mut self, slot: Slot, window: Window) {
        let had_place = !self.windows(slot).is_empty();
        let left = if had_place {
            None
        } else {
            self.take_left_place(slot)
        };
        let first_time = !self.known.contains(&window.id);
        self.know(window.id.clone());
        let wanted = match (first_time, &left) {
            (true, _) => window.open_at_start,
            (false, Some(left)) => left.is_open,
            (false, None) => false,
        };
        let is_away = self.is_away(&window.id);
        let place = self.place_mut(slot);
        if !had_place {
            place.is_settled = left.is_some();
            place.awaited = left.and_then(|left| Some((left.front?, left.is_open)));
        }
        // A window that has one of the system is never in front of its place.
        let opens = first_time && wanted && !place.is_settled;
        if !is_away && (place.front.is_none() || opens) {
            place.front = Some(window.id.clone());
            place.open = wanted;
            place.is_settled |= wanted;
        }
        let awaited = place.awaited.take_if(|(id, _)| *id == window.id);
        if let Some((_, was_open)) = awaited.filter(|_| !is_away) {
            place.front = Some(window.id.clone());
            place.open |= was_open && !first_time;
        }
        place.windows.push(window);
    }

    fn know(&mut self, id: String) {
        self.known.retain(|known| *known != id);
        self.known.push(id);
        let over = self.known.len().saturating_sub(KNOWN_WINDOWS);
        self.known.drain(..over);
    }

    /// A place as it is now; one without windows as it was when it had them last.
    fn half_state(&self, slot: Slot) -> Option<HalfState> {
        let place = self.place(slot);
        if place.windows.is_empty() {
            return self.left.iter().find(|left| left.slot == slot).cloned();
        }
        // What it waits for is what the person left: the next run waits for it too.
        let (front, is_open) = match &place.awaited {
            Some((id, was_open)) => (Some(id.clone()), *was_open),
            None => (place.front.clone(), place.open),
        };
        Some(HalfState {
            slot,
            is_open,
            front,
        })
    }

    fn leave_place(&mut self, state: HalfState) {
        self.left.retain(|left| left.slot != state.slot);
        self.left.push(state);
    }

    fn take_left_place(&mut self, slot: Slot) -> Option<HalfState> {
        let at = self.left.iter().position(|left| left.slot == slot)?;
        Some(self.left.remove(at))
    }

    /// Brings a tool window to the front of its place and shows the place; with `focus` the focus goes into it.
    pub fn show(&mut self, id: &str, focus: bool) -> Option<MoveFocus> {
        let slot = self.slot_of(id)?;
        if self.is_away(id) {
            let shown = self.modes.iter_mut().filter(|it| it.id == id);
            shown.for_each(|it| it.is_open = true);
        } else {
            let place = self.place_mut(slot);
            place.front = Some(id.to_owned());
            place.open = true;
            place.is_settled = true;
            // The person sees another one now.
            place.awaited = None;
            self.maximized.take_if(|maximized| maximized != id);
            self.hidden_by_all.retain(|hidden| *hidden != slot);
        }
        focus.then(|| {
            self.last = Some(id.to_owned());
            MoveFocus::ToolWindow(id.to_owned())
        })
    }

    /// Hides a tool window that is shown with the focus in it, else shows it; with `focus` the focus goes into it when
    /// it is shown (a third-party plugin moves it only while a person waits for it, docs/decisions/0087).
    pub fn toggle(&mut self, id: &str, focus: bool) -> Option<MoveFocus> {
        self.slot_of(id)?;
        match self.is_shown(id) && self.has_focus(id) {
            true => self.hide(id),
            false => self.show(id, focus),
        }
    }

    /// Hides a tool window that is shown, and not the one in the other half of its side; the focus goes to the editors if
    /// it was there.
    pub fn hide(&mut self, id: &str) -> Option<MoveFocus> {
        if !self.is_shown(id) {
            return None;
        }
        let slot = self.slot_of(id)?;
        if self.is_away(id) {
            let shown = self.modes.iter_mut().filter(|it| it.id == id);
            shown.for_each(|it| it.is_open = false);
        } else {
            self.close(slot);
        }
        self.maximized.take_if(|maximized| maximized == id);
        self.has_focus(id).then_some(MoveFocus::Editors)
    }

    /// Hide Active Tool Window: the tool window with the focus, else the one that had it last, if it is shown, is
    /// hidden; the focus goes to the editors if it was there.
    pub fn hide_active(&mut self) -> Option<MoveFocus> {
        let id = self.last.clone()?;
        self.hide(&id)
    }

    /// Hides a side, as its edge dragged to the stripe does. Returns whether it was shown.
    pub fn hide_place(&mut self, dock: Dock) -> bool {
        let was = self.is_side_open(dock);
        for slot in halves(dock) {
            self.close(slot);
        }
        was
    }

    /// The person closes a place: it waits for no window any more.
    fn close(&mut self, slot: Slot) {
        let place = self.place_mut(slot);
        place.open = false;
        place.awaited = None;
    }

    /// Hide Side and Hide Bottom Tool Windows (UI-35). Returns where the focus goes: out of what is hidden.
    pub fn hide_sides(&mut self, docks: &[Dock]) -> Option<MoveFocus> {
        let had_focus = match &self.focus {
            Focus::ToolWindow(id) if !self.is_away(id) => {
                let slot = self.slot_of(id);
                slot.is_some_and(|slot| docks.contains(&slot.dock))
            }
            _ => false,
        };
        for dock in docks {
            self.hide_place(*dock);
        }
        had_focus.then_some(MoveFocus::Editors)
    }

    /// Hide All Tool Windows: hides the places that are shown; when none is, shows the ones it hid. The windows of the
    /// system stay: they take no room of the editors.
    pub fn hide_all(&mut self) -> Option<MoveFocus> {
        let open: Vec<Slot> = SLOTS
            .into_iter()
            .filter(|slot| self.is_open(*slot))
            .collect();
        if open.is_empty() {
            for slot in std::mem::take(&mut self.hidden_by_all) {
                if self.front(slot).is_some() {
                    self.place_mut(slot).open = true;
                }
            }
            return None;
        }
        let had_focus = matches!(&self.focus, Focus::ToolWindow(id) if !self.is_away(id));
        self.maximized = None;
        for slot in SLOTS {
            self.close(slot);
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
        if !self.is_side_open(dock) || self.maximized().is_some() || self.is_away(id) {
            return false;
        }
        let columns = self.columns(dock);
        let now = self.size(dock) * columns;
        let wanted = if by > 0. {
            (now + by).min(self.most(dock, room)).max(now)
        } else {
            (now + by).max(SMALLEST * columns).min(now)
        };
        self.set_size(dock, wanted / columns)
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
        if self.is_side_open(dock) && !self.is_over(dock) {
            self.size(dock) * self.columns(dock)
        } else {
            0.
        }
    }

    /// The size of a place as it is drawn in `room`: as the person left it, smaller when the window is too small for
    /// it.
    pub fn drawn_size(&self, dock: Dock, room: Room) -> f32 {
        (self.size(dock) * self.columns(dock)).min(self.most(dock, room))
    }

    /// The same of a side that takes room of the editors; 0 for one that is hidden, or lies over them.
    pub fn taken(&self, dock: Dock, room: Room) -> f32 {
        match self.is_side_open(dock) && !self.is_over(dock) {
            true => self.drawn_size(dock, room),
            false => 0.,
        }
    }

    /// The edge of a place was dragged to `size`: the place takes it within its bounds in `room`.
    pub fn drag_to(&mut self, dock: Dock, size: f32, room: Room) -> bool {
        if !self.is_side_open(dock) || !size.is_finite() {
            return false;
        }
        let columns = self.columns(dock);
        let size = size.min(self.most(dock, room)).max(SMALLEST * columns);
        self.set_size(dock, size / columns)
    }

    /// The first halves of the sides that have tool windows now, on the left, on the right and at the bottom; one that has
    /// none as it was when it had them last (docs/decisions/0090). The second halves are in [`Places::arrangement`].
    pub fn place_states(&self) -> Vec<PlaceState> {
        let locations = [Dock::Left, Dock::Right, Dock::Bottom];
        let states = locations.into_iter().filter_map(|location| {
            let state = self.half_state(Slot::first(location));
            // The size is of the side: it is kept for a second half that is alone too.
            if state.is_none() && !self.has_windows(location) {
                return None;
            }
            Some(PlaceState {
                location,
                is_open: state.as_ref().is_some_and(|state| state.is_open),
                size: self.sizes[side(location)],
                front: state.and_then(|state| state.front),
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
            if let Some(size) = fitting(state.size) {
                self.sizes[side(state.location)] = size;
            }
            let moved = self.put_back(&HalfState {
                slot: Slot::first(state.location),
                is_open: state.is_open,
                front: state.front.clone(),
            });
            focus = focus.or(moved);
        }
        focus
    }

    /// A place as it was left. Without windows yet it is kept for the ones that come.
    fn put_back(&mut self, state: &HalfState) -> Option<MoveFocus> {
        let slot = state.slot;
        if self.windows(slot).is_empty() {
            self.leave_place(state.clone());
            return None;
        }
        // The window of a plugin that registers after the others: the place waits for it, and shows no other one in its
        // stead, which nobody asked for. It waits for ever when the plugin is gone (docs/decisions/0213).
        let front = state.front.clone();
        let awaited = front.filter(|id| self.window(id).is_none());
        let is_open = state.is_open && awaited.is_none();
        let front = state.front.clone();
        let front = front.filter(|id| self.slot_of(id) == Some(slot) && !self.is_away(id));
        let place = self.place_mut(slot);
        if front.is_some() {
            place.front = front;
        }
        place.open = is_open;
        place.awaited = awaited.map(|id| (id, state.is_open));
        place.is_settled = true;
        let Focus::ToolWindow(id) = &self.focus else {
            return None;
        };
        (!is_open && self.slot_of(id) == Some(slot) && !self.is_away(id))
            .then_some(MoveFocus::Editors)
    }
}

/// A size that is one: finite and above nothing, and not smaller than [`SMALLEST`].
fn fitting(size: f32) -> Option<f32> {
    (size.is_finite() && size > 0.).then(|| size.max(SMALLEST))
}

pub(crate) mod kept;

#[cfg(test)]
mod tests;
