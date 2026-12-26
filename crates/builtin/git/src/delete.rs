//! Deleting a branch and the way back (G3, GT-10, GT-11, docs/decisions/0195).
//!
//! - A local branch goes with `git branch -d`. When git says that it is not merged, the commits that no other branch and
//!   no tag has are counted: with none the branch goes, with some the person is asked and reads which.
//! - A branch of a server always asks: others work with it. The push that deletes it carries the commit the person was
//!   asked about (`--force-with-lease`), so a branch that got new commits since then stays. A protected branch
//!   (`git.protected-branches`) is not deleted there at all.
//! - The notification of a deletion has Restore: the branch comes back at its commit — a local one with its upstream, which
//!   git forgets with the branch — while the plugin runs. It leads to the other half too: the branch of the server that a
//!   deleted local one followed, and the local ones that followed a deleted one of the server.

use std::{
    path::PathBuf,
    sync::{MutexGuard, PoisonError},
};

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    texts::{Message, MessageArgument},
    values::ValueKind,
};

use crate::{
    Git,
    actions::text,
    branches::{LOCAL, REMOTE},
    failure::{Failure, Reason},
    log::{ObjectId, commands::WINDOW},
    operations::{Operation, Told, short},
    push,
    repository::{Read, ReadError},
    run::Access,
};

/// The buttons of the notifications of a deletion.
pub const RESTORE: &str = "git.restore-branch";
pub const RESTORE_ON_SERVER: &str = "git.restore-branch-on-server";
pub const VIEW_COMMITS: &str = "git.show-deleted-commits";
pub const DELETE_TRACKED: &str = "git.delete-tracked-branch";
pub const DELETE_FOLLOWERS: &str = "git.delete-following-branches";
/// The answer to a question, with the branch and the commit that it was about.
pub const CONFIRMED: &str = "git.delete-branch-confirmed";
/// The questions: commits of a local branch are lost, others lose a branch, others lose a branch with commits.
pub const CONFIRM: &str = "git.confirm-delete-branch";
pub const CONFIRM_ON_SERVER: &str = "git.confirm-delete-on-server";
pub const CONFIRM_WITH_COMMITS: &str = "git.confirm-delete-on-server-with-commits";
/// The notifications: of a local branch, of one that followed a branch of a server, of a branch of a server, of one
/// that local branches followed.
pub const DELETED: &str = "git.deleted";
pub const DELETED_FOLLOWER: &str = "git.deleted-follower";
pub const DELETED_ON_SERVER: &str = "git.deleted-on-server";
pub const DELETED_FOLLOWED: &str = "git.deleted-followed";

const BRANCH: &str = "branch";
const SEEN: &str = "seen";

/// What the answers and the buttons ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The person said yes to the deletion of the branch, by its full name, at this commit.
    Confirmed { branch: String, seen: ObjectId },
    /// Several local branches of the tree, each with the commit that the person was asked about (GT-17).
    Several(Vec<(String, Option<ObjectId>)>),
    /// The branches of the last deletion: one, or all that Clean Up Branches… took.
    Restore(Vec<Gone>),
}

impl Step {
    /// The first one, for the words of the status item.
    fn branch(&self) -> &str {
        match self {
            Self::Confirmed { branch, .. } => branch,
            Self::Several(branches) => branches.first().map_or("", |(branch, _)| branch),
            Self::Restore(gone) => gone.first().map_or("", |gone| &gone.branch),
        }
    }

    pub(crate) fn message(&self) -> Message {
        let key = match self {
            Self::Confirmed { .. } | Self::Several(_) => "progress.delete",
            Self::Restore(_) => "progress.restore-branch",
        };
        Message::new(key).with("branch", short(self.branch()))
    }
}

/// A branch that was deleted, and what brings it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gone {
    /// The full name.
    pub branch: String,
    pub tip: ObjectId,
    /// `branch.<name>.remote` and `branch.<name>.merge` of a local one.
    pub upstream: Option<(String, String)>,
    /// The branch of a server that a local one followed and that is there still, or the local ones that followed one of a
    /// server: full names.
    pub related: Vec<String>,
}

/// The last deletions, for the buttons of their notifications.
#[derive(Default)]
pub(crate) struct Deleted {
    here: Option<(Option<PathBuf>, Vec<Gone>)>,
    on_server: Option<(Option<PathBuf>, Vec<Gone>)>,
}

/// What a deletion takes away.
pub(crate) struct Found {
    pub(crate) gone: Gone,
    /// The subjects of the commits that nothing else has, the newest first, and whether there are more of them.
    pub(crate) lost: Vec<String>,
    more: bool,
}

