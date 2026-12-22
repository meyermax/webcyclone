//! `docs.*`: the documentation for agents (step 9 of stage 5, docs/decisions/0100). The pages are part of the binary
//! (`webcyclone_control_api::documentation`): the thread of the server answers from them, also while the application
//! is busy, and reads nothing from the disk.

use webcyclone_control_api::{
    Handlers,
    docs::{DocsGet, DocsList, DocsListAnswer},
    documentation,
};
use webcyclone_ui::State;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.server::<DocsList>(|_, _| {
        Ok(DocsListAnswer {
            pages: documentation::pages(),
        })
    });
    handlers.server::<DocsGet>(|_, input| documentation::get(input.path.as_deref()));
}
