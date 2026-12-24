//! The bookmarks in the editors (N39, docs/decisions/0185). The commands are the ones of the plugin `bookmarks`, not of the
//! plugin `editor`: this part does them on the main thread.

use super::Part;
use crate::editor::bookmarks::{self, signs};

/// What the part keeps for the window.
pub use crate::editor::bookmarks::InWindow;

/// What the part keeps for the tab of a document: nothing, the bookmarks are the ones of the project.
#[derive(Default)]
pub struct InTab;

pub(super) const PART: Part = Part {
    name: "bookmarks",
    strings: include_str!("../../../locales/editor/bookmarks.en.toml"),
    run: |s, command, args, _| bookmarks::run(s, command, args),
    poll: |s, _, _| bookmarks::poll(s),
    closed: bookmarks::closed,
    overlay: |s, _| signs::view(s).into_iter().collect(),
    ..Part::NONE
};
