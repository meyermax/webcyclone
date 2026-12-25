//! Files and directories dragged out of the window Project (N17, UI-61, docs/decisions/0187; U11, 0189). Onto a directory:
//! the dialog Move with that directory in its field; when the setting says what happens to the imports, the move itself;
//! with Option, Ctrl on the other systems, a copy. Onto an editor: the files open there. The terminal takes their paths
//! ([`paths`]). Out of the window: the files themselves, for the file manager and the other programs; what they drop onto
//! a directory is copied into it (U33).
//!
//! The windows of the program share a drag (`rune::App`), so what is dragged says which project it is of, and no other
//! window takes it.

use std::path::PathBuf;

use rune::{DragItem, DragPayload, El, Mods, PayloadHover, PointerEvent, Tx, el};
use rust_i18n::t;
use webcyclone_core::api::commands::Argument;

use super::{
    asked,
    paths::{directory, last},
};
use crate::{
    editor::{
        Editor, bring_to_front,
        files::outside,
        plugin::{OPEN_FILE, PATH},
        splits::layout::GroupId,
        tabs,
    },
    tool_windows,
    window::State,
};

/// The window of the built-in plugin `project-tree`: the other windows show paths that are not to be moved.
const PROJECT_WINDOW: &str = "project-tree.project";

/// The mark of the directory that takes what is dragged.
pub const TARGET_KEY: &str = "tree-drop-target";
const TINT: f32 = 0.16;
/// How long the pointer is over a collapsed directory before it expands, in seconds.
const OPENS_AFTER: f64 = 0.7;

/// What is dragged.
struct Dragged {
    window: String,
    /// The rows from the top down.
    paths: Vec<String>,
    /// The ones of them that an editor can open.
    files: Vec<String>,
}

/// What the pointer is over with something that can go there.
pub struct Aim {
    /// The path of the row.
    row: String,
    /// The directory that takes it: the row, or the one the file of the row is in.
    directory: String,
    /// Since when, from the first frame after it.
    since: Option<f64>,
    has_opened: bool,
}

/// Where a file or a directory goes when it is dropped on a directory: not where it is already, and a directory not into
/// itself.
fn goes(path: &str, to: &str) -> Option<String> {
    if path.is_empty() || is_inside(to, path) || directory(path) == to {
        return None;
    }
    Some(match to {
        "" => last(path).to_owned(),
        to => format!("{to}/{}", last(path)),
    })
}

fn is_inside(path: &str, of: &str) -> bool {
    let rest = path.strip_prefix(of);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The ones that go into the directory; the ones that are there already stay. Nothing goes when a directory would go into
/// itself.
fn all_that_go(paths: &[String], to: &str) -> Vec<String> {
    if paths.iter().any(|path| is_inside(to, path)) {
        return Vec::new();
    }
    let go = paths.iter().filter(|path| goes(path, to).is_some());
    go.cloned().collect()
}

/// What is dragged, when it is of this window.
fn of_this_window<'a>(s: &State, payload: &'a DragPayload) -> Option<&'a Dragged> {
    let dragged = payload.downcast_ref::<Dragged>()?;
    (dragged.window == s.projects.key).then_some(dragged)
}

/// The files that are dragged, for the places that take their paths, such as the terminal (UI-152): the rows of the window
/// Project, or the file of a tab where a tab is not moved to. Empty when it is something else.
pub fn paths(s: &State, payload: &DragPayload, takes_tabs: bool) -> Vec<PathBuf> {
    match of_this_window(s, payload) {
        Some(dragged) => on_the_disk(s, &dragged.paths),
        None if takes_tabs => tabs::drag::file(s, payload).into_iter().collect(),
        None => Vec::new(),
    }
}

fn on_the_disk(s: &State, paths: &[String]) -> Vec<PathBuf> {
    let Some(link) = &s.editor.link else {
        return Vec::new();
    };
    let paths = paths.iter();
    paths
        .filter_map(|path| link.paths.resolve(path).ok())
        .collect()
}

