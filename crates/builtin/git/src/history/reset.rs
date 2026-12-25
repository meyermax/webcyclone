//! Reset Current Branch to Here, Reset HEAD and Undo Commit (G9, docs/decisions/0197): the branch goes to another commit,
//! and the person chooses what becomes of the files. What throws changes away is asked before it runs, with what is lost.
//! The branch may go back ([`super::GO_BACK`]) while nothing else moved it.

use webcyclone_plugin_api::{
    commands::Argument,
    diagnostics::Severity,
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message},
};

use super::{
    COMMIT, ELEMENT, ON_ONE_COMMIT, Rewritten, Step, command, confirmation, shown, text, words,
};
use crate::{
    Git,
    branch_tree::HEAD,
    commit::{WINDOW, WindowTab},
    failure::Failure,
    operations::{Operation, Told},
    repository::Head,
    run::{Access, GitRun},
};

/// The action of a commit of the log.
pub const RESET_TO_HERE: &str = "git.log-reset-to-here";
/// The same with a commit that a person types.
pub const RESET_HEAD: &str = "git.reset-head";
/// The field of the commit and its command.
pub const RESET_HEAD_TO: &str = "git.reset-head-to";
pub const CHOOSE_RESET: &str = "git.choose-reset";
/// The list of the ways, and the commands of its items.
pub const WAYS: &str = "git.reset-ways";
pub const RESET_TO: &str = "git.reset-to";
pub const RESET_HARD: &str = "git.reset-hard";
/// The question before a hard one.
pub const CONFIRM_RESET_HARD: &str = "git.confirm-reset-hard";
pub const RESET_HARD_CONFIRMED: &str = "git.reset-hard-confirmed";
/// The last commit is taken apart.
pub const UNDO_COMMIT: &str = "git.log-undo-commit";

/// The commands of this file that are not actions of the selected commit.
pub(super) const COMMANDS: [&str; 5] = [
    RESET_HEAD,
    CHOOSE_RESET,
    RESET_TO,
    RESET_HARD,
    RESET_HARD_CONFIRMED,
];

const MODE: &str = "mode";

/// What becomes of the index and of the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Soft,
    Mixed,
    Hard,
    Keep,
}

impl Way {
    /// In the order of the list: the first one loses nothing.
    const ALL: [Self; 4] = [Self::Soft, Self::Mixed, Self::Hard, Self::Keep];

    fn id(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Mixed => "mixed",
            Self::Hard => "hard",
            Self::Keep => "keep",
        }
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|way| way.id() == id)
    }

    fn option(self) -> String {
        format!("--{}", self.id())
    }

    /// Its name with what it does.
    fn title(self) -> &'static str {
        match self {
            Self::Soft => "history.reset.soft",
            Self::Mixed => "history.reset.mixed",
            Self::Hard => "history.reset.hard",
            Self::Keep => "history.reset.keep",
        }
    }

    pub(super) fn changes_the_work_tree(self) -> bool {
        matches!(self, Self::Hard | Self::Keep)
    }

    /// The way that takes the branch back after this one and leaves the changes of the files as they are.
    fn back(self) -> Self {
        match self {
            // The files stayed where they were.
            Self::Soft => Self::Soft,
            Self::Mixed => Self::Mixed,
            Self::Hard | Self::Keep => Self::Keep,
        }
    }
}

