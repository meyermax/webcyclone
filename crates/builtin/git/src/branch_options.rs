//! What else is done with a branch (G32, docs/decisions/0195): its name goes on the clipboard (GT-14), another branch of a
//! remote is the one it tracks, or none (GT-13), and a renamed branch may leave the one that has the old name (GT-12).
//!
//! A favorite branch or tag (GT-04) stands before the others of its group, in the tree and in the list Branches, and the log
//! may show the favorite ones only. `main` and `master`, here and on a remote, are favorite until the person says
//! otherwise. The project keeps what the person said, not the whole list ([`Favorites`]).

use std::{
    collections::BTreeSet,
    sync::{MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    storage::Store,
    texts::{Label, Message},
    values::ValueKind,
};

use crate::{
    Git,
    actions::text,
    branch_tree::{Listing, TAG},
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

/// The branch or the tag `branch`, a full name, becomes a favorite one, or is none any more.
pub const TOGGLE_FAVORITE: &str = "git.toggle-favorite-branch";
/// The key of the store of the project: a line for each `+refs/heads/a` and `-refs/heads/main`.
const FAVORITES: &str = "favorite-branches";

/// What the person said of the favorite branches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Favorites {
    /// Marked and unmarked, by their full names; the others are as [`is_by_itself`] says.
    marked: BTreeSet<String>,
    unmarked: BTreeSet<String>,
}

/// `main` and `master`, here and on a remote.
fn is_by_itself(full: &str) -> bool {
    let name = match full.strip_prefix(REMOTE) {
        Some(there) => there.split_once('/').map(|(_, name)| name),
        None => full.strip_prefix(LOCAL),
    };
    matches!(name, Some("main" | "master"))
}

impl Favorites {
    fn read(kept: &str) -> Self {
        let with = |sign: char| {
            let names = kept.lines().filter_map(move |line| line.strip_prefix(sign));
            names.map(str::to_owned).collect()
        };
        Self {
            marked: with('+'),
            unmarked: with('-'),
        }
    }

    fn written(&self) -> Option<String> {
        let marked = self.marked.iter().map(|full| format!("+{full}\n"));
        let unmarked = self.unmarked.iter().map(|full| format!("-{full}\n"));
        let lines: String = marked.chain(unmarked).collect();
        (!lines.is_empty()).then_some(lines)
    }

    fn has(&self, full: &str) -> bool {
        self.marked.contains(full) || (is_by_itself(full) && !self.unmarked.contains(full))
    }

    fn set(&mut self, full: &str, is_favorite: bool) {
        self.marked.remove(full);
        self.unmarked.remove(full);
        match (is_favorite, is_by_itself(full)) {
            (true, false) => self.marked.insert(full.to_owned()),
            (false, true) => self.unmarked.insert(full.to_owned()),
            _ => false,
        };
    }
}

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
        command(
            TOGGLE_FAVORITE,
            "commands.toggle-favorite-branch",
            vec![given(BRANCH, true)],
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

    fn favorites(&self) -> Favorites {
        let kept = self.host.storage.get(Store::Project, FAVORITES.into());
        Favorites::read(&kept.ok().flatten().unwrap_or_default())
    }

    fn keep_the_favorites(&self, favorites: &Favorites) -> Result<(), ApiError> {
        let storage = &self.host.storage;
        storage.set(Store::Project, FAVORITES.into(), favorites.written())
    }

    /// The references with the favorite ones among them.
    pub(crate) fn with_favorites(&self, mut refs: Listing) -> Listing {
        let favorites = self.favorites();
        let local = refs.local.iter();
        let local = local.map(|branch| format!("{LOCAL}{}", branch.name));
        let remote = refs.remote.iter();
        let remote = remote.map(|branch| format!("{REMOTE}{}", branch.name));
        let tags = refs.tags.iter().map(|tag| format!("{TAG}{tag}"));
        let all = local.chain(remote).chain(tags);
        refs.favorites = all.filter(|full| favorites.has(full)).collect();
        refs
    }

    pub(crate) fn toggle_favorite(&self, full: &str) -> Result<(), ApiError> {
        self.toggle_favorites(&[full.to_owned()])
    }

    /// All of them become favorite ones, or none when all of them are.
    pub(crate) fn toggle_favorites(&self, all: &[String]) -> Result<(), ApiError> {
        let mut favorites = self.favorites();
        let becomes = !all.iter().all(|full| favorites.has(full));
        for full in all {
            favorites.set(full, becomes);
        }
        self.keep_the_favorites(&favorites)?;
        // The tree reads the references again.
        self.log.repository_changed();
        Ok(())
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
            TOGGLE_FAVORITE => {
                let full = text(arguments, BRANCH).unwrap_or_default();
                return Some(self.toggle_favorite(&full));
            }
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
        let renamed = format!("{LOCAL}{name}");
        self.forget_in_the_log(branch, Some(&renamed));
        let mut favorites = self.favorites();
        if favorites.has(branch) != favorites.has(&renamed) {
            // It is the same branch: what the person said of it goes with it.
            favorites.set(&renamed, favorites.has(branch));
        }
        favorites.set(branch, is_by_itself(branch));
        let _ = self.keep_the_favorites(&favorites);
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

    /// G32, GT-04: `main` and `master` are favorite by themselves, here and on a remote; what the person says of any
    /// branch is kept, and nothing when it is what the program thinks.
    #[test]
    fn g32_gt04_the_favorites_are_kept_as_the_person_said() {
        let mut favorites = Favorites::default();
        for full in ["refs/heads/main", "refs/remotes/origin/master"] {
            assert!(favorites.has(full), "{full}");
        }
        for full in ["refs/heads/a/main", "refs/tags/main", "refs/heads/topic"] {
            assert!(!favorites.has(full), "{full}");
        }
        assert_eq!(favorites.written(), None);
        favorites.set("refs/heads/main", false);
        favorites.set("refs/heads/topic", true);
        let kept = favorites.written().expect("two lines");
        assert_eq!(kept, "+refs/heads/topic\n-refs/heads/main\n");
        assert_eq!(Favorites::read(&kept), favorites);
        assert!(!favorites.has("refs/heads/main") && favorites.has("refs/heads/topic"));
        favorites.set("refs/heads/main", true);
        favorites.set("refs/heads/topic", false);
        assert_eq!(favorites.written(), None);
    }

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
