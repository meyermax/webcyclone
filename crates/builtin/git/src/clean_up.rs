//! Clean Up Branches… (G32, GT-18, docs/decisions/0195): the local branches that nobody needs any more. The ones that are
//! merged into what is checked out go one by one or all at once; the ones whose branch on the server is gone, as after a
//! merge request that was squashed, one by one, and each asks when commits would be lost ([`crate::delete`]).
//!
//! What is checked out here or in another working tree and the favorite branches are never offered. A deletion of all has
//! Restore as a deletion of one.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message, MessageArgument},
    values::ValueKind,
};

use crate::{
    Git,
    actions::{DELETE_BRANCH, text},
    branches::LOCAL,
    delete::RESTORE,
    failure::Failure,
    operations::{Operation, Told, short},
    push::force::named,
    run::{Access, GitRun},
};

pub const CLEAN_UP: &str = "git.clean-up-branches";
/// Asks whether every merged branch goes.
pub const DELETE_MERGED: &str = "git.delete-merged-branches";
/// The answer, with the names that the question had, a line each.
pub const CONFIRMED: &str = "git.delete-merged-confirmed";
pub const CONFIRM: &str = "git.confirm-delete-merged";
/// The list.
pub const BRANCHES: &str = "git.branches-to-clean-up";

const NAMES: &str = "branches";
/// What `git for-each-ref` says of a branch, with a zero between the fields.
const FORMAT: &str =
    "--format=%(refname)%00%(committerdate:short)%00%(upstream:track)%00%(worktreepath)";

/// A branch that may go.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Old {
    /// The full name.
    branch: String,
    /// The day of its last commit: `2026-12-25`.
    day: String,
    is_merged: bool,
}

/// The branches of the two answers of git: of the merged ones, and of all.
fn old(merged: &str, all: &str, favorites: &BTreeSet<String>) -> Vec<Old> {
    let lines = |text: &str, is_merged: bool| -> Vec<Old> {
        let lines = text.lines().filter_map(|line| {
            let mut fields = line.split('\0');
            let (branch, day) = (fields.next()?, fields.next()?);
            let (track, tree) = (fields.next()?, fields.next()?);
            let may_go = tree.is_empty() && !favorites.contains(branch);
            (may_go && (is_merged || track == "[gone]")).then(|| Old {
                branch: branch.to_owned(),
                day: day.to_owned(),
                is_merged,
            })
        });
        lines.collect()
    };
    let mut old = lines(merged, true);
    let gone = lines(all, false).into_iter();
    let gone: Vec<Old> = gone
        .filter(|gone| old.iter().all(|merged| merged.branch != gone.branch))
        .collect();
    old.extend(gone);
    // Stable: the ones of a day stay by their names.
    old.sort_by(|a, b| (!a.is_merged, &a.day).cmp(&(!b.is_merged, &b.day)));
    old
}

fn items(old: &[Old]) -> Vec<PickItem> {
    let merged = old.iter().filter(|old| old.is_merged).count();
    let all = (merged > 1).then(|| PickItem {
        label: Label::Message(Message::new("clean-up.all").with("count", merged.to_string())),
        detail: None,
        icon: None,
        group_key: None,
        pinned: true,
        command: CommandTarget {
            command: DELETE_MERGED.into(),
            arguments: Vec::new(),
        },
    });
    let each = old.iter().map(|old| PickItem {
        label: Label::Data(short(&old.branch).to_owned()),
        detail: Some(old.day.clone()),
        icon: Some(Icon::Action(ActionIcon::Branch)),
        group_key: Some(match old.is_merged {
            true => "clean-up.merged".into(),
            false => "clean-up.gone".into(),
        }),
        pinned: false,
        command: CommandTarget {
            command: DELETE_BRANCH.into(),
            arguments: vec![Argument::new("branch", old.branch.as_str())],
        },
    });
    all.into_iter().chain(each).collect()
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
    let notification = |id: &str, text: &str, actions| -> Contribution {
        Notification {
            id: id.into(),
            severity: Severity::Information,
            text_key: text.into(),
            actions,
        }
        .into()
    };
    let names = Parameter {
        name: NAMES.into(),
        kind: ValueKind::Text,
        required: true,
    };
    let restore = NotificationAction {
        title_key: "delete.restore".into(),
        command: RESTORE.into(),
    };
    vec![
        command(CLEAN_UP, "commands.clean-up-branches", Vec::new()),
        command(DELETE_MERGED, "commands.delete-merged-branches", Vec::new()),
        command(CONFIRMED, "commands.delete-merged-confirmed", vec![names]),
        PickList {
            id: BRANCHES.into(),
            title_key: "clean-up.title".into(),
            placeholder_key: Some("branches.filter".into()),
        }
        .into(),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "clean-up.question-title".into(),
            text_key: "clean-up.question".into(),
            confirm_key: "delete.button".into(),
            command: CONFIRMED.into(),
        }
        .into(),
        notification("git.deleted-merged", "clean-up.deleted", vec![restore]),
        notification("git.nothing-to-clean-up", "clean-up.nothing", Vec::new()),
        // New Branch without Checkout… (GT-06): nothing else shows that it is there.
        notification("git.created-branch", "outcomes.created-branch", Vec::new()),
    ]
}

