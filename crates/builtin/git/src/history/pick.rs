//! Cherry-Pick and Revert Commit of the log (G9, docs/decisions/0197): the changes of commits once more on the current
//! branch, or their opposite, a new commit for each. One that changes nothing there is passed over, or committed empty
//! when the setting says so. A conflict waits as any does (`crate::conflicts`).

use webcyclone_plugin_api::{
    commands::Argument,
    diagnostics::Severity,
    errors::ApiError,
    manifest::Contribution,
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use super::{ELEMENT, ON_A_COMMIT, Step, command, shown, text};
use crate::{
    Git,
    branch_tree::HEAD,
    failure::{Failure, Reason},
    operations::{Operation, Told},
    run::Output,
};

pub const CHERRY_PICK: &str = "git.log-cherry-pick";
pub const REVERT: &str = "git.log-revert";

/// The message of a picked commit names the commit it comes from, when that one is on a server.
pub const SUFFIX_SETTING: &str = "git.cherry-pick-suffix";
/// What becomes of a commit that changes nothing on the branch: `skip` or `commit`.
pub const EMPTY_SETTING: &str = "git.cherry-pick-empty";
const SKIP: &str = "skip";
const COMMIT_EMPTY: &str = "commit";

/// The parameter with every selected commit, as the core gives it (`webcyclone_core::ELEMENTS`).
pub(super) const ELEMENTS: &str = "elements";

/// The two ways of one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Take,
    Revert,
}

impl Pick {
    fn verb(self) -> &'static str {
        match self {
            Self::Take => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let choice = |value: &str, title: &str| SettingChoice {
        value: Value::Text(value.into()),
        title_key: title.into(),
    };
    let parameters = [(ELEMENT, false), (ELEMENTS, false)];
    vec![
        command(
            CHERRY_PICK,
            "commands.log-cherry-pick",
            Some(ON_A_COMMIT),
            &parameters,
        ),
        command(
            REVERT,
            "commands.log-revert",
            Some(ON_A_COMMIT),
            &parameters,
        ),
        Setting {
            key: SUFFIX_SETTING.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.cherry-pick-suffix".into(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
        Setting {
            key: EMPTY_SETTING.into(),
            kind: ValueKind::Text,
            default: Value::Text(SKIP.into()),
            description_key: "settings.cherry-pick-empty".into(),
            choices: vec![
                choice(SKIP, "settings.cherry-pick-empty-skip"),
                choice(COMMIT_EMPTY, "settings.cherry-pick-empty-commit"),
            ],
            program: false,
        }
        .into(),
    ]
}

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 9] = [
    (
        "git.cherry-picked",
        "outcomes.cherry-picked",
        Severity::Information,
    ),
    (
        "git.cherry-picked-partly",
        "outcomes.cherry-picked-partly",
        Severity::Information,
    ),
    (
        "git.cherry-pick-nothing",
        "outcomes.cherry-pick-nothing",
        Severity::Information,
    ),
    (
        "git.cherry-pick-already",
        "outcomes.cherry-pick-already",
        Severity::Information,
    ),
    ("git.reverted", "outcomes.reverted", Severity::Information),
    (
        "git.reverted-partly",
        "outcomes.reverted-partly",
        Severity::Information,
    ),
    (
        "git.revert-nothing",
        "outcomes.revert-nothing",
        Severity::Information,
    ),
    (
        "git.revert-elsewhere",
        "outcomes.revert-elsewhere",
        Severity::Warning,
    ),
    (
        "git.pick-of-a-merge",
        "outcomes.pick-of-a-merge",
        Severity::Warning,
    ),
];

/// The commits a command is about: every selected one, or the one.
pub(super) fn commits_of(arguments: &[Argument]) -> Vec<String> {
    let several = arguments.iter().find_map(|argument| match &argument.value {
        Value::Texts(all) if argument.name == ELEMENTS && !all.is_empty() => Some(all.clone()),
        _ => None,
    });
    several.unwrap_or_else(|| text(arguments, ELEMENT).into_iter().collect())
}

/// The ids for a person, the first ones of many.
fn listed(commits: &[String]) -> String {
    const MOST: usize = 5;
    let mut ids: Vec<&str> = commits.iter().take(MOST).map(|id| shown(id)).collect();
    if commits.len() > MOST {
        ids.push("…");
    }
    ids.join(", ")
}

impl Git {
    /// The commits come as the log has them, the newest first.
    pub(super) async fn pick_command(
        &self,
        pick: Pick,
        arguments: &[Argument],
    ) -> Result<(), ApiError> {
        let mut commits = Vec::new();
        for name in commits_of(arguments) {
            match self.commit_named(name).await {
                Some(commit) => commits.push(commit),
                None => return self.say("git.no-commit-selected"),
            }
        }
        if commits.is_empty() {
            return self.say("git.no-commit-selected");
        }
        let step = Step::Pick { pick, commits };
        match self.refusal_of(&step).await {
            Ok(None) => return self.step(step),
            Ok(Some(told)) => self.tell(told),
            Err(failure) => self.tell(self.failed(&failure, &Operation::History(step))),
        }
        Ok(())
    }

    pub(super) fn branch_or_head(&self) -> String {
        self.current_branch().unwrap_or_else(|| HEAD.to_owned())
    }