pub(super) fn contributions() -> Vec<Contribution> {
    let on_a_commit =
        |id: &str, title: &str| command(id, title, Some(ON_ONE_COMMIT), &[(ELEMENT, false)]);
    vec![
        on_a_commit(RESET_TO_HERE, "commands.log-reset-to-here"),
        on_a_commit(UNDO_COMMIT, "commands.log-undo-commit"),
        command(RESET_HEAD, "commands.reset-head", None, &[]),
        command(
            CHOOSE_RESET,
            "commands.choose-reset",
            None,
            &[("text", true)],
        ),
        command(
            RESET_TO,
            "commands.reset-to",
            None,
            &[(COMMIT, true), (MODE, true)],
        ),
        command(RESET_HARD, "commands.reset-hard", None, &[(COMMIT, true)]),
        command(
            RESET_HARD_CONFIRMED,
            "commands.reset-hard-confirmed",
            None,
            &[(COMMIT, true)],
        ),
        TextPrompt {
            id: RESET_HEAD_TO.into(),
            title_key: "history.reset.head-title".into(),
            placeholder_key: Some("history.reset.head-placeholder".into()),
            command: CHOOSE_RESET.into(),
        }
        .into(),
        PickList {
            id: WAYS.into(),
            title_key: "history.reset.title".into(),
            placeholder_key: Some("history.reset.placeholder".into()),
        }
        .into(),
        confirmation(
            CONFIRM_RESET_HARD,
            "history.reset.hard-title",
            "history.reset.hard-question",
            "history.reset.hard-button",
            RESET_HARD_CONFIRMED,
        ),
    ]
}

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 7] = [
    (
        "git.reset-done",
        "outcomes.reset-done",
        Severity::Information,
    ),
    (
        "git.reset-in-place",
        "outcomes.reset-in-place",
        Severity::Information,
    ),
    (
        "git.commit-undone",
        "outcomes.commit-undone",
        Severity::Information,
    ),
    (
        "git.undo-not-last",
        "outcomes.undo-not-last",
        Severity::Warning,
    ),
    ("git.undo-pushed", "outcomes.undo-pushed", Severity::Warning),
    (
        "git.undo-of-a-merge",
        "outcomes.undo-of-a-merge",
        Severity::Warning,
    ),
    ("git.undo-first", "outcomes.undo-first", Severity::Warning),
];

