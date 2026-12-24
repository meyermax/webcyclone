//! `contract.*`: the extension points of the contract of plugins (AG-2, AG-7; docs/decisions/0099). Both answer on
//! the thread of the server from what the binary carries — the data the generator makes of the WIT files, the
//! permissions of the core and the examples of `docs/agent/examples` — and touch nothing of the application.

use webcyclone_control_api::{
    Handlers,
    contract::{ContractGet, ContractList},
    points,
};
use webcyclone_ui::State;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers
        .server::<ContractList>(|_, _| Ok(points::list()))
        .server::<ContractGet>(|_, input| points::get(&input.name));
}
