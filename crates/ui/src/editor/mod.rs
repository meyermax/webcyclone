//! The editors — the station R3 of stage R (RU-5, docs/decisions/0158): the tabs in the central island, the text of a
//! document of the layer of documents of the core (`docs/decisions/0024`), its highlighting, the numbers of its lines,
//! the caret, the selection, the input methods and undo of Rune.
//!
//! What R0 left here: the side of the editor that the layer of documents needs ([`editors`]), which refuses every edit
//! and save of an open document while no document is open, and the empty island. R3 replaces the inside of every
//! function; the signatures are the seams the root window and the project call.

use std::sync::Arc;

use rune::{Cx, El, KeyEvent, TextStyle, Tx, col, text};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{BoxFuture, commands::Argument, errors::ApiError},
    documents::{DiskChange, EditorEdits, Editors},
};

use crate::{
    bell::Bell,
    project::Project,
    window::{Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// The state of the editors of the window.
#[derive(Default)]
pub struct Editor {}

impl Editor {
    pub fn of(_project: &Project, _bell: &Bell) -> Self {
        Self {}
    }
}

/// The side of the editor of the layer of documents of a project: what the editor does with the documents it has open.
pub fn editors() -> Arc<dyn Editors> {
    Arc::new(NoEditors)
}

/// No document is open in an editor yet.
struct NoEditors;

impl Editors for NoEditors {
    fn edit(
        &self,
        edits: Vec<EditorEdits>,
        _on_disk: Vec<DiskChange>,
    ) -> BoxFuture<'static, Result<(), ApiError>> {
        let place = edits
            .first()
            .map(|edits| edits.path.clone())
            .unwrap_or_default();
        Box::pin(async move { not_open(&place) })
    }

    fn save(&self, names: Vec<String>) -> BoxFuture<'static, Result<(), ApiError>> {
        let place = names.first().cloned().unwrap_or_default();
        Box::pin(async move {
            if place.is_empty() {
                Ok(())
            } else {
                not_open(&place)
            }
        })
    }
}

fn not_open(path: &str) -> Result<(), ApiError> {
    Err(ErrorCode::DocumentsNotOpen.error(
        format!("document {path}"),
        "the document is not open in an editor",
        "an open document",
        "open the document first",
    ))
}

/// The scenes of the editors, for `--scene`.
pub const SCENES: &[Scene] = &[];

/// The content of the central island.
pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let look = &s.look;
    col().key("editors").w_full().h_full().center().child(
        text(t!("editor.empty").into_owned())
            .font(TextStyle::new(13., 400.))
            .color(look.muted()),
    )
}

pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}

pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the plugin `ui` of the editors (`ui.next-tab`, `ui.split-and-move-right`…).
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}
