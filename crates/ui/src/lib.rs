//! Windows, dock, tool windows and palettes on GPUI.

pub mod commands;
mod main_window;

pub use main_window::{MAIN_WINDOW_ID, MainWindow, open_main_window};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");
