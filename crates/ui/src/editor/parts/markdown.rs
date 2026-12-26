//! The preview of a Markdown text (L5, docs/decisions/0208) and its editing (L27).

use super::Part;
use crate::editor::markdown;

/// What the part keeps for the window.
pub type InWindow = markdown::Window;

/// What the part keeps for the tab of a document.
pub type InTab = markdown::Preview;

pub(super) const PART: Part = Part {
    name: "markdown",
    strings: include_str!("../../../locales/editor/markdown.en.toml"),
    contributions: markdown::contributions,
    run: |s, command, _, tx| markdown::run(s, command, tx),
    key: markdown::edit::commands::on_key,
    came_to_the_front: markdown::came_to_the_front,
    on_the_text: |s, cx| {
        let mut over = markdown::edit::handles::overlay(s, cx);
        over.extend(markdown::edit::toolbar::overlay(s, cx));
        over
    },
    ..Part::NONE
};
