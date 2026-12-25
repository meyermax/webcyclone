//! The view modes of the window (U58, ED-162, UI-102–UI-104, docs/decisions/0192). Distraction-Free Mode leaves the text
//! alone in the window: no stripes, no status bar, no tabs, no tool windows until one is asked for, and the text in the
//! middle. Zen Mode is the same on the full screen. Presentation Mode shows the code to others: the full screen and
//! everything bigger.
//!
//! A mode is of a window and lives while the window does. The settings keep what they say, so the end of the mode is the
//! window as it was.

use std::cell::Cell;

use rune::{Cx, Tx};
use webcyclone_core::api::{
    commands::{Argument, Command},
    manifest::Contribution,
    settings::Setting,
    values::{Value, ValueKind},
};

use self::assistant::Said;
use crate::{
    editor::code_view::settings,
    shell::{
        self, Focus,
        places::{Arrangement, PlaceState, SIDES},
    },
    window::{Done, State},
};

pub mod assistant;
#[cfg(test)]
mod tests;

/// Commands that begin a mode, or end it when the window is in it.
pub const DISTRACTION_FREE: &str = "ui.toggle-distraction-free-mode";
pub const ZEN: &str = "ui.toggle-zen-mode";
pub const PRESENTATION: &str = "ui.toggle-presentation-mode";
/// The commands, all done by the window.
pub const COMMANDS: [&str; 4] = [DISTRACTION_FREE, ZEN, PRESENTATION, assistant::TOGGLE];

/// How the window shows its project.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    DistractionFree,
    Zen,
    Presentation,
}

impl Mode {
    /// Every mode, in the order of the lists.
    pub const ALL: [Self; 4] = [
        Self::Normal,
        Self::DistractionFree,
        Self::Zen,
        Self::Presentation,
    ];

    fn fills_the_screen(self) -> bool {
        matches!(self, Self::Zen | Self::Presentation)
    }
}

/// What the window keeps of its mode.
#[derive(Default)]
pub struct ViewModes {
    mode: Mode,
    /// The tool windows that were shown before the mode, which come back after it.
    hidden: Vec<String>,
    /// The mode made the window fill the screen: its end gives it its size back.
    has_filled: bool,
    /// Whether the window fills the screen, as the last frame saw it, and as the last poll did.
    is_full: Cell<bool>,
    was_full: bool,
    /// What Presentation Assistant says now.
    said: Option<Said>,
}

impl ViewModes {
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Only the text is wanted: no stripes, bars and tabs.
    pub fn is_quiet(&self) -> bool {
        self.mode != Mode::Normal
    }

    /// The text stands in the middle of the window, without the numbers of its lines.
    pub fn is_centered(&self) -> bool {
        matches!(self.mode, Mode::DistractionFree | Mode::Zen)
    }

    /// Everything is bigger, for the people who look from afar.
    pub fn is_for_others(&self) -> bool {
        self.mode == Mode::Presentation
    }

    /// The title bar goes with the frame of the system: without the full screen its buttons are there.
    pub fn has_title_bar(&self) -> bool {
        !(self.mode.fills_the_screen() && self.is_full.get())
    }

    /// What the next run puts back: the places as they were before the mode.
    pub fn without_the_mode(&self, mut places: Vec<PlaceState>) -> Vec<PlaceState> {
        for place in &mut places {
            place.is_open |= self.hid(place.front.as_ref());
        }
        places
    }

    /// The same for the second halves of the sides (U2).
    pub fn arrangement_without_the_mode(&self, mut arrangement: Arrangement) -> Arrangement {
        for half in &mut arrangement.seconds {
            half.is_open |= self.hid(half.front.as_ref());
        }
        arrangement
    }

    /// Whether the mode hid the tool window in front of a place.
    fn hid(&self, front: Option<&String>) -> bool {
        front.is_some_and(|front| self.hidden.contains(front))
    }

    /// The frame that is drawn now sees whether the window fills the screen.
    pub fn look(&self, cx: &Cx<State>) {
        self.is_full.set(cx.is_full_screen());
    }
}

/// The commands and the setting, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = [
        (DISTRACTION_FREE, "commands.distraction_free_mode"),
        (ZEN, "commands.zen_mode"),
        (PRESENTATION, "commands.presentation_mode"),
        (assistant::TOGGLE, "commands.presentation_assistant"),
    ];
    let setting = Setting {
        key: assistant::SETTING.into(),
        kind: ValueKind::Boolean,
        default: Value::Boolean(false),
        description_key: "settings.presentation_assistant".into(),
        choices: Vec::new(),
        program: false,
    };
    let commands = commands.into_iter().map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    });
    commands.chain([setting.into()])
}

/// Does a command of the modes.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    let mode = match command {
        DISTRACTION_FREE => Mode::DistractionFree,
        ZEN => Mode::Zen,
        PRESENTATION => Mode::Presentation,
        assistant::TOGGLE => {
            let is_on = assistant::is_on(s);
            settings::set(s, assistant::SETTING, Value::Boolean(!is_on));
            return Done::Did(Ok(()));
        }
        _ => return Done::NotMine(args),
    };
    let next = match s.view_modes.mode == mode {
        true => Mode::Normal,
        false => mode,
    };
    enter(s, next, tx);
    Done::Did(Ok(()))
}

/// The window is in the mode `mode` from now on.
pub fn enter(s: &mut State, mode: Mode, tx: &mut Tx) {
    let before = std::mem::replace(&mut s.view_modes.mode, mode);
    if before == mode {
        return;
    }
    if before == Mode::Normal {
        hide_the_windows(s, tx);
    }
    if mode == Mode::Normal {
        show_the_windows(s);
    }
    let is_full = s.view_modes.is_full.get();
    if mode.fills_the_screen() && !is_full {
        s.view_modes.has_filled = true;
        tx.set_full_screen(true);
    }
    if !mode.fills_the_screen() && std::mem::take(&mut s.view_modes.has_filled) {
        tx.set_full_screen(false);
    }
    s.view_modes.was_full = is_full;
    s.shell.sync_shown();
    s.bell.ring();
    tx.animated();
}

/// The tool windows that are shown go, and the focus goes to the text.
fn hide_the_windows(s: &mut State, tx: &mut Tx) {
    let places = &mut s.shell.places;
    let had_focus = matches!(places.focus(), Focus::ToolWindow(_));
    let mut hidden = Vec::new();
    hidden.extend(places.shown_in_places().map(str::to_owned));
    for dock in SIDES {
        places.hide_place(dock);
    }
    s.view_modes.hidden = hidden;
    if had_focus {
        shell::focus_editors(s, tx);
    }
}

/// The tool windows that the mode hid come back, each to a place where the person opened no other one since.
fn show_the_windows(s: &mut State) {
    for id in std::mem::take(&mut s.view_modes.hidden) {
        let places = &mut s.shell.places;
        let slot = places.slot_of(&id);
        if slot.is_some_and(|slot| !places.is_open(slot)) {
            places.show(&id, false);
        }
    }
}

/// The person took the window from the full screen with the buttons or the keys of the system: its mode ends too.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let is_over = assistant::poll(s, now);
    let is_full = s.view_modes.is_full.get();
    let was_full = std::mem::replace(&mut s.view_modes.was_full, is_full);
    if !(s.view_modes.mode.fills_the_screen() && was_full && !is_full) {
        return is_over;
    }
    s.view_modes.has_filled = false;
    enter(s, Mode::Normal, tx);
    true
}
