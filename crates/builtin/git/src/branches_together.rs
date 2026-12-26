//! What is done with several selected branches of the tree of the window Git (G32, GT-17), the branches of the person
//! (GT-70) and the sides of a comparison (G34, GT-15, docs/decisions/0195).
//!
//! - Several are updated, copied, marked and deleted at once, two are compared. A deletion asks one question about all of
//!   them, and one Restore brings them all back.
//! - Show My Branches leaves in the tree the branches whose last commit is of the person, by `user.email`, and the current
//!   one.
//! - Compare shows the commits that only one of the two branches has; the button in the bar of the log shows the ones of one
//!   side, then of the other.

use std::collections::BTreeSet;

use webcyclone_plugin_api::{
    commands::{Argument, Command},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    texts::{Message, MessageArgument},
    values::Value,
};

use crate::{
    Git,
    branch_actions::{COMPARE, COPY_NAME, DELETE, FAVORITE, Line, UPDATE},
    branch_tree::TAG,
    branches::LOCAL,
    delete::{Found, RESTORE, Step, look},
    log::{
        ObjectId,
        commands::WINDOW,
        select::{Part, parts},
    },
    operations::{Operation, Told, short},
    push,
    repository::Read,
    run::{Access, GitRun},
};

/// The parameter with every selected branch, full names; there when several are selected.
pub const ELEMENTS: &str = "elements";
/// The actions of the tree that work on several branches.
pub const OF_SEVERAL: [&str; 5] = [UPDATE, COMPARE, FAVORITE, COPY_NAME, DELETE];

/// Shows the branches of the person only, or all of them again.
pub const SHOW_MINE: &str = "git.branches-show-mine";
/// Shows the commits of one side of the comparison, then of the other.
pub const OTHER_SIDE: &str = "git.log-swap-branches";

/// The question about the commits that go with several branches, and its answer.
pub const CONFIRM: &str = "git.confirm-delete-branches";
pub const CONFIRMED: &str = "git.delete-branches-confirmed";
const BRANCHES: &str = "branches";

pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameters| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let restore = NotificationAction {
        title_key: "delete.restore".into(),
        command: RESTORE.into(),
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
        command(SHOW_MINE, "commands.branches-show-mine", Vec::new()),
        command(OTHER_SIDE, "commands.log-swap-branches", Vec::new()),
        command(
            CONFIRMED,
            "commands.delete-branches-confirmed",
            vec![webcyclone_plugin_api::commands::Parameter {
                name: BRANCHES.into(),
                kind: webcyclone_plugin_api::values::ValueKind::Text,
                required: true,
            }],
        ),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "together.delete-title".into(),
            text_key: "together.delete-question".into(),
            confirm_key: "delete.button".into(),
            command: CONFIRMED.into(),
        }
        .into(),
        notification(
            "git.deleted-several",
            Severity::Information,
            "together.deleted",
            vec![restore],
        ),
        notification(
            "git.delete-one-by-one",
            Severity::Warning,
            "together.one-by-one",
            Vec::new(),
        ),
        notification(
            "git.not-two-branches",
            Severity::Warning,
            "together.not-two",
            Vec::new(),
        ),
        notification(
            "git.nothing-compared",
            Severity::Information,
            "together.nothing-compared",
            Vec::new(),
        ),
    ]
}

/// What can be done with the selected ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Several {
    pub count: usize,
    pub update: bool,
    pub delete: bool,
}

/// The menu of several selected branches.
pub fn menu(several: Several) -> Vec<Line> {
    let item = |command, key: &str, available| Line::Item {
        command,
        message: Message::new(key).with("count", several.count.to_string()),
        available,
    };
    vec![
        item(COMPARE, "together.compare", several.count == 2),
        item(UPDATE, "together.update", several.update),
        Line::Separator,
        item(FAVORITE, "together.favorite", true),
        item(COPY_NAME, "together.copy", true),
        Line::Separator,
        item(DELETE, "together.delete", several.delete),
    ]
}

/// The selected ones that a command got; none when it is one.
pub(crate) fn several(arguments: &[Argument]) -> Vec<String> {
    let given = arguments
        .iter()
        .find(|argument| argument.name == ELEMENTS)
        .map(|argument| &argument.value);
    match given {
        Some(Value::Texts(names)) if names.len() > 1 => names.clone(),
        _ => Vec::new(),
    }
}

