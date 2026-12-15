//! Tool windows: the service plugins call and the panels with what the plugins contribute.

mod elements;
mod form;
mod load;
mod panel;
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
pub(crate) use panel::{UnfoldStopped, failed, init, no_view};
pub(crate) use service::{Move, Pending};
pub use service::{ToolWindowRequests, tool_windows};
