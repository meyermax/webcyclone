//! Force Push and the protected branches (G25, GT-165, GT-166, docs/decisions/0199).
//!
//! Force Push of the window Push Commits, or of the answer to a push that was refused, first fetches the remote: then it
//! is known what the server has now and loses, and the person is asked with the names of these commits. The answer
//! carries what they saw, the commit of the server and the one of the branch: `--force-with-lease` with that very commit
//! replaces nothing that came after the question. A branch that loses nothing is pushed as any other, without a question.
//!
//! A protected branch (`git.protected-branches`) is never pushed by force, and Amend does not change a commit that is on
//! one ([`Git::protected_with`]).

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    dialogs::Confirmation,
    errors::ApiError,
    manifest::Contribution,
    texts::MessageArgument,
    values::ValueKind,
};

use super::{Order, commands::WINDOW, commands::text, outgoing, there};
use crate::{
    Git,
    branches::LOCAL,
    failure::Failure,
    log::ObjectId,
    operations::{Operation, Told, short},
    repository::{Read, ReadError},
    run::Access,
};

/// Force Push of the push that the window in front shows.
pub const FORCE: &str = "git.push-force";
/// The question and what its button runs.
pub const CONFIRM: &str = "git.confirm-force-push";
pub const CONFIRMED: &str = "git.force-push-confirmed";
/// The parameters of [`CONFIRMED`]: the commit that the server had when the person was asked, and the one of the branch.
const THERE: &str = "there";
const TIP: &str = "tip";

/// How many of the lost commits the question names.
const NAMED: usize = 5;

/// A push that replaces what the server has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Force {
    pub order: Order,
    /// The key of the window that asked for it: it closes with the push.
    pub window: Option<String>,
    /// What the person saw when they said yes; `None`: they are to be asked.
    pub seen: Option<Seen>,
}

/// The commits that the question was about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub there: ObjectId,
    pub tip: ObjectId,
}

/// What the branch of the server loses.
struct Lost {
    seen: Seen,
    /// The newest first, at most [`super::LIMIT`].
    subjects: Vec<String>,
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let id = |name: &str| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: true,
    };
    vec![
        Command {
            id: CONFIRMED.into(),
            title_key: "commands.force-push-confirmed".into(),
            condition: None,
            parameters: vec![id(THERE), id(TIP)],
        }
        .into(),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "push.force-title".into(),
            text_key: "push.force".into(),
            confirm_key: "push.force-button".into(),
            command: CONFIRMED.into(),
        }
        .into(),
    ]
}

/// The first subjects, and `…` when there are more.
pub(crate) fn named(subjects: &[String]) -> String {
    let mut named: Vec<&str> = subjects.iter().take(NAMED).map(String::as_str).collect();
    if subjects.len() > NAMED {
        named.push("…");
    }
    named.join("\n")
}

/// What the target of an order loses with a push by force; `None` when the branch has every commit of it, or when the
/// remote has no such branch.
fn lost(repository: &gix::Repository, order: &Order) -> Read<Option<Lost>> {
    let Some(there) = there(repository, &order.target)? else {
        return Ok(None);
    };
    let tip = match order.up_to {
        Some(commit) => commit,
        None => repository
            .find_reference(format!("{LOCAL}{}", order.branch).as_str())
            .map_err(ReadError::of)?
            .peel_to_id()
            .map_err(ReadError::of)?
            .detach(),
    };
    let (commits, _) = outgoing(repository, there, vec![tip])?;
    Ok((!commits.is_empty()).then(|| Lost {
        seen: Seen { there, tip },
        subjects: commits.into_iter().map(|commit| commit.subject).collect(),
    }))
}

/// The protected branch of a remote that has the commit, as the person reads it: `origin/main`.
fn protected_with(
    repository: &gix::Repository,
    commit: ObjectId,
    is_protected: impl Fn(&str) -> bool,
) -> Read<Option<String>> {
    for remote in repository.remote_names() {
        let Ok(remote) = remote.to_str() else {
            continue;
        };
        let prefix = format!("refs/remotes/{remote}/");
        let references = repository.references().map_err(ReadError::of)?;
        let own = references.prefixed(prefix.as_str());
        for reference in own.map_err(ReadError::of)?.flatten() {
            let mut reference = reference;
            let name = reference.name().as_bstr().to_str_lossy().into_owned();
            let branch = name.strip_prefix(&prefix).unwrap_or_default();
            if branch == "HEAD" || !is_protected(branch) {
                continue;
            }
            let Ok(tip) = reference.peel_to_id() else {
                continue;
            };
            let base = repository.merge_base(commit, tip.detach());
            let is_there = matches!(base, Ok(Some(base)) if base.detach() == commit);
            if is_there {
                return Ok(Some(format!("{remote}/{branch}")));
            }
        }
    }
    Ok(None)
}

