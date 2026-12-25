//! Where a tool window stands is the person's (U1, UI-22, UI-28, docs/decisions/0188): Move To in the menu of its button,
//! in the menu "⋮" of its title and in Find Action, with the six places of WebStorm. The commands move the window that has
//! the focus, or had it last; the menu of a button moves the window of the button, hidden or not.
//!
//! The button and the title of a window are dragged too (UI-23): onto a stripe, between its buttons, or to an edge of the
//! room between the stripes, where there may be no stripe yet. A line shows the gap between the buttons, a tint the place.

use rune::{DragPayload, El, PayloadHover, PointerEvent, PointerPress, Transition, Tx, el};
use rust_i18n::t;
use webcyclone_core::api::{commands::Command, manifest::Contribution, tool_windows::Dock};

use super::{
    Room, away,
    places::{Half, SLOTS, Slot, ViewMode},
    stripes::{self, Drawn},
};
use crate::{
    editor::code_view::menu::{self, Act, Item, Line, Menu, Place},
    key_contexts, look,
    window::State,
};

/// The commands, a place each.
const MOVES: [(&str, Slot); 6] = [
    ("ui.move-tool-window-left-top", Slot::first(Dock::Left)),
    ("ui.move-tool-window-left-bottom", Slot::second(Dock::Left)),
    ("ui.move-tool-window-bottom-left", Slot::first(Dock::Bottom)),
    (
        "ui.move-tool-window-bottom-right",
        Slot::second(Dock::Bottom),
    ),
    ("ui.move-tool-window-right-top", Slot::first(Dock::Right)),
    (
        "ui.move-tool-window-right-bottom",
        Slot::second(Dock::Right),
    ),
];

/// Command that gives a tool window all the room, and takes it back (U3, UI-29).
pub const MAXIMIZE: &str = "ui.maximize-tool-window";

/// The commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let titles = [
        "commands.move_tool_window_left_top",
        "commands.move_tool_window_left_bottom",
        "commands.move_tool_window_bottom_left",
        "commands.move_tool_window_bottom_right",
        "commands.move_tool_window_right_top",
        "commands.move_tool_window_right_bottom",
    ];
    let command = |id: &str, title: &str, condition: Option<&str>| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: condition.map(str::to_owned),
            parameters: Vec::new(),
        }
        .into()
    };
    let moves = MOVES.into_iter().zip(titles);
    let moves =
        moves.map(move |((id, _), title)| command(id, title, Some(key_contexts::TOOL_WINDOW)));
    // Anywhere: without the focus in a tool window it is the one that had it last.
    moves.chain([command(MAXIMIZE, "commands.maximize_tool_window", None)])
}

/// Whether the window does the command here.
pub fn is_command(command: &str) -> bool {
    command == MAXIMIZE || MOVES.iter().any(|(id, _)| *id == command)
}

/// Runs a command of this module; `false`: it is not one of them.
pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    if command == MAXIMIZE {
        let focus = s.shell.places.toggle_maximized();
        s.shell.sync_shown();
        super::move_focus(s, focus, tx);
        tx.animated();
        return true;
    }
    let Some((_, slot)) = MOVES.iter().find(|(id, _)| *id == command) else {
        return false;
    };
    if let Some(window) = s.shell.places.last().map(str::to_owned) {
        move_window(s, &window, *slot, None, tx);
    }
    true
}

/// The person moves a tool window to a place, before the window `before` of it, else after its last one.
pub fn move_window(s: &mut State, window: &str, slot: Slot, before: Option<&str>, tx: &mut Tx) {
    let focus = s.shell.places.move_to(window, slot, before);
    s.shell.sync_shown();
    super::move_focus(s, focus, tx);
    tx.animated();
}

/// What a place is called in the menus.
fn name(slot: Slot) -> String {
    match (slot.dock, slot.half) {
        (Dock::Left, Half::First) => t!("move_tool_window.left_top"),
        (Dock::Left, Half::Second) => t!("move_tool_window.left_bottom"),
        (Dock::Bottom, Half::First) => t!("move_tool_window.bottom_left"),
        (Dock::Bottom, Half::Second) => t!("move_tool_window.bottom_right"),
        (Dock::Right, Half::First) => t!("move_tool_window.right_top"),
        (Dock::Right, Half::Second) => t!("move_tool_window.right_bottom"),
    }
    .into_owned()
}