/// The filter with the other side of the comparison that it is: of both sides the first one's commits, then the ones of the
/// other and back; `None`: it compares nothing.
pub fn other_side(filter: &str) -> Option<String> {
    let mut parts = parts(filter);
    let side = match (parts.next()?, parts.next()) {
        (Part::Either { one, other }, None) => format!("{other}..{one}"),
        (Part::After { from, to }, None) => format!("{to}..{from}"),
        _ => return None,
    };
    Some(side)
}

/// The branches whose last commit is of `me`: from lines `<name>\0<the address in angle brackets>`.
fn of_the_person(listed: &str, me: &str) -> BTreeSet<String> {
    let mine = listed.lines().filter_map(|line| {
        let (name, author) = line.split_once('\0')?;
        let author = author.trim_start_matches('<').trim_end_matches('>');
        author.eq_ignore_ascii_case(me).then(|| name.to_owned())
    });
    mine.collect()
}

impl Git {
    /// The branches of the person, for the tree; `None` when it shows all of them.
    pub(crate) async fn my_branches(&self) -> Option<BTreeSet<String>> {
        if !self.log.shows_mine() {
            return None;
        }
        let target = self.target()?;
        let run = |arguments: &[&str]| {
            let run = GitRun::new(Access::Read, arguments.iter().copied());
            self.queue.run(&target, run.silently())
        };
        let me = run(&["config", "user.email"]).await.ok()?;
        let me = String::from_utf8_lossy(&me.stdout).trim().to_owned();
        let format = "--format=%(refname)%00%(authoremail)";
        let listed = run(&["for-each-ref", format, "refs/heads", "refs/remotes"]).await;
        let listed = listed.ok()?;
        Some(of_the_person(&String::from_utf8_lossy(&listed.stdout), &me))
    }

