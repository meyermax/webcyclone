//! The window of a project on Rune (stage R, docs/decisions/0155): the core put together without GPUI ([`project`]), the
//! window ([`window`]) and the modules of the stations of stage R — the shell ([`shell`], R1), the tool windows
//! ([`tool_windows`], R2), the editors ([`editor`], R3), the commands, keys and palettes ([`palettes`], R4), the
//! terminal ([`terminal`], R5). The parts every station shares: the theme ([`theme`]), the sizes ([`look`]), the way
//! the core reaches the window ([`bell`]), the plugin `ui` ([`plugin`]), the messages, the runner of commands, and the
//! headless test kit (`testing`, the feature `testing`).

#![forbid(unsafe_code)]

pub mod abbreviations;
pub mod agent_questions;
pub mod assign_keys;
pub mod bell;
pub mod code_preview;
pub mod color_schemes;
pub mod commands;
pub mod consents;
mod dialog;
pub mod editor;
pub mod external_tools;
pub mod file_templates;
pub mod find_in_files;
pub mod find_window;
pub mod fonts;
pub mod icons;
pub mod jobs;
pub mod key_contexts;
mod keymap;
pub mod leaving;
pub mod local_history;
pub mod look;
pub mod menus;
pub mod messages;
pub mod navigation;
pub mod navigation_bar;
pub mod own_menus;
pub mod palettes;
pub mod plugin;
pub mod program;
pub mod project;
pub mod projects;
pub mod questions;
mod remedy;
pub mod runtime;
pub mod schemes;
pub mod scopes;
pub mod scratches;
pub mod scroll_bars;
pub mod seen;
pub mod settings_window;
pub mod shell;
pub mod show_usages;
pub mod surface;
pub mod switcher;
pub mod terminal;
pub mod theme;
pub mod tool_windows;
pub mod view_modes;
mod whose;
pub mod window;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

#[cfg(test)]
mod rune_copy;
/// What a tool window shows, read for the control API (docs/decisions/0107).
pub mod reading {
    pub use crate::tool_windows::reading::*;
}

pub use project::{Project, Requests, Startup};
pub use window::{State, app};

// The components of Rune: the stations build their surfaces with them (docs/decisions/0155).
use rune_kit as _;

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");

/// The name of the application, for a window without a project.
pub fn t_app_name() -> String {
    rust_i18n::t!("application.name").into_owned()
}
