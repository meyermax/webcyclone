//! The commands of the registry as the interface sees them: titles, availability, running.

use crate::{
    api::{
        commands::{Argument, Command},
        errors::ApiError,
    },
    call::{Call, Calls, unknown_command},
    condition::{Condition, ContextKeys},
    error::ErrorCode,
    id::PluginId,
    registry::{Entry, Registry},
};

/// Whether Find Action shows the command and keys can run it: both have no arguments to pass.
pub fn is_action(command: &Command) -> bool {
    command
        .parameters
        .iter()
        .all(|parameter| !parameter.required)
}

/// A command to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub id: String,
    pub plugin: PluginId,
    pub title: String,
    /// See [`is_action`].
    pub is_action: bool,
    /// Whether it can be run in the context the list was made for.
    pub is_available: bool,
}

/// The commands of a [`Registry`]. A clone is the same catalog.
///
/// The methods return at once and may be called on the thread that draws (AR-4).
#[derive(Clone)]
pub struct CommandCatalog {
    calls: Calls,
}

impl CommandCatalog {
    pub fn new(calls: Calls) -> Self {
        Self { calls }
    }

    pub fn registry(&self) -> &Registry {
        self.calls.registry()
    }

    /// All commands in the order they were registered.
    pub fn commands(&self, context: &ContextKeys, locale: &str) -> Vec<CommandInfo> {
        let commands = self.registry().all::<Command>().into_iter();
        commands
            .map(|entry| {
                let Command { id, title_key, .. } = &entry.value;
                CommandInfo {
                    id: id.clone(),
                    plugin: entry.plugin.clone(),
                    title: self
                        .registry()
                        .text(entry.plugin.as_str(), title_key, locale),
                    is_action: is_action(&entry.value),
                    is_available: check(&entry, context).is_ok(),
                }
            })
            .collect()
    }

    /// The commands that Find Action shows and that keys can run.
    pub fn actions(&self, context: &ContextKeys, locale: &str) -> Vec<CommandInfo> {
        let mut commands = self.commands(context, locale);
        commands.retain(|command| command.is_action);
        commands
    }

    /// Why a command cannot be run in this context.
    pub fn check(&self, command: &str, context: &ContextKeys) -> Result<(), ApiError> {
        match self.registry().find::<Command>(command) {
            Some(entry) => check(&entry, context),
            None => Err(unknown_command(command)),
        }
    }

    /// Runs a command that is available in this context. The error means that it was not started;
    /// how it ended is in the [`Call`].
    pub fn run(
        &self,
        command: &str,
        args: Vec<Argument>,
        context: &ContextKeys,
    ) -> Result<Call<()>, ApiError> {
        let command = self.calls.command(command)?;
        check(&command.entry, context)?;
        self.calls.run(command, args)
    }

    /// What is wrong with the commands themselves: their conditions. Such a command is never
    /// available.
    pub fn problems(&self) -> Vec<ApiError> {
        let commands = self.registry().all::<Command>().into_iter();
        commands
            .filter_map(|entry| condition(&entry).err())
            .collect()
    }
}

fn check(entry: &Entry<Command>, context: &ContextKeys) -> Result<(), ApiError> {
    match condition(entry)? {
        Some(condition) if !condition.holds(context) => Err(ErrorCode::CommandsUnavailable.error(
            place(entry),
            "the command is not available here",
            format!("a context where `{condition}` holds"),
            "move the focus to where the command works",
        )),
        _ => Ok(()),
    }
}

fn condition(entry: &Entry<Command>) -> Result<Option<Condition>, ApiError> {
    let condition = entry.value.condition.as_deref().map(Condition::parse);
    condition
        .transpose()
        .map_err(|error| error.at(&format!("{}, condition", place(entry))))
}

fn place(entry: &Entry<Command>) -> String {
    format!("plugin {}, command {}", entry.plugin, entry.value.id)
}

#[cfg(test)]
mod tests;
