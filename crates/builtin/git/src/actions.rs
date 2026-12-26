//! The branches and the network for the user (GIT-4, GIT-5, UI-7): the status item of the branch, the list of
//! the branches, the prompt of a new branch, the actions of Find Action. Step 7 of stage 3, docs/decisions/0057.
//!
//! - The status item `git.branch` shows the branch with its icon, the short id of the commit when HEAD is not on a
//!   branch, a merge or a rebase that is in progress, and with arrows how many commits the upstream does not have
//!   and the other way round; it follows the state of the repository the plugin reads anyway, without asking
//!   again. A project without a repository has no item. Pressing it shows the list above it.
//! - The list `git.branches` ([`branch_list`]): the actions on top whatever is typed, the recent branches, the local
//!   ones, the ones of the remotes, the tags. A branch or a tag leads to its actions, the same list with the branch as
//!   its context: check out, a new branch from it, merge it into the current one, rebase the current one onto it,
//!   delete it. The items are read with `gix` on a thread of the plugin when the list is shown.
//! - Every write goes through [`crate::operations`]; an action without a repository says so.

use std::sync::{Mutex, MutexGuard, PoisonError};

use webcyclone_plugin_api::{
    BoxFuture,
    background::BackgroundTask,
    command_handler::CommandHandler,
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_list_handler::PickListHandler,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    status_bar::{Side, Status, StatusItem, StatusLevel},
    texts::{Label, Message},
    values::{Value, ValueKind},
};

use crate::{
    Git, branch_list,
    branch_options::TOGGLE_FAVORITE,
    branch_tree::TAG,
    branches::{self, LOCAL, NameProblem, REMOTE},
    history::Rewritten,
    operations::{self, Cancelled, Operation, short},
    push::commands::PUSH_NOW,
    repository::{Head, Operation as InProgress, Snapshot},
};

/// The status item of the branch.
pub const BRANCH_ITEM: &str = "git.branch";
/// The status item of the operation that runs.
pub const OPERATION_ITEM: &str = "git.operation";
/// The list of the branches and of the actions of a branch.
pub const BRANCHES: &str = "git.branches";
/// The prompt for the name of a new branch.
pub const NEW_BRANCH_NAME: &str = "git.new-branch-name";

/// Actions: commands without required parameters (Find Action, key bindings, the scenario of acceptance).
pub const SHOW_BRANCHES: &str = "git.branches";
pub const NEW_BRANCH: &str = "git.new-branch";
pub const FETCH: &str = "git.fetch";
pub const PULL: &str = "git.pull";
pub const PUSH: &str = "git.push";
pub const CANCEL: &str = "git.cancel";

/// Commands of the list and of the prompt, with the branch by its full name.
pub const BRANCH_ACTIONS: &str = "git.branch-actions";
pub const CREATE_BRANCH: &str = "git.create-branch";
/// New Branch without Checkout… (G32).
pub const NEW_BRANCH_ONLY: &str = "git.new-branch-only";
/// The parameter of [`CREATE_BRANCH`] that leaves the person where they are, with any text.
const STAY: &str = "stay";
pub const CHECKOUT: &str = "git.checkout";
pub const DELETE_BRANCH: &str = "git.delete-branch";
pub const MERGE: &str = "git.merge";
pub const REBASE: &str = "git.rebase";

/// What the status item of the branch shows now; told to the core when it changes.
#[derive(Default)]
pub(crate) struct Branching {
    shown: Mutex<Option<Status>>,
    pub(crate) operations: operations::Operations,
    rewritten: Mutex<Option<Rewritten>>,
}

impl Branching {
    /// The branch that may go back to where it was before its commits were made anew (G8).
    pub(crate) fn rewritten(&self) -> MutexGuard<'_, Option<Rewritten>> {
        let rewritten = self.rewritten.lock();
        rewritten.unwrap_or_else(PoisonError::into_inner)
    }
}

