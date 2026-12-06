//! plugins.create, plugins.reload, plugins.freeze, plugins.unfreeze: the handlers step 5 of stage 5 makes (docs/decisions/0092).

use gpui_kit::App;
use webcyclone_control_api::Handlers;

pub(super) fn register(_handlers: &mut Handlers<App>) {}
