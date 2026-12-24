//! What the tool window Find shows (N6, N9, NAV-3, UI-21, docs/decisions/0033, 0145, 0182): the places that Find Usages
//! or Find in Files found, by files. The window is a tree of the plugin `editor`
//! ([`crate::editor::language::windows`]): the nodes are made here, on the threads of the core, out of [`Found`]. Here
//! is too the search that Find in Files handed over and that goes on for the tool window ([`FindWindow`]).

pub mod found;

use rune::Tx;

pub use found::{Found, Place, Progress, What};

use crate::{
    find_in_files::live::{self, Asked, Live},
    window::State,
};

/// So many lines the tool window has of a search in files at most.
pub const LIMIT: u32 = 10_000;

/// What the window of the project keeps for the tool window Find.
#[derive(Default)]
pub struct FindWindow {
    /// The search in files whose lines come to the tool window.
    live: Option<Live>,
}

/// Shows the lines of Find in Files with the focus in the tool window. Without `found` they are looked for from the
/// beginning: the window shows them as they come.
pub fn show_lines(s: &mut State, asked: Asked, found: Option<live::Found>) {
    let Some(project) = &s.project else {
        return;
    };
    let Some(shared) = project.language.shared() else {
        return;
    };
    let query = asked.query.clone();
    s.find_window.live = None;
    let found = found.unwrap_or_else(|| {
        let mut live = Live::default();
        live.start(asked, LIMIT, project, &s.bell);
        let found = live.shown().clone();
        s.find_window.live = Some(live);
        found
    });
    shared.show_found(Found::of_lines(query, &found));
}

/// The lines that came since the last frame go to the tool window.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(live) = &mut s.find_window.live else {
        return false;
    };
    let changed = live.drain(now);
    if let Some(until) = live.waits_until() {
        tx.wake_at(until);
    }
    let Some(asked) = live.asked().filter(|_| changed) else {
        return false;
    };
    let found = Found::of_lines(asked.query.clone(), live.shown());
    let has_ended = live.has_ended();
    if let Some(shared) = s.project.as_ref().and_then(|it| it.language.shared())
        && !shared.update_found(found)
    {
        // Another search took its place.
        s.find_window.live = None;
    }
    if has_ended {
        s.find_window.live = None;
    }
    // The tree asks for its nodes: nothing else is drawn anew.
    false
}
