//! The tests of the project in the editors (R13, docs/decisions/0204): the arrows before the tests of a text. The commands are
//! the ones of the plugin `tests`, not of the plugin `editor`: this part does them on the main thread.

use super::Part;
use crate::editor::test_runs;

/// What the part keeps for the window, and for the tab of a document.
pub use crate::editor::test_runs::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "tests",
    strings: include_str!("../../../locales/editor/tests.en.toml"),
    run: test_runs::run,
    poll: test_runs::poll,
    ..Part::NONE
};
