//! The plugin of the toolchain probe: a command that shows a notification.

mod bindings;

use bindings::exports::webcyclone::plugin::command_handler::Guest;
use bindings::webcyclone::plugin::commands::Argument;
use bindings::webcyclone::plugin::errors::ApiError;
use bindings::webcyclone::plugin::notifications;
use bindings::webcyclone::plugin::texts::MessageArgument;

struct Probe;

impl Guest for Probe {
    async fn run(command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        let count: u32 = args.len().to_string();
        let unused = 1;
        notifcations::show("x", &[])?;
        notifications::show(
            "acme.probe.ran",
            &[
                MessageArgument { name: "command".into(), value: command },
                MessageArgument { name: "arguments".into(), value: count },
            ],
        )
    }
}

bindings::export!(Probe with_types_in bindings);
