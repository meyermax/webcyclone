//! The tool windows — the station R2 of stage R (RU-4, docs/decisions/0157): the service `tool-windows` that plugins
//! call (`service`, the same as in `main`), the content of a window in its place — tree, list, table, form, text, its
//! title with the actions of its plugin — and the host of the native views of the built-in plugins
//! (`webcyclone_view_api::NativeViews`, the terminal of R5 is the first).
//!
//! What R0 left here: the service, the native views of the plugins kept for R2, and a placeholder content that names
//! the window. R2 replaces the inside of every function; the signatures are the seams the root window and the shell
//! call.

mod service;

use rune::{Cx, El, KeyEvent, TextStyle, Tx, col, row, text};
use webcyclone_core::api::{commands::Argument, tool_windows::ToolWindow};
use webcyclone_view_api::NativeViews;

pub use service::{Move, Pending, Refresh, ToolWindowRequests, tool_windows};

use crate::{
    bell::Bell,
    look,
    project::Project,
    window::{Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// The state of the tool windows of the window.
#[derive(Default)]
pub struct ToolWindows {
    /// The factories of the views the built-in plugins draw themselves, by plugin (docs/decisions/0052).
    pub native_views: Vec<NativeViews>,
}

impl ToolWindows {
    pub fn of(_project: &Project, native_views: Vec<NativeViews>, _bell: &Bell) -> Self {
        Self { native_views }
    }
}

/// The scenes of the tool windows, for `--scene`.
pub const SCENES: &[Scene] = &[];

/// The content of the tool window `id` in its place, with its title.
pub fn content(s: &State, _cx: &mut Cx<State>, id: &str) -> El {
    let look = &s.look;
    let title = s
        .project
        .as_ref()
        .and_then(|project| {
            let entry = project.registry.find::<ToolWindow>(id)?;
            Some(
                project
                    .registry
                    .text(entry.plugin.as_str(), &entry.value.title_key, "en"),
            )
        })
        .unwrap_or_else(|| id.to_owned());
    col()
        .key(format!("tool-window-{id}"))
        .w_full()
        .h_full()
        .child(
            row()
                .key(format!("tool-window-title-{id}"))
                .h(34.)
                .px(12.)
                .center_y()
                .child(
                    text(title)
                        .font(TextStyle::new(look::ROW_HEIGHT * 0.54, 600.))
                        .color(look.text()),
                ),
        )
}

/// What plugins asked of the content of their windows: refreshes and selections (the moves are the shell's).
pub fn requests(_s: &mut State, _pending: Pending, _tx: &mut Tx) -> bool {
    false
}

pub fn poll(_s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    false
}

pub fn on_key(_s: &mut State, _event: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

/// The commands of the plugin `ui` of the tool windows (`ui.expand-selected`, `ui.collapse-all`, `ui.show-cut`…).
pub fn run(_s: &mut State, _command: &str, args: Vec<Argument>, _tx: &mut Tx) -> Done {
    Done::NotMine(args)
}