/// The contributions of the branches and of the network: a block of their own beside the ones of step 3.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters: Vec<Parameter>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let text = |name: &str, required: bool| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let branch = || vec![text("branch", true)];
    let mut contributions = vec![
        StatusItem {
            id: BRANCH_ITEM.into(),
            side: Side::Right,
            // At the edge, after the items of the document (10–30), as the reference has it.
            order: 5,
            initial: None,
        }
        .into(),
        StatusItem {
            id: OPERATION_ITEM.into(),
            side: Side::Right,
            order: 40,
            initial: None,
        }
        .into(),
        PickList {
            id: BRANCHES.into(),
            title_key: "branches.title".into(),
            placeholder_key: Some("branches.filter".into()),
        }
        .into(),
        TextPrompt {
            id: NEW_BRANCH_NAME.into(),
            title_key: "branches.new-title".into(),
            placeholder_key: Some("branches.new-placeholder".into()),
            command: CREATE_BRANCH.into(),
        }
        .into(),
        BackgroundTask {
            id: operations::TASK.into(),
            at_start: false,
        }
        .into(),
        command(SHOW_BRANCHES, "commands.branches", Vec::new()),
        command(NEW_BRANCH, "commands.new-branch", vec![text("from", false)]),
        command(
            NEW_BRANCH_ONLY,
            "commands.new-branch-only",
            vec![text("from", false)],
        ),
        command(FETCH, "commands.fetch", Vec::new()),
        command(PULL, "commands.pull", Vec::new()),
        command(PUSH, "commands.push", Vec::new()),
        command(CANCEL, "commands.cancel", Vec::new()),
        command(BRANCH_ACTIONS, "commands.branch-actions", branch()),
        command(
            CREATE_BRANCH,
            "commands.create-branch",
            vec![text("text", true), text("from", false), text(STAY, false)],
        ),
        command(CHECKOUT, "commands.checkout", branch()),
        command(DELETE_BRANCH, "commands.delete-branch", branch()),
        command(MERGE, "commands.merge", branch()),
        command(REBASE, "commands.rebase", branch()),
    ];
    for (id, text_key, severity) in NOTIFICATIONS {
        let (id, text_key): (&str, &str) = (id, text_key);
        let actions = match id {
            // SEC-2: the one thing that makes it work.
            "git.failed.untrusted" => vec![NotificationAction {
                title_key: "notifications.trust".into(),
                command: "app.trust-project".into(),
            }],
            crate::delete::DELETED => crate::delete::of_a_local(),
            "git.pulled" => crate::incoming::of_an_update(),
            "git.failed.branch-in-worktree" => crate::worktrees::of_a_taken_branch(),
            // The operation waits: going back is one press away (step 8, docs/decisions/0059).
            "git.failed.conflict-merge"
            | "git.failed.conflict-rebase"
            | "git.failed.conflict-cherry-pick"
            | "git.failed.conflict-revert" => {
                vec![NotificationAction {
                    title_key: "notifications.abort".into(),
                    command: crate::conflicts::ABORT.into(),
                }]
            }
            // G50: what makes the action possible.
            "git.no-remote" => vec![NotificationAction {
                title_key: "remotes.add".into(),
                command: crate::remotes::ADD.into(),
            }],
            id if id.starts_with("git.no-repository-") => vec![NotificationAction {
                title_key: "commands.create-repository".into(),
                command: crate::remotes::CREATE_REPOSITORY.into(),
            }],
            // A branch that the server did not have is what a merge request is made of (G30).
            "git.pushed-new" | "git.pushed-created" => vec![NotificationAction {
                title_key: "commands.review-create".into(),
                command: crate::review::commands::CREATE.into(),
            }],
            _ => Vec::new(),
        };
        contributions.push(
            Notification {
                id: id.into(),
                severity,
                text_key: text_key.into(),
                actions,
            }
            .into(),
        );
    }
    contributions
}

