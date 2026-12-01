//! The contributions of the window Commit and its commands (GIT-2, UI-1, UI-4): actions of the registry, in
//! Find Action, which work without the window too. Without a repository each says so in its own words.
//!
//! - `git.toggle-commit-window` shows and hides the window;
//! - `git.commit` and `git.commit-and-push` check what they can at once — the trust, the message, that something
//!   is chosen — and put the commit into the queue of the operations of the plugin (step 7): a hook that takes a
//!   minute does not end in the limit of a command, and nothing waits for git (AR-4). Why a commit did not
//!   happen is said in the window, next to its buttons, the window shown;
//! - `git.include-all-in-commit`, `git.exclude-all-from-commit` check or uncheck every change, and show the
//!   window;
//! - `git.show-commit-diff` opens the difference of the change the user is on in the window, with the flags of
//!   its groups.

use webcyclone_plugin_api::{
    commands::{Argument, Command},
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::Notification,
    tool_windows::{ContentKind, Location, NativeContent, ToolWindow},
};

use super::Plan;
use crate::{
    Git,
    diff::DiffKey,
    failure::{Failure, Reason},
    operations::{Operation, Told},
};

/// The tool window, and the id of the factory of its view.
pub const WINDOW: &str = "git.commit-window";
pub const TOGGLE_WINDOW: &str = "git.toggle-commit-window";
pub const COMMIT: &str = "git.commit";
pub const COMMIT_AND_PUSH: &str = "git.commit-and-push";
pub const INCLUDE_ALL: &str = "git.include-all-in-commit";
pub const EXCLUDE_ALL: &str = "git.exclude-all-from-commit";
pub const SHOW_COMMIT_DIFF: &str = "git.show-commit-diff";

/// The notifications of a commit: what was made, and what each action says without a repository.
const NOTIFICATIONS: [(&str, &str, Severity); 10] = [
    (
        "git.committed",
        "commit.outcomes.committed",
        Severity::Information,
    ),
    (
        "git.committed-pushing",
        "commit.outcomes.committed-pushing",
        Severity::Information,
    ),
    (
        "git.commit-index-not-updated",
        "commit.outcomes.index-not-updated",
        Severity::Warning,
    ),
    (
        "git.commit-over-another",
        "commit.outcomes.over-another",
        Severity::Warning,
    ),
    (
        "git.no-repository-commit",
        "commit.outcomes.no-repository-commit",
        Severity::Warning,
    ),
    (
        "git.no-repository-commit-and-push",
        "commit.outcomes.no-repository-commit-and-push",
        Severity::Warning,
    ),
    (
        "git.no-repository-include-all",
        "commit.outcomes.no-repository-include-all",
        Severity::Warning,
    ),
    (
        "git.no-repository-exclude-all",
        "commit.outcomes.no-repository-exclude-all",
        Severity::Warning,
    ),
    (
        "git.no-repository-commit-diff",
        "commit.outcomes.no-repository-commit-diff",
        Severity::Warning,
    ),
    (
        "git.no-change-to-diff",
        "commit.outcomes.no-change-to-diff",
        Severity::Information,
    ),
];

/// The contributions of the window Commit: a block of their own after the ones of the other steps.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str| -> Contribution {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    };
    let mut contributions = vec![
        ToolWindow {
            id: WINDOW.into(),
            title_key: "commit.title".into(),
            location: Location::Left,
            icon: Some(Icon::Action(ActionIcon::Commit)),
            toggle_command: TOGGLE_WINDOW.into(),
            // Drawn by the plugin; the keys go to the bindings first, as in any tool window.
            content: ContentKind::Native(NativeContent { key_context: None }),
            open_at_start: false,
            actions: Vec::new(),
        }
        .into(),
        command(TOGGLE_WINDOW, "commands.toggle-commit-window"),
        command(COMMIT, "commands.commit"),
        command(COMMIT_AND_PUSH, "commands.commit-and-push"),
        command(INCLUDE_ALL, "commands.include-all"),
        command(EXCLUDE_ALL, "commands.exclude-all"),
        command(SHOW_COMMIT_DIFF, "commands.show-commit-diff"),
    ];
    for (id, text_key, severity) in NOTIFICATIONS {
        contributions.push(
            Notification {
                id: id.into(),
                severity,
                text_key: text_key.into(),
                actions: Vec::new(),
            }
            .into(),
        );
    }
    contributions
}

impl Git {
    /// Does a command of the window Commit; `None` for another command. The plugin has one handler of
    /// commands (`actions.rs`, step 7), which asks this.
    pub(crate) async fn commit_command(
        &self,
        command: &str,
        _args: Vec<Argument>,
    ) -> Option<Result<(), ApiError>> {
        let without = match command {
            TOGGLE_WINDOW => return Some(self.host.tool_windows.toggle(WINDOW.into())),
            COMMIT => "git.no-repository-commit",
            COMMIT_AND_PUSH => "git.no-repository-commit-and-push",
            INCLUDE_ALL => "git.no-repository-include-all",
            EXCLUDE_ALL => "git.no-repository-exclude-all",
            SHOW_COMMIT_DIFF => "git.no-repository-commit-diff",
            _ => return None,
        };
        if !self.repository_now().await {
            return Some(self.say(without));
        }
        Some(match command {
            COMMIT => self.ask_to_commit(false),
            COMMIT_AND_PUSH => self.ask_to_commit(true),
            INCLUDE_ALL | EXCLUDE_ALL => {
                self.commit.set_all(command == INCLUDE_ALL);
                self.show_window();
                Ok(())
            }
            _ => self.show_commit_diff(),
        })
    }

