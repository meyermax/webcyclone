//! The state of a conflict (GIT-7), step 8 of stage 3, docs/decisions/0059: while a merge, a rebase, a
//! cherry-pick or a revert waits, Continue Merge or Rebase and Abort Merge or Rebase — actions of the registry
//! and items on top of the list of the branches, with the files that have conflicts under them, which open in
//! the editor with their markers. The window to resolve conflicts is the backlog.
//!
//! Continue refuses while a file still has conflict markers — in the file `git` would take, or in its open
//! document — and says which; else it marks the conflicted files resolved (`git add`) and runs
//! `git <operation> --continue`. Abort runs `git <operation> --abort` (`git bisect reset` for a bisect). Both
//! are operations of the queue of step 7, and in a project that is not trusted they say so with the button
//! to trust it (SEC-2).

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    commands::{Argument, Command},
    diagnostics::Severity,
    errors::ApiError,
    icons::Icon,
    manifest::Contribution,
    notifications::Notification,
    pick_lists::{PickItem, PickLabel},
    search::CommandTarget,
    texts::Message,
};

use crate::{
    Git,
    failure::Failure,
    operations::{Operation, Told},
    repository::{Operation as InProgress, Read, ReadError},
    run::{Access, GitRun},
    worker,
};

/// Actions.
pub const CONTINUE: &str = "git.continue";
pub const ABORT: &str = "git.abort";
/// The command that opens a file of the project in the editor (`editor.open-file` of the core).
const OPEN_FILE: &str = "editor.open-file";

/// What the user asked to do with the operation that waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Abort,
}

impl Step {
    pub(crate) fn message(self) -> Message {
        Message::new(match self {
            Self::Continue => "progress.continue",
            Self::Abort => "progress.abort",
        })
    }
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
    let mut contributions = vec![
        command(CONTINUE, "commands.continue"),
        command(ABORT, "commands.abort"),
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

pub(crate) const NOTIFICATIONS: [(&str, &str, Severity); 5] = [
    ("git.continued", "outcomes.continued", Severity::Information),
    ("git.aborted", "outcomes.aborted", Severity::Information),
    (
        "git.nothing-to-continue",
        "outcomes.nothing-to-continue",
        Severity::Information,
    ),
    (
        "git.nothing-to-abort",
        "outcomes.nothing-to-abort",
        Severity::Information,
    ),
    ("git.unresolved", "outcomes.unresolved", Severity::Warning),
];

/// The subcommand of `git` that goes on with an operation, or aborts it.
fn subcommand(operation: InProgress) -> &'static str {
    match operation {
        InProgress::Merge => "merge",
        InProgress::Rebase => "rebase",
        InProgress::CherryPick => "cherry-pick",
        InProgress::Revert => "revert",
        InProgress::ApplyMailbox => "am",
        InProgress::Bisect => "bisect",
    }
}

/// The paths of the repository that the index has with conflicts, once each.
pub fn conflicted(repository: &gix::Repository) -> Read<Vec<String>> {
    let index = repository.index_or_empty().map_err(ReadError::of)?;
    let mut paths: Vec<String> = index
        .entries()
        .iter()
        .filter(|entry| entry.stage_raw() != 0)
        .map(|entry| entry.path(&index).to_str_lossy().into_owned())
        .collect();
    paths.dedup();
    Ok(paths)
}

/// Whether a text has a line that starts a conflict or ends one.
fn has_markers(text: &str) -> bool {
    text.lines()
        .any(|line| line.starts_with("<<<<<<<") || line.starts_with(">>>>>>>"))
}

impl Git {
    /// Runs Continue or Abort; `None` when the command is not one of them.
    pub(crate) async fn conflict_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        let step = match command {
            CONTINUE => Step::Continue,
            ABORT => Step::Abort,
            _ => return None,
        };
        let nothing = match step {
            Step::Continue => "git.nothing-to-continue",
            Step::Abort => "git.nothing-to-abort",
        };
        // Without a repository nothing waits either.
        if !self.repository_now().await {
            return Some(self.say(nothing));
        }
        // The state the plugin read last: it reads it after every change of `.git` and every operation, and the
        // operation reads it again before it runs. A command answers at once so (the scenario of acceptance sees
        // the answer of the command it ran, not of a thread that ends later).
        let snapshot = match self.snapshot() {
            Some(snapshot) => Some(snapshot),
            None => self.read_snapshot_now().await,
        };
        let waits = snapshot.and_then(|snapshot| snapshot.operation);
        if waits.is_none() {
            return Some(self.say(nothing));
        }
        if !self.host.project.is_trusted() {
            let told = self.failed(&Failure::untrusted(), &Operation::Conflict(step));
            self.tell(told);
            return Some(Ok(()));
        }
        Some(self.enqueue(Operation::Conflict(step)))
    }

    /// The paths of the repository with conflicts now.
    pub(crate) async fn read_conflicted(&self) -> Vec<String> {
        let Some(opened) = self.state().repository.clone() else {
            return Vec::new();
        };
        let read = self
            .read
            .run(move |_| conflicted(&opened.repository.to_thread_local()))
            .await;
        match read {
            Ok(Ok(paths)) => paths,
            Ok(Err(_)) | Err(worker::Gone) => Vec::new(),
        }
    }

