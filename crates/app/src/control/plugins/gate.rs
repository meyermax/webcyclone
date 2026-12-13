//! `plugins.port-activate` and `plugins.port-info` (step 6 of stage 6, AG-14; docs/decisions/0125): the gate of the
//! recordings, the mark of what it checked, the port of a plugin in detail. Empty until that step: the methods wait
//! in `webcyclone_control_api::NOT_YET`, and an agent does not see them.

use gpui_kit::App;
use webcyclone_control_api::Handlers;

pub(super) fn register(_handlers: &mut Handlers<App>) {}