/// The places for the menu of the title of `window`: the command, the name, and whether the window is there.
pub(crate) fn places_of(s: &State, window: &str) -> [(&'static str, String, bool); 6] {
    let now = s.shell.places.slot_of(window);
    MOVES.map(|(id, slot)| (id, name(slot), now == Some(slot)))
}

/// What an item of the menu of a button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Move(String, Slot),
    Mode(String, ViewMode),
    Hide(String),
    /// The names under all the buttons (UI-33).
    Names,
    /// An item of the menu of the layouts (U26).
    Layout(super::layouts::Press),
}

/// The right button on the button of a tool window.
pub(super) fn open_menu(s: &mut State, window: &str, at: PointerPress, tx: &mut Tx) {
    let now = s.shell.places.slot_of(window);
    let item = |title: String, is_checked, press| {
        Line::Item(Item {
            title,
            is_checked,
            act: Act::ToolWindow(press),
        })
    };
    let mut lines = Vec::new();
    if s.shell.places.is_shown(window) {
        let title = t!("tool_windows.hide").into_owned();
        lines.push(item(title, false, Press::Hide(window.to_owned())));
        lines.push(Line::Separator);
    }
    lines.push(Line::Title(t!("move_tool_window.title").into_owned()));
    lines.extend(SLOTS.map(|slot| {
        let press = Press::Move(window.to_owned(), slot);
        item(name(slot), now == Some(slot), press)
    }));
    lines.push(Line::Separator);
    lines.push(Line::Title(t!("tool_window_mode.title").into_owned()));
    lines.extend(
        away::modes(s, window)
            .map(|(mode, name, is_it)| item(name, is_it, Press::Mode(window.to_owned(), mode))),
    );
    lines.push(Line::Separator);
    let title = t!("commands.toggle_tool_window_names").into_owned();
    let has_names = s.shell.places.options.has_names;
    lines.push(item(title, has_names, Press::Names));
    menu::open_over_the_window(s, Menu::new(Place::At(at.x, at.y), lines), tx);
}

/// An item of the menu of a button was chosen.
pub(crate) fn press(s: &mut State, press: Press, tx: &mut Tx) {
    match press {
        Press::Move(window, slot) => move_window(s, &window, slot, None, tx),
        Press::Mode(window, mode) => away::set_mode(s, &window, mode, tx),
        Press::Layout(press) => super::layouts::press(s, press),
        Press::Names => super::options::toggle_names(s),
        Press::Hide(window) => {
            let focus = s.shell.places.hide(&window);
            s.shell.sync_shown();
            super::move_focus(s, focus, tx);
            tx.animated();
        }
    }
}

/// What is dragged: the numbers of the windows of the program are their own, so another one does not take it.
struct Dragged {
    program_window: String,
    window: String,
}

/// Where the window that is dragged goes when the button is let go.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub slot: Slot,
    /// The window it goes before; `None`: after the last one.
    before: Option<String>,
    /// The gap in a stripe: at which side, and how far from its top.
    gap: Option<(Dock, f32)>,
}

/// The keys of the marks of the target.
pub const GAP_KEY: &str = "tool-window-drop-gap";
pub const PLACE_KEY: &str = "tool-window-drop-place";

const GAP_HEIGHT: f32 = 2.;
const TINT: f32 = 0.12;
/// How much of the room between the stripes is of the sides at its edges, and of the bottom.
const EDGE: f32 = 0.25;
const LOW: f32 = 0.3;

/// The element moves the tool window when it is dragged.
pub(crate) fn source(s: &State, window: &str, view: El) -> El {
    view.drag_payload(Dragged {
        program_window: s.projects.key.clone(),
        window: window.to_owned(),
    })
}

/// The tool window that is dragged, when it is one of this window and is still there.
fn dragged(s: &State, payload: &DragPayload) -> Option<String> {
    let dragged = payload.downcast_ref::<Dragged>()?;
    let is_here = dragged.program_window == s.projects.key;
    let is_known = s.shell.places.window(&dragged.window).is_some();
    (is_here && is_known).then(|| dragged.window.clone())
}

