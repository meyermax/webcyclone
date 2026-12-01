//! Tool windows: the service plugins call and the panels with what the plugins contribute.

mod elements;
mod load;
mod panel;
mod service;

pub use panel::{
    ACTIONS_ID, BUSY_ID, DETAIL_ID, ToolWindowPanel, tool_window_action_id, tool_window_element_id,
};
pub(crate) use panel::{failed, init, no_view};
pub(crate) use service::{Move, Pending};
pub use service::{ToolWindowRequests, tool_windows};
