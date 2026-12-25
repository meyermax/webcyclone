//! What else is done with a branch (G32, docs/decisions/0195): its name goes on the clipboard (GT-14), another branch of a
//! remote is the one it tracks, or none (GT-13), and a renamed branch may leave the one that has the old name (GT-12).

use std::sync::{MutexGuard, PoisonError};

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message},
    values::ValueKind,
};

use crate::{
    Git,
    actions::text,
    branches::{Branches, LOCAL, REMOTE},
    operations::{Operation, Told, short},
    run::Access,
};

/// The answer of the list: the local branch `branch` tracks `upstream`, or nothing without one; short names.
pub const TRACK: &str = "git.set-tracked-branch";
/// The button after a rename: the branch does not track the one with the old name any more.
pub const UNTRACK_RENAMED: &str = "git.untrack-renamed-branch";
/// The branches of the remotes, for the local branch that is the context.
pub const TRACKED_BRANCHES: &str = "git.tracked-branches";
/// The notification of a rename of a branch that tracks one of another name.
pub const RENAMED: &str = "git.renamed-tracking";

const BRANCH: &str = "branch";
const UPSTREAM: &str = "upstream";

pub(crate) fn contributions() -> Vec<Contribution> {
    let given = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title: &str, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let notification = |id: &str, text: &str, actions| -> Contribution {
        Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text.into(),
            actions,
        }
        .into()
    };
    let untrack = NotificationAction {
        title_key: "tracked.untrack".into(),
        command: UNTRACK_RENAMED.into(),
    };
    vec![
        command(
            TRACK,
            "commands.set-tracked-branch",
            vec![given(BRANCH, true), given(UPSTREAM, false)],
        ),
        command(
            UNTRACK_RENAMED,
            "commands.untrack-renamed-branch",
            Vec::new(),
        ),
        PickList {
            id: TRACKED_BRANCHES.into(),
            title_key: "tracked.title".into(),
            placeholder_key: Some("tracked.filter".into()),
        }
        .into(),
        notification("git.tracks", "tracked.tracks", Vec::new()),
        notification("git.tracks-nothing", "tracked.tracks-nothing", Vec::new()),
        notification(RENAMED, "tracked.renamed", vec![untrack]),
    ]
}

/// The items of the list: to track nothing, when the branch tracks something; then the branches of the remotes, the ones
/// with the name of the branch first.
fn items(branches: &Branches, branch: &str) -> Vec<PickItem> {
    let item = |label: Label, upstream: Option<&str>| {
        let upstream = upstream.map(|upstream| Argument::new(UPSTREAM, upstream));
        PickItem {
            label,
            detail: None,
            icon: None,
            group_key: None,
            pinned: upstream.is_none(),
            command: CommandTarget {
                command: TRACK.into(),
                arguments: std::iter::once(Argument::new(BRANCH, branch))
                    .chain(upstream)
                    .collect(),
            },
        }
    };
    let tracked = branches
        .local(branch)
        .and_then(|local| local.upstream.as_deref());
    let nothing = tracked.map(|tracked| {
        let message = Message::new("tracked.nothing").with(UPSTREAM, tracked);
        item(Label::Message(message), None)
    });
    let mut remote: Vec<_> = branches.remote.iter().collect();
    // Stable: in each half they stay by their names.
    remote.sort_by_key(|remote| remote.branch != branch);
    let remote = remote.into_iter().map(|remote| PickItem {
        icon: Some(Icon::Action(ActionIcon::Branch)),
        detail: (tracked == Some(remote.name.as_str())).then(|| "✓".into()),
        ..item(Label::Data(remote.name.clone()), Some(&remote.name))
    });
    nothing.into_iter().chain(remote).collect()
}

impl Git {
    fn renamed(&self) -> MutexGuard<'_, Option<String>> {
        self.branch_renamed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The name of a branch, a tag or a branch of a remote, as it is typed in a terminal.
    pub(crate) async fn copy_the_name(&self, full: &str) -> Result<(), ApiError> {
        self.host.clipboard.write_text(short(full).to_owned()).await
    }

    /// The list of the branches that a local one may track.
    pub(crate) fn ask_what_to_track(&self, branch: &str) -> Result<(), ApiError> {
        let lists = &self.host.pick_lists;
        let context = Some(branch.to_owned());
        lists.show(TRACKED_BRANCHES.into(), context, PickAnchor::Center)
    }