/// The notifications of the operations: what was done, why not, and what the action needs.
const NOTIFICATIONS: [(&str, &str, Severity); 52] = [
    ("git.pushed", "outcomes.pushed", Severity::Information),
    (
        "git.pushed-new",
        "outcomes.pushed-new",
        Severity::Information,
    ),
    (
        "git.pushed-created",
        "outcomes.pushed-created",
        Severity::Information,
    ),
    (
        "git.pushed-upstream",
        "outcomes.pushed-upstream",
        Severity::Information,
    ),
    (
        "git.push-up-to-date",
        "outcomes.push-up-to-date",
        Severity::Information,
    ),
    ("git.fetched", "outcomes.fetched", Severity::Information),
    (
        "git.fetch-up-to-date",
        "outcomes.fetch-up-to-date",
        Severity::Information,
    ),
    ("git.pulled", "outcomes.pulled", Severity::Information),
    (
        "git.pull-up-to-date",
        "outcomes.pull-up-to-date",
        Severity::Information,
    ),
    ("git.merged", "outcomes.merged", Severity::Information),
    (
        "git.merge-up-to-date",
        "outcomes.merge-up-to-date",
        Severity::Information,
    ),
    ("git.rebased", "outcomes.rebased", Severity::Information),
    ("git.deleted", "outcomes.deleted", Severity::Information),
    ("git.cancelled", "outcomes.cancelled", Severity::Information),
    (
        "git.nothing-to-cancel",
        "outcomes.nothing-to-cancel",
        Severity::Information,
    ),
    (
        "git.no-repository-branches",
        "outcomes.no-repository-branches",
        Severity::Warning,
    ),
    (
        "git.no-repository-new-branch",
        "outcomes.no-repository-new-branch",
        Severity::Warning,
    ),
    (
        "git.no-repository-fetch",
        "outcomes.no-repository-fetch",
        Severity::Warning,
    ),
    (
        "git.no-repository-pull",
        "outcomes.no-repository-pull",
        Severity::Warning,
    ),
    (
        "git.no-repository-push",
        "outcomes.no-repository-push",
        Severity::Warning,
    ),
    ("git.no-upstream", "outcomes.no-upstream", Severity::Warning),
    (
        "git.not-pushed-yet",
        "outcomes.not-pushed-yet",
        Severity::Warning,
    ),
    (
        "git.index-repaired",
        "outcomes.index-repaired",
        Severity::Warning,
    ),
    (
        "git.index-not-checked",
        "outcomes.index-not-checked",
        Severity::Warning,
    ),
    ("git.no-remote", "outcomes.no-remote", Severity::Warning),
    ("git.detached", "outcomes.detached", Severity::Warning),
    ("git.failed.no-git", "failed.no-git", Severity::Error),
    ("git.failed.too-old", "failed.too-old", Severity::Error),
    (
        "git.failed.untrusted",
        "failed.untrusted",
        Severity::Warning,
    ),
    ("git.failed.locked", "failed.locked", Severity::Error),
    ("git.failed.not-saved", "failed.not-saved", Severity::Error),
    (
        "git.failed.hook-rejected",
        "failed.hook-rejected",
        Severity::Error,
    ),
    (
        "git.failed.conflict-merge",
        "failed.conflict-merge",
        Severity::Warning,
    ),
    (
        "git.failed.conflict-rebase",
        "failed.conflict-rebase",
        Severity::Warning,
    ),
    (
        "git.failed.conflict-cherry-pick",
        "failed.conflict-cherry-pick",
        Severity::Warning,
    ),
    (
        "git.failed.conflict-revert",
        "failed.conflict-revert",
        Severity::Warning,
    ),
    (
        "git.failed.local-changes",
        "failed.local-changes",
        Severity::Error,
    ),
    (
        "git.failed.untracked-files",
        "failed.untracked-files",
        Severity::Error,
    ),
    ("git.failed.unmerged", "failed.unmerged", Severity::Error),
    (
        "git.failed.unstaged-changes",
        "failed.unstaged-changes",
        Severity::Error,
    ),
    (
        "git.failed.not-fully-merged",
        "failed.not-fully-merged",
        Severity::Error,
    ),
    (
        "git.failed.branch-in-worktree",
        "failed.branch-in-worktree",
        Severity::Error,
    ),
    (
        "git.failed.already-exists",
        "failed.already-exists",
        Severity::Error,
    ),
    ("git.failed.diverged", "failed.diverged", Severity::Error),
    (
        "git.failed.fetch-first",
        "failed.fetch-first",
        Severity::Error,
    ),
    (
        "git.failed.non-fast-forward",
        "failed.non-fast-forward",
        Severity::Error,
    ),
    (
        "git.failed.remote-rejected",
        "failed.remote-rejected",
        Severity::Error,
    ),
    ("git.failed.no-access", "failed.no-access", Severity::Error),
    (
        "git.failed.repository-not-found",
        "failed.repository-not-found",
        Severity::Error,
    ),
    (
        "git.failed.unreachable",
        "failed.unreachable",
        Severity::Error,
    ),
    (
        "git.failed.unknown-path",
        "failed.unknown-path",
        Severity::Error,
    ),
    ("git.failed.other", "failed.other", Severity::Error),
];

pub(crate) fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

pub(crate) fn unexpected(call: &str) -> ApiError {
    ApiError {
        code: "git.unexpected-call".into(),
        place: format!("plugin git, {call}"),
        message: "the plugin has nothing for this call".into(),
        expected: "a call for a contribution of the manifest".into(),
        fix: "make the manifest and the handlers of the plugin agree".into(),
        source: None,
    }
}

fn plain(key: &str) -> Label {
    Label::Message(Message::new(key))
}

fn target(command: &str, arguments: Vec<Argument>) -> CommandTarget {
    CommandTarget {
        command: command.into(),
        arguments,
    }
}

/// `origin/main ↑1 ↓2`: data, shown as it is.
pub(crate) fn upstream_detail(
    upstream: Option<&str>,
    ahead_behind: Option<(u32, u32)>,
) -> Option<String> {
    let upstream = upstream?;
    let arrows = match ahead_behind {
        Some((0, 0)) | None => String::new(),
        Some((ahead, 0)) => format!(" ↑{ahead}"),
        Some((0, behind)) => format!(" ↓{behind}"),
        Some((ahead, behind)) => format!(" ↑{ahead} ↓{behind}"),
    };
    Some(format!("{upstream}{arrows}"))
}

impl Git {
    fn branching_shown(&self) -> std::sync::MutexGuard<'_, Option<Status>> {
        self.branching
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The status item of the branch as the state of the repository says, told to the core when it changed.
    pub(crate) async fn show_branch(&self) {
        let status = match self.snapshot() {
            None => None,
            Some(snapshot) => Some(self.branch_status(&snapshot).await),
        };
        {
            let mut shown = self.branching_shown();
            if *shown == status {
                return;
            }
            shown.clone_from(&status);
        }
        let _ = self.host.status_bar.update(BRANCH_ITEM.into(), status);
    }

