//! Tool windows: the service plugins call and the panels with what the plugins contribute.

mod elements;
mod form;
mod load;
pub(crate) mod panel;
mod service;
mod table;

pub use elements::KeptTree;
pub(crate) use elements::UNFOLD_LIMIT;
pub use panel::KEPT_NODES;
pub use panel::{
    ACTIONS_ID, BUSY_ID, DETAIL_ID, FIELD_PROBLEM_ID, FORM_SUBMIT_ID, LIBRARY_ROOT_ID, OUTSIDE_ID,
    PLATE_ID, ROW_ICON_ID, ReadCell, ReadColumn, ReadContent, ReadElement, ReadField,
    ReadFieldKind, ReadForm, ReadRefusal, ReadRequest, ReadRow, Reading, Shown, TABLE_HEADER_ID,
    TITLE_ICON_ID, ToolWindowPanel, empty_text, form_field_id, icon_name, minimize_button_id,
    table_cell_id, table_column_id, tool_window_action_id, tool_window_element_id,
    tool_window_name_id, tool_window_title_id,
};
pub use panel::{
    MENU_GROUP_LINE_ID, MENU_KEYS_ID, MenuLine, ShownItem, TOOL_WINDOW_MENU_ID,
    tool_window_menu_item_id,
};
pub(crate) use panel::{UnfoldStopped, failed, init, no_view};
pub use panel::{content_tab_id, content_tabs_id};
pub(crate) use service::{Move, Pending};
pub use service::{ToolWindowRequests, tool_windows};

/// The file or the directory of the project that Cut of the window Project took, until Paste moves it or Copy takes
/// another (UI-23, docs/decisions/0147): the rows of the trees with its path are muted, in every tool window of the
/// window. `ui.show-cut` sets it; the empty path is none.
pub(crate) struct CutPath(gpui_kit::SharedString);

pub(crate) fn set_cut_path(path: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let here = window.window_handle().window_id();
    crate::per_window::insert(here, CutPath(path.to_owned().into()), cx);
    window.refresh();
}

pub(crate) fn cut_path(
    window: &gpui_kit::Window,
    cx: &gpui_kit::App,
) -> Option<gpui_kit::SharedString> {
    let here = window.window_handle().window_id();
    let cut = crate::per_window::get::<CutPath>(here, cx)?;
    (!cut.0.is_empty()).then(|| cut.0.clone())
}
