//! Running commands that nobody waits for.

use std::sync::Arc;

use webcyclone_core::{
    Call, Calls, CommandCatalog, ContextKeys, Runtime,
    api::{
        commands::{Argument, Commands},
        errors::ApiError,
    },
};

use crate::{
    messages::Messages,
    tool_windows::{Press, Presses},
};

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
    /// Who shows a window of a third-party plugin before the code of the plugin answers.
    presses: Option<Presses>,
}

impl CommandRunner {
    pub fn new(calls: Calls, runtime: Arc<dyn Runtime>, messages: Messages) -> Self {
        Self {
            catalog: CommandCatalog::new(calls.clone()),
            calls,
            runtime,
            messages,
            presses: None,
        }
    }

    /// The command of a window of a third-party plugin shows and hides the window at once (docs/decisions/0213).
    pub fn with_presses(mut self, presses: Presses) -> Self {
        self.presses = Some(presses);
        self
    }

    /// The person runs `command`, which `start` begins.
    fn begin(
        &self,
        command: &str,
        start: impl FnOnce() -> Result<Call<()>, ApiError>,
    ) -> Result<(), ApiError> {
        let (call, press) = match &self.presses {
            Some(presses) => presses.press(command, start)?,
            None => (start()?, None),
        };
        self.watch(call, press);
        Ok(())
    }

    pub fn catalog(&self) -> &CommandCatalog {
        &self.catalog
    }

    /// The calls of the plugins it runs commands with.
    pub fn calls(&self) -> &Calls {
        &self.calls
    }

    /// Runs a command without arguments if it is available in this context: a person pressed its keys, chose it
    /// in a menu or in Find Action, pressed its button.
    pub fn run(&self, command: &str, context: &ContextKeys) {
        let start = || self.catalog.run_by_person(command, Vec::new(), context);
        if let Err(error) = self.begin(command, start) {
            self.messages.command_refused(error);
        }
    }

    /// Runs a command with arguments, whatever its condition is: the button of a form runs the command of its
    /// plugin as the plugin would.
    pub fn run_with(&self, command: &str, args: Vec<Argument>) {
        let start = || self.calls.run_command_by_person(command, args);
        if let Err(error) = self.begin(command, start) {
            self.messages.command_refused(error);
        }
    }

    /// The same for a command that the core does itself in the main thread: `code` is called before this
    /// returns. No plugin waits for a person then: what the core asks plugins while it does the command — a
    /// provider of quick fixes, of places, of formatting — is not their command (docs/decisions/0087).
    pub fn run_here(
        &self,
        command: &str,
        context: &ContextKeys,
        code: impl FnOnce(Vec<Argument>) -> Result<(), ApiError>,
    ) {
        let ran = self.catalog.run_here(command, Vec::new(), context, code);
        match ran {
            Ok(Ok(())) => {}
            Ok(Err(error)) => self.messages.command_failed(error),
            Err(error) => self.messages.command_refused(error),
        }
    }

    /// Runs a command that a person chose — a result of a search, an item of a list of choices, a mark in the
    /// editor — with its arguments: the plugin that owns it, and only that one, may ask them something now
    /// (docs/decisions/0084, 0087).
    pub fn execute_by_person(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        self.begin(&command, || {
            self.calls.run_command_by_person(&command, args)
        })
    }

    /// The same, and `then` hears of the error it ended with, or of none, on a thread of the core.
    pub(crate) fn execute_by_person_then(
        &self,
        command: String,
        args: Vec<Argument>,
        then: impl FnOnce(Option<&ApiError>) + Send + 'static,
    ) -> Result<(), ApiError> {
        let call = self.calls.run_command_by_person(&command, args)?;
        let messages = self.messages.clone();
        self.runtime.spawn(Box::pin(async move {
            let ended = call.await;
            then(ended.as_ref().err());
            if let Err(error) = ended {
                messages.command_failed(error);
            }
        }));
        Ok(())
    }

    /// Runs the answer of a confirmation: a person pressed the button of the question of the core. The one way to
    /// run it (docs/decisions/0084).
    pub fn run_confirmed(&self, confirmation: &str, args: Vec<Argument>) {
        match self.calls.run_confirmed(confirmation, args) {
            Ok(call) => self.watch(call, None),
            Err(error) => self.messages.command_refused(error),
        }
    }

    fn watch(&self, call: Call<()>, press: Option<Press>) {
        let messages = self.messages.clone();
        self.runtime.spawn(Box::pin(async move {
            let error = call.await.err();
            match (press, error) {
                (Some(press), error) => press.ended(error),
                (None, Some(error)) => messages.command_failed(error),
                (None, None) => {}
            }
        }));
    }
}

impl Commands for CommandRunner {
    fn execute(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        let call = self.calls.run_command(&command, args)?;
        self.watch(call, None);
        Ok(())
    }
}
