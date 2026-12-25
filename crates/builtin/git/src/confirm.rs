//! The questions before what cannot be taken back (review A, findings 13 and 14; docs/decisions/0062): stopping
//! an operation that changes the files, and Abort of a merge, a rebase, a cherry-pick or a revert that waits.
//! Since contract 0.4 they are confirmations of the core (`dialogs.confirm`, docs/decisions/0073), as the drop
//! of a stash is: the dialog says what stays, its button does it, Cancel — under Return and Escape — keeps
//! things as they are.
//!
//! The command of the button names what it was asked about — the number of the operation, the operation that
//! waits — so an answer that comes after that one ended does nothing to the next. Such a command has a
//! parameter that is required: it is not an action of Find Action.

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    texts::MessageArgument,
    values::{Value, ValueKind},
};

use crate::{Git, conflicts::Step, operations::Operation, repository::Operation as InProgress};

/// The question before an operation that changes the files is stopped, and its command.
pub const CONFIRM_STOP: &str = "git.confirm-stop";
pub const STOP_CONFIRMED: &str = "git.stop-confirmed";
/// The question before Abort, and its command.
pub const CONFIRM_ABORT: &str = "git.confirm-abort";
pub const ABORT_CONFIRMED: &str = "git.abort-confirmed";
/// The question before a commit is left out (G20), and its command.
pub const CONFIRM_SKIP: &str = "git.confirm-skip";
pub const SKIP_CONFIRMED: &str = "git.skip-confirmed";

/// The parameter of the commands: what the question was about.
const OPERATION: &str = "operation";

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: vec![Parameter {
                name: OPERATION.into(),
                kind: ValueKind::Text,
                required: true,
            }],
        }
        .into()
    };
    vec![
        command(STOP_CONFIRMED, "commands.stop-confirmed"),
        command(ABORT_CONFIRMED, "commands.abort-confirmed"),
        command(SKIP_CONFIRMED, "commands.skip-confirmed"),
        Confirmation {
            id: CONFIRM_STOP.into(),
            title_key: "confirm.stop-title".into(),
            text_key: "confirm.stop".into(),
            confirm_key: "confirm.stop-button".into(),
            command: STOP_CONFIRMED.into(),
        }
        .into(),
        Confirmation {
            id: CONFIRM_ABORT.into(),
            title_key: "confirm.abort-title".into(),
            text_key: "confirm.abort".into(),
            confirm_key: "confirm.abort-button".into(),
            command: ABORT_CONFIRMED.into(),
        }
        .into(),
        Confirmation {
            id: CONFIRM_SKIP.into(),
            title_key: "confirm.skip-title".into(),
            text_key: "confirm.skip".into(),
            confirm_key: "confirm.skip-button".into(),
            command: SKIP_CONFIRMED.into(),
        }
        .into(),
        Notification {
            id: "git.stopped".into(),
            severity: Severity::Warning,
            text_key: "outcomes.stopped".into(),
            actions: Vec::new(),
        }
        .into(),
    ]
}

/// The name of an operation that waits, as the command of the question names it.
fn name(operation: InProgress) -> &'static str {
    match operation {
        InProgress::Merge => "merge",
        InProgress::Rebase => "rebase",
        InProgress::CherryPick => "cherry-pick",
        InProgress::Revert => "revert",
        InProgress::ApplyMailbox => "am",
        InProgress::Bisect => "bisect",
    }
}

fn operation_of(arguments: &[Argument]) -> String {
    arguments
        .iter()
        .find(|argument| argument.name == OPERATION)
        .and_then(|argument| match &argument.value {
            Value::Text(text) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

impl Git {
    /// The question before an operation that changes the files is stopped.
    pub(crate) fn ask_to_stop(&self, number: u64) -> Result<(), ApiError> {
        let arguments = vec![Argument::new(OPERATION, number.to_string())];
        self.host
            .dialogs
            .confirm(CONFIRM_STOP.into(), Vec::new(), arguments)
    }

    /// The question before Abort of the operation that waits.
    pub(crate) fn ask_to_abort(&self, waits: InProgress) -> Result<(), ApiError> {
        let texts = vec![MessageArgument {
            name: OPERATION.into(),
            value: name(waits).into(),
        }];
        let arguments = vec![Argument::new(OPERATION, name(waits))];
        self.host
            .dialogs
            .confirm(CONFIRM_ABORT.into(), texts, arguments)
    }

    /// The question before the commit that waits is left out: with its message, so the person sees what goes.
    pub(crate) async fn ask_to_skip(&self, waits: InProgress) -> Result<(), ApiError> {
        let commit = self.read_stopped_at(waits).await.unwrap_or_default();
        let texts = vec![MessageArgument {
            name: "commit".into(),
            value: commit,
        }];
        let arguments = vec![Argument::new(OPERATION, name(waits))];
        self.host
            .dialogs
            .confirm(CONFIRM_SKIP.into(), texts, arguments)
    }

    /// Runs a command of the questions; `None` when it is not one.
    pub(crate) async fn confirm_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let asked = operation_of(arguments);
        Some(match command {
            STOP_CONFIRMED => {
                let stopped = asked
                    .parse::<u64>()
                    .is_ok_and(|number| self.branching.operations.stop(number));
                match stopped {
                    true => Ok(()),
                    false => self.say("git.nothing-to-cancel"),
                }
            }
            ABORT_CONFIRMED | SKIP_CONFIRMED => {
                let step = match command {
                    SKIP_CONFIRMED => Step::Skip,
                    _ => Step::Abort,
                };
                let waits = self.read_snapshot_now().await.and_then(|now| now.operation);
                match waits.filter(|waits| name(*waits) == asked) {
                    Some(_) if !self.host.project.is_trusted() => {
                        let told = self.failed(
                            &crate::failure::Failure::untrusted(),
                            &Operation::Conflict(step),
                        );
                        self.tell(told);
                        Ok(())
                    }
                    Some(_) => self.enqueue(Operation::Conflict(step)),
                    None => self.say(match step {
                        Step::Skip => "git.nothing-to-skip",
                        _ => "git.nothing-to-abort",
                    }),
                }
            }
            _ => return None,
        })
    }
}