    async fn branch_status(&self, snapshot: &Snapshot) -> Status {
        let short_id = |commit: &str| commit.chars().take(8).collect::<String>();
        let (branch, text, tooltip) = match &snapshot.head {
            Head::Branch { name, .. } | Head::Unborn { name } => {
                let shown = self.with_repository(name);
                let message = |key: &str| Message::new(key).with("branch", shown.clone());
                let (text, tooltip) = match snapshot.upstream.as_ref() {
                    Some(upstream) => {
                        let (ahead, behind) = upstream.ahead_behind.unwrap_or((0, 0));
                        let key = match (ahead, behind) {
                            (0, 0) => "status.branch",
                            (_, 0) => "status.ahead",
                            (0, _) => "status.behind",
                            _ => "status.both",
                        };
                        let text = message(key)
                            .with("ahead", ahead.to_string())
                            .with("behind", behind.to_string());
                        // As old as the last Fetch is what the arrows say (G36).
                        let tooltip = match self.last_answer() {
                            Some(time) => message("status.tooltip-fetched").with("time", time),
                            None => message("status.tooltip-upstream"),
                        };
                        let tooltip = tooltip
                            .with("upstream", upstream.name.clone())
                            .with("ahead", ahead.to_string())
                            .with("behind", behind.to_string());
                        (text, tooltip)
                    }
                    None => (message("status.branch"), message("status.tooltip")),
                };
                (name.clone(), text, tooltip)
            }
            Head::Detached { commit } => {
                let id = short_id(commit);
                // A rebase leaves HEAD off the branch it rebases: that one is named.
                let rebased = match snapshot.operation {
                    Some(InProgress::Rebase) => self.rebased_branch().await,
                    _ => None,
                };
                let branch = rebased.unwrap_or_else(|| id.clone());
                let text =
                    Message::new("status.detached").with("commit", self.with_repository(&id));
                let tooltip = Message::new("status.tooltip-detached").with("commit", id);
                (branch, text, tooltip)
            }
        };
        let (text, tooltip, level) = match snapshot.operation {
            None => (text, tooltip, StatusLevel::Normal),
            Some(operation) => {
                let (key, tooltip) = match operation {
                    InProgress::Merge => ("status.merging", "status.tooltip-merging"),
                    InProgress::Rebase => ("status.rebasing", "status.tooltip-rebasing"),
                    InProgress::CherryPick => ("status.cherry-picking", "status.tooltip-operation"),
                    InProgress::Revert => ("status.reverting", "status.tooltip-operation"),
                    InProgress::Bisect => ("status.bisecting", "status.tooltip-operation"),
                    InProgress::ApplyMailbox => ("status.applying", "status.tooltip-operation"),
                };
                let text = Message::new(key).with("branch", branch.clone());
                let tooltip = Message::new(tooltip).with("branch", branch);
                (text, tooltip, StatusLevel::Warning)
            }
        };
        Status {
            text,
            tooltip: Some(tooltip),
            level,
            command: Some(SHOW_BRANCHES.into()),
            icon: Some(Icon::Action(ActionIcon::Branch)),
        }
    }

    /// The branch a rebase rebases, as `git branch` names the place of HEAD: `(no branch, rebasing topic)`. A
    /// read of the system `git` (the plugin reads no file itself, AR-3), only while a rebase waits.
    async fn rebased_branch(&self) -> Option<String> {
        let target = self.target()?;
        let run = crate::run::GitRun::new(
            crate::run::Access::Read,
            ["branch", "--list", "--format=%(HEAD)%(refname)"],
        );
        let output = self.queue.run(&target, run).await.ok()?;
        let output = String::from_utf8_lossy(&output.stdout);
        output.lines().find_map(|line| {
            let rest = line.strip_prefix("*(no branch, rebasing ")?;
            Some(rest.strip_suffix(')')?.to_owned())
        })
    }

    /// The repository, once the task has looked for it: an action right after the start waits a little for
    /// it, instead of saying that there is none.
    ///
    /// It waits for the news that the repository was looked for, not for the task to have nothing to do: the
    /// statuses that the task reads after it are not needed here. It waited for an idle task by polling with a
    /// timer of 20 ms before (step 7); the timer of a test of GPUI runs only when the test moves its clock, so a
    /// command that came while the statuses were read waited for ever (docs/plans/stage-3/report-step-8.md,
    /// `application branches::git4_a_command_while_the_plugin_reads_the_statuses_is_not_held`). The timer is
    /// only the limit now.
    pub(crate) async fn repository_now(&self) -> bool {
        let looked =
            crate::blame::first(self.known_repository(), self.host.background.sleep(2_000));
        match looked.await {
            Some(found) => found.is_some(),
            None => self.target().is_some(),
        }
    }

    /// Tells the user something that is not an outcome of an operation, such as that there is no repository.
    pub(crate) fn say(&self, notification: &'static str) -> Result<(), ApiError> {
        self.tell(operations::Told {
            notification,
            arguments: Vec::new(),
        });
        Ok(())
    }

    fn show_list(&self, context: Option<String>) -> Result<(), ApiError> {
        let anchor = PickAnchor::StatusItem(BRANCH_ITEM.into());
        self.host.pick_lists.show(BRANCHES.into(), context, anchor)
    }

