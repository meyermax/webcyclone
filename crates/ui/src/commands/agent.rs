//! The commands an agent of the control API runs in the window of a project (AG-3, docs/decisions/0097, 0165).

use rune::Tx;
use webcyclone_core::{
    Call,
    api::{commands::Argument, errors::ApiError},
};

use crate::{
    palettes::{is_window_command, place_keys},
    window::{State, done_by_nobody, run_command},
};

/// How a command an agent of the control API started goes ([`run_for_agent`]).
pub enum AgentRun {
    /// The window did it here and now: how it ended.
    Done(Result<(), ApiError>),
    /// A command of a plugin runs: it ends with the call.
    Started(Call<()>),
}

/// Runs a command for an agent: with its arguments, if it is available where the person is, which the agent does not
/// move; here and now if the window does it itself, otherwise the command of its plugin, which asks nobody anything
/// (`CommandCatalog::run_by_agent`). Nobody else is told, and Find Action does not count it as the person's: the error
/// is the agent's. Whether the agent may run the command at all the control API decides first.
pub fn run_for_agent(
    s: &mut State,
    id: &str,
    args: Vec<Argument>,
    tx: &mut Tx,
) -> Result<AgentRun, ApiError> {
    let context = place_keys(s, tx);
    let Some(project) = &s.project else {
        return Err(done_by_nobody(id, false));
    };
    let runner = project.runner.clone();
    let catalog = runner.catalog();
    if is_window_command(id) {
        let done = catalog.run_here(id, args, &context, |args| run_command(s, id, args, tx))?;
        return Ok(AgentRun::Done(done));
    }
    Ok(AgentRun::Started(catalog.run_by_agent(id, args, &context)?))
}
