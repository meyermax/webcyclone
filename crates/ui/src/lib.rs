//! Windows, dock, tool windows and palettes on GPUI.

pub mod commands;
pub mod key_contexts;
mod main_window;
mod plugin;
mod runtime;
mod themes;
mod tool_windows;

pub use main_window::{MAIN_WINDOW_ID, MainWindow, MainWindowServices, open_main_window};
pub use plugin::{SELECT_THEME, plugin};
pub use runtime::GpuiRuntime;
pub use themes::{MemoryThemeSetting, THEME_SETTING, ThemeChanges, ThemeSetting, follow_theme};
pub use tool_windows::{ToolWindowPanel, ToolWindowRequests, tool_window_element_id, tool_windows};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");

/// Call once, after `gpui_kit::init`.
pub fn init(cx: &mut gpui_kit::App) {
    tool_windows::init(cx);
}
