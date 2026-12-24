//! `plugins.*`: the steps that make these handlers at once have a file each (docs/decisions/0092) — three of stage 5,
//! three of stage 6, which ports a plugin to Rust (docs/decisions/0125).

use webcyclone_control_api::Handlers;
use webcyclone_ui::State;

mod act;
mod check;
pub(crate) mod gate;
mod port;
mod read;
mod test;

pub(super) fn register(handlers: &mut Handlers<State>) {
    read::register(handlers);
    act::register(handlers);
    test::register(handlers);
    port::register(handlers);
    check::register(handlers);
    gate::register(handlers);
}