impl Git {
    async fn old_branches(&self) -> Result<Vec<Old>, Failure> {
        let refs = self.read_now(crate::branch_tree::read).await?;
        let favorites = self.with_favorites(refs).favorites;
        let Some(target) = self.target() else {
            return Ok(Vec::new());
        };
        let ask = |arguments: Vec<&str>| {
            let run = GitRun::new(Access::Read, arguments);
            self.queue.run(&target, run)
        };
        let merged = ask(vec!["for-each-ref", "--merged=HEAD", FORMAT, LOCAL]).await?;
        let all = ask(vec!["for-each-ref", FORMAT, LOCAL]).await?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        Ok(old(&text(&merged.stdout), &text(&all.stdout), &favorites))
    }

    /// Runs a command of this list; `None` for another one.
    pub(crate) async fn clean_up_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        match command {
            CLEAN_UP | DELETE_MERGED => {}
            CONFIRMED => {
                let names = text(arguments, NAMES).unwrap_or_default();
                let branches = names.lines().map(str::to_owned).collect();
                return Some(self.enqueue(Operation::CleanUp { branches }));
            }
            _ => return None,
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        let old = match self.old_branches().await {
            Ok(old) => old,
            Err(failure) => {
                self.tell(self.failed(&failure, &Operation::Fetch));
                return Some(Ok(()));
            }
        };
        if command == CLEAN_UP && !old.is_empty() {
            let lists = &self.host.pick_lists;
            return Some(lists.show(BRANCHES.into(), None, PickAnchor::Center));
        }
        let merged = old.iter().filter(|old| old.is_merged);
        let merged: Vec<String> = merged.map(|old| old.branch.clone()).collect();
        if merged.is_empty() {
            return Some(self.say("git.nothing-to-clean-up"));
        }
        let shown: Vec<String> = merged.iter().map(|full| short(full).to_owned()).collect();
        let given = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let texts = vec![
            given("count", merged.len().to_string()),
            given("branches", named(&shown)),
        ];
        let arguments = vec![Argument::new(NAMES, merged.join("\n"))];
        let dialogs = &self.host.dialogs;
        Some(dialogs.confirm(CONFIRM.into(), texts, arguments))
    }

    /// `None` for another list.
    pub(crate) async fn clean_up_items(
        &self,
        list: &str,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != BRANCHES {
            return None;
        }
        let old = self.old_branches().await;
        Some(old.map(|old| items(&old)).map_err(|failure| ApiError {
            code: "git.unreadable".into(),
            place: "plugin git, the merged branches".into(),
            message: failure.text,
            expected: "a repository that git can read".into(),
            fix: "check the repository with `git status` in a terminal".into(),
            source: None,
        }))
    }

    /// Deletes the branches that git still finds merged; the notification has the way back of them all.
    pub(crate) async fn clean_up(&self, operation: &Operation, branches: &[String]) -> Told {
        let mut gone = Vec::new();
        let mut failed = None;
        for branch in branches {
            match self.delete_merged(operation, branch).await {
                Ok(deleted) => gone.extend(deleted),
                Err(failure) => failed = Some(failure),
            }
        }
        if let (true, Some(failure)) = (gone.is_empty(), failed) {
            return self.failed(&failure, operation);
        }
        let count = gone.len().to_string();
        self.remember_deleted(gone);
        Told::new("git.deleted-merged").with("count", count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G32, GT-18: the merged branches are the first, the oldest before the others; then the ones that are gone on the
    /// server. What is checked out in a working tree and a favorite branch stay.
    #[test]
    fn g32_gt18_the_branches_that_nobody_needs() {
        let line = |name: &str, day: &str, track: &str, tree: &str| {
            format!("refs/heads/{name}\0{day}\0{track}\0{tree}\n")
        };
        let merged = [
            line("fix", "2026-11-02", "[gone]", ""),
            line("main", "2026-12-25", "", "/work/shop"),
            line("next", "2026-12-01", "", ""),
            line("old", "2026-10-01", "", ""),
        ]
        .concat();
        let others = [
            line("squashed", "2026-09-01", "[gone]", ""),
            line("topic", "2026-12-24", "[ahead 1]", ""),
        ];
        let all = merged.clone() + &others.concat();
        let favorites = BTreeSet::from(["refs/heads/next".to_owned()]);
        let old = old(&merged, &all, &favorites);
        let lines = items(&old).into_iter().map(|item| {
            let label = match item.label {
                Label::Data(name) => name,
                Label::Message(message) => format!("{}!", message.key),
            };
            let group = item.group_key.unwrap_or_default();
            format!("{group} {label} {}", item.detail.unwrap_or_default())
        });
        assert_eq!(
            lines.collect::<Vec<_>>(),
            [
                " clean-up.all! ",
                "clean-up.merged old 2026-10-01",
                "clean-up.merged fix 2026-11-02",
                "clean-up.gone squashed 2026-09-01",
            ]
        );
    }
}