fn lines(output: &[u8]) -> Vec<String> {
    let output = String::from_utf8_lossy(output);
    let lines = output.split('\0').filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

impl Git {
    /// The field of a commit for Reset HEAD.
    fn ask_where_to_reset(&self, typed: String, error: Option<Message>) -> Result<(), ApiError> {
        self.host
            .dialogs
            .ask_text(RESET_HEAD_TO.into(), typed, error, Vec::new())
    }

    /// The list of the ways.
    fn ask_how_to_reset(&self, commit: String) -> Result<(), ApiError> {
        self.host
            .pick_lists
            .show(WAYS.into(), Some(commit), PickAnchor::Center)
    }

    /// Runs a command that names its commit by itself; `None` when it is not one.
    pub(super) async fn reset_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        match command {
            RESET_HEAD => return Some(self.ask_where_to_reset(HEAD.into(), None)),
            CHOOSE_RESET => {
                let typed = text(arguments, "text").unwrap_or_default();
                let name = typed.trim().to_owned();
                return Some(match self.commit_named(name.clone()).await {
                    Some(commit) => self.ask_how_to_reset(commit),
                    None => {
                        let error = Message::new("history.reset.unknown").with("name", name);
                        self.ask_where_to_reset(typed, Some(error))
                    }
                });
            }
            RESET_TO_HERE | UNDO_COMMIT | RESET_TO | RESET_HARD | RESET_HARD_CONFIRMED => {}
            _ => return None,
        }
        let of = match command {
            RESET_TO_HERE | UNDO_COMMIT => ELEMENT,
            _ => COMMIT,
        };
        let commit = match text(arguments, of) {
            Some(name) => self.commit_named(name).await,
            None => None,
        };
        let Some(commit) = commit else {
            return Some(self.say("git.no-commit-selected"));
        };
        Some(match command {
            RESET_TO_HERE => self.ask_how_to_reset(commit),
            UNDO_COMMIT => self.undo_command(commit).await,
            RESET_HARD => self.ask_to_reset_hard(commit).await,
            RESET_HARD_CONFIRMED => self.step(Step::Reset {
                commit,
                way: Way::Hard,
            }),
            _ => match text(arguments, MODE).and_then(|mode| Way::of(&mode)) {
                Some(Way::Hard) => self.ask_to_reset_hard(commit).await,
                Some(way) => self.step(Step::Reset { commit, way }),
                None => self.ask_how_to_reset(commit),
            },
        })
    }

    /// The ways of a reset to the commit; `None` for another list.
    pub(crate) fn reset_items(&self, list: &str, commit: Option<&str>) -> Option<Vec<PickItem>> {
        if list != WAYS {
            return None;
        }
        let commit = commit?;
        let items = Way::ALL.into_iter().map(|way| {
            let mut arguments = vec![Argument::new(COMMIT, commit)];
            let command = match way {
                Way::Hard => RESET_HARD,
                _ => {
                    arguments.push(Argument::new(MODE, way.id()));
                    RESET_TO
                }
            };
            PickItem {
                label: Label::Message(Message::new(way.title())),
                detail: None,
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: command.into(),
                    arguments,
                },
            }
        });
        Some(items.collect())
    }

    /// A hard reset asks with what is lost; without anything to lose it runs.
    async fn ask_to_reset_hard(&self, commit: String) -> Result<(), ApiError> {
        let step = Step::Reset {
            commit: commit.clone(),
            way: Way::Hard,
        };
        let lost = async {
            let files = self.files_lost(&commit).await?;
            let commits = self.count(&[HEAD, &format!("^{commit}")]).await?;
            Ok::<_, Failure>((files, commits))
        };
        match lost.await {
            Ok((0, 0)) => self.step(step),
            Ok((files, commits)) => {
                let current = self.branch_or_head();
                let texts = words(&[
                    ("current", &current),
                    (COMMIT, shown(&commit)),
                    ("files", &files.to_string()),
                    ("count", &commits.to_string()),
                ]);
                let arguments = vec![Argument::new(COMMIT, commit)];
                self.host
                    .dialogs
                    .confirm(CONFIRM_RESET_HARD.into(), texts, arguments)
            }
            Err(failure) => {
                self.tell(self.failed(&failure, &Operation::History(step)));
                Ok(())
            }
        }
    }

    /// How many files have something that no commit has and that a hard reset throws away: the changed ones, and the ones
    /// that git does not know in the way of a file of the commit.
    async fn files_lost(&self, commit: &str) -> Result<usize, Failure> {
        /// As many paths as fit into the arguments of a program.
        const PATHS: usize = 500;
        let changed = self.read_git(&["diff", "--name-only", "-z", HEAD]).await?;
        let mut lost = lines(&changed).len();
        let new = ["diff", "--name-only", "--diff-filter=A", "-z", HEAD, commit];
        for paths in lines(&self.read_git(&new).await?).chunks(PATHS) {
            let mut arguments = vec!["ls-files", "--others", "-z", "--"];
            arguments.extend(paths.iter().map(String::as_str));
            lost += lines(&self.read_git(&arguments).await?).len();
        }
        Ok(lost)
    }

    pub(super) async fn read_git(&self, arguments: &[&str]) -> Result<Vec<u8>, Failure> {
        let Some(target) = self.target() else {
            return Err(super::no_repository());
        };
        let run = GitRun {
            environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
            ..GitRun::new(Access::Read, arguments.iter().copied())
        };
        Ok(self.queue.run(&target, run).await?.stdout)
    }

    pub(crate) async fn reset(
        &self,
        operation: &Operation,
        commit: &str,
        way: Way,
    ) -> Result<Told, Failure> {
        let before = self.read_snapshot_now().await.map(|now| now.head);
        let before = before.as_ref().and_then(Head::commit).map(str::to_owned);
        let off = self.count(&[HEAD, &format!("^{commit}")]).await?;
        self.git(operation, &["reset", &way.option(), commit])
            .await?;
        let outcome = |id: &'static str| {
            Told::new(id)
                .with("current", self.branch_or_head())
                .with(COMMIT, shown(commit))
                .with(MODE, way.id())
                .with("count", off.to_string())
        };
        Ok(match before {
            Some(before) if before != commit => {
                *self.branching.rewritten() = Some(Rewritten {
                    branch: self.current_branch(),
                    before,
                    after: commit.to_owned(),
                    way: way.back(),
                    message: None,
                });
                outcome("git.reset-done")
            }
            _ => outcome("git.reset-in-place"),
        })
    }

    /// Undo Commit: only of the last commit, which no server has and which has one parent.
    async fn undo_command(&self, commit: String) -> Result<(), ApiError> {
        match self.refusal_of_undo(&commit).await {
            Ok(None) => return self.step(Step::Undo { commit }),
            Ok(Some(id)) => self.tell(
                Told::new(id)
                    .with(COMMIT, shown(&commit))
                    .with("current", self.branch_or_head()),
            ),
            Err(failure) => {
                self.tell(self.failed(&failure, &Operation::History(Step::Undo { commit })));
            }
        }
        Ok(())
    }

    async fn refusal_of_undo(&self, commit: &str) -> Result<Option<&'static str>, Failure> {
        Ok(if !self.is_the_last(commit).await {
            Some("git.undo-not-last")
        } else if self.is_a_merge(commit).await? {
            Some("git.undo-of-a-merge")
        } else if self.is_on_a_server(commit).await? {
            Some("git.undo-pushed")
        } else if self
            .count(&["--no-walk", "--max-parents=0", commit])
            .await?
            > 0
        {
            Some("git.undo-first")
        } else {
            None
        })
    }

    async fn is_the_last(&self, commit: &str) -> bool {
        let now = self.read_snapshot_now().await;
        now.is_some_and(|now| now.head.commit() == Some(commit))
    }

    /// The changes of the commit are in the window Commit again, all of them chosen, with its message.
    pub(super) async fn undo(&self, operation: &Operation, commit: &str) -> Result<Told, Failure> {
        // A commit was made while the operation waited for another one.
        if !self.is_the_last(commit).await {
            return Ok(Told::new("git.undo-not-last")
                .with(COMMIT, shown(commit))
                .with("current", self.branch_or_head()));
        }
        let message = self.read_git(&["log", "-1", "--format=%B", commit]).await?;
        let message = String::from_utf8_lossy(&message).trim_end().to_owned();
        let parent = format!("{commit}^");
        self.git(operation, &["reset", "--soft", &parent]).await?;
        let now = self.read_snapshot_now().await;
        if let Some(after) = now.as_ref().and_then(|now| now.head.commit()) {
            *self.branching.rewritten() = Some(Rewritten {
                branch: self.current_branch(),
                before: commit.to_owned(),
                after: after.to_owned(),
                way: Way::Soft,
                message: Some(message.clone()),
            });
        }
        self.commit.put_message(&message);
        self.commit.ask_to_show(WindowTab::Commit);
        // Without the window the changes are there too.
        let _ = self.host.tool_windows.show(WINDOW.into(), true);
        Ok(Told::new("git.commit-undone").with(COMMIT, shown(commit)))
    }

    /// Takes the branch back to where it was, while it is where the last change left it.
    pub(super) async fn go_back(
        &self,
        operation: &Operation,
        was: &Rewritten,
    ) -> Result<Told, Failure> {
        let branch = was.branch.as_deref().unwrap_or(HEAD);
        let head = self.read_snapshot_now().await.map(|now| now.head);
        let is_there = head.is_some_and(|head| {
            let name = match &head {
                Head::Branch { name, .. } | Head::Unborn { name } => Some(name),
                Head::Detached { .. } => None,
            };
            name == was.branch.as_ref() && head.commit() == Some(was.after.as_str())
        });
        if !is_there {
            return Ok(Told::new("git.branch-moved").with("branch", branch));
        }
        self.git(operation, &["reset", &was.way.option(), &was.before])
            .await?;
        *self.branching.rewritten() = None;
        if let Some(message) = &was.message {
            self.commit.forget_message(message);
        }
        Ok(Told::new("git.went-back")
            .with("branch", branch)
            .with(COMMIT, shown(&was.before)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G9, GT-94: the ways by their names, as git calls them; the first one of the list throws nothing away, and only the
    /// ones that write files wait for the documents to be saved.
    #[test]
    fn g9_gt94_the_ways_of_a_reset() {
        let options = Way::ALL.map(Way::option);
        assert_eq!(options, ["--soft", "--mixed", "--hard", "--keep"]);
        for way in Way::ALL {
            assert_eq!(Way::of(way.id()), Some(way));
        }
        assert_eq!(Way::of("merge"), None);
        assert_eq!(
            Way::ALL.map(Way::changes_the_work_tree),
            [false, false, true, true]
        );
        // The files stay in the first two, so only the branch goes back; `--hard` never does.
        assert_eq!(
            Way::ALL.map(Way::back),
            [Way::Soft, Way::Mixed, Way::Keep, Way::Keep]
        );
    }
}