    /// Checks what can be checked at once and puts the commit into the queue of the operations.
    fn ask_to_commit(&self, push: bool) -> Result<(), ApiError> {
        if self.commit.lock().busy {
            return Ok(()); // the one that runs says how it went
        }
        // SEC-2: the hooks are programs of the repository.
        let planned = match self.host.project.is_trusted() {
            true => self.commit.plan(push),
            false => Err(Failure::untrusted()),
        };
        match planned {
            Ok(plan) => {
                self.commit.set_busy(true);
                self.enqueue(Operation::Commit(Box::new(plan)))
                    .inspect_err(|_| self.commit.set_busy(false))
            }
            Err(failure) => {
                self.commit_refused(failure);
                Ok(())
            }
        }
    }

    /// Why the commit did not happen, in the window, shown; where the groups of a file are to be chosen again, its
    /// difference with the flags of the groups opens too (review C, finding 9).
    fn commit_refused(&self, failure: Failure) {
        let first = match &failure.reason {
            Reason::GroupsChanged { files } => files.first().cloned(),
            _ => None,
        };
        self.commit.refused(failure);
        self.show_window();
        if let Some(file) = first {
            let _ = self.open_diff(&DiffKey::for_commit(file), true);
        }
    }

    /// Shows the window without the focus, so that the user sees what an action did or why not. A core without
    /// windows, as in the tests of the plugin, is no error.
    fn show_window(&self) {
        let _ = self.host.tool_windows.show(WINDOW.into(), false);
    }

    fn show_commit_diff(&self) -> Result<(), ApiError> {
        let change = self.commit.lock().change_at_cursor();
        let change = change.filter(|change| !change.in_project.ends_with('/'));
        match change {
            Some(change) => self.open_diff(&DiffKey::for_commit(change.in_project), true),
            None => self.say("git.no-change-to-diff"),
        }
    }

    /// The commit, as an operation of the queue: the window says why not; what was made is told.
    pub(crate) async fn commit_operation(&self, plan: &Plan) -> Option<Told> {
        let committed = self.commit_plan(plan).await;
        // Also when the commit is stopped and this is never reached: `Git::operation_over`.
        self.commit.set_busy(false);
        let committed = match committed {
            Ok(committed) => committed,
            Err(failure) => {
                self.commit_refused(failure);
                return None;
            }
        };
        self.commit.committed(
            plan,
            committed.commit.clone(),
            committed.subject.clone(),
            &committed.left,
        );
        if let Some(failure) = &committed.index_not_updated {
            let files = plan
                .files
                .iter()
                .map(|planned| planned.change.path.as_str());
            self.tell(
                Told::new("git.commit-index-not-updated")
                    .with("commit", committed.commit.clone())
                    .with("files", files.collect::<Vec<_>>().join(", "))
                    .with("git", failure.text.trim()),
            );
        }
        if let Some(other) = &committed.over_another {
            // The commit came after the last check of HEAD and before git read it (review A, finding 8).
            self.tell(
                Told::new("git.commit-over-another")
                    .with("commit", committed.commit.clone())
                    .with("other", other.clone()),
            );
        }
        let notification = match plan.push {
            // A push that fails does not take the commit back: its own notification says why.
            true => {
                let _ = self.enqueue(Operation::Push);
                "git.committed-pushing"
            }
            false => "git.committed",
        };
        Some(
            Told::new(notification)
                .with("commit", committed.commit)
                .with("subject", committed.subject),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// QA-4: every notification and every title of the window Commit has a text in the resources.
    #[test]
    fn qa4_the_texts_of_the_window_commit_are_in_the_resources() {
        let resources = include_str!("../../locales/en.toml");
        let mut table = String::new();
        let mut keys = Vec::new();
        for line in resources.lines().map(str::trim) {
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                table = name.to_owned();
            } else if let Some((key, _)) = line.split_once(" = ") {
                keys.push(format!("{table}.{key}"));
            }
        }
        let mut needed: Vec<String> = NOTIFICATIONS
            .iter()
            .map(|(_, key, _)| (*key).to_owned())
            .collect();
        for contribution in contributions() {
            match contribution {
                Contribution::Command(command) => needed.push(command.title_key),
                Contribution::ToolWindow(window) => needed.push(window.title_key),
                _ => {}
            }
        }
        for key in needed {
            assert!(keys.contains(&key), "{key} in locales/en.toml");
        }
    }
}