/// The files an editor can open.
pub(in crate::editor) fn files<'a>(s: &State, payload: &'a DragPayload) -> Option<&'a [String]> {
    let files = of_this_window(s, payload)?.files.as_slice();
    (!files.is_empty()).then_some(files)
}

fn dropped(s: &State, payload: &DragPayload, to: &str) -> Vec<String> {
    let dragged = of_this_window(s, payload);
    dragged.map_or_else(Vec::new, |dragged| all_that_go(&dragged.paths, to))
}

/// The files open in a split, in their order, and the last one is in front.
pub(in crate::editor) fn open_in(editor: &mut Editor, files: &[String], split: GroupId) {
    let group = editor.parts.splits.layout().group(split);
    // The person works there from now on. A split without tabs is the only one.
    if let Some(front) = group.and_then(|group| group.front()) {
        bring_to_front(editor, front);
    }
    let files = files.iter();
    let files = files.map(|file| vec![Argument::new(PATH, file.as_str())]);
    asked::run_in_turn(editor, OPEN_FILE, files.collect());
}

/// Whether what is dropped with these keys is copied.
fn copies(mods: Mods) -> bool {
    match cfg!(target_os = "macos") {
        true => mods.alt,
        false => mods.ctrl,
    }
}

/// What a row of a tool window is for a drag.
pub struct Row<'a> {
    pub window: &'a str,
    /// The id of its node.
    pub id: &'a str,
    pub path: Option<&'a str>,
    pub is_directory: bool,
    /// How many rows go with it, itself among them (U10).
    pub count: usize,
}

/// The row with what a drag does to it: a path of the window Project can be dragged, alone or with the others that are
/// selected, and takes what is dragged into its directory.
pub fn row(s: &State, of: &Row<'_>, row: El) -> El {
    let Some(path) = of.path.filter(|_| of.window == PROJECT_WINDOW) else {
        return row;
    };
    let row = match path {
        "" => row, // the root of the project
        path => {
            let (id, taken) = (of.id.to_owned(), of.id.to_owned());
            let row = row
                .on_drag_payload(move |s: &State| dragged_with(s, &id))
                // When the pointer leaves the window.
                .drag_out(move |s: &State| {
                    let files = on_the_disk(s, &rows_with(s, &taken).0);
                    let item = files
                        .iter()
                        .fold(DragItem::new(), |item, file| item.file(file));
                    (!files.is_empty()).then_some(item)
                });
            match of.count {
                0 | 1 => row.drag_preview_label(last(path).to_owned()),
                count => {
                    let label = t!("editor.refactor.drag.several", count = count);
                    row.drag_preview_label(label.into_owned())
                }
            }
        }
    };
    let to = match of.is_directory {
        true => path,
        false => directory(path),
    };
    let (accepts, taken) = (to.to_owned(), to.to_owned());
    let (hovered, directory) = (path.to_owned(), to.to_owned());
    let (from_outside, goes_to) = (path.to_owned(), to.to_owned());
    let into = to.to_owned();
    let row = row
        .on_drop_files(move |s: &mut State, files: &[PathBuf], _tx: &mut Tx| {
            s.editor.parts.refactor.aim = None;
            outside::bring_in(s, files.to_vec(), into.clone());
        })
        .on_drop_hover(move |s: &mut State, over, _tx: &mut Tx| {
            hover(s, &from_outside, &goes_to, over);
        })
        .accepts_payload(move |s: &State, payload| !dropped(s, payload, &accepts).is_empty())
        .on_payload_hover(move |s: &mut State, hover: &PayloadHover, _tx: &mut Tx| {
            self::hover(s, &hovered, &directory, hover.over());
        })
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, _at: PointerEvent, tx: &mut Tx| {
                s.editor.parts.refactor.aim = None;
                let names = dropped(s, payload, &taken);
                match copies(tx.mods()) {
                    true => asked::copy_into(&mut s.editor, &names, &taken),
                    false => asked::drop_into(&mut s.editor, &names, &taken),
                }
            },
        );
    let aim = s.editor.parts.refactor.aim.as_ref();
    if !of.is_directory || aim.is_none_or(|aim| aim.directory != path) {
        return row;
    }
    row.child(
        el().key(TARGET_KEY)
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(s.look.accent().alpha(TINT))
            .a11y_hidden(),
    )
}