impl Git {
    /// Runs the answer to the question; `None` for another command.
    pub(crate) fn force_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if command != CONFIRMED {
            return None;
        }
        let asked = self.pushing().asked.take();
        let id = |name: &str| text(arguments, name).and_then(|id| id.parse::<ObjectId>().ok());
        // An answer to another question, or a second one to this question, does nothing.
        let force = asked.filter(|asked| {
            let seen = asked.seen.map(|seen| (seen.there, seen.tip));
            seen.is_some() && seen == id(THERE).zip(id(TIP))
        });
        Some(match force {
            Some(force) => self.enqueue(Operation::ForcePush(Box::new(force))),
            None => Ok(()),
        })
    }

    /// The operation: looks what the server has, asks, or pushes what the person said yes to.
    pub(crate) async fn force_push(&self, operation: &Operation, force: &Force) -> Option<Told> {
        let order = &force.order;
        let name = short(&order.target.branch).to_owned();
        if order.target.as_configured {
            return Some(Told::new("git.force-push-unnamed").with("branch", order.branch.as_str()));
        }
        if self.is_protected(&name) {
            return Some(
                Told::new("git.force-push-protected")
                    .with("branch", name)
                    .with("target", order.target.shown.as_str()),
            );
        }
        if force.seen.is_none()
            && let Err(failure) = self.fetch_from(operation, &order.target.remote).await
        {
            return Some(self.failed(&failure, operation));
        }
        let lost = match self.what_is_lost(order).await {
            Ok(lost) => lost,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let lease = match &lost {
            // Nothing is replaced: the push needs no force.
            None => None,
            Some(lost) if force.seen == Some(lost.seen) => Some(lost.seen.there),
            Some(lost) => {
                self.ask_to_force(force, lost);
                return None;
            }
        };
        if let Some(window) = &force.window {
            let views = &self.host.native_views;
            let _ = views.close(WINDOW.into(), window.clone());
        }
        let told = self.send(operation, order, lease).await?;
        let count = lost.map_or(0, |lost| lost.subjects.len());
        Some(match told.notification {
            "git.force-pushed" => told.with("count", count.to_string()),
            _ => told,
        })
    }

    async fn what_is_lost(&self, order: &Order) -> Result<Option<Lost>, Failure> {
        let order = order.clone();
        self.read_now(move |repository| lost(repository, &order))
            .await
    }

    fn ask_to_force(&self, force: &Force, lost: &Lost) {
        let order = &force.order;
        let given = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let texts = vec![
            given("branch", order.shown()),
            given("target", order.target.shown.clone()),
            given("count", lost.subjects.len().to_string()),
            given("commits", named(&lost.subjects)),
        ];
        let arguments = vec![
            Argument::new(THERE, lost.seen.there.to_string()),
            Argument::new(TIP, lost.seen.tip.to_string()),
        ];
        self.pushing().asked = Some(Force {
            seen: Some(lost.seen),
            ..force.clone()
        });
        let _ = self.host.dialogs.confirm(CONFIRM.into(), texts, arguments);
    }

    /// Downloads what a remote has now, and forgets the branches it has not.
    pub(crate) async fn fetch_from(
        &self,
        operation: &Operation,
        remote: &str,
    ) -> Result<(), Failure> {
        let arguments = ["fetch", "--prune", "--progress", remote].map(str::to_owned);
        let ran = self.run_git(operation, Access::Network, arguments.to_vec());
        ran.await.map(|_| ())
    }

    /// The protected branch of a remote that has the last commit already: what others have is not changed (GT-166).
    pub async fn protected_with(&self, commit: &str) -> Option<String> {
        let commit = commit.parse::<ObjectId>().ok()?;
        let patterns = self.protected_patterns();
        let read = self.read_now(move |repository| {
            protected_with(repository, commit, |branch| {
                patterns
                    .iter()
                    .any(|pattern| super::commands::is_of(pattern, branch))
            })
        });
        read.await.ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-165: the question names the first of the lost commits, and says when there are more.
    #[test]
    fn g25_gt165_the_question_names_the_first_commits() {
        let subjects = |count: usize| -> Vec<String> {
            (1..=count)
                .map(|number| format!("Change {number}"))
                .collect()
        };
        assert_eq!(named(&subjects(2)), "Change 1\nChange 2");
        assert_eq!(named(&subjects(5)).lines().count(), 5);
        let many = named(&subjects(7));
        assert_eq!(many.lines().last(), Some("…"));
        assert_eq!(many.lines().nth(4), Some("Change 5"));
        assert_eq!(many.lines().count(), 6);
    }
}