    /// The prompt of a new branch from `from` (or from HEAD): a branch of a remote gives its name.
    fn ask_name(
        &self,
        from: Option<String>,
        stays: bool,
        initial: String,
        error: Option<Message>,
    ) -> Result<(), ApiError> {
        let from = from.map(|from| Argument::new("from", from));
        let stays = stays.then(|| Argument::new(STAY, "yes"));
        let arguments = from.into_iter().chain(stays).collect();
        self.host
            .dialogs
            .ask_text(NEW_BRANCH_NAME.into(), initial, error, arguments)
    }

    async fn create_branch(&self, arguments: &[Argument]) -> Result<(), ApiError> {
        let typed = text(arguments, "text").unwrap_or_default();
        let from = text(arguments, "from");
        let stays = text(arguments, STAY).is_some();
        if !self.repository_now().await {
            return self.say("git.no-repository-new-branch");
        }
        let name = typed.trim().to_owned();
        let branches = match self.read_branches().await {
            Ok(branches) => branches,
            Err(failure) => {
                let told = self.failed(&failure, &Operation::Fetch);
                self.tell(told);
                return Ok(());
            }
        };
        let problem = branches::check_name(&name, &branches).err();
        let cleaned = branches::cleaned(&name);
        if problem == Some(NameProblem::Invalid)
            && branches::check_name(&cleaned, &branches).is_ok()
        {
            // The nearest name is in the field: Enter takes it.
            let error = Message::new("branches.errors.cleaned").with("name", name);
            return self.ask_name(from, stays, cleaned, Some(error));
        }
        let error = problem.map(|problem| match problem {
            NameProblem::Empty => Message::new("branches.errors.empty"),
            NameProblem::Invalid => {
                Message::new("branches.errors.invalid").with("name", name.clone())
            }
            NameProblem::Taken => Message::new("branches.errors.taken").with("name", name.clone()),
        });
        if let Some(error) = error {
            // Asked again with what was typed, and why it is not taken.
            return self.ask_name(from, stays, typed, Some(error));
        }
        self.enqueue(match stays {
            true => Operation::CreateOnly { name, from },
            false => Operation::Create { name, from },
        })
    }

    /// The items of the list: the actions and the branches, or the actions of one branch.
    async fn items(&self, context: Option<String>) -> Result<Vec<PickItem>, ApiError> {
        let snapshot = self.snapshot();
        let current = match snapshot.as_ref().map(|snapshot| &snapshot.head) {
            Some(Head::Branch { name, .. } | Head::Unborn { name }) => Some(name.clone()),
            _ => None,
        };
        let shown = match self.read_branch_list().await {
            Ok(shown) => shown,
            Err(message) => {
                return Err(ApiError {
                    code: "git.unreadable".into(),
                    place: "plugin git, the list of branches".into(),
                    message,
                    expected: "a repository that git can read".into(),
                    fix: "check the repository with `git status` in a terminal".into(),
                    source: None,
                });
            }
        };
        Ok(match context {
            Some(branch) => {
                let is_favorite = shown.refs.favorites.contains(&branch);
                branch_actions(&branch, current.as_deref(), is_favorite)
            }
            None => {
                // An operation waits after a conflict: Continue, Abort and the files first (step 8).
                let mut waiting = match snapshot.and_then(|snapshot| snapshot.operation) {
                    Some(waits) => self.conflict_items(waits).await,
                    None => Vec::new(),
                };
                waiting.extend(self.repository_item());
                branch_list::items(&shown, waiting)
            }
        })
    }
}

/// What can be done with a branch: check it out, a new branch from it, merge it, rebase onto it, delete it.
/// The current one has only the new branch from it.
fn branch_actions(branch: &str, current: Option<&str>, is_favorite: bool) -> Vec<PickItem> {
    let name = short(branch).to_owned();
    let is_local = branch.starts_with(LOCAL);
    let is_current = is_local && Some(name.as_str()) == current;
    let with = |key: &str| {
        let message = Message::new(key).with("branch", name.clone());
        Label::Message(match current {
            Some(current) => message.with("current", current),
            None => message.with("current", "HEAD"),
        })
    };
    let item = |label: Label, command: &str| PickItem {
        label,
        detail: None,
        icon: None,
        group_key: None,
        pinned: false,
        command: target(command, vec![Argument::new("branch", branch)]),
    };
    let new_from = PickItem {
        command: target(NEW_BRANCH, vec![Argument::new("from", branch)]),
        ..item(with("branches.new-from"), NEW_BRANCH)
    };
    let favorite = match is_favorite {
        true => crate::branch_actions::NO_FAVORITE_KEY,
        false => crate::branch_actions::FAVORITE_KEY,
    };
    let favorite = item(plain(favorite), TOGGLE_FAVORITE);
    let new_only = PickItem {
        command: target(NEW_BRANCH_ONLY, vec![Argument::new("from", branch)]),
        ..item(with("branches.new-only"), NEW_BRANCH_ONLY)
    };
    let new_tree = item(plain("worktrees.new-from"), crate::worktrees::NEW);
    if is_current {
        return vec![new_from, new_only, new_tree, favorite];
    }
    let mut items = vec![
        item(plain("branches.checkout"), CHECKOUT),
        new_from,
        new_only,
        new_tree,
    ];
    if current.is_some() {
        items.push(item(with("branches.merge"), MERGE));
        items.push(item(with("branches.rebase"), REBASE));
    }
    if is_local {
        items.push(item(plain("branches.delete"), DELETE_BRANCH));
    } else if branch.starts_with(REMOTE) {
        items.push(item(plain("branches.delete-on-server"), DELETE_BRANCH));
    } else if branch.starts_with(TAG) {
        let of_the_tag = |key: &str, command: &str| PickItem {
            command: target(command, vec![Argument::new("tag", branch)]),
            ..item(plain(key), command)
        };
        items.push(of_the_tag("tags.push", crate::tags::PUSH));
        items.push(item(plain("branches.delete"), DELETE_BRANCH));
        items.push(of_the_tag("tags.delete-there", crate::tags::DELETE_THERE));
    }
    items.push(favorite);
    items
}

