//! The settings window.
use crate::window::{Done, Scene, State};
use rune::{Cx, El, Tx};
use webcyclone_core::api::commands::Argument;
mod fields;
mod keymap_page;
#[derive(Default)]
pub struct SettingsWindow {}
pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}
pub fn overlay(_s: &State, _cx: &mut Cx<State>) -> Option<El> {
    None
}
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}
pub const SCENES: &[Scene] = &[];
