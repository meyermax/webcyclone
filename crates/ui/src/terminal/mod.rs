//! The terminal in the window — the station R5 of stage R (RU-7, docs/decisions/0160). The model of the terminal and its
//! view are the built-in plugin's (`crates/builtin/terminal`, the view on Rune in its module `views`): the window shows
//! it as the native content of the tool window Terminal through the host of R2 (`NativeView`: the view, its `poll`,
//! its commands, the waker of the window, the focus of its screen, the input method).
//!
//! What the window itself needs for the terminal is little, and none of it is in this module:
//!
//! - the keys: the screen of the view takes them first (Rune gives them to the focused element before the keymap), and
//!   leaves to the keymap of the window the ones with Cmd and the ones the IDE keeps over the terminal
//!   (`KEPT_BY_THE_IDE` of the plugin); the keymap sees the key context `terminal` of the tool window (R2, R4);
//! - a path in the output: Cmd+click runs the command `editor.open-file` of the editor (the seam of R3) by its id
//!   through the registry of the core;
//! - the clipboard: the view asks the core (`clipboard` of the host), the window answers (R1).
//!
//! So the functions the root calls do nothing; the scenes show the window of the terminal for `--scene`.

use rune::{KeyEvent, Tx};
use webcyclone_core::api::commands::Argument;

use crate::{
    bell::Bell,
    project::Project,
    window::{self, Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// The command of the plugin of the terminal that shows its window (`terminal.toggle`).
pub const TOGGLE: &str = "terminal.toggle";

/// The state of the terminal in the window.
#[derive(Default)]
pub struct Terminal {}

impl Terminal {
    pub fn of(_project: &Project, _bell: &Bell) -> Self {
        Self {}
    }
}

/// The scenes of the terminal, for `--scene`: its window shown, as the person shows it, in both themes. The shell
/// starts on the threads of the core: a picture of its output needs `--realtime` and `--at`.
pub const SCENES: &[Scene] = &[
    ("r5-terminal", |s| show(s, false)),
    ("r5-terminal-dark", |s| show(s, true)),
];

/// Shows the window of the terminal by its command, in the theme of the scene.
pub fn show(s: &mut State, dark: bool) {
    window::set_dark(s, dark);
    if let Some(project) = &s.project {
        // A build without the terminal has no such command: the scene shows the window without it.
        let _ = project
            .runner
            .execute_by_person(TOGGLE.into(), Vec::new());
    }
}

pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}

pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the window for the terminal: none of the plugin `ui` is the terminal's.
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}