impl CommandHandler for Git {
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let branch = text(&args, "branch").unwrap_or_default();
            let without = match command.as_str() {
                SHOW_BRANCHES => "git.no-repository-branches",
                NEW_BRANCH | NEW_BRANCH_ONLY => "git.no-repository-new-branch",
                FETCH => "git.no-repository-fetch",
                PULL => "git.no-repository-pull",
                PUSH | PUSH_NOW => "git.no-repository-push",
                CANCEL => {
                    return match self.branching.operations.cancel() {
                        Cancelled::Done => Ok(()),
                        Cancelled::NothingRuns => self.say("git.nothing-to-cancel"),
                        // It changes the files: asked first (review A, finding 13).
                        Cancelled::NotCancellable(number) => self.ask_to_stop(number),
                    };
                }
                CREATE_BRANCH => return self.create_branch(&args).await,
                BRANCH_ACTIONS | CHECKOUT | DELETE_BRANCH | MERGE | REBASE => {
                    "git.no-repository-branches"
                }
                _ => {
                    // The list Branches (G1, docs/decisions/0195).
                    if let Some(done) = self.branch_list_command(&command, &args).await {
                        return done;
                    }
                    // The changes in the way of a checkout or a merge (G2, docs/decisions/0195).
                    if let Some(done) = self.smart_command(&command, &args) {
                        return done;
                    }
                    // Several branches, the ones of the person, the sides of a comparison (docs/decisions/0195).
                    if let Some(done) = self.together_command(&command, &args) {
                        return done;
                    }
                    // The working trees (G26, docs/decisions/0195).
                    if let Some(done) = self.worktrees_command(&command, &args).await {
                        return done;
                    }
                    // Tags (G46, docs/decisions/0195).
                    if let Some(done) = self.tags_command(&command, &args).await {
                        return done;
                    }
                    // What an update brought in (G22, docs/decisions/0195).
                    if let Some(done) = self.incoming_command(&command) {
                        return done;
                    }
                    // A file against a branch or an earlier version (G34, docs/decisions/0195).
                    if let Some(done) = self.against_command(&command, &args).await {
                        return done;
                    }
                    // A merge, a rebase and a pull with options (G33, docs/decisions/0195).
                    if let Some(done) = self.ways_command(&command, &args).await {
                        return done;
                    }
                    // The branches that nobody needs any more (G32, docs/decisions/0195).
                    if let Some(done) = self.clean_up_command(&command, &args).await {
                        return done;
                    }
                    // What a branch tracks (G32, docs/decisions/0195).
                    if let Some(done) = self.options_command(&command, &args) {
                        return done;
                    }
                    // What a deletion of a branch leads to (G3, docs/decisions/0195).
                    if let Some(done) = self.delete_command(&command, &args) {
                        return done;
                    }
                    // The tree of the branches (UI-24, step 6b, docs/decisions/0149).
                    if let Some(done) = self.branch_tree_command(&command, &args).await {
                        return done;
                    }
                    // What is done with a commit of the log (G8, docs/decisions/0197).
                    if let Some(done) = self.history_command(&command, &args).await {
                        return done;
                    }
                    // The log, the stash, the conflicts (step 8 of stage 3, docs/decisions/0059).
                    if let Some(done) = self.log_command(&command, &args).await {
                        return done;
                    }
                    if let Some(done) = self.stash_command(&command, &args).await {
                        return done;
                    }
                    // The tab Shelf of the window Commit (UI-27, docs/decisions/0153).
                    if let Some(done) = self.shelf_command(&command, &args).await {
                        return done;
                    }
                    if let Some(done) = self.confirm_command(&command, &args).await {
                        return done;
                    }
                    if let Some(done) = self.conflict_command(&command).await {
                        return done;
                    }
                    if let Some(done) = self.lines_command(&command).await {
                        return done;
                    }
                    if let Some(done) = self.blame_command(&command, &args).await {
                        return done;
                    }
                    if let Some(done) = self.merge_command(&command, &args).await {
                        return done;
                    }
                    // The console of the window Git (UI-25, docs/decisions/0150).
                    if let Some(done) = self.console_command(&command, &args).await {
                        return done;
                    }
                    // The window Commit (step 6 of stage 3, docs/decisions/0058).
                    if let Some(done) = self.commit_command(&command, args.clone()).await {
                        return done;
                    }
                    // The patches (G42, docs/decisions/0196).
                    if let Some(done) = self.patch_command(&command, &args).await {
                        return done;
                    }
                    // The pages on GitLab and GitHub (G31, docs/decisions/0199).
                    if let Some(done) = self.hosting_command(&command, &args).await {
                        return done;
                    }
                    // The window Push Commits (G24, docs/decisions/0199).
                    if let Some(done) = self.push_command(&command, &args).await {
                        return done;
                    }
                    // The remotes and a new repository (G50).
                    if let Some(done) = self.remotes_command(&command, &args).await {
                        return done;
                    }
                    // The keys of the signatures (G56).
                    if let Some(done) = self.signature_command(&command, &args).await {
                        return done;
                    }
                    // New and deleted files, and how Update Project brings the commits in (G56).
                    if let Some(done) = self.new_files_command(&command, &args) {
                        return done;
                    }
                    if let Some(done) = self.update_command(&command, &args) {
                        return done;
                    }
                    // Which repository of the project the window works with (G51).
                    if let Some(done) = self.repository_command(&command, &args).await {
                        return done;
                    }
                    // The window Merge Requests (G27, docs/decisions/0200).
                    if let Some(done) = self.jira_command(&command).await {
                        return done;
                    }
                    // The tasks (R33, docs/decisions/0206).
                    if let Some(done) = self.task_command(&command, &args).await {
                        return done;
                    }
                    // SonarQube (L30, docs/decisions/0209).
                    if let Some(done) = self.sonar_command(&command, &args).await {
                        return done;
                    }
                    if let Some(done) = self.review_command(&command, &args).await {
                        return done;
                    }
                    // Git ▸ of a file (G4, docs/decisions/0196).
                    if let Some(done) = self.files_command(&command, &args).await {
                        return done;
                    }
                    // The differences (step 5 of stage 3, docs/decisions/0056).
                    if let Some(done) = self.diff_command(&command, args).await {
                        return done;
                    }
                    return Err(unexpected(&format!("command {command}")));
                }
            };
            if !self.repository_now().await {
                return self.say(without);
            }
            match command.as_str() {
                SHOW_BRANCHES => self.show_list(None),
                BRANCH_ACTIONS => self.show_list(Some(branch)),
                NEW_BRANCH | NEW_BRANCH_ONLY => {
                    let from = text(&args, "from");
                    // From a branch of a remote: the name of its branch there.
                    let initial = from
                        .as_deref()
                        .and_then(|from| from.strip_prefix(REMOTE))
                        .and_then(|from| from.split_once('/'))
                        .map_or(String::new(), |(_, name)| name.to_owned());
                    self.ask_name(from, command == NEW_BRANCH_ONLY, initial, None)
                }
                FETCH => self.enqueue(Operation::Fetch),
                PULL => self.update_project(),
                PUSH => self.show_push(None),
                PUSH_NOW => self.enqueue(Operation::Push),
                CHECKOUT => self.checkout_or_ask(branch).await,
                DELETE_BRANCH if branch.starts_with(TAG) => self.delete_tag(&branch),
                DELETE_BRANCH => self.enqueue(Operation::Delete { branch }),
                MERGE => self.enqueue(Operation::Merge { branch }),
                REBASE => self.enqueue(Operation::Rebase { branch }),
                _ => Err(unexpected(&format!("command {command}"))),
            }
        })
    }
}