/// The pointer came to a row with something for its directory, or left it.
fn hover(s: &mut State, row: &str, directory: &str, is_over: bool) {
    let aim = &mut s.editor.parts.refactor.aim;
    let was_here = aim.as_ref().is_some_and(|aim| aim.row == row);
    if is_over && !was_here {
        *aim = Some(Aim {
            row: row.to_owned(),
            directory: directory.to_owned(),
            since: None,
            has_opened: false,
        });
    } else if !is_over && was_here {
        // The row the pointer came to may have said so already.
        *aim = None;
    }
}

/// The place of the rows of a tool window: below the ones of the window Project, the root of the project takes the files of
/// other programs (U33).
pub fn below(window: &str, view: El) -> El {
    match window == PROJECT_WINDOW {
        true => view.on_drop_files(|s: &mut State, files: &[PathBuf], _tx: &mut Tx| {
            outside::bring_in(s, files.to_vec(), String::new());
        }),
        false => view,
    }
}

/// The row that the pointer took, or all the selected ones when it is one of them: all of them, and the files among them.
fn rows_with(s: &State, id: &str) -> (Vec<String>, Vec<String>) {
    let rows = s.tool_windows.dragged_with(PROJECT_WINDOW, id);
    let rows = rows.into_iter().filter(|(path, _)| !path.is_empty());
    let rows: Vec<(String, bool)> = rows.collect();
    let files = rows.iter().filter(|(_, is_directory)| !is_directory);
    let files = files.map(|(path, _)| path.clone()).collect();
    (rows.into_iter().map(|(path, _)| path).collect(), files)
}

fn dragged_with(s: &State, id: &str) -> Option<DragPayload> {
    let (paths, files) = rows_with(s, id);
    (!paths.is_empty()).then(|| {
        DragPayload::new(Dragged {
            window: s.projects.key.clone(),
            paths,
            files,
        })
    })
}

/// The start of a frame: a collapsed directory expands when the pointer stays over it, so that what is dragged can go
/// deeper. Whether one did.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let aim = s.editor.parts.refactor.aim.as_mut();
    let Some(aim) = aim.filter(|aim| aim.row == aim.directory && !aim.has_opened) else {
        return false;
    };
    let opens_at = *aim.since.get_or_insert(now) + OPENS_AFTER;
    if now < opens_at {
        tx.wake_at(opens_at);
        return false;
    }
    aim.has_opened = true;
    let directory = aim.directory.clone();
    tool_windows::expand(s, PROJECT_WINDOW, &directory)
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

    /// U11: of several, the ones that are in the directory already stay there; a directory never goes into itself, nor
    /// does anything go with it then.
    #[test]
    fn u11_what_goes_of_several() {
        let paths =
            |names: &[&str]| -> Vec<String> { names.iter().map(ToString::to_string).collect() };
        let dragged = paths(&["src/a.ts", "lib/b.ts", "lib/deep"]);
        assert_eq!(all_that_go(&dragged, ""), dragged);
        assert_eq!(all_that_go(&dragged, "lib"), paths(&["src/a.ts"]));
        assert_eq!(all_that_go(&dragged, "lib/deep"), [""; 0]);
        assert_eq!(all_that_go(&dragged, "lib/deep/er"), [""; 0]);
        assert_eq!(all_that_go(&dragged, "lib/deeper"), dragged);
    }
}
