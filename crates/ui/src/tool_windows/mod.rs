//! Tool windows: the service plugins call and the panels with what the plugins contribute.

mod elements;
mod form;
mod load;
mod panel;
mod service;
mod table;

pub use panel::{
    ACTIONS_ID, BUSY_ID, DETAIL_ID, FIELD_PROBLEM_ID, FORM_SUBMIT_ID, TABLE_HEADER_ID,
    ToolWindowPanel, form_field_id, table_cell_id, table_column_id, tool_window_action_id,
    tool_window_element_id,
};
pub(crate) use panel::{failed, init, no_view};
pub(crate) use service::{Move, Pending};
pub use service::{ToolWindowRequests, tool_windows};
