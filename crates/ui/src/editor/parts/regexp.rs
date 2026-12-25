//! Regular expressions: their colors, what is wrong in them, the card where they are tried (L29, docs/decisions/0210).

use super::Part;
use crate::editor::regexp::{self, CHECK, EXPLAIN, card};

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::regexp::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "regexp",
    strings: include_str!("../../../locales/editor/regexp.en.toml"),
    contributions: regexp::contributions,
    run: |s, command, _, _| {
        let explains = match command {
            CHECK => false,
            EXPLAIN => true,
            _ => return None,
        };
        regexp::open(s, explains);
        Some(Ok(()))
    },
    poll: |s, _, _| regexp::poll(s),
    edited: regexp::edited,
    closed: |editor, _| card::close(editor),
    came_to_the_front: |editor, _| card::close(editor),
    decorations: regexp::decorations,
    overlay: |s, _| card::view(s).into_iter().collect(),
    ..Part::NONE
};
