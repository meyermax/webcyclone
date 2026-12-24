//! Several carets, the selection by the structure of the code and by columns, the moves of the caret (E10, E11, E12, E32,
//! E33, E42): what [`crate::editor::carets`] adds to the editors.

use webcyclone_core::api::manifest::Contribution;

use super::Part;
use crate::editor::{
    carets::{self, Memory, rectangle},
    plugin::language_command,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
pub type InTab = Memory;

pub(super) const PART: Part = Part {
    name: "carets",
    strings: include_str!("../../../locales/editor/carets.en.toml"),
    contributions,
    run: |s, command, _, tx| carets::run(s, command, tx).map(|_| Ok(())),
    key: |s, event, _| carets::key(s, event),
    press: |s, press, _| {
        if let Some(tab) = s.editor.front_mut() {
            rectangle::press(tab, press);
        }
        // The field drags: the rectangle follows it.
        false
    },
    poll: |s, _, tx| rectangle::follow(&mut s.editor, tx),
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = carets::COMMANDS.iter();
    commands
        .map(|(id, title, condition)| language_command(id, title, Some(condition)))
        .chain(carets::settings())
        .collect()
}
