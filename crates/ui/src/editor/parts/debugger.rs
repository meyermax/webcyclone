//! The debugger in the editors (R7, R8, docs/decisions/0203): the breakpoints before the text and the line where a program
//! stands. The commands are the ones of the plugin `debugger`, not of the plugin `editor`: this part does them on the main
//! thread.

use super::Part;
use crate::editor::debugger;

/// What the part keeps for the window.
pub use crate::editor::debugger::InWindow;

/// What the part keeps for the tab of a document: nothing, the breakpoints are the ones of the project.
#[derive(Default)]
pub struct InTab;

pub(super) const PART: Part = Part {
    name: "debugger",
    strings: include_str!("../../../locales/editor/debugger.en.toml"),
    run: debugger::run,
    key: |s, event, _| debugger::quick::key(s, event),
    poll: |s, _, tx| debugger::poll(s, tx),
    overlay: |s, cx| {
        let list = debugger::list::view(s).into_iter();
        list.chain(debugger::complete::view(s, cx)).collect()
    },
    ..Part::NONE
};
