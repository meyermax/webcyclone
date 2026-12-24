//! A file or a directory dragged onto a directory of the window Project (N17, UI-61, docs/decisions/0187): the dialog Move
//! with that directory in its field; when the setting says what happens to the imports, the move itself.
//!
//! The windows of the program share a drag (`rune::App`), so what is dragged says which project it is of, and no other
//! window takes it.

use rune::{DragPayload, El, PayloadHover, PointerEvent, Tx, el};

use super::{
    asked,
    paths::{directory, last},
};
use crate::window::State;

/// The window of the built-in plugin `project-tree`: the other windows show paths that are not to be moved.
const PROJECT_WINDOW: &str = "project-tree.project";

/// The mark of the directory that takes what is dragged.
pub const TARGET_KEY: &str = "tree-drop-target";
const TINT: f32 = 0.16;

/// What is dragged.
struct Dragged {
    window: String,
    path: String,
}

/// Where a file or a directory goes when it is dropped on a directory: not where it is already, and a directory not into
/// itself.
fn goes(path: &str, to: &str) -> Option<String> {
    let is_itself = to == path
        || to
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with('/'));
    if path.is_empty() || is_itself || directory(path) == to {
        return None;
    }
    Some(match to {
        "" => last(path).to_owned(),
        to => format!("{to}/{}", last(path)),
    })
}

/// The new path and the old one, when what is dragged is of this window and can go into the directory.
fn dropped(s: &State, payload: &DragPayload, to: &str) -> Option<(String, String)> {
    let dragged = payload.downcast_ref::<Dragged>()?;
    let is_here = dragged.window == s.projects.key;
    let new = is_here.then(|| goes(&dragged.path, to)).flatten()?;
    Some((dragged.path.clone(), new))
}

/// The row of a tool window with what a drag does to it: a path of the window Project can be dragged, a directory there
/// takes it.
pub fn row(s: &State, window: &str, path: Option<&str>, is_directory: bool, row: El) -> El {
    let Some(path) = path.filter(|_| window == PROJECT_WINDOW) else {
        return row;
    };
    let row = match path {
        "" => row, // the root of the project
        path => row
            .drag_payload(Dragged {
                window: s.projects.key.clone(),
                path: path.to_owned(),
            })
            .drag_preview_label(last(path).to_owned()),
    };
    if !is_directory {
        return row;
    }
    let (accepts, hovered, taken) = (path.to_owned(), path.to_owned(), path.to_owned());
    let row = row
        .accepts_payload(move |s: &State, payload| dropped(s, payload, &accepts).is_some())
        .on_payload_hover(move |s: &mut State, hover: &PayloadHover, _tx: &mut Tx| {
            let over = &mut s.editor.parts.refactor.drop_target;
            if hover.over() {
                *over = Some(hovered.clone());
            } else if over.as_ref() == Some(&hovered) {
                // The directory the pointer came to may have said so already.
                *over = None;
            }
        })
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, _at: PointerEvent, _tx: &mut Tx| {
                s.editor.parts.refactor.drop_target = None;
                if let Some((from, to)) = dropped(s, payload, &taken) {
                    asked::drop_into(&mut s.editor, &from, &to);
                }
            },
        );
    if s.editor.parts.refactor.drop_target.as_deref() != Some(path) {
        return row;
    }
    row.child(
        el().key(TARGET_KEY)
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(s.look.accent().alpha(TINT))
            .a11y_hidden(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-61: what is dropped where it is, or into itself, does not go anywhere.
    #[test]
    fn n17_what_is_dropped_goes_into_the_directory() {
        for (path, to, expected) in [
            ("src/a.ts", "lib", Some("lib/a.ts")),
            ("src/a.ts", "", Some("a.ts")),
            ("src/a.ts", "src", None),
            ("a.ts", "", None),
            ("src", "src", None),
            ("src", "src/deep", None),
            ("src", "src2", Some("src2/src")),
            ("", "lib", None),
        ] {
            assert_eq!(goes(path, to).as_deref(), expected, "{path} on {to:?}");
        }
    }
}