    /// Why the commits are not picked or reverted: git would say it in words about its options, or not at all.
    async fn refusal_of(&self, step: &Step) -> Result<Option<Told>, Failure> {
        let Step::Pick { pick, commits } = step else {
            return Ok(None);
        };
        for commit in commits {
            let about = |id: &'static str| {
                Told::new(id)
                    .with("commit", shown(commit))
                    .with("current", self.branch_or_head())
            };
            if self.is_a_merge(commit).await? {
                return Ok(Some(about("git.pick-of-a-merge")));
            }
            let is_here = self.count(&[commit, "^HEAD"]).await? == 0;
            match (pick, is_here) {
                (Pick::Take, true) => return Ok(Some(about("git.cherry-pick-already"))),
                (Pick::Revert, false) => return Ok(Some(about("git.revert-elsewhere"))),
                _ => {}
            }
        }
        Ok(None)
    }

    pub(super) async fn is_a_merge(&self, commit: &str) -> Result<bool, Failure> {
        let merges = self
            .count(&["--no-walk", "--min-parents=2", commit])
            .await?;
        Ok(merges > 0)
    }

    /// A branch of a server has the commit, as it was at the last fetch.
    pub(super) async fn is_on_a_server(&self, commit: &str) -> Result<bool, Failure> {
        Ok(self.count(&[commit, "--not", "--remotes"]).await? == 0)
    }

    pub(super) async fn pick(
        &self,
        operation: &Operation,
        pick: Pick,
        commits: &[String],
    ) -> Result<Told, Failure> {
        let mut arguments = vec![pick.verb()];
        // The log has the newest first: the oldest is taken first, the newest is reverted first.
        let mut in_order: Vec<&str> = commits.iter().map(String::as_str).collect();
        match pick {
            Pick::Take => {
                in_order.reverse();
                if self.names_the_commits(commits).await? {
                    arguments.push("-x");
                }
                let of_empty = self.host.settings.get(EMPTY_SETTING.into());
                if matches!(of_empty, Ok(Value::Text(it)) if it == COMMIT_EMPTY) {
                    arguments.push("--keep-redundant-commits");
                }
            }
            Pick::Revert => arguments.push("--no-edit"),
        }
        arguments.extend(in_order);
        let ran = self.git(operation, &arguments).await;
        let skipped = self.past_the_empty(operation, pick, ran).await?;
        let id = match (pick, skipped) {
            (Pick::Take, 0) => "git.cherry-picked",
            (Pick::Revert, 0) => "git.reverted",
            (Pick::Take, skipped) if skipped == commits.len() => "git.cherry-pick-nothing",
            (Pick::Revert, skipped) if skipped == commits.len() => "git.revert-nothing",
            (Pick::Take, _) => "git.cherry-picked-partly",
            (Pick::Revert, _) => "git.reverted-partly",
        };
        Ok(Told::new(id)
            .with("commits", listed(commits))
            .with("current", self.branch_or_head())
            .with("skipped", skipped.to_string()))
    }

    /// The hash of a commit that only this repository has says nothing to anybody else.
    async fn names_the_commits(&self, commits: &[String]) -> Result<bool, Failure> {
        let wanted = self.host.settings.get(SUFFIX_SETTING.into());
        if !matches!(wanted, Ok(Value::Boolean(true))) {
            return Ok(false);
        }
        for commit in commits {
            if !self.is_on_a_server(commit).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Goes on after the commits that change nothing, where git stops, and says how many there were.
    pub(crate) async fn past_the_empty(
        &self,
        operation: &Operation,
        pick: Pick,
        mut ran: Result<Output, Failure>,
    ) -> Result<usize, Failure> {
        let mut skipped = 0;
        loop {
            match ran {
                Ok(_) => return Ok(skipped),
                Err(failure) if failure.reason != Reason::NothingToCommit => return Err(failure),
                Err(_) => skipped += 1,
            }
            // After a single revert that changes nothing git waits for nothing. In the middle of several it does, and
            // only its own state says so: no `REVERT_HEAD` is there.
            let nothing_waits = format!("no {} in progress", pick.verb());
            ran = match self.git(operation, &[pick.verb(), "--skip"]).await {
                Err(failure) if failure.text.contains(&nothing_waits) => return Ok(skipped),
                ran => ran,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G9: a command is about every selected commit when several are, else about the one; the ids of many are cut.
    #[test]
    fn g9_the_commits_of_a_command() {
        let one = Argument::new(ELEMENT, "a");
        let several = Argument::new(ELEMENTS, vec!["b".to_owned(), "c".to_owned()]);
        let none = Argument::new(ELEMENTS, Vec::<String>::new());
        assert_eq!(commits_of(&[one.clone(), several]), ["b", "c"]);
        assert_eq!(commits_of(&[one, none]), ["a"]);
        assert!(commits_of(&[]).is_empty());
        let ids: Vec<String> = (1..=6).map(|it| format!("{it}234567890")).collect();
        assert_eq!(listed(&ids[..2]), "12345678, 22345678");
        assert_eq!(
            listed(&ids[..5]),
            "12345678, 22345678, 32345678, 42345678, 52345678"
        );
        assert!(listed(&ids).ends_with("52345678, …"));
    }
}
