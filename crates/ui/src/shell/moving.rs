//! Where a tool window stands is the person's (U1, UI-22, UI-28, docs/decisions/0188): Move To in the menu of its button,
//! in the menu "⋮" of its title and in Find Action, with the six places of WebStorm. The commands move the window that has
//! the focus, or had it last; the menu of a button moves the window of the button, hidden or not.

use rune::{PointerPress, Tx};
use rust_i18n::t;
use webcyclone_core::api::{commands::Command, manifest::Contribution, tool_windows::Dock};

use super::places::{Half, SLOTS, Slot};
use crate::{
    editor::code_view::menu::{self, Act, Item, Line, Menu, Place},
    key_contexts,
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
    MOVES.into_iter().zip(titles).map(|((id, _), title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::TOOL_WINDOW.into()),
            parameters: Vec::new(),
        }
        .into()
    })
}

/// Whether the window does the command here.
pub fn is_command(command: &str) -> bool {
    MOVES.iter().any(|(id, _)| *id == command)
}

/// Runs a command of this module; `false`: it is not one of them.
pub(super) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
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

/// The commands of Move To for the menu of the title of `window`: the id, the title, and whether the window is there.
pub(crate) fn of_title(s: &State, window: &str) -> Vec<(&'static str, String, bool)> {
    let now = s.shell.places.slot_of(window);
    let moves = MOVES.into_iter().map(|(id, slot)| {
        let title = t!("move_tool_window.to", place = name(slot)).into_owned();
        (id, title, now == Some(slot))
    });
    moves.collect()
}

/// What an item of the menu of a button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Move(String, Slot),
    Hide(String),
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
    menu::open_over_the_window(s, Menu::new(Place::At(at.x, at.y), lines), tx);
}

/// An item of the menu of a button was chosen.
pub(crate) fn press(s: &mut State, press: Press, tx: &mut Tx) {
    match press {
        Press::Move(window, slot) => move_window(s, &window, slot, None, tx),
        Press::Hide(window) => {
            let focus = s.shell.places.hide(&window);
            s.shell.sync_shown();
            super::move_focus(s, focus, tx);
            tx.animated();
        }
    }
}
