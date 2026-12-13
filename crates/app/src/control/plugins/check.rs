//! `plugins.port-check` (step 4 of stage 6, AG-13, AG-6; docs/decisions/0125): compiles `rust/src/` of a plugin in
//! the sandbox of the system and answers the messages of the compiler. Empty until that step: the method waits in
//! `webcyclone_control_api::NOT_YET`, and an agent does not see it.

use gpui_kit::App;
use webcyclone_control_api::Handlers;

pub(super) fn register(_handlers: &mut Handlers<App>) {}