    /// Runs a command of this module; `None` for another one.
    pub(crate) fn together_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        match command {
            SHOW_MINE => {
                self.log.toggle_mine();
                Some(Ok(()))
            }
            OTHER_SIDE => {
                let filter = self.log.filter().branch;
                Some(match filter.as_deref().and_then(other_side) {
                    Some(side) => {
                        self.log.set_branch(Some(side));
                        Ok(())
                    }
                    None => self.say("git.nothing-compared"),
                })
            }
            CONFIRMED => {
                let text = crate::actions::text(arguments, BRANCHES).unwrap_or_default();
                let seen = text.lines().filter_map(|line| {
                    let (id, name) = line.split_once(' ')?;
                    Some((name.to_owned(), id.parse().ok()))
                });
                Some(self.delete_several(seen.collect()))
            }
            _ => None,
        }
    }

    fn delete_several(&self, branches: Vec<(String, Option<ObjectId>)>) -> Result<(), ApiError> {
        self.enqueue(Operation::Deleting(Box::new(Step::Several(branches))))
    }

    /// An action of the tree for all the selected branches.
    pub(crate) async fn act_on_several(
        &self,
        command: &str,
        names: Vec<String>,
    ) -> Result<(), ApiError> {
        let of = |prefix: &str| -> Vec<String> {
            let names = names.iter().filter(|name| name.starts_with(prefix));
            names.cloned().collect()
        };
        let (local, tags) = (of(LOCAL), of(TAG));
        match command {
            COMPARE => match names.as_slice() {
                [one, other] => {
                    self.log.set_branch(Some(format!("{one}...{other}")));
                    self.host.tool_windows.show(WINDOW.into(), false)
                }
                _ => self.say("git.not-two-branches"),
            },
            UPDATE if local.is_empty() => self.say("git.not-a-local-branch"),
            UPDATE => {
                let current = self.current_branch().map(|name| format!("{LOCAL}{name}"));
                local
                    .into_iter()
                    .try_for_each(|branch| match Some(&branch) == current.as_ref() {
                        true => self.update_project(),
                        false => self.enqueue(Operation::UpdateBranch { branch }),
                    })
            }
            FAVORITE => self.toggle_favorites(&names),
            COPY_NAME => {
                let names: Vec<&str> = names.iter().map(|name| short(name)).collect();
                self.host.clipboard.write_text(names.join("\n")).await
            }
            _ if local.len() + tags.len() < names.len() => self.say("git.delete-one-by-one"),
            _ => {
                tags.iter().try_for_each(|tag| self.delete_tag(tag))?;
                match local.is_empty() {
                    true => Ok(()),
                    false => {
                        let unseen = local.into_iter().map(|name| (name, None));
                        self.delete_several(unseen.collect())
                    }
                }
            }
        }
    }

    /// Deletes local branches, or asks first when some of them have commits that nothing else has.
    pub(crate) async fn delete_them(
        &self,
        operation: &Operation,
        branches: &[(String, Option<ObjectId>)],
    ) -> Option<Told> {
        let names: Vec<String> = branches.iter().map(|(name, _)| name.clone()).collect();
        let read = self.read_now(move |repository| {
            // What only another one of them has is lost too.
            let found = names.iter().map(|name| look(repository, name, &names));
            found
                .filter_map(Result::transpose)
                .collect::<Read<Vec<Found>>>()
        });
        let found = match read.await {
            Ok(found) => found,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let is_agreed = |found: &Found| {
            let branch = branches.iter().find(|(name, _)| *name == found.gone.branch);
            branch.is_some_and(|(_, seen)| *seen == Some(found.gone.tip))
        };
        let is_lost = |found: &&Found| !found.lost.is_empty();
        if found.iter().any(|found| is_lost(&found)) && !found.iter().all(is_agreed) {
            let lost = found.iter().filter(is_lost);
            let lost: Vec<String> = lost
                .map(|found| format!("{}: {}", short(&found.gone.branch), found.lost.join("; ")))
                .collect();
            let given = |name: &str, value: String| MessageArgument {
                name: name.into(),
                value,
            };
            let texts = vec![
                given("count", found.len().to_string()),
                given("branches", push::force::named(&lost)),
            ];
            let all = found.iter();
            let all = all.map(|found| format!("{} {}", found.gone.tip, found.gone.branch));
            let arguments = vec![Argument::new(BRANCHES, all.collect::<Vec<_>>().join("\n"))];
            let dialogs = &self.host.dialogs;
            let _ = dialogs.confirm(CONFIRM.into(), texts, arguments);
            return None;
        }
        let (mut gone, mut failed) = (Vec::new(), None);
        for found in found {
            let words = ["branch", "-D", short(&found.gone.branch)].map(str::to_owned);
            match self.run_git(operation, Access::Write, words.to_vec()).await {
                Ok(_) => {
                    self.forget_in_the_log(&found.gone.branch, None);
                    gone.push(found.gone);
                }
                Err(failure) => failed = Some(failure),
            }
        }
        if let Some(failure) = failed {
            if gone.is_empty() {
                return Some(self.failed(&failure, operation));
            }
            self.tell(self.failed(&failure, operation));
        }
        let count = gone.len().to_string();
        self.remember_deleted(gone);
        Some(Told::new("git.deleted-several").with("count", count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G34, GT-15: both sides, then the commits of the chosen branch, then of the other one, and around.
    #[test]
    fn g34_gt15_the_sides_of_a_comparison() {
        let first = other_side("refs/heads/topic...refs/heads/main").unwrap();
        assert_eq!(first, "refs/heads/main..refs/heads/topic");
        let second = other_side(&first).unwrap();
        assert_eq!(second, "refs/heads/topic..refs/heads/main");
        assert_eq!(other_side(&second), Some(first));
        for nothing in ["refs/heads/main", "a b", "a...b c", ""] {
            assert_eq!(other_side(nothing), None, "{nothing}");
        }
    }

    /// G32, GT-70: a branch is of the person whose address its last commit has.
    #[test]
    fn g32_gt70_whose_a_branch_is() {
        let listed = "refs/heads/a\0<Me@example.org>\nrefs/heads/b\0<you@example.org>\n\
                      refs/remotes/origin/c\0<me@example.org>\n";
        let mine = of_the_person(listed, "me@example.org");
        assert_eq!(
            mine.into_iter().collect::<Vec<_>>(),
            ["refs/heads/a", "refs/remotes/origin/c"]
        );
    }
}
