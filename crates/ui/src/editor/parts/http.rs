//! The files of requests to servers (R27, docs/decisions/0205).

use super::Part;
use crate::editor::http;

/// What the part keeps for the window and for the tab of a document.
pub use crate::editor::http::{InTab, InWindow};

pub(super) const PART: Part = Part {
    name: "http",
    strings: include_str!("../../../locales/editor/http.en.toml"),
    contributions: http::contributions,
    run: |s, command, _, tx| http::run(s, command, tx),
    poll: |s, _, tx| http::poll(s, tx),
    opened: http::read,
    text_changed: |editor, id, _| http::read(editor, id),
    bar: http::bar,
    highlights: http::highlights,
    ..Part::NONE
};
