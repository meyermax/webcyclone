//! The application put together: startup, the seams between its parts, Find Action, the acceptance
//! scenario of stage 1.

mod after_quit;
mod benchmark;
mod documents;
mod double_tap;
mod editor_actions;
mod editor_splits;
mod find_action;
mod interface;
mod keyboard;
mod keymap;
mod menu;
mod native_views;
mod navigation;
mod played_shells;
mod project_switcher;
mod project_windows;
mod projects;
mod refused;
mod sample_vcs;
mod scenario;
mod seams;
mod search;
mod settings_window;
mod splits;
mod startup;
mod startup_report;
mod structure;
mod support;
#[cfg(feature = "builtin-terminal")]
mod terminal;
mod trust;
mod vcs;

// The sample of a built-in plugin with native views: next to the other samples of the plugin API.
#[path = "../plugin_api/pad/mod.rs"]
mod pad;
