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
    pick_lists::PickItem,
    search::CommandTarget,
    texts::{Label, Message},
};

use crate::{
    Git,
    failure::Failure,
    history::{self, pick::Pick},
    operations::{Operation, Told},
    repository::{Operation as InProgress, Read, ReadError},
    run::{Access, GitRun},
    worker,
};

/// Actions.
pub const CONTINUE: &str = "git.continue";
pub const ABORT: &str = "git.abort";
/// Leaves the commit out that a rebase, a cherry-pick or a revert stopped at, and goes on (G20, GT-156).
pub const SKIP: &str = "git.skip-commit";
/// The command that opens a file of the project in the editor (`editor.open-file` of the core).
const OPEN_FILE: &str = "editor.open-file";

/// What the user asked to do with the operation that waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Abort,
    /// The commit that has the conflicts is left out.
    Skip,
}

impl Step {
    pub(crate) fn message(self) -> Message {
        Message::new(match self {
            Self::Continue => "progress.continue",
            Self::Abort => "progress.abort",
            Self::Skip => "progress.skip",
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
        command(SKIP, "commands.skip-commit"),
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

pub(crate) const NOTIFICATIONS: [(&str, &str, Severity); 7] = [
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
    ("git.skipped", "outcomes.skipped", Severity::Information),
    (
        "git.nothing-to-skip",
        "outcomes.nothing-to-skip",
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

/// What says that there is nothing to do.
fn nothing_to(step: Step) -> &'static str {
    match step {
        Step::Continue => "git.nothing-to-continue",
        Step::Abort => "git.nothing-to-abort",
        Step::Skip => "git.nothing-to-skip",
    }
}

/// Whether an operation puts commits one after another, one of which can be left out.
fn has_commits(operation: InProgress) -> bool {
    !matches!(operation, InProgress::Merge | InProgress::Bisect)
}

/// What a failure of the next commit is told as: a rebase that stops again is a rebase with conflicts.
fn stopped_again(waits: InProgress, operation: &Operation) -> Operation {
    match waits {
        InProgress::Rebase => Operation::Rebase {
            branch: String::new(),
        },
        _ => match pick_of(waits) {
            Some(pick) => Operation::History(history::Step::Pick {
                pick,
                commits: Vec::new(),
            }),
            None => operation.clone(),
        },
    }
}

/// What an operation that puts commits of the log onto the branch does with them.
fn pick_of(waits: InProgress) -> Option<Pick> {
    match waits {
        InProgress::CherryPick => Some(Pick::Take),
        InProgress::Revert => Some(Pick::Revert),
        _ => None,
    }
}

/// The first line of the message of the commit an operation stopped at.
fn stopped_at(repository: &gix::Repository, operation: InProgress) -> Option<String> {
    let name = match operation {
        InProgress::Rebase | InProgress::ApplyMailbox => "REBASE_HEAD",
        InProgress::CherryPick => "CHERRY_PICK_HEAD",
        InProgress::Revert => "REVERT_HEAD",
        InProgress::Merge | InProgress::Bisect => return None,
    };
    let id = repository.find_reference(name).ok()?.id().detach();
    let commit = repository.find_commit(id).ok()?;
    let message = commit.message_raw().ok()?.to_str_lossy();
    message.lines().next().map(str::to_owned)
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

impl Git {
    /// Runs Continue or Abort; `None` when the command is not one of them.
    pub(crate) async fn conflict_command(&self, command: &str) -> Option<Result<(), ApiError>> {
        let step = match command {
            CONTINUE => Step::Continue,
            ABORT => Step::Abort,
            SKIP => Step::Skip,
            _ => return None,
        };
        let nothing = nothing_to(step);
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
        if waits.is_none_or(|waits| step == Step::Skip && !has_commits(waits)) {
            return Some(self.say(nothing));
        }
        if !self.host.project.is_trusted() {
            let told = self.failed(&Failure::untrusted(), &Operation::Conflict(step));
            self.tell(told);
            return Some(Ok(()));
        }
        // Abort takes back the resolved conflicts: asked first (review A, finding 14).
        if let (Step::Abort, Some(waits)) = (step, waits) {
            return Some(self.ask_to_abort(waits));
        }
        // Skip takes a commit out of the branch: asked first, with its message.
        if let (Step::Skip, Some(waits)) = (step, waits) {
            return Some(self.ask_to_skip(waits).await);
        }
        Some(self.enqueue(Operation::Conflict(step)))
    }

    /// The message of the commit that waits, for the question before it is left out.
    pub(crate) async fn read_stopped_at(&self, waits: InProgress) -> Option<String> {
        let opened = self.state().repository.clone()?;
        let read = self
            .read
            .run(move |_| stopped_at(&opened.repository.to_thread_local(), waits));
        read.await.ok()?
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

    /// The items on top of the list of the branches while an operation waits: the window of the conflicts, Continue,
    /// Skip Commit where there is one to skip, Abort, and the files
    /// with conflicts, which open in the editor.
    pub(crate) async fn conflict_items(&self, waits: InProgress) -> Vec<PickItem> {
        let item = |label: Label, command: &str, arguments: Vec<Argument>| PickItem {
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
                Label::Message(Message::new("branches.resolve")),
                crate::merge::commands::RESOLVE,
                Vec::new(),
            ),
            item(
                Label::Message(Message::new("branches.continue")),
                CONTINUE,
                Vec::new(),
            ),
            item(
                Label::Message(Message::new("branches.abort")),
                ABORT,
                Vec::new(),
            ),
        ];
        if has_commits(waits) {
            // After Continue.
            items.insert(
                2,
                item(
                    Label::Message(Message::new("branches.skip")),
                    SKIP,
                    Vec::new(),
                ),
            );
        }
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
                    Label::Data(in_project.clone()),
                    OPEN_FILE,
                    vec![Argument::new("path", in_project)],
                )
            });
        }
        items
    }

    /// The operation that waits goes on to its end, which is told as `done`, or to the next commit with conflicts. A commit
    /// of which nothing is left is passed over (G9).
    async fn go_on(
        &self,
        operation: &Operation,
        waits: InProgress,
        arguments: Vec<String>,
        done: &'static str,
    ) -> Told {
        let ran = self.run_git(operation, Access::Write, arguments).await;
        let ran = match pick_of(waits) {
            Some(pick) => self.past_the_empty(operation, pick, ran).await.map(|_| ()),
            None => ran.map(|_| ()),
        };
        match ran {
            Ok(()) => Told::new(done),
            Err(failure) => self.failed(&failure, &stopped_again(waits, operation)),
        }
    }

    /// Runs Continue or Abort for the operation that waits.
    pub(crate) async fn conflict_operate(&self, operation: &Operation, step: Step) -> Option<Told> {
        let nothing = nothing_to(step);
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
        if waits == InProgress::Bisect || step == Step::Skip && !has_commits(waits) {
            return Some(Told::new(nothing));
        }
        if step == Step::Skip {
            let arguments = vec![verb.to_owned(), "--skip".into()];
            return Some(self.go_on(operation, waits, arguments, "git.skipped").await);
        }
        let conflicted = self.read_conflicted().await;
        if !conflicted.is_empty() {
            // The rule of the window Commit too (review A, findings 9 and 17).
            let unresolved = match self.with_markers(&conflicted).await {
                Ok(unresolved) => unresolved,
                Err(failure) => return Some(self.failed(&failure, operation)),
            };
            if !unresolved.is_empty() {
                return Some(Told::new("git.unresolved").with("files", unresolved.join(", ")));
            }
            // Resolved: `git add` marks them so; a file the user deleted is a deletion. The paths are paths, not
            // patterns: `pages/[id].tsx` is not `pages/i.tsx` (review A, finding 10).
            let mut arguments: Vec<String> = ["add", "-A", "--"].map(str::to_owned).to_vec();
            arguments.extend(conflicted);
            let run = GitRun {
                environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                ..GitRun::new(Access::Write, arguments)
            };
            if let Err(failure) = self.run_git_as(operation, run).await {
                return Some(self.failed(&failure, operation));
            }
        }
        let arguments = vec![verb.to_owned(), "--continue".into()];
        Some(
            self.go_on(operation, waits, arguments, "git.continued")
                .await,
        )
    }
}
