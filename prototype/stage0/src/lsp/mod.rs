//! TypeScript language server support for the stage 0 prototype: completion
//! (NAV-2) and go to definition (NAV-3) through `tsc --lsp --stdio`.
//!
//! Layers, bottom up:
//!
//! - [`framing`], [`rpc`]: `Content-Length` frames and JSON-RPC, no I/O.
//! - [`position`], [`uri`], [`sync`]: unit conversions at the client boundary
//!   (UTF-16 columns, `file://` URIs, `didChange` from editor edits).
//! - [`client`]: the server process, its pipes and the request table. Does
//!   not depend on GPUI.
//! - [`convert`]: server answers made fit for the editor's hooks.
//! - [`service`], [`providers`]: the GPUI side. One entity owns the client,
//!   keeps documents in sync, restarts a crashed server and serves the
//!   editor's `CompletionProvider` and `DefinitionProvider`.
//!
//! See `docs/plans/stage-0/report-lsp.md` for what was verified and how.

pub mod client;
pub mod convert;
pub mod framing;
pub mod position;
pub mod providers;
pub mod rpc;
pub mod service;
pub mod sync;
pub mod ts_server;
pub mod uri;

#[cfg(test)]
mod client_tests;
#[cfg(test)]
mod mock_server;
#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tsc_tests;
#[cfg(test)]
pub mod ui_tests;

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{EditorState, GoToDefinition, ShowCompletions};
use gpui_kit::{App, Entity, KeyBinding, Window};

/// Key context of the code editor in gpui-component 0.11.0
/// (`key_context("Input mode=editor")` in `gpui-base/src/input/editor/mod.rs`).
const EDITOR_CONTEXT: &str = "Input && mode == editor";

/// Binds completion and go to definition as WebStorm does on macOS. The
/// editor defines both actions and leaves them without keys.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-space", ShowCompletions, Some(EDITOR_CONTEXT)),
        KeyBinding::new("cmd-b", GoToDefinition, Some(EDITOR_CONTEXT)),
    ]);
}

/// Puts the caret of `editor` at a position sent by the language server
/// (column in UTF-16 units), scrolls it into view and focuses the editor.
pub fn reveal(
    editor: &Entity<EditorState>,
    position: lsp_types::Position,
    window: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |state, cx| {
        let offset = position::lsp_to_offset(state.text(), position);
        state.set_selected_range(offset..offset, cx);
        state.focus(window, cx);
    });
}

/// Makes a path absolute without touching the disk.
pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}
