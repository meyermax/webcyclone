//! A push that the server refused because it has commits that the branch does not (G25, GT-167, docs/decisions/0199).
//!
//! The notification `git.push-rejected` has the ways out: Rebase and Merge bring the commits of the target into the
//! current branch and push again, Force Push asks what may go (`super::force`), Settings is where the answer is given
//! once for all: `git.push-rejected-update`. With such an answer the update runs by itself, once for each push.
//!
//! What was refused is kept until the next push is refused: the buttons of a notification have no arguments.

use std::sync::{MutexGuard, PoisonError};

use webcyclone_plugin_api::{
    commands::Command,
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use super::{Order, force::Force};
use crate::{
    Git,
    failure::{Failure, Reason},
    operations::{Operation, RebaseMode, Told, short},
    repository::{Head, Snapshot},
    run::{Access, GitRun},
};

pub const REBASE: &str = "git.push-rejected-rebase";
pub const MERGE: &str = "git.push-rejected-merge";
pub const FORCE: &str = "git.push-rejected-force";
/// The notification of the refusal.
pub const REJECTED: &str = "git.push-rejected";
/// What a refused push does by itself: `ask`, `rebase` or `merge`.
pub const UPDATE: &str = "git.push-rejected-update";
/// The settings of the application: a plugin only reads them.
const OPEN_SETTINGS: &str = "ui.open-settings";

/// What the pushes keep between a question and its answer.
#[derive(Default)]
pub(crate) struct Pushing {
    /// The push that the server refused last.
    rejected: Option<Order>,
    /// The push by force that the person is asked about.
    pub(super) asked: Option<Force>,
}

/// How the commits of the server come into the branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Rebase,
    Merge,
}

/// The update after a refused push, and the push again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub order: Order,
    pub how: How,
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let action = |title: &str, command: &str| NotificationAction {
        title_key: title.into(),
        command: command.into(),
    };
    let choice = |value: &str, title: &str| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title.into(),
    };
    let notification = |id: &str, severity, text: &str, actions| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions,
        }
        .into()
    };
    vec![
        command(REBASE, "commands.push-rejected-rebase"),
        command(MERGE, "commands.push-rejected-merge"),
        command(FORCE, "commands.push-rejected-force"),
        notification(
            REJECTED,
            Severity::Error,
            "push.rejected",
            vec![
                action("push.rejected-rebase", REBASE),
                action("push.rejected-merge", MERGE),
                action("push.rejected-force", FORCE),
                action("push.rejected-settings", OPEN_SETTINGS),
            ],
        ),
        // After an amend the server has the commit as it was (UI-27): only Force Push replaces it.
        notification(
            "git.failed.amended-push-rejected",
            Severity::Error,
            "commit.outcomes.amended-push-rejected",
            vec![action("push.rejected-force", FORCE)],
        ),
        notification(
            "git.nothing-rejected",
            Severity::Information,
            "push.nothing-rejected",
            Vec::new(),
        ),
        notification(
            "git.push-another-branch",
            Severity::Warning,
            "push.another-branch",
            Vec::new(),
        ),
        notification(
            "git.push-another-repository",
            Severity::Warning,
            "push.another-repository",
            Vec::new(),
        ),
        notification(
            "git.force-pushed",
            Severity::Information,
            "push.force-pushed",
            Vec::new(),
        ),
        notification(
            "git.force-push-stale",
            Severity::Error,
            "push.force-stale",
            Vec::new(),
        ),
        notification(
            "git.force-push-protected",
            Severity::Error,
            "push.force-protected",
            Vec::new(),
        ),
        notification(
            "git.force-push-unnamed",
            Severity::Warning,
            "push.force-unnamed",
            Vec::new(),
        ),
        notification(
            "git.amend-protected",
            Severity::Warning,
            "push.amend-protected",
            Vec::new(),
        ),
        Setting {
            key: UPDATE.into(),
            kind: ValueKind::Text,
            default: Value::Text("ask".into()),
            description_key: "settings.push-rejected-update".into(),
            choices: vec![
                choice("ask", "choices.push-rejected.ask"),
                choice("rebase", "choices.push-rejected.rebase"),
                choice("merge", "choices.push-rejected.merge"),
            ],
            program: false,
        }
        .into(),
    ]
}

