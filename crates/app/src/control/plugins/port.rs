//! `plugins.port` (step 3 of stage 6, AG-12; docs/decisions/0125): freezes a draft first, writes the start of
//! `rust/src/` and answers the task of the port. Empty until that step: the method waits in
//! `webcyclone_control_api::NOT_YET`, and an agent does not see it.

use gpui_kit::App;
use webcyclone_control_api::Handlers;

pub(super) fn register(_handlers: &mut Handlers<App>) {}
