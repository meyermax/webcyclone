//! The tabs of a bar: the menu of a tab, the ones that close together, the names of files that are called the same, the
//! pinned ones, the preview, the limit (E1–E3, E23–E25, E53).

use std::{collections::VecDeque, path::Path};

use rune::Tx;
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    manifest::Contribution,
    values::Value,
};

use super::Part;
use crate::{
    editor::{
        Editor,
        closing::{ask_to_close, close_together},
        front, no_editor, plugin,
        tabs::{menu, overlay, strip::Group},
    },
    window::State,
};

/// Every tab of the bar, the ones at a side of the tab in front, the ones whose files have no changes (ED-03, ED-04). They
/// have no keys, as in WebStorm.
pub const CLOSE_ALL_TABS: &str = "editor.close-all-tabs";
pub const CLOSE_TABS_TO_THE_LEFT: &str = "editor.close-tabs-to-the-left";
pub const CLOSE_TABS_TO_THE_RIGHT: &str = "editor.close-tabs-to-the-right";
pub const CLOSE_UNMODIFIED_TABS: &str = "editor.close-unmodified-tabs";

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The menu of a tab while it is open.
    pub open: Option<menu::Open>,
    /// The tabs of the ones that close together that the person is not asked about yet.
    pub(in crate::editor) to_ask: VecDeque<u64>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "tabs",
    strings: include_str!("../../../locales/editor/tabs.en.toml"),
    contributions,
    run,
    closed,
    overlay: |s, _| overlay::view(s).into_iter().collect(),
    ..Part::NONE
};

fn contributions() -> Vec<Contribution> {
    let commands = [
        (CLOSE_ALL_TABS, "editor.tab.commands.close_all"),
        (
            CLOSE_TABS_TO_THE_LEFT,
            "editor.tab.commands.close_to_the_left",
        ),
        (
            CLOSE_TABS_TO_THE_RIGHT,
            "editor.tab.commands.close_to_the_right",
        ),
        (
            CLOSE_UNMODIFIED_TABS,
            "editor.tab.commands.close_unmodified",
        ),
    ];
    let commands = commands.into_iter().map(|(id, title_key)| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            // In a tab of a document, or of a view such as a difference.
            condition: Some("editor || view".into()),
            parameters: Vec::new(),
        }
        .into()
    });
    commands.collect()
}

/// The menu of a tab goes with it.
fn closed(editor: &mut Editor, id: u64) {
    let open = &mut editor.parts.tabs.open;
    if open.as_ref().is_some_and(|open| open.of == id) {
        *open = None;
    }
}

fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let editor = &mut s.editor;
    match command {
        crate::plugin::NEXT_TAB => front::step(editor, 1),
        crate::plugin::PREVIOUS_TAB => front::step(editor, -1),
        plugin::CLOSE_TAB => match named(editor, args) {
            Some(id) => ask_to_close(editor, id),
            None => return Some(Err(no_editor(command))),
        },
        plugin::CLOSE_OTHER_TABS => close_together(editor, Group::Others, editor.front),
        CLOSE_ALL_TABS => close_together(editor, Group::All, editor.front),
        CLOSE_TABS_TO_THE_LEFT => close_together(editor, Group::ToTheLeft, editor.front),
        CLOSE_TABS_TO_THE_RIGHT => close_together(editor, Group::ToTheRight, editor.front),
        CLOSE_UNMODIFIED_TABS => close_together(editor, Group::Unmodified, editor.front),
        _ => return None,
    }
    Some(Ok(()))
}

/// The tab that the argument `path` names, of a document or of a view; the one in front without it.
fn named(editor: &Editor, args: &[Argument]) -> Option<u64> {
    let path = args
        .iter()
        .find_map(|argument| match (&*argument.name, &argument.value) {
            (plugin::PATH, Value::Text(path)) => Some(path),
            _ => None,
        });
    let Some(path) = path else {
        return editor.front;
    };
    let document = editor
        .tabs
        .iter()
        .find(|tab| tab.name == *path || tab.file == Path::new(path))
        .map(|tab| tab.id);
    let mut views = editor.views.iter();
    document.or_else(|| views.find(|tab| tab.name() == *path).map(|tab| tab.id))
}