/// Reads a branch before it is deleted; `None`: there is no such branch. `with_it`: the ones that are deleted too, full
/// names.
pub(crate) fn look(
    repository: &gix::Repository,
    branch: &str,
    with_it: &[String],
) -> Read<Option<Found>> {
    let found = repository.try_find_reference(branch);
    let Some(mut reference) = found.map_err(ReadError::of)? else {
        return Ok(None);
    };
    let followed = follows(repository, &reference);
    let tip = reference.peel_to_id().map_err(ReadError::of)?.detach();
    let mut others = Vec::new();
    let mut related = Vec::new();
    let references = repository.references().map_err(ReadError::of)?;
    for reference in references.all().map_err(ReadError::of)?.flatten() {
        let mut reference = reference;
        let name = reference.name().as_bstr().to_str_lossy().into_owned();
        let counts = [LOCAL, REMOTE, crate::branch_tree::TAG];
        // `origin/HEAD` is another name of a branch, perhaps of this one.
        let is_a_name = reference.try_id().is_none();
        let goes = name == branch || with_it.contains(&name);
        if goes || is_a_name || !counts.iter().any(|prefix| name.starts_with(prefix)) {
            continue;
        }
        if branch.starts_with(REMOTE) && follows(repository, &reference).as_deref() == Some(branch)
        {
            related.push(name);
        }
        // A tag may name what is no commit.
        let commit = reference.peel_to_id().ok().and_then(|id| {
            let commit = id.object().ok()?.peel_to_commit().ok()?;
            Some(commit.id)
        });
        others.extend(commit);
    }
    // The person may be on no branch: what is checked out is not lost.
    let head = repository.head().map_err(ReadError::of)?;
    others.extend(head.id().map(|id| id.detach()));
    if branch.starts_with(LOCAL) {
        let is_there =
            |name: &String| matches!(repository.try_find_reference(name.as_str()), Ok(Some(_)));
        related.extend(
            followed
                .filter(|name| name.starts_with(REMOTE))
                .filter(is_there),
        );
    }
    let (commits, more) = push::outgoing(repository, tip, others)?;
    Ok(Some(Found {
        gone: Gone {
            upstream: upstream_of(repository, branch),
            branch: branch.to_owned(),
            tip,
            related,
        },
        lost: commits.into_iter().map(|commit| commit.subject).collect(),
        more,
    }))
}

/// The branch of a remote that a local one follows, full: `refs/remotes/origin/main`.
fn follows(repository: &gix::Repository, local: &gix::Reference<'_>) -> Option<String> {
    let name = local.name();
    if !name.as_bstr().starts_with(LOCAL.as_bytes()) {
        return None;
    }
    let tracking =
        repository.branch_remote_tracking_ref_name(name, gix::remote::Direction::Fetch)?;
    Some(tracking.ok()?.as_bstr().to_str_lossy().into_owned())
}

/// What the configuration says of the upstream of a local branch, as it is written there.
fn upstream_of(repository: &gix::Repository, branch: &str) -> Option<(String, String)> {
    let name = branch.strip_prefix(LOCAL)?;
    let config = repository.config_snapshot();
    let value = |key: &str| {
        let value = config.string_by("branch", Some(name.into()), key)?;
        Some(value.to_str_lossy().into_owned())
    };
    Some((value("remote")?, value("merge")?))
}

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
    let given = |name: &str| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: true,
    };
    let question = |id: &str, title: &str, text: &str| -> Contribution {
        Confirmation {
            id: id.into(),
            title_key: title.into(),
            text_key: text.into(),
            confirm_key: "delete.button".into(),
            command: CONFIRMED.into(),
        }
        .into()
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
    let there = "delete.server-title";
    vec![
        command(RESTORE, "commands.restore-branch", Vec::new()),
        command(
            RESTORE_ON_SERVER,
            "commands.restore-branch-on-server",
            Vec::new(),
        ),
        command(VIEW_COMMITS, "commands.show-deleted-commits", Vec::new()),
        command(DELETE_TRACKED, "commands.delete-tracked-branch", Vec::new()),
        command(
            DELETE_FOLLOWERS,
            "commands.delete-following-branches",
            Vec::new(),
        ),
        command(
            CONFIRMED,
            "commands.delete-branch-confirmed",
            vec![given(BRANCH), given(SEEN)],
        ),
        question(CONFIRM, "delete.title", "delete.question"),
        question(CONFIRM_ON_SERVER, there, "delete.server-question"),
        question(
            CONFIRM_WITH_COMMITS,
            there,
            "delete.server-question-with-commits",
        ),
        notification(
            DELETED_FOLLOWER,
            Severity::Information,
            "outcomes.deleted",
            [of_a_local(), vec![action("delete.tracked", DELETE_TRACKED)]].concat(),
        ),
        notification(
            DELETED_ON_SERVER,
            Severity::Information,
            "delete.deleted-on-server",
            vec![action("delete.restore", RESTORE_ON_SERVER)],
        ),
        notification(
            DELETED_FOLLOWED,
            Severity::Information,
            "delete.deleted-on-server",
            vec![
                action("delete.restore", RESTORE_ON_SERVER),
                action("delete.local", DELETE_FOLLOWERS),
            ],
        ),
        notification(
            "git.restored-branch",
            Severity::Information,
            "delete.restored",
            Vec::new(),
        ),
        notification(
            "git.restored-branches",
            Severity::Information,
            "delete.restored-many",
            Vec::new(),
        ),
        notification(
            "git.delete-protected",
            Severity::Warning,
            "delete.protected",
            Vec::new(),
        ),
        notification(
            "git.delete-stale",
            Severity::Error,
            "delete.stale",
            Vec::new(),
        ),
        notification(
            "git.nothing-deleted",
            Severity::Information,
            "delete.nothing",
            Vec::new(),
        ),
    ]
}

