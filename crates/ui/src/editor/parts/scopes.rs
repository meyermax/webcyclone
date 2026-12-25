//! Sets of files with a name (U50, docs/decisions/0193).

use super::Part;
use crate::scopes;

/// What the part keeps for the window.
pub use crate::scopes::InWindow;

pub(super) const PART: Part = Part {
    name: "scopes",
    strings: include_str!("../../../locales/editor/scopes.en.toml"),
    contributions: scopes::contributions,
    run: |s, command, _, _| scopes::run(s, command),
    poll: |s, _, _| scopes::poll(s),
    ..Part::NONE
};
