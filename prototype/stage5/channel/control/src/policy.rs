//! What the agent may not do, in one place for every face (AG-5). The socket, `ctl` and the bridges of MCP are
//! clients of the socket; the server calls [`allow`] before every method, and a method that names a target (a
//! command) asks [`may_execute`]. A new face is one more client and passes here; a new method is a row of the
//! table, and [`allow`] sees its kind.
//!
//! What is not in the table cannot be called at all: there is no method that grants a permission, trusts a
//! project, switches a plugin on, answers a question of a person, reads a secret or the clipboard.

use crate::{
    error::ApiError,
    state::{CLIPBOARD_COMMANDS, PERSON_ONLY_COMMANDS, State},
    table::{Kind, Method},
};

/// In `--safe-mode` only the methods that read answer (decision of the owner 0089).
pub fn allow(method: &Method, safe_mode: bool) -> Result<(), ApiError> {
    if safe_mode && method.kind == Kind::Act {
        return Err(ApiError::new(
            "control.safe-mode",
            format!("method {}", method.name),
            "WebCyclone runs with --safe-mode: the control API only reads",
            "a method that reads",
            "start WebCyclone without --safe-mode",
        ));
    }
    Ok(())
}

/// Whether the agent may run `command`. In the product: the registry, with a caller `Agent` next to the plugins'
/// `may_name_command`, so that the services a command reaches (clipboard, secrets, dialogs) know who asked.
pub fn may_execute(state: &State, command: &str) -> Result<(), ApiError> {
    let place = format!("method commands.execute, command {command}");
    if PERSON_ONLY_COMMANDS.contains(&command) {
        return Err(ApiError::new(
            "control.person-only",
            place,
            format!(
                "{command} gives or takes permissions or the trust, or switches a plugin on or off: only a person \
                 runs it, in the window Plugins and the questions of WebCyclone (AG-5)"
            ),
            "a command that the control API may run",
            "ask the person to do it in WebCyclone; no setting allows it through the API",
        ));
    }
    if state
        .confirmation_answers
        .iter()
        .any(|answer| answer == command)
    {
        return Err(ApiError::new(
            "commands.confirmation-only",
            place,
            format!(
                "{command} answers a confirmation: it runs when a person presses the button of the question"
            ),
            "the command that asks the question, which a person answers",
            "run the command that asks the question; the person answers it",
        ));
    }
    if CLIPBOARD_COMMANDS.contains(&command) {
        return Err(ApiError::new(
            "control.clipboard",
            place,
            format!(
                "{command} reads or writes the clipboard of the system, which the control API does not touch"
            ),
            "a command that does not use the clipboard",
            "edit the text with the methods of the documents instead",
        ));
    }
    if !state.commands.iter().any(|known| known == command) {
        return Err(ApiError::new(
            "commands.unknown",
            place,
            format!("there is no command {command}"),
            "the identifier of a registered command",
            "list the commands with `webcyclone ctl commands.list`",
        ));
    }
    Ok(())
}
