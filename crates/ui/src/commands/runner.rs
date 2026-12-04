//! Running commands that nobody waits for.

use std::sync::Arc;

use webcyclone_core::{
    Call, Calls, CommandCatalog, ContextKeys, Runtime,
    api::{
        commands::{Argument, Commands},
        errors::ApiError,
    },
};

use crate::messages::Messages;

/// Runs commands for the user, by keys or from a palette, and for plugins: it is the service `commands`
/// of the host. Nobody waits for such a command, so the user is told what went wrong with it (REL-1).
///
/// The methods return at once (AR-4). A clone does the same.
#[derive(Clone)]
pub struct CommandRunner {
    calls: Calls,
    catalog: CommandCatalog,
    runtime: Arc<dyn Runtime>,
    messages: Messages,
}

impl CommandRunner {
    pub fn new(calls: Calls, runtime: Arc<dyn Runtime>, messages: Messages) -> Self {
        Self {
            catalog: CommandCatalog::new(calls.clone()),
            calls,
            runtime,
            messages,
        }
    }

    pub fn catalog(&self) -> &CommandCatalog {
        &self.catalog
    }

    /// Runs a command without arguments if it is available in this context.
    pub fn run(&self, command: &str, context: &ContextKeys) {
        match self.catalog.run(command, Vec::new(), context) {
            Ok(call) => self.watch(call),
            Err(error) => self.messages.command_refused(error),
        }
    }

    /// Runs a command with arguments, whatever its condition is: the button of a form runs the command of its
    /// plugin as the plugin would.
    pub(super) fn run_with(&self, command: &str, args: Vec<Argument>) {
        match self.calls.run_command(command, args) {
            Ok(call) => self.watch(call),
            Err(error) => self.messages.command_refused(error),
        }
    }

    /// The same for a command that the core does itself in the main thread: `code` is called before this
    /// returns.
    pub(super) fn run_here(
        &self,
        command: &str,
        context: &ContextKeys,
        code: impl FnOnce(Vec<Argument>) -> Result<(), ApiError>,
    ) {
        match self.catalog.run_here(command, Vec::new(), context, code) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => self.messages.command_failed(error),
            Err(error) => self.messages.command_refused(error),
        }
    }

    fn watch(&self, call: Call<()>) {
        let messages = self.messages.clone();
        self.runtime.spawn(Box::pin(async move {
            if let Err(error) = call.await {
                messages.command_failed(error);
            }
        }));
    }
}

impl Commands for CommandRunner {
    fn execute(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        let call = self.calls.run_command(&command, args)?;
        self.watch(call);
        Ok(())
    }
}
