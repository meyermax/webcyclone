//! `plugins.*`: three steps of stage 5 that work at once make these handlers, each in its file (docs/decisions/0092).

use gpui_kit::App;
use webcyclone_control_api::Handlers;

mod act;
mod read;
mod test;

pub(super) fn register(handlers: &mut Handlers<App>) {
    read::register(handlers);
    act::register(handlers);
    test::register(handlers);
}
