//! The files beside the code: YAML, `.env`, SQL and others (L1, docs/decisions/0207).

use super::Part;
use crate::editor::{data, no_editor};

/// What the part keeps for the window.
pub use crate::editor::data::view::InWindow;

pub(super) const PART: Part = Part {
    name: "data",
    strings: include_str!("../../../locales/editor/data.en.toml"),
    contributions: || {
        let mut all = data::contributions();
        all.push(data::view::command());
        all
    },
    run: |s, command, _, _| {
        let is_done = (command == data::view::CHOOSE).then(|| data::view::choose(s))?;
        Some(is_done.then_some(()).ok_or_else(|| no_editor(command)))
    },
    poll: |s, _, tx| data::view::poll(s, tx),
    bar: data::view::bar,
    ..Part::NONE
};
