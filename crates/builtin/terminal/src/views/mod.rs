//! The window of the terminal, its tabs, the grid, the keys and the mouse: the only module of the plugin that draws.
//! In `main` it is a view of GPUI; in the branch of stage R it is the station R5's view on Rune
//! (`webcyclone_view_api::NativeView`, docs/decisions/0155, 0160). Until then the plugin has no factory for its window,
//! and the commands of the view are refused as the commands of a view that is not open.

use std::sync::Arc;

use webcyclone_plugin_api::Host;
use webcyclone_view_api::NativeViews;

use crate::Shared;

/// The factories of the views of the plugin: the window of the terminal (R5).
pub fn views(_shared: Arc<Shared>, _host: Host) -> NativeViews {
    NativeViews::new()
}