    /// The items on top of the list of the branches while an operation waits: Continue, Abort, and the files
    /// with conflicts, which open in the editor.
    pub(crate) async fn conflict_items(&self) -> Vec<PickItem> {
        let item = |label: PickLabel, command: &str, arguments: Vec<Argument>| PickItem {
            label,
            detail: None,
            icon: None,
            group_key: None,
            pinned: true,
            command: CommandTarget {
                command: command.into(),
                arguments,
            },
        };
        let mut items = vec![
            item(
                PickLabel::Message(Message::new("branches.continue")),
                CONTINUE,
                Vec::new(),
            ),
            item(
                PickLabel::Message(Message::new("branches.abort")),
                ABORT,
                Vec::new(),
            ),
        ];
        let Some(location) = self.location() else {
            return items;
        };
        for path in self.read_conflicted().await {
            // A file outside of the project is not opened by the editor.
            let Some(in_project) = location.in_project(&path) else {
                continue;
            };
            items.push(PickItem {
                icon: Some(Icon::File(in_project.clone())),
                group_key: Some("branches.conflicts".into()),
                pinned: false,
                ..item(
                    PickLabel::Data(in_project.clone()),
                    OPEN_FILE,
                    vec![Argument::new("path", in_project)],
                )
            });
        }
        items
    }

    /// The files that still have conflict markers: in the file `git` would take, or in the open document.
    async fn unresolved(&self, conflicted: &[String]) -> Result<Vec<String>, Failure> {
        let Some(target) = self.target() else {
            return Ok(conflicted.to_vec());
        };
        let mut arguments: Vec<String> =
            ["grep", "-l", "-I", "-e", "^<<<<<<<", "-e", "^>>>>>>>", "--"]
                .map(str::to_owned)
                .to_vec();
        arguments.extend(conflicted.iter().cloned());
        let found = match self
            .queue
            .run(&target, GitRun::new(Access::Read, arguments))
            .await
        {
            Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
            // `git grep` found nothing.
            Err(failure) if failure.code == Some(1) => String::new(),
            Err(failure) => return Err(failure),
        };
        let mut unresolved: Vec<String> = found.lines().map(str::to_owned).collect();
        let location = self.location();
        for path in conflicted {
            let in_project = location
                .as_ref()
                .and_then(|location| location.in_project(path));
            let open = in_project.and_then(|path| self.host.documents.text(path));
            if open.is_some_and(|open| has_markers(&open.text)) && !unresolved.contains(path) {
                unresolved.push(path.clone());
            }
        }
        unresolved.sort();
        Ok(unresolved)
    }

    /// Runs Continue or Abort for the operation that waits.
    pub(crate) async fn conflict_operate(&self, operation: &Operation, step: Step) -> Option<Told> {
        let nothing = match step {
            Step::Continue => "git.nothing-to-continue",
            Step::Abort => "git.nothing-to-abort",
        };
        let Some(waits) = self
            .read_snapshot_now()
            .await
            .and_then(|snapshot| snapshot.operation)
        else {
            return Some(Told::new(nothing));
        };
        let verb = subcommand(waits);
        if step == Step::Abort {
            let arguments = match waits {
                InProgress::Bisect => vec!["bisect".to_owned(), "reset".into()],
                _ => vec![verb.to_owned(), "--abort".into()],
            };
            return Some(
                match self.run_git(operation, Access::Write, arguments).await {
                    Ok(_) => Told::new("git.aborted"),
                    Err(failure) => self.failed(&failure, operation),
                },
            );
        }
        if waits == InProgress::Bisect {
            return Some(Told::new(nothing));
        }
        let conflicted = self.read_conflicted().await;
        if !conflicted.is_empty() {
            let unresolved = match self.unresolved(&conflicted).await {
                Ok(unresolved) => unresolved,
                Err(failure) => return Some(self.failed(&failure, operation)),
            };
            if !unresolved.is_empty() {
                return Some(Told::new("git.unresolved").with("files", unresolved.join(", ")));
            }
            // Resolved: `git add` marks them so; a file the user deleted is a deletion.
            let mut arguments: Vec<String> = ["add", "-A", "--"].map(str::to_owned).to_vec();
            arguments.extend(conflicted);
            if let Err(failure) = self.run_git(operation, Access::Write, arguments).await {
                return Some(self.failed(&failure, operation));
            }
        }
        let arguments = vec![verb.to_owned(), "--continue".into()];
        Some(
            match self.run_git(operation, Access::Write, arguments).await {
                Ok(_) => Told::new("git.continued"),
                // A rebase that meets the conflicts of its next commit stops again.
                Err(failure) => {
                    let as_what = match waits {
                        InProgress::Rebase => Operation::Rebase {
                            branch: String::new(),
                        },
                        _ => operation.clone(),
                    };
                    self.failed(&failure, &as_what)
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-7: a conflict marker starts a line; the same characters inside a line are text.
    #[test]
    fn git7_conflict_markers_start_their_lines() {
        assert!(has_markers(
            "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> topic\n"
        ));
        assert!(has_markers(">>>>>>> topic"));
        assert!(!has_markers("a\nb <<<<<<< c\n=======\n"));
        assert!(!has_markers(""));
    }
}
