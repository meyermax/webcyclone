//! The part `problems` of the editors (docs/decisions/0175, 0184): the window Problems and what a person does with one of
//! them.

use super::Part;
use crate::editor::{
    language::ask::Questions,
    problems::{self, bulb, fixes, intentions},
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The problem of the window Problems whose fixes are shown once its file is there.
    pub(in crate::editor) to_fix: Option<fixes::ToFix>,
    /// The fixes of the problem whose hint is shown, and the questions about them.
    pub(in crate::editor) hint: Option<fixes::Hint>,
    pub(in crate::editor) questions: Option<Questions<fixes::Known>>,
    /// The bulb beside the line of the caret, and the questions about it.
    pub(in crate::editor) bulb: Option<bulb::Bulb>,
    pub(in crate::editor) bulbs: Option<Questions<Option<bulb::Can>>>,
    /// The questions about what the rows of the list of actions change.
    pub(in crate::editor) previews: Option<Questions<Vec<intentions::Line>>>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "problems",
    strings: include_str!("../../../locales/editor/problems.en.toml"),
    contributions: fixes::contributions,
    run: fixes::run,
    poll: |s, now, tx| {
        problems::follow_the_front(&s.editor);
        fixes::poll(s, now, tx)
    },
    key: |s, event, _| intentions::key(s, event),
    asked_for: fixes::asked_for,
    ..Part::NONE
};
