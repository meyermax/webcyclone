//! The views the plugin draws itself: the tool window Git (its log, branches and console), the tab of a difference, the
//! window Commit and the shelf. In `main` they are views of GPUI; in the branch of stage R they are views on Rune
//! (`webcyclone_view_api::NativeView`, docs/decisions/0155) — the station R2 makes the window Git, the others are for the
//! next stage. Until then the plugin has no factories, and the commands of its views are refused as the commands of a
//! view that is not open.

use std::sync::Arc;

use webcyclone_view_api::NativeViews;

use crate::Git;

/// The factories of the views of the plugin.
pub(crate) fn add(_views: &mut NativeViews, _git: Arc<Git>) {}