impl PickListHandler for Git {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        Box::pin(async move {
            match list.as_str() {
                BRANCHES => Git::items(self, context).await,
                // The filters of the log and the stash (step 8 of stage 3, docs/decisions/0059).
                _ => {
                    if let Some(items) = self.log_items(&list).await {
                        return items;
                    }
                    if let Some(items) = self.branch_tree_items(&list, context.clone()).await {
                        return items;
                    }
                    if let Some(items) = self.remotes_items(&list, context.clone()).await {
                        return items;
                    }
                    if let Some(items) = self.worktree_items(&list, context.as_deref()).await {
                        return Ok(items);
                    }
                    if let Some(items) = self.tag_items(&list, context.as_deref()).await {
                        return Ok(items);
                    }
                    if let Some(items) = self.update_items(&list) {
                        return Ok(items);
                    }
                    if let Some(items) = self.repository_items(&list) {
                        return Ok(items);
                    }
                    if let Some(items) = self.signature_items(&list).await {
                        return items;
                    }
                    if let Some(items) = self.list_items(&list, context.as_deref()) {
                        return Ok(items);
                    }
                    if let Some(items) = self.sonar_items(&list, context.as_deref()).await {
                        return items;
                    }
                    if let Some(items) = self.compared_items(&list, context.as_deref()).await {
                        return items;
                    }
                    if let Some(items) = self.reset_items(&list, context.as_deref()) {
                        return Ok(items);
                    }
                    if let Some(items) = self.compare_items(&list, context.as_deref()) {
                        return Ok(items);
                    }
                    if let Some(items) = self.against_items(&list, context.as_deref()).await {
                        return items;
                    }
                    if let Some(items) = self.ways_items(&list, context.as_deref()).await {
                        return items;
                    }
                    if let Some(items) = self.clean_up_items(&list).await {
                        return items;
                    }
                    if let Some(items) = self.options_items(&list, context.as_deref()).await {
                        return items;
                    }
                    if let Some(items) = self.smart_items(&list, context.as_deref()) {
                        return Ok(items);
                    }
                    if let Some(items) = self.push_items(&list).await {
                        return items;
                    }
                    if let Some(items) = self.review_items(&list).await {
                        return items;
                    }
                    if let Some(items) = self.task_items(&list, context.clone()).await {
                        return items;
                    }
                    if let Some(items) = self.stash_items(&list, context).await {
                        return items;
                    }
                    if let Some(items) = self.amend_items(&list).await {
                        return Ok(items);
                    }
                    if let Some(items) = self.message_items(&list) {
                        return Ok(items);
                    }
                    Err(unexpected(&format!("pick list {list}")))
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[PickItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| {
                let label = match &item.label {
                    Label::Message(message) => {
                        let arguments: Vec<String> = message
                            .arguments
                            .iter()
                            .map(|argument| format!("{}={}", argument.name, argument.value))
                            .collect();
                        format!("{}({})", message.key, arguments.join(","))
                    }
                    Label::Data(data) => data.clone(),
                };
                let detail = item
                    .detail
                    .as_ref()
                    .map_or(String::new(), |detail| format!(" — {detail}"));
                let pinned = if item.pinned { "!" } else { "" };
                format!("{pinned}{label}{detail} -> {}", item.command.command)
            })
            .collect()
    }

    /// GIT-4, G3: the actions of a branch: the current one has only a new branch from it; one of a remote is deleted on
    /// the server.
    #[test]
    fn git4_the_actions_of_a_branch_are_what_can_be_done_with_it() {
        assert_eq!(
            labels(&branch_actions("refs/heads/a", Some("main"), false)),
            [
                "branches.checkout() -> git.checkout",
                "branches.new-from(branch=a,current=main) -> git.new-branch",
                "branches.new-only(branch=a,current=main) -> git.new-branch-only",
                "worktrees.new-from() -> git.new-worktree",
                "branches.merge(branch=a,current=main) -> git.merge",
                "branches.rebase(branch=a,current=main) -> git.rebase",
                "branches.delete() -> git.delete-branch",
                "branches-panel.menu.favorite() -> git.toggle-favorite-branch",
            ]
        );
        assert_eq!(
            labels(&branch_actions("refs/heads/main", Some("main"), true)),
            [
                "branches.new-from(branch=main,current=main) -> git.new-branch",
                "branches.new-only(branch=main,current=main) -> git.new-branch-only",
                "worktrees.new-from() -> git.new-worktree",
                "branches-panel.menu.no-favorite() -> git.toggle-favorite-branch",
            ]
        );
        let remote = labels(&branch_actions(
            "refs/remotes/origin/b",
            Some("main"),
            false,
        ));
        assert_eq!(remote.len(), 8, "{remote:?}");
        assert_eq!(
            remote[6],
            "branches.delete-on-server() -> git.delete-branch"
        );
        // Not on a branch: nothing to merge into.
        let detached = labels(&branch_actions("refs/heads/a", None, false));
        assert_eq!(detached.len(), 6, "{detached:?}");
    }

    /// GIT-4: the upstream of a branch and the arrows.
    #[test]
    fn git4_the_upstream_has_arrows_for_what_is_ahead_and_behind() {
        assert_eq!(upstream_detail(None, Some((1, 1))), None);
        assert_eq!(upstream_detail(Some("o/a"), None).as_deref(), Some("o/a"));
        assert_eq!(
            upstream_detail(Some("o/a"), Some((0, 0))).as_deref(),
            Some("o/a")
        );
        assert_eq!(
            upstream_detail(Some("o/a"), Some((3, 0))).as_deref(),
            Some("o/a ↑3")
        );
        assert_eq!(
            upstream_detail(Some("o/a"), Some((0, 4))).as_deref(),
            Some("o/a ↓4")
        );
    }

    /// QA-4: every notification and every key the plugin names has a text in its resources.
    #[test]
    fn qa4_the_texts_of_the_branches_and_the_network_are_in_the_resources() {
        let resources: toml_like::Keys = toml_like::keys(include_str!("../locales/en.toml"));
        for (_, key, _) in NOTIFICATIONS {
            assert!(resources.iter().any(|known| known == key), "{key}");
        }
    }

    /// A few lines enough to find the keys of the resources of the plugin without a parser.
    mod toml_like {
        pub type Keys = Vec<String>;

        pub fn keys(text: &str) -> Keys {
            let mut table = String::new();
            let mut keys = Vec::new();
            for line in text.lines().map(str::trim) {
                if let Some(name) = line
                    .strip_prefix('[')
                    .and_then(|line| line.strip_suffix(']'))
                {
                    table = name.to_owned();
                } else if let Some((key, _)) = line.split_once(" = ") {
                    keys.push(format!("{table}.{key}"));
                }
            }
            keys
        }
    }
}