impl Git {
    pub(crate) fn pushing(&self) -> MutexGuard<'_, Pushing> {
        self.pushing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs a button of the notification; `None` for another command.
    pub(crate) fn rejected_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        let how = match command {
            REBASE => Some(How::Rebase),
            MERGE => Some(How::Merge),
            FORCE => None,
            _ => return None,
        };
        let Some(order) = self.pushing().rejected.clone() else {
            return Some(self.say("git.nothing-rejected"));
        };
        Some(self.enqueue(match how {
            Some(how) => Operation::UpdateAndPush(Box::new(Update { order, how })),
            None => Operation::ForcePush(Box::new(Force {
                order,
                window: None,
                seen: None,
            })),
        }))
    }

    /// What a refused push does by itself; `None`: the person is asked.
    fn updates_by_itself(&self) -> Option<How> {
        match self.host.settings.get(UPDATE.into()) {
            Ok(Value::Text(how)) if how == "rebase" => Some(How::Rebase),
            Ok(Value::Text(how)) if how == "merge" => Some(How::Merge),
            _ => None,
        }
    }

    /// The server refused a push: what is told, or `None` when the update starts by itself.
    pub(crate) fn refused(
        &self,
        operation: &Operation,
        order: &Order,
        failure: &Failure,
    ) -> Option<Told> {
        let is_behind = matches!(failure.reason, Reason::FetchFirst | Reason::NonFastForward);
        // Without the name of the branch of the server there is nothing to update from. After an update the commit that a
        // part of a branch goes up to is another one, and the push again would send what the person did not choose.
        if !is_behind || order.target.as_configured || order.up_to.is_some() {
            return Some(self.failed(failure, operation));
        }
        self.pushing().rejected = Some(order.clone());
        let is_current = self.current_branch().as_deref() == Some(order.branch.as_str());
        // After an amend the server has the commit as it was: an update would bring it back.
        if !is_current || matches!(operation, Operation::PushAmended) {
            return Some(self.failed(failure, operation));
        }
        let is_updated = matches!(operation, Operation::UpdateAndPush(_));
        if let Some(how) = self.updates_by_itself().filter(|_| !is_updated) {
            let order = order.clone();
            let update = Operation::UpdateAndPush(Box::new(Update { order, how }));
            self.branching.operations.queue_first(update);
            return None;
        }
        Some(
            Told::new(REJECTED)
                .with("branch", order.branch.as_str())
                .with("target", order.target.shown.as_str()),
        )
    }

    /// The operation: the commits of the target come into the current branch, then the push again.
    pub(crate) async fn update_and_push(
        &self,
        operation: &Operation,
        update: &Update,
        before: Option<&Snapshot>,
    ) -> Option<Told> {
        let Update { order, how } = update;
        let head = before.map(|before| &before.head);
        let is_current = matches!(head, Some(Head::Branch { name, .. }) if *name == order.branch);
        if !is_current {
            // The person went to another branch before they pressed the button.
            return Some(
                Told::new("git.push-another-branch").with("branch", order.branch.as_str()),
            );
        }
        let remote = &order.target.remote;
        if let Err(failure) = self.fetch_from(operation, remote).await {
            return Some(self.failed(&failure, operation));
        }
        // From here on the files change: it is stopped only after a question (review A, finding 3).
        self.branching.operations.set_cancellable(false);
        self.finishing(Some(operation.message()));
        let tracking = format!("refs/remotes/{remote}/{}", short(&order.target.branch));
        let shown = order.target.shown.clone();
        let (arguments, as_what) = match how {
            How::Rebase => {
                let mode = self.rebase_mode(&order.branch).await;
                let commit = head.and_then(Head::commit).map(str::to_owned);
                let mode = mode.unwrap_or(RebaseMode::Rebase);
                let arguments = self.rebase_onto(operation, mode, &tracking, commit.as_deref());
                (arguments.await, Operation::Rebase { branch: shown })
            }
            How::Merge => {
                let tracking = self.name_for_git(&tracking).await;
                let arguments = ["merge", "--no-edit", tracking.as_str()];
                let arguments = arguments.map(str::to_owned).to_vec();
                (arguments, Operation::Merge { branch: shown })
            }
        };
        // Changes that are not committed do not keep it from the update (G2).
        let run = GitRun::new(Access::Write, arguments);
        let ran = self.run_with_changes(operation, run).await;
        if let Err(failure) = ran {
            return Some(self.failed(&failure, &as_what));
        }
        self.branching.operations.set_cancellable(true);
        self.finishing(None);
        self.send(operation, order, None).await
    }
}
