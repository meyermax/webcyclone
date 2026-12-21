//! Commands, keys and palettes — the station R4 of stage R (RU-6, docs/decisions/0159): the keys of the keymap of the
//! core run its commands in the window, double Shift; Find Action, Search Everywhere, Recent Files, More Tool Windows
//! and the lists of choices of plugins as frosted glass over the window.
//!
//! What R0 left here: nothing is shown and no key is taken. R4 replaces the inside of every function; the signatures
//! are the seams the root window calls.

use rune::{Cx, El, KeyEvent, Tx};
use webcyclone_core::{PickRequest, api::commands::Argument};

use crate::{
    bell::Bell,
    project::Project,
    window::{Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// The state of the palettes of the window.
#[derive(Default)]
pub struct Palettes {
    /// The lists of choices and prompts plugins asked for that no palette shows yet.
    pub waiting: Vec<PickRequest>,
}

impl Palettes {
    pub fn of(_project: &Project, _bell: &Bell) -> Self {
        Self::default()
    }
}

/// The scenes of the palettes, for `--scene`.
pub const SCENES: &[Scene] = &[];

/// The palette over the window, if one is open.
pub fn overlay(_s: &State, _cx: &mut Cx<State>) -> Option<El> {
    None
}

/// Lists of choices and prompts of plugins (`pick-lists`, `dialogs`).
pub fn pick_lists(s: &mut State, requests: Vec<PickRequest>, _tx: &mut Tx) -> bool {
    s.palettes.waiting.extend(requests);
    false
}

pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}

/// The first to see a key that the focused element did not take: the keymap of the core.
pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the plugin `ui` of the palettes (`ui.find-action`, `ui.search-everywhere`, `ui.more-tool-windows`…).
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}