/// `view` takes the tool windows that are dropped on it where `target` says.
fn takes(view: El, target: impl Fn(&State, PointerEvent) -> Option<Target> + 'static) -> El {
    let target = std::rc::Rc::new(target);
    let hovered = target.clone();
    view.accepts_payload(|s: &State, payload| dragged(s, payload).is_some())
        .on_payload_hover(move |s: &mut State, hover: &PayloadHover, tx: &mut Tx| {
            let aimed = hover.point().and_then(|at| hovered(s, at));
            let is_same = s.shell.target == aimed;
            s.shell.target = aimed;
            if is_same && !hover.entered() && !hover.left() {
                tx.live_only();
            }
        })
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, at: PointerEvent, tx: &mut Tx| {
                s.shell.target = None;
                let window = dragged(s, payload);
                if let (Some(window), Some(target)) = (window, target(s, at)) {
                    move_window(s, &window, target.slot, target.before.as_deref(), tx);
                }
            },
        )
}

/// A column of buttons takes a window between them.
pub(super) fn over_a_stripe(s: &State, side: Dock, drawn: Drawn, column: El) -> El {
    let column = takes(column, move |_, at| {
        let gap = drawn.gap_at(at.y);
        Some(Target {
            slot: gap.slot,
            before: gap.before,
            gap: Some((side, gap.mark)),
        })
    });
    let gap = s.shell.target.as_ref().and_then(|target| target.gap);
    let Some((_, mark)) = gap.filter(|(at, _)| *at == side) else {
        return column;
    };
    let width = stripes::button_width(s);
    column.child(
        el().key(GAP_KEY)
            .pin(
                Some((stripes::measures(s).stripe - width) / 2.),
                Some(mark - GAP_HEIGHT / 2.),
                None,
                None,
            )
            .size(width, GAP_HEIGHT)
            .fill(s.look.accent())
            // It is where the pointer is, without a spring.
            .transition(Transition::none())
            .instant_changes()
            .a11y_hidden(),
    )
}

/// The place at a point of the room between the stripes, as shares of its width and its height: an edge of it. Nothing in
/// the middle, where the editors are.
fn place_at(x: f32, y: f32) -> Option<Slot> {
    let half = |is_first| if is_first { Half::First } else { Half::Second };
    if y >= 1. - LOW {
        return Some(Slot::new(Dock::Bottom, half(x < 0.5)));
    }
    let half = half(y < (1. - LOW) / 2.);
    match x {
        x if x < EDGE => Some(Slot::new(Dock::Left, half)),
        x if x >= 1. - EDGE => Some(Slot::new(Dock::Right, half)),
        _ => None,
    }
}

/// The part of the room a place has while a window is dragged, as shares: the left, the top, the width, the height.
fn part_of(slot: Slot) -> [f32; 4] {
    let is_second = f32::from(u8::from(slot.half == Half::Second));
    let high = (1. - LOW) / 2.;
    match slot.dock {
        Dock::Left => [0., is_second * high, EDGE, high],
        Dock::Right => [1. - EDGE, is_second * high, EDGE, high],
        Dock::Bottom => [is_second * 0.5, 1. - LOW, 0.5, LOW],
    }
}

/// The room between the stripes takes a window at its edges, and shows the place a window goes to.
pub(super) fn over_the_room(s: &State, room: Room, cards: El) -> El {
    let cards = takes(cards, |_, at| {
        let slot = place_at(at.x / at.w.max(1.), at.y / at.h.max(1.))?;
        Some(Target {
            slot,
            before: None,
            gap: None,
        })
    });
    let Some(target) = &s.shell.target else {
        return cards;
    };
    let [left, top, width, height] = part_of(target.slot);
    let margin = s.look.measures().margin();
    let (left, top) = (margin + left * room.width, margin + top * room.height);
    cards.child(
        el().key(PLACE_KEY)
            .pin(Some(left), Some(top), None, None)
            .size(width * room.width, height * room.height)
            .radius(look::ISLAND_RADIUS)
            .fill(s.look.accent().alpha(TINT))
            .transition(Transition::none())
            .instant_changes()
            .paint_order(2)
            .a11y_hidden(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U1, UI-23: the edges of the room are the places, its middle is none, and what is tinted is where the pointer is.
    #[test]
    fn u1_the_edges_of_the_room_are_the_places() {
        assert_eq!(place_at(0.5, 0.3), None);
        for slot in SLOTS {
            let [left, top, width, height] = part_of(slot);
            for (x, y) in [(0.02, 0.02), (0.5, 0.5), (0.98, 0.98)] {
                let at = (left + x * width, top + y * height);
                assert_eq!(place_at(at.0, at.1), Some(slot), "{slot:?} {at:?}");
            }
        }
    }
}
