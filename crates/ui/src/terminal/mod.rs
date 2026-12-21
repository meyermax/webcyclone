//! The terminal in the window — the station R5 of stage R (RU-7, docs/decisions/0160). The model of the terminal and its
//! view are the built-in plugin's (`crates/builtin/terminal`, the view on Rune in its module `views`): the window shows
//! it as the native content of the tool window Terminal through the host of R2. What the window itself needs for the
//! terminal — keys it keeps from the terminal, links to files opened in the editor of R3 — is here.
//!
//! What R0 left here: nothing. R5 replaces the inside of every function; the signatures are the seams the root window
//! calls.

use rune::{KeyEvent, Tx};
use webcyclone_core::api::commands::Argument;

use crate::{
    bell::Bell,
    project::Project,
    window::{Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// The state of the terminal in the window.
#[derive(Default)]
pub struct Terminal {}

impl Terminal {
    pub fn of(_project: &Project, _bell: &Bell) -> Self {
        Self {}
    }
}

/// The scenes of the terminal, for `--scene`.
pub const SCENES: &[Scene] = &[];

pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}

pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the window for the terminal.
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}
