//! Windows, dock, tool windows and palettes on GPUI.

pub mod alive;
pub mod commands;
mod dock;
pub mod double_tap;
pub mod editor_area;
mod find_action;
pub mod icons;
pub mod key_contexts;
mod main_window;
mod messages;
pub mod navigation;
pub mod notification_cards;
mod plugin;
mod runtime;
pub mod search;
pub mod settings_window;
pub mod status_bar;
pub mod stripes;
mod themes;
mod tool_windows;

pub use find_action::{ACTION_SHORTCUT_ID, FIND_ACTION_ID};
pub use main_window::{
    MAIN_WINDOW_ID, MainWindow, MainWindowServices, RESIZE_STEP, open_main_window,
};
pub use messages::{MESSAGE_ID, Message, MessageKind, MessageRequests, Messages, messages};
pub use plugin::{
    FIND_ACTION, FOCUS_EDITOR, HIDE_ACTIVE_TOOL_WINDOW, HIDE_ALL_TOOL_WINDOWS,
    JUMP_TO_LAST_TOOL_WINDOW, MOVE_TO_NEXT_SPLIT, NEXT_SPLIT, NEXT_TAB, OPEN_KEYMAP_FILE,
    OPEN_SETTINGS, OPEN_SETTINGS_FILE, PREVIOUS_SPLIT, PREVIOUS_TAB, SELECT_THEME,
    SHRINK_TOOL_WINDOW, SPLIT_AND_MOVE_DOWN, SPLIT_AND_MOVE_LEFT, SPLIT_AND_MOVE_RIGHT,
    SPLIT_AND_MOVE_UP, STRETCH_TOOL_WINDOW, plugin,
};
pub use runtime::GpuiRuntime;
pub use search::{SearchServices, connect_search};
pub use themes::{THEME_SETTING, follow_theme};
pub use tool_windows::{
    DETAIL_ID, ToolWindowPanel, ToolWindowRequests, tool_window_element_id, tool_windows,
};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");

/// Call once, after `gpui_kit::init`.
pub fn init(cx: &mut gpui_kit::App) {
    tool_windows::init(cx);
    search::init(cx);
}