    /// Runs the answer of the list or the button; `None` for another command.
    pub(crate) fn options_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let (branch, upstream) = match command {
            TRACK => (text(arguments, BRANCH), text(arguments, UPSTREAM)),
            UNTRACK_RENAMED => (self.renamed().take(), None),
            _ => return None,
        };
        Some(match branch {
            Some(branch) => self.enqueue(Operation::Track { branch, upstream }),
            None => self.say("git.no-branch-selected"),
        })
    }

    /// `None` for another list.
    pub(crate) async fn options_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != TRACKED_BRANCHES {
            return None;
        }
        let read = self.read_branches().await;
        Some(match (read, context) {
            (Ok(branches), Some(branch)) => Ok(items(&branches, branch)),
            (Ok(_), None) => Ok(Vec::new()),
            (Err(failure), _) => Err(ApiError {
                code: "git.unreadable".into(),
                place: "plugin git, the branches of the remotes".into(),
                message: failure.text,
                expected: "a repository that git can read".into(),
                fix: "check the repository with `git status` in a terminal".into(),
                source: None,
            }),
        })
    }

    pub(crate) async fn track(
        &self,
        operation: &Operation,
        branch: &str,
        upstream: Option<&str>,
    ) -> Told {
        let what = match upstream {
            // The full name: a local branch may be called `origin/main` too.
            Some(upstream) => format!("--set-upstream-to={REMOTE}{upstream}"),
            None => "--unset-upstream".to_owned(),
        };
        let arguments = ["branch", what.as_str(), branch].map(str::to_owned);
        let ran = self.run_git(operation, Access::Write, arguments.to_vec());
        if let Err(failure) = ran.await {
            return self.failed(&failure, operation);
        }
        match upstream {
            Some(upstream) => Told::new("git.tracks").with(UPSTREAM, upstream),
            None => Told::new("git.tracks-nothing"),
        }
        .with(BRANCH, branch)
    }

    pub(crate) async fn rename_branch(
        &self,
        operation: &Operation,
        branch: &str,
        name: &str,
    ) -> Told {
        // Before the rename: the repository that is open has the configuration as it was.
        let branches = self.read_branches().await.unwrap_or_default();
        let arguments = ["branch", "-m", short(branch), name].map(str::to_owned);
        let ran = self.run_git(operation, Access::Write, arguments.to_vec());
        if let Err(failure) = ran.await {
            return self.failed(&failure, operation);
        }
        self.forget_in_the_log(branch, Some(&format!("{LOCAL}{name}")));
        let tracked = branches.local(short(branch)).and_then(|local| {
            let tracked = branches.remote(local.upstream.as_deref()?)?;
            // It has the new name already: there is nothing to leave.
            (tracked.branch != name).then(|| tracked.name.clone())
        });
        let told = match tracked {
            Some(tracked) => {
                *self.renamed() = Some(name.to_owned());
                Told::new(RENAMED).with(UPSTREAM, tracked)
            }
            None => Told::new("git.renamed"),
        };
        told.with(BRANCH, short(branch)).with("name", name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branches::{Local, Remote};

    /// G32, GT-13: the branch with the same name on a remote is the first to choose; to track nothing is offered to a
    /// branch that tracks something, and the tracked one has a mark.
    #[test]
    fn g32_gt13_the_branches_that_may_be_tracked() {
        let local = |name: &str, upstream: Option<&str>| Local {
            name: name.into(),
            upstream: upstream.map(str::to_owned),
            ahead_behind: None,
        };
        let remote = |branch: &str| Remote {
            name: format!("origin/{branch}"),
            remote: "origin".into(),
            branch: branch.into(),
        };
        let branches = Branches {
            local: vec![local("topic", Some("origin/main")), local("new", None)],
            remote: vec![remote("a"), remote("main"), remote("topic")],
            remotes: vec!["origin".into()],
        };
        let lines = |branch: &str| -> Vec<String> {
            let items = items(&branches, branch).into_iter().map(|item| {
                let label = match item.label {
                    Label::Data(name) => name,
                    Label::Message(message) => format!("{}!", message.key),
                };
                format!("{label}{}", item.detail.unwrap_or_default())
            });
            items.collect()
        };
        let expected = [
            "tracked.nothing!",
            "origin/topic",
            "origin/a",
            "origin/main✓",
        ];
        assert_eq!(lines("topic"), expected);
        assert_eq!(lines("new"), ["origin/a", "origin/main", "origin/topic"]);
    }
}
