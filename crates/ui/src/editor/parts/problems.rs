//! The part `problems` of the editors (docs/decisions/0175, 0184): the window Problems and what a person does with one of
//! them.

use super::Part;
use crate::editor::{
    language::ask::Questions,
    problems::{self, fixes},
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The problem of the window Problems whose fixes are shown once its file is there.
    pub(in crate::editor) to_fix: Option<fixes::ToFix>,
    /// The fixes of the problem whose hint is shown, and the questions about them.
    pub(in crate::editor) hint: Option<fixes::Hint>,
    pub(in crate::editor) questions: Option<Questions<fixes::Known>>,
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
    asked_for: fixes::asked_for,
    ..Part::NONE
};
