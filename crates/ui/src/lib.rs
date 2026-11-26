//! Windows, dock, tool windows and palettes on GPUI.

pub mod commands;
mod dock;
pub mod double_tap;
mod find_action;
pub mod key_contexts;
mod main_window;
mod messages;
pub mod navigation;
mod plugin;
mod runtime;
pub mod search;
pub mod settings_window;
mod themes;
mod tool_windows;

pub use find_action::{ACTION_SHORTCUT_ID, FIND_ACTION_ID};
pub use main_window::{MAIN_WINDOW_ID, MainWindow, MainWindowServices, open_main_window};
pub use messages::{MESSAGE_ID, Message, MessageKind, MessageRequests, Messages, messages};
pub use plugin::{
    FIND_ACTION, OPEN_KEYMAP_FILE, OPEN_SETTINGS, OPEN_SETTINGS_FILE, SELECT_THEME, plugin,
};
pub use runtime::GpuiRuntime;
pub use search::{SearchServices, connect_search};
pub use themes::{THEME_SETTING, follow_theme};
pub use tool_windows::{ToolWindowPanel, ToolWindowRequests, tool_window_element_id, tool_windows};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");

/// Call once, after `gpui_kit::init`.
pub fn init(cx: &mut gpui_kit::App) {
    tool_windows::init(cx);
    search::init(cx);
}
