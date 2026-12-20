//! Windows, dock, tool windows and palettes on GPUI.

pub mod alive;
mod clipboard;
pub mod commands;
mod dock;
pub mod double_tap;
pub mod editor_area;
mod file_statuses;
mod find_action;
pub mod fonts;
pub mod icons;
pub mod key_contexts;
pub mod look;
mod main_window;
mod messages;
pub mod native_views;
pub mod navigation;
pub mod notification_cards;
pub mod operations;
mod per_window;
pub mod pick_lists;
mod plugin;
mod runtime;
pub mod search;
pub mod settings_window;
pub mod status_bar;
pub mod stripes;
mod themes;
pub mod title_bar;
pub mod tool_window_list;
mod tool_windows;
mod write_refusal;

pub use clipboard::{reveal_instead, reveal_path, serve_clipboard};
pub use file_statuses::{
    LIBRARIES, OUTSIDE_OPACITY, OUTSIDE_ROLE, Outside, outside_background, show_file_statuses,
};
pub use find_action::{ACTION_SHORTCUT_ID, FIND_ACTION_ID};
pub use main_window::{
    ContentTabState, KNOWN_WINDOWS, MAIN_WINDOW_ID, MainWindow, MainWindowServices, PlaceState,
    RESIZE_STEP, TreeState, main_window_in, main_window_options, open_main_window,
};
pub use messages::{
    MESSAGE_ID, Message, MessageKind, MessageRequests, Messages, cards_width, error_line, messages,
    not_used_title, show_messages,
};
pub use plugin::{
    COLLAPSE_ALL, EXPAND_SELECTED, EXPAND_SELECTED_STOPPED, FIND_ACTION, FOCUS_EDITOR,
    HIDE_ACTIVE_TOOL_WINDOW, HIDE_ALL_TOOL_WINDOWS, JUMP_TO_LAST_TOOL_WINDOW, MORE_TOOL_WINDOWS,
    MOVE_TO_NEXT_SPLIT, NEXT_SPLIT, NEXT_TAB, NEXT_TOOL_WINDOW_TAB, OPEN_KEYMAP_FILE,
    OPEN_SETTINGS, OPEN_SETTINGS_FILE, PREVIOUS_SPLIT, PREVIOUS_TAB, PREVIOUS_TOOL_WINDOW_TAB,
    SELECT_THEME, SHOW_BACKGROUND_OPERATIONS, SHOW_CUT, SHRINK_TOOL_WINDOW, SPLIT_AND_MOVE_DOWN,
    SPLIT_AND_MOVE_LEFT, SPLIT_AND_MOVE_RIGHT, SPLIT_AND_MOVE_UP, STRETCH_TOOL_WINDOW, plugin,
};
pub use runtime::GpuiRuntime;
pub use search::SearchServices;
pub use themes::{
    CARET_LINE_OPACITY, CodeFont, FONT_FAMILY_SETTING, FONT_SETTINGS, FONT_SIZE_SETTING,
    FONT_SIZE_STANDARD, FONT_SIZES, InstalledFonts, LINE_SPACING_SETTING, LINE_SPACING_STANDARD,
    LINE_SPACINGS, THEME_SETTING, TerminalColors, ThemeRoles, ThemeSource, VcsColors,
    code_line_height, follow_theme, follow_theme_in, role_color, vcs_color, with_installed_fonts,
};
pub use tool_windows::{
    ACTIONS_ID, BUSY_ID, DETAIL_ID, FIELD_PROBLEM_ID, FORM_SUBMIT_ID, KEPT_NODES, KeptTree,
    LIBRARY_ROOT_ID, OUTSIDE_ID, PLATE_ID, ROW_ICON_ID, TABLE_HEADER_ID, TITLE_ICON_ID,
    ToolWindowPanel, ToolWindowRequests, form_field_id, minimize_button_id, table_cell_id,
    table_column_id, tool_window_action_id, tool_window_element_id, tool_window_name_id,
    tool_window_title_id, tool_windows,
};
pub use tool_windows::{
    MENU_GROUP_LINE_ID, MENU_KEYS_ID, MenuLine, ShownItem, TOOL_WINDOW_MENU_ID,
    tool_window_menu_item_id,
};
pub use tool_windows::{content_tab_id, content_tabs_id};
/// What a tool window shows, read for the control API (docs/decisions/0107).
pub mod reading {
    pub use crate::tool_windows::{
        ReadCell, ReadColumn, ReadContent, ReadElement, ReadField, ReadFieldKind, ReadForm,
        ReadRefusal, ReadRequest, ReadRow, Reading, Shown, empty_text, icon_name,
    };
}
pub use write_refusal::{WRITE_REFUSAL_ID, follow_write_refusal};

// String resources of this crate (QA-4, docs/decisions/0005).
rust_i18n::i18n!("locales", fallback = "en");

/// Call after `gpui_kit::init`. What it binds is bound once for the process: the second project of a
/// process calls it too (UI-8).
pub fn init(cx: &mut gpui_kit::App) {
    struct Initialized;
    impl gpui_kit::Global for Initialized {}
    if cx.has_global::<Initialized>() {
        return;
    }
    cx.set_global(Initialized);
    fonts::load(cx);
    tool_windows::init(cx);
    search::init(cx);
}
