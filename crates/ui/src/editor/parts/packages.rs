//! The latest versions of the packages of the project (N29, docs/decisions/0186).

use super::Part;
use crate::editor::language::package::latest;

/// What the part keeps for the window.
pub use crate::editor::language::package::latest::InWindow;

pub(super) const PART: Part = Part {
    name: "packages",
    strings: include_str!("../../../locales/editor/packages.en.toml"),
    contributions: latest::contributions,
    poll: |s, _, _| {
        latest::poll(s);
        false
    },
    ..Part::NONE
};
