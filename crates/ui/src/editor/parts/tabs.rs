//! The tabs of a bar: the menu of a tab, the ones that close together, the names of files that are called the same, the
//! pinned ones, the preview, the limit (E1–E3, E23–E25, E53).

use std::path::Path;

use rune::Tx;
use webcyclone_core::api::{commands::Argument, errors::ApiError, values::Value};

use super::Part;
use crate::{
    editor::{Editor, closing::ask_to_close, front, no_editor, plugin},
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {}

pub(super) const PART: Part = Part {
    name: "tabs",
    strings: include_str!("../../../locales/editor/tabs.en.toml"),
    run,
    ..Part::NONE
};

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
        plugin::CLOSE_OTHER_TABS => {
            let mut others = editor.order();
            others.retain(|id| Some(*id) != editor.front);
            for id in others {
                ask_to_close(editor, id);
            }
        }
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
