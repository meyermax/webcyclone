//! Find and Replace in the file (E13, E14, E34): what the search in [`crate::editor::find`] adds to the editors.

use webcyclone_core::api::manifest::Contribution;

use super::Part;
use crate::editor::{
    find::{self, Finding, Panel, history, view},
    plugin::language_command,
};

/// What the part keeps for the window.
pub type InWindow = Finding;

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The panel, once it was opened or something was searched for.
    pub panel: Option<Panel>,
}

pub(super) const PART: Part = Part {
    name: "find",
    strings: include_str!("../../../locales/editor/find.en.toml"),
    contributions,
    run: |s, command, _, tx| {
        if let Some(did) = crate::find_window::run(s, command, tx) {
            return Some(did);
        }
        // The switches and the history are the ones of Find in Files while its window is open.
        let there = crate::find_in_files::took(s, command).then_some(true);
        let did = there.or_else(|| find::run(&mut s.editor, command));
        did.map(|_| Ok(()))
    },
    key: |s, event, _| find::key_in_the_text(&mut s.editor, event),
    poll: |s, _, _| find::poll(s),
    came_to_the_front: find::came_to_the_front,
    edited: |tab, _| find::edited(tab),
    text_changed: |editor, id, _| find::text_changed(editor, id),
    bar: view::bar,
    highlights: view::matches,
    overlay: |s, _| {
        let lists = [history::overlay(s), crate::find_window::menu::overlay(s)];
        lists.into_iter().flatten().collect()
    },
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = find::COMMANDS.iter().chain(&crate::find_window::COMMANDS);
    commands
        .map(|(id, title, condition)| language_command(id, title, Some(condition)))
        .collect()
}
