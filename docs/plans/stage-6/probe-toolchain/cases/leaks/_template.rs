//! A leak case of the toolchain probe: the plugin of the probe with one more item, CASE, that tries to read a
//! file of the person outside of the plugin at compile time. leaks.sh puts the case in and the path of the
//! secret in place of @SECRET@ (@SECRET_HEAD@ and @SECRET_TAIL@ are its two halves, @SECRET_UP@ is it relative to src/).

// INNER

mod bindings;

use bindings::exports::webcyclone::plugin::command_handler::Guest;
use bindings::webcyclone::plugin::commands::Argument;
use bindings::webcyclone::plugin::errors::ApiError;
use bindings::webcyclone::plugin::notifications;
use bindings::webcyclone::plugin::texts::MessageArgument;

// CASE

struct Probe;

impl Guest for Probe {
    async fn run(command: String, _args: Vec<Argument>) -> Result<(), ApiError> {
        notifications::show(
            "acme.probe.ran",
            &[MessageArgument { name: command, value: LEAK.into() }],
        )
    }
}

bindings::export!(Probe with_types_in bindings);
