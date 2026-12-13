//! A plugin that compiles but does not link: it calls a function that nothing defines.

mod bindings;

use bindings::exports::webcyclone::plugin::command_handler::Guest;
use bindings::webcyclone::plugin::commands::Argument;
use bindings::webcyclone::plugin::errors::ApiError;

unsafe extern "C" {
    fn defined_nowhere(value: u32) -> u32;
}

struct Probe;

impl Guest for Probe {
    async fn run(_command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        let _ = unsafe { defined_nowhere(args.len() as u32) };
        Ok(())
    }
}

bindings::export!(Probe with_types_in bindings);