fn action(title: &str, command: &str) -> NotificationAction {
    NotificationAction {
        title_key: title.into(),
        command: command.into(),
    }
}

/// The buttons of the notification of a local branch.
pub(crate) fn of_a_local() -> Vec<NotificationAction> {
    vec![
        action("delete.restore", RESTORE),
        action("delete.view-commits", VIEW_COMMITS),
    ]
}

impl Git {
    fn deleted(&self) -> MutexGuard<'_, Deleted> {
        self.branches_deleted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The last deletion of a branch here or on a server, in the repository that the window works with.
    fn last_deleted(&self, on_server: bool) -> Option<Vec<Gone>> {
        let here = self.location().map(|location| location.workdir);
        let deleted = self.deleted();
        let last = match on_server {
            true => &deleted.on_server,
            false => &deleted.here,
        };
        let (repository, gone) = last.as_ref()?;
        (*repository == here).then(|| gone.clone())
    }

    /// Runs a button of a notification or an answer; `None` for another command.
    pub(crate) fn delete_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let restore = |gone| Operation::Deleting(Box::new(Step::Restore(gone)));
        if command == CONFIRMED {
            let branch = text(arguments, BRANCH).unwrap_or_default();
            let seen = text(arguments, SEEN).and_then(|seen| seen.parse().ok());
            return Some(match seen {
                Some(seen) => {
                    let step = Step::Confirmed { branch, seen };
                    self.enqueue(Operation::Deleting(Box::new(step)))
                }
                None => Ok(()),
            });
        }
        let on_server = match command {
            RESTORE | VIEW_COMMITS | DELETE_TRACKED => false,
            RESTORE_ON_SERVER | DELETE_FOLLOWERS => true,
            _ => return None,
        };
        let Some(gone) = self.last_deleted(on_server) else {
            return Some(self.say("git.nothing-deleted"));
        };
        Some(match command {
            RESTORE | RESTORE_ON_SERVER => self.enqueue(restore(gone)),
            VIEW_COMMITS => {
                let tips = gone.iter().map(|gone| gone.tip.to_string());
                self.log
                    .set_branch(Some(tips.collect::<Vec<_>>().join(" ")));
                self.host.tool_windows.show(WINDOW.into(), true)
            }
            _ if gone.iter().all(|gone| gone.related.is_empty()) => self.say("git.nothing-deleted"),
            _ => gone
                .into_iter()
                .flat_map(|gone| gone.related)
                .try_for_each(|branch| self.enqueue(Operation::Delete { branch })),
        })
    }

    /// Runs a step of the queue.
    pub(crate) async fn delete_step(&self, operation: &Operation, step: &Step) -> Option<Told> {
        match step {
            Step::Confirmed { branch, seen } => {
                self.delete_branch(operation, branch, Some(*seen)).await
            }
            Step::Several(branches) => self.delete_them(operation, branches).await,
            Step::Restore(gone) => Some(self.restore(operation, gone).await),
        }
    }

    /// Deletes a branch, or asks first; `seen`: the person said yes to the deletion at this commit.
    pub(crate) async fn delete_branch(
        &self,
        operation: &Operation,
        branch: &str,
        seen: Option<ObjectId>,
    ) -> Option<Told> {
        let is_local = branch.starts_with(LOCAL);
        // `origin` and `feature/a` of `refs/remotes/origin/feature/a`: a name of a remote may have a slash too.
        let there = match is_local {
            true => None,
            false => match self.read_branches().await {
                Ok(branches) => branches.remote(short(branch)).cloned(),
                Err(failure) => return Some(self.failed(&failure, operation)),
            },
        };
        if let Some(there) = &there
            && self.is_protected(&there.branch)
        {
            let told = Told::new("git.delete-protected");
            return Some(told.with("branch", short(branch)));
        }
        let name = branch.to_owned();
        let found = match self
            .read_now(move |repository| look(repository, &name, &[]))
            .await
        {
            Ok(Some(found)) if is_local || there.is_some() => found,
            Ok(_) => return Some(Told::new("git.failed.no-branch").with("branch", short(branch))),
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let is_agreed = seen == Some(found.gone.tip);
        let ran = match there {
            None => self.delete_here(operation, &found, is_agreed).await,
            Some(_) if !is_agreed => {
                self.ask_to_delete(&found);
                return None;
            }
            Some(there) => {
                let lease = format!(
                    "--force-with-lease={LOCAL}{}:{}",
                    there.branch, found.gone.tip
                );
                let what = format!(":{LOCAL}{}", there.branch);
                let remote = there.remote.as_str();
                let arguments = ["push", "--porcelain", lease.as_str(), remote, what.as_str()];
                let arguments = arguments.map(str::to_owned).to_vec();
                let ran = self.run_git(operation, Access::Network, arguments).await;
                ran.map(|_| true)
            }
        };
        match ran {
            Ok(true) => Some(self.is_deleted(found.gone)),
            // The person is asked.
            Ok(false) => None,
            Err(failure) if !is_local && failure.reason == Reason::FetchFirst => {
                Some(Told::new("git.delete-stale").with("branch", short(branch)))
            }
            Err(failure) => Some(self.failed(&failure, operation)),
        }
    }

    /// Whether the local branch is deleted; else the person is asked.
    async fn delete_here(
        &self,
        operation: &Operation,
        found: &Found,
        is_agreed: bool,
    ) -> Result<bool, Failure> {
        let name = short(&found.gone.branch);
        let run = |how: &str| {
            let arguments = ["branch", how, name].map(str::to_owned).to_vec();
            self.run_git(operation, Access::Write, arguments)
        };
        if !is_agreed {
            match run("-d").await {
                Ok(_) => return Ok(true),
                Err(failure) if !matches!(failure.reason, Reason::NotFullyMerged { .. }) => {
                    return Err(failure);
                }
                Err(_) if !found.lost.is_empty() => {
                    self.ask_to_delete(found);
                    return Ok(false);
                }
                // Another branch has every commit of it: nothing is lost.
                Err(_) => {}
            }
        }
        run("-D").await.map(|_| true)
    }

    fn ask_to_delete(&self, found: &Found) {
        let Found { gone, lost, more } = found;
        let given = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let count = match more {
            true => format!("{}+", lost.len()),
            false => lost.len().to_string(),
        };
        let texts = vec![
            given("branch", short(&gone.branch).to_owned()),
            given("count", count),
            given("commits", push::force::named(lost)),
        ];
        let question = match (gone.branch.starts_with(LOCAL), lost.is_empty()) {
            (true, _) => CONFIRM,
            (false, true) => CONFIRM_ON_SERVER,
            (false, false) => CONFIRM_WITH_COMMITS,
        };
        let arguments = vec![
            Argument::new(BRANCH, gone.branch.as_str()),
            Argument::new(SEEN, gone.tip.to_string()),
        ];
        let dialogs = &self.host.dialogs;
        let _ = dialogs.confirm(question.into(), texts, arguments);
    }

    /// The branch is gone: what the notification says, and what its buttons will need.
    fn is_deleted(&self, mut gone: Gone) -> Told {
        let is_local = gone.branch.starts_with(LOCAL);
        // The log of a branch that is gone shows every branch (UI-24).
        self.forget_in_the_log(&gone.branch, None);
        // git keeps the branch that is checked out.
        let current = self.current_branch().map(|name| format!("{LOCAL}{name}"));
        gone.related
            .retain(|branch| Some(branch) != current.as_ref());
        let (id, other) = match (is_local, gone.related.is_empty()) {
            (true, true) => (DELETED, DELETED_FOLLOWER),
            (true, false) => (DELETED_FOLLOWER, DELETED),
            (false, true) => (DELETED_ON_SERVER, DELETED_FOLLOWED),
            (false, false) => (DELETED_FOLLOWED, DELETED_ON_SERVER),
        };
        // The buttons are of the last deletion: the notification of an earlier one would bring back this branch.
        let _ = self.host.notifications.hide(other.into());
        let told = Told::new(id).with("branch", short(&gone.branch));
        let repository = self.location().map(|location| location.workdir);
        let last = Some((repository, vec![gone]));
        let mut deleted = self.deleted();
        match is_local {
            true => deleted.here = last,
            false => deleted.on_server = last,
        }
        told
    }

    /// The branches that Clean Up Branches… deleted at once.
    pub(crate) fn remember_deleted(&self, gone: Vec<Gone>) {
        for other in [
            DELETED,
            DELETED_FOLLOWER,
            "git.deleted-merged",
            "git.deleted-several",
        ] {
            let _ = self.host.notifications.hide(other.into());
        }
        let repository = self.location().map(|location| location.workdir);
        self.deleted().here = Some((repository, gone));
    }

    /// Deletes a local branch that git finds merged; `None`: it is not there any more.
    pub(crate) async fn delete_merged(
        &self,
        operation: &Operation,
        branch: &str,
    ) -> Result<Option<Gone>, Failure> {
        let name = branch.to_owned();
        let found = self.read_now(move |repository| look(repository, &name, &[]));
        let Some(found) = found.await? else {
            return Ok(None);
        };
        let arguments = ["branch", "-d", short(branch)].map(str::to_owned);
        self.run_git(operation, Access::Write, arguments.to_vec())
            .await?;
        self.forget_in_the_log(branch, None);
        Ok(Some(found.gone))
    }

    async fn restore(&self, operation: &Operation, all: &[Gone]) -> Told {
        let is_local = all.iter().all(|gone| gone.branch.starts_with(LOCAL));
        let (mut left, mut failed) = (Vec::new(), None);
        for gone in all {
            if let Err(told) = self.restore_branch(operation, gone).await {
                left.push(gone.clone());
                failed = Some(told);
            }
        }
        {
            let mut deleted = self.deleted();
            let last = match is_local {
                true => &mut deleted.here,
                false => &mut deleted.on_server,
            };
            // The button may be pressed again for what did not come back.
            if let Some((_, gone)) = last.as_mut().filter(|(_, last)| *last == all) {
                *gone = left;
            }
            last.take_if(|(_, gone)| gone.is_empty());
        }
        match (failed, all) {
            (Some(failed), _) => failed,
            (None, [gone]) => Told::new("git.restored-branch").with("branch", short(&gone.branch)),
            (None, all) => Told::new("git.restored-branches").with("count", all.len().to_string()),
        }
    }

    /// Brings one back; else what to tell.
    async fn restore_branch(&self, operation: &Operation, gone: &Gone) -> Result<(), Told> {
        let name = short(&gone.branch);
        let tip = gone.tip.to_string();
        let ran = match gone.branch.starts_with(LOCAL) {
            true => {
                let arguments = ["branch", name, tip.as_str()].map(str::to_owned);
                self.run_git(operation, Access::Write, arguments.to_vec())
                    .await
            }
            false => {
                let remote = self.read_now(crate::branches::read).await;
                let remotes = remote.map(|branches| branches.remotes).unwrap_or_default();
                // The longest first: a remote `a/b` before `a`.
                let there = remotes.iter().filter_map(|remote| {
                    let branch = name.strip_prefix(remote.as_str())?.strip_prefix('/')?;
                    Some((remote.clone(), branch.to_owned()))
                });
                let Some((remote, branch)) = there.max_by_key(|(remote, _)| remote.len()) else {
                    return Err(Told::new("git.no-remote"));
                };
                let what = format!("{tip}:{LOCAL}{branch}");
                let arguments = ["push", "--porcelain", remote.as_str(), what.as_str()];
                let arguments = arguments.map(str::to_owned);
                self.run_git(operation, Access::Network, arguments.to_vec())
                    .await
            }
        };
        if let Err(failure) = ran {
            return Err(self.failed(&failure, operation));
        }
        if let Some((remote, merge)) = &gone.upstream {
            for (key, value) in [("remote", remote), ("merge", merge)] {
                let key = format!("branch.{name}.{key}");
                let arguments = ["config", "--local", key.as_str(), value.as_str()];
                let arguments = arguments.map(str::to_owned);
                // The branch is there; without its upstream it is only not followed.
                let _ = self
                    .run_git(operation, Access::Write, arguments.to_vec())
                    .await;
            }
        }
        Ok(())
    }
}
