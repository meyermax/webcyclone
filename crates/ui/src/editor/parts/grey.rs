//! Grey text behind the caret (L9, docs/decisions/0211).

use super::Part;
use crate::editor::grey;

/// What the part keeps for the window.
pub use crate::editor::grey::InWindow;

pub(super) const PART: Part = Part {
    name: "grey",
    strings: include_str!("../../../locales/editor/grey.en.toml"),
    contributions: grey::contributions,
    run: |s, command, _, _| grey::run(s, command),
    key: |s, event, _| grey::key(s, event),
    poll: grey::poll,
    text_changed: |editor, _, _| grey::text_changed(editor),
    ..Part::NONE
};
