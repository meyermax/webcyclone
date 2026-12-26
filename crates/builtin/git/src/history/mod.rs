//! What is done with a commit of the log, and what changes the history from it (G8, docs/decisions/0197), without the
//! screen: Checkout Revision, New Branch and New Tag at a commit, Push All up to Here, Rebase onto Selected Commit.
//!
//! Every action is a command of the registry with the parameter `element`, the id of the selected commit, which the core
//! gives it from the log — from its menu, from Find Action —, as it gives a branch of the tree of the branches. An agent
//! gives the commit itself, by any name git knows. What changes the repository goes through the queue of the operations
//! ([`crate::operations`]) as one more of them ([`Step`]).
//!
//! What makes commits anew asks first, and says how many, and which of them are on the server. Once it is done the
//! branch may go back to where it was, while nothing else moved it ([`Rewritten`]); the changes of the files are left in
//! peace, or git refuses.
//!
//! - [`menu`]: the menu of a commit, and of several;
//! - [`compare`]: Compare Versions and Compare with Local;
//! - [`file`]: a file of a commit against the working one, as it was then, and back into the working tree;
//! - [`pick`]: Cherry-Pick and Revert Commit;
//! - [`part`]: the same with some of the files of a commit;
//! - [`rewrite`]: Edit Commit Message, Squash, Fixup, Drop, Interactively Rebase from Here;
//! - [`show`]: Show History of a file and of a folder;
//! - [`reset`]: Reset Current Branch to Here, Reset HEAD, Undo Commit, and the way back.

pub mod compare;
pub mod file;
pub mod menu;
pub mod part;
pub mod pick;
pub mod reset;
pub mod rewrite;
pub mod show;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    texts::{Message, MessageArgument},
    values::{Value, ValueKind},
};

use self::{
    part::Part,
    pick::{CHERRY_PICK, Pick, REVERT},
    reset::{RESET_TO_HERE, UNDO_COMMIT, Way},
    rewrite::Rewrite,
};
use crate::{
    Git,
    branch_tree::{HEAD, TAG},
    branches::{self, Branches, LOCAL, NameProblem, PushTarget, REMOTE},
    failure::{Failure, Reason},
    operations::{Operation, Told},
    report::{self, Pushed},
    repository::Head,
    run::{Access, GitRun},
};

/// The actions of a commit: commands with the parameter `element`.
pub const CHECKOUT: &str = "git.log-checkout-revision";
pub const NEW_BRANCH: &str = "git.log-new-branch";
pub const NEW_TAG: &str = "git.log-new-tag";
pub const PUSH_UP_TO: &str = "git.log-push-up-to-here";
pub const REBASE_ONTO: &str = "git.log-rebase-onto";

/// Every action of a commit.
pub const COMMIT_ACTIONS: [&str; 9] = [
    CHECKOUT,
    NEW_BRANCH,
    NEW_TAG,
    PUSH_UP_TO,
    REBASE_ONTO,
    CHERRY_PICK,
    REVERT,
    RESET_TO_HERE,
    UNDO_COMMIT,
];

/// The field of the name of a tag and its command.
pub const NEW_TAG_NAME: &str = "git.new-tag-name";
pub const CREATE_TAG: &str = "git.create-tag";
/// The questions and their commands.
pub const CONFIRM_PUSH_UP_TO: &str = "git.confirm-push-up-to";
pub const CONFIRM_PUSH_UP_TO_NEW: &str = "git.confirm-push-up-to-new";
pub const PUSH_UP_TO_CONFIRMED: &str = "git.push-up-to-confirmed";
pub const CONFIRM_REBASE_ONTO: &str = "git.confirm-rebase-onto";
pub const CONFIRM_REBASE_ONTO_PUSHED: &str = "git.confirm-rebase-onto-pushed";
pub const REBASE_ONTO_CONFIRMED: &str = "git.rebase-onto-confirmed";
/// The branch goes back to where it was before the last change of its history.
pub const GO_BACK: &str = "git.history-undo";

/// Where the actions of a commit work: in the log, but not in the tree of the branches, whose element is a branch.
pub const ON_A_COMMIT: &str = "tool-window == git.log && tool-window-tab == log && !git-branches";
/// The same for what is done with one commit only (G10).
pub const ON_ONE_COMMIT: &str =
    "tool-window == git.log && tool-window-tab == log && !git-branches && !several-elements";

const ELEMENT: &str = "element";
const COMMIT: &str = "commit";
const BRANCH: &str = "branch";

/// What a person asked for. Commits by their full ids, branches by their short names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// HEAD on the commit and on no branch.
    Checkout {
        commit: String,
    },
    /// A tag without a message.
    Tag {
        name: String,
        commit: String,
    },
    /// The branch goes to where Push would push it, up to the commit.
    PushUpTo {
        branch: String,
        commit: String,
    },
    /// The current branch onto the commit.
    RebaseOnto {
        commit: String,
    },
    /// Cherry-Pick or Revert; the newest first.
    Pick {
        pick: Pick,
        commits: Vec<String>,
    },
    /// The current branch, or HEAD on a commit, goes to the commit.
    Reset {
        commit: String,
        way: Way,
    },
    /// Commits of the branch are made anew by a plan.
    Rewrite(Box<Rewrite>),
    /// The last commit is taken apart.
    Undo {
        commit: String,
    },
    /// What a commit did to some files is done in the working tree, or taken back.
    PickFiles {
        pick: Pick,
        part: Part,
    },
    /// The working file becomes the one of the commit; its path in the repository.
    Get {
        commit: String,
        path: String,
    },
    GoBack(Rewritten),
}

/// A branch whose history was changed: it may go back while it is where that left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewritten {
    /// Short; `None` for HEAD on a commit.
    pub branch: Option<String>,
    pub before: String,
    pub after: String,
    /// How it goes back.
    pub way: Way,
    /// The message that Undo Commit gave to the window Commit.
    pub message: Option<String>,
}

impl Step {
    pub(crate) fn is_of_the_network(&self) -> bool {
        matches!(self, Self::PushUpTo { .. })
    }

    pub(crate) fn changes_the_work_tree(&self) -> bool {
        match self {
            Self::Checkout { .. }
            | Self::RebaseOnto { .. }
            | Self::Pick { .. }
            | Self::PickFiles { .. }
            | Self::Rewrite(_)
            | Self::Get { .. } => true,
            Self::Reset { way, .. } | Self::GoBack(Rewritten { way, .. }) => {
                way.changes_the_work_tree()
            }
            Self::Tag { .. } | Self::PushUpTo { .. } | Self::Undo { .. } => false,
        }
    }

    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::Checkout { commit } => {
                Message::new("progress.checkout").with(BRANCH, shown(commit))
            }
            Self::Tag { name, .. } => Message::new("progress.tag").with("tag", name.as_str()),
            Self::PushUpTo { .. } => Message::new("progress.push"),
            Self::RebaseOnto { commit } => {
                Message::new("progress.rebase").with(BRANCH, shown(commit))
            }
            Self::Pick { pick, .. } => Message::new(match pick {
                Pick::Take => "progress.cherry-pick",
                Pick::Revert => "progress.revert",
            }),
            Self::Reset { commit, .. } => {
                Message::new("progress.reset").with(COMMIT, shown(commit))
            }
            Self::Undo { commit } => {
                Message::new("progress.undo-commit").with(COMMIT, shown(commit))
            }
            Self::PickFiles { pick, .. } => part::progress(*pick),
            Self::Rewrite(planned) => rewrite::progress(planned),
            Self::Get { path, .. } => file::progress(path),
            Self::GoBack(rewritten) => {
                let branch = rewritten.branch.as_deref().unwrap_or(HEAD);
                Message::new("progress.go-back").with(BRANCH, branch)
            }
        }
    }
}

/// The id of a commit as a person reads it.
pub(crate) fn shown(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

/// A command with parameters of a text, but for [`pick::ELEMENTS`]; `true` for the required ones.
fn command(
    id: &str,
    title: &str,
    condition: Option<&str>,
    parameters: &[(&str, bool)],
) -> Contribution {
    let parameters = parameters.iter().map(|(name, required)| Parameter {
        name: (*name).into(),
        kind: match *name {
            pick::ELEMENTS => ValueKind::Texts,
            _ => ValueKind::Text,
        },
        required: *required,
    });
    Command {
        id: id.into(),
        title_key: title.into(),
        condition: condition.map(str::to_owned),
        parameters: parameters.collect(),
    }
    .into()
}

fn confirmation(id: &str, title: &str, text: &str, button: &str, command: &str) -> Contribution {
    Confirmation {
        id: id.into(),
        title_key: title.into(),
        text_key: text.into(),
        confirm_key: button.into(),
        command: command.into(),
    }
    .into()
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let on_a_commit =
        |id: &str, title: &str| command(id, title, Some(ON_ONE_COMMIT), &[(ELEMENT, false)]);
    let mut contributions = vec![
        on_a_commit(CHECKOUT, "commands.log-checkout-revision"),
        on_a_commit(NEW_BRANCH, "commands.log-new-branch"),
        on_a_commit(NEW_TAG, "commands.log-new-tag"),
        on_a_commit(PUSH_UP_TO, "commands.log-push-up-to-here"),
        on_a_commit(REBASE_ONTO, "commands.log-rebase-onto"),
        command(
            CREATE_TAG,
            "commands.create-tag",
            None,
            &[("text", true), (COMMIT, false)],
        ),
        command(
            PUSH_UP_TO_CONFIRMED,
            "commands.push-up-to-confirmed",
            None,
            &[(BRANCH, true), (COMMIT, true)],
        ),
        command(
            REBASE_ONTO_CONFIRMED,
            "commands.rebase-onto-confirmed",
            None,
            &[(BRANCH, true), (COMMIT, true)],
        ),
        command(GO_BACK, "commands.history-undo", None, &[]),
        TextPrompt {
            id: NEW_TAG_NAME.into(),
            title_key: "history.tag.title".into(),
            placeholder_key: Some("history.tag.placeholder".into()),
            command: CREATE_TAG.into(),
        }
        .into(),
        confirmation(
            CONFIRM_PUSH_UP_TO,
            "history.push-up-to.title",
            "history.push-up-to.question",
            "history.push-up-to.button",
            PUSH_UP_TO_CONFIRMED,
        ),
        confirmation(
            CONFIRM_PUSH_UP_TO_NEW,
            "history.push-up-to.title",
            "history.push-up-to.question-new",
            "history.push-up-to.button",
            PUSH_UP_TO_CONFIRMED,
        ),
        confirmation(
            CONFIRM_REBASE_ONTO,
            "history.rebase-onto.title",
            "history.rebase-onto.question",
            "history.rebase-onto.button",
            REBASE_ONTO_CONFIRMED,
        ),
        confirmation(
            CONFIRM_REBASE_ONTO_PUSHED,
            "history.rebase-onto.title",
            "history.rebase-onto.question-pushed",
            "history.rebase-onto.button",
            REBASE_ONTO_CONFIRMED,
        ),
    ];
    contributions.extend(compare::contributions());
    contributions.extend(file::contributions());
    contributions.extend(part::contributions());
    contributions.extend(rewrite::contributions());
    contributions.extend(show::contributions());
    contributions.extend(pick::contributions());
    contributions.extend(reset::contributions());
    for (id, text_key, severity) in notifications() {
        let actions = match id {
            id if WITH_THE_WAY_BACK.contains(&id) || rewrite::WITH_THE_WAY_BACK.contains(&id) => {
                vec![NotificationAction {
                    title_key: "notifications.history-undo".into(),
                    command: GO_BACK.into(),
                }]
            }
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

/// The outcomes after which the branch may go back.
const WITH_THE_WAY_BACK: [&str; 3] = [
    "git.rebased-onto-commit",
    "git.reset-done",
    "git.commit-undone",
];

/// What came of the actions, and what they need.
fn notifications() -> impl Iterator<Item = (&'static str, &'static str, Severity)> {
    let of_a_commit = NOTIFICATIONS.into_iter().chain(pick::NOTIFICATIONS);
    of_a_commit
        .chain(reset::NOTIFICATIONS)
        .chain(compare::NOTIFICATIONS)
        .chain(file::NOTIFICATIONS)
        .chain(part::NOTIFICATIONS)
        .chain(rewrite::NOTIFICATIONS)
        .chain(show::NOTIFICATIONS)
}

const NOTIFICATIONS: [(&str, &str, Severity); 14] = [
    (
        "git.no-commit-selected",
        "outcomes.no-commit-selected",
        Severity::Warning,
    ),
    (
        "git.checked-out-revision",
        "outcomes.checked-out-revision",
        Severity::Information,
    ),
    ("git.tagged", "outcomes.tagged", Severity::Information),
    (
        "git.pushed-up-to",
        "outcomes.pushed-up-to",
        Severity::Information,
    ),
    (
        "git.pushed-up-to-new",
        "outcomes.pushed-up-to-new",
        Severity::Information,
    ),
    (
        "git.pushed-up-to-already",
        "outcomes.pushed-up-to-already",
        Severity::Information,
    ),
    (
        "git.push-up-to-configured",
        "outcomes.push-up-to-configured",
        Severity::Warning,
    ),
    (
        "git.not-on-the-branch",
        "outcomes.not-on-the-branch",
        Severity::Warning,
    ),
    (
        "git.rebased-onto-commit",
        "outcomes.rebased-onto-commit",
        Severity::Information,
    ),
    (
        "git.rebase-onto-nothing",
        "outcomes.rebase-onto-nothing",
        Severity::Information,
    ),
    (
        "git.branch-moved",
        "outcomes.branch-moved",
        Severity::Warning,
    ),
    ("git.went-back", "outcomes.went-back", Severity::Information),
    (
        "git.nothing-to-go-back",
        "outcomes.nothing-to-go-back",
        Severity::Warning,
    ),
    (
        "git.no-branch-to-push",
        "outcomes.no-branch-to-push",
        Severity::Warning,
    ),
];

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn words(pairs: &[(&str, &str)]) -> Vec<MessageArgument> {
    let pairs = pairs.iter();
    pairs
        .map(|(name, value)| MessageArgument {
            name: (*name).into(),
            value: (*value).into(),
        })
        .collect()
}

fn no_repository() -> Failure {
    let text = "the project is not in a repository any more";
    Failure::new(Reason::Other, text)
}

impl Git {
    /// Runs a command about a commit; `None` when it is not one.
    pub(crate) async fn history_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if let Some(shown) = self.show_history_command(command, arguments).await {
            return Some(shown);
        }
        let of = match command {
            CREATE_TAG | PUSH_UP_TO_CONFIRMED | REBASE_ONTO_CONFIRMED | file::GET_CONFIRMED => {
                COMMIT
            }
            GO_BACK => {
                let rewritten = self.branching.rewritten().clone();
                return Some(match rewritten {
                    Some(rewritten) => self.step(Step::GoBack(rewritten)),
                    None => self.say("git.nothing-to-go-back"),
                });
            }
            compare::COMPARE_VERSIONS | compare::COMPARE_LOCAL | compare::VERSIONS_DIFF => ELEMENT,
            command if COMMIT_ACTIONS.contains(&command) => ELEMENT,
            command if reset::COMMANDS.contains(&command) => COMMIT,
            command if rewrite::COMMANDS.contains(&command) => ELEMENT,
            _ => return None,
        };
        // What is done with a commit is done in its repository (G51).
        let commits = match of {
            ELEMENT => pick::commits_of(arguments),
            _ => text(arguments, of).into_iter().collect(),
        };
        match self.work_with_the_one_with(&commits).await {
            Ok(true) => {}
            Ok(false) => return Some(Ok(())),
            Err(error) => return Some(Err(error)),
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        if let Some(done) = self.versions_command(command, arguments).await {
            return Some(done);
        }
        // Before a name or an answer is asked: it would come to nothing.
        if !self.host.project.is_trusted() {
            let commit = String::new();
            let checkout = Operation::History(Step::Checkout { commit });
            self.tell(self.failed(&Failure::untrusted(), &checkout));
            return Some(Ok(()));
        }
        match command {
            CHERRY_PICK => return Some(self.pick_command(Pick::Take, arguments).await),
            REVERT => return Some(self.pick_command(Pick::Revert, arguments).await),
            _ => {}
        }
        if let Some(done) = self.reset_command(command, arguments).await {
            return Some(done);
        }
        if let Some(done) = self.rewrite_command(command, arguments).await {
            return Some(done);
        }
        let named = match text(arguments, of) {
            // A tag at the last commit.
            None if command == CREATE_TAG => Some("HEAD".to_owned()),
            named => named,
        };
        let commit = match named {
            Some(named) => self.commit_named(named).await,
            None => None,
        };
        let Some(commit) = commit else {
            return Some(self.say("git.no-commit-selected"));
        };
        if let Some(done) = self.get_command(command, &commit, arguments) {
            return Some(done);
        }
        let branch = text(arguments, BRANCH).unwrap_or_default();
        Some(match command {
            CHECKOUT => self.step(Step::Checkout { commit }),
            NEW_BRANCH => self.ask_new_branch_name(Some(commit), String::new()),
            NEW_TAG => self.ask_tag(commit, String::new(), None),
            CREATE_TAG => {
                let typed = text(arguments, "text").unwrap_or_default();
                self.create_tag(typed, commit).await
            }
            PUSH_UP_TO => self.ask_to_push_up_to(commit).await,
            PUSH_UP_TO_CONFIRMED => self.step(Step::PushUpTo { branch, commit }),
            REBASE_ONTO => self.ask_to_rebase_onto(commit).await,
            _ => match self.current_branch() {
                Some(current) if current == branch => self.step(Step::RebaseOnto { commit }),
                _ => self.moved(&branch),
            },
        })
    }

    fn step(&self, step: Step) -> Result<(), ApiError> {
        self.enqueue(Operation::History(step))
    }

    /// The branch is not where the question found it.
    fn moved(&self, branch: &str) -> Result<(), ApiError> {
        self.tell(Told::new("git.branch-moved").with(BRANCH, branch));
        Ok(())
    }

    /// The full id of the commit that a name of git names.
    pub(crate) async fn commit_named(&self, name: String) -> Option<String> {
        let opened = self.state().repository.clone()?;
        let read = self.read.run(move |_| {
            let repository = opened.repository.to_thread_local();
            let id = repository.rev_parse_single(name.as_str()).ok()?;
            let commit = id.object().ok()?.peel_to_commit().ok()?;
            Some(commit.id.to_string())
        });
        read.await.ok().flatten()
    }

    /// How many commits git lists for the revisions: `["main", "^origin/main"]`.
    async fn count(&self, revisions: &[&str]) -> Result<usize, Failure> {
        let Some(target) = self.target() else {
            return Err(no_repository());
        };
        let arguments = ["rev-list", "--count"].iter().chain(revisions);
        let run = GitRun::new(Access::Read, arguments.copied().chain(["--"]));
        let output = self.queue.run(&target, run).await?;
        let count = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<usize>();
        count.map_err(|_| Failure::new(Reason::Other, "git rev-list gave no number"))
    }

    /// The field of the name of a tag at the commit.
    fn ask_tag(
        &self,
        commit: String,
        typed: String,
        error: Option<Message>,
    ) -> Result<(), ApiError> {
        let arguments = vec![Argument::new(COMMIT, commit)];
        self.host
            .dialogs
            .ask_text(NEW_TAG_NAME.into(), typed, error, arguments)
    }

    /// The answer of the field: asked again with the reason when git would not take the name.
    async fn create_tag(&self, typed: String, commit: String) -> Result<(), ApiError> {
        let name = typed.trim().to_owned();
        let is_taken = {
            let full = format!("{TAG}{name}");
            let opened = self.state().repository.clone();
            let read = self.read.run(move |_| {
                let repository = opened?.repository.to_thread_local();
                repository.try_find_reference(full.as_str()).ok()?.map(drop)
            });
            read.await.ok().flatten().is_some()
        };
        let problem = match branches::check_name(&name, &Branches::default()) {
            Err(NameProblem::Empty) => Some("history.tag.empty"),
            Err(_) => Some("history.tag.invalid"),
            Ok(()) if is_taken => Some("history.tag.taken"),
            Ok(()) => None,
        };
        match problem {
            Some(problem) => {
                let error = Message::new(problem).with("name", name);
                self.ask_tag(commit, typed, Some(error))
            }
            None => self.step(Step::Tag { name, commit }),
        }
    }

    /// Where Push would push the branch; `None` without a remote.
    async fn target_of(&self, branch: &str) -> Result<Option<PushTarget>, Failure> {
        let unreadable = |text: String| Failure::new(Reason::Other, text);
        let Some(opened) = self.state().repository.clone() else {
            return Err(unreadable("the project is not in a repository".into()));
        };
        let branch = branch.to_owned();
        let read = self
            .read
            .run(move |_| branches::push_target(&opened.repository.to_thread_local(), &branch))
            .await;
        match read {
            Ok(Ok(target)) => Ok(target),
            Ok(Err(error)) => Err(unreadable(error.0)),
            Err(_) => Err(unreadable("reading panicked".into())),
        }
    }

    /// Push All up to Here: what goes where, asked before it goes.
    async fn ask_to_push_up_to(&self, commit: String) -> Result<(), ApiError> {
        let Some(branch) = self.current_branch() else {
            return self.say("git.no-branch-to-push");
        };
        let step = Step::PushUpTo {
            branch: branch.clone(),
            commit: commit.clone(),
        };
        match self.about_push_up_to(&branch, &commit).await {
            Ok(Err(told)) => self.tell(told),
            Err(failure) => self.tell(self.failed(&failure, &Operation::History(step))),
            Ok(Ok((question, texts))) => {
                let arguments = vec![Argument::new(BRANCH, branch), Argument::new(COMMIT, commit)];
                return self.host.dialogs.confirm(question.into(), texts, arguments);
            }
        }
        Ok(())
    }

    /// The question of the push, or why there is nothing to push.
    async fn about_push_up_to(
        &self,
        branch: &str,
        commit: &str,
    ) -> Result<Result<(&'static str, Vec<MessageArgument>), Told>, Failure> {
        let tip = format!("{LOCAL}{branch}");
        if self.count(&[commit, &format!("^{tip}")]).await? > 0 {
            return Ok(Err(Told::new("git.not-on-the-branch")
                .with(BRANCH, branch)
                .with(COMMIT, shown(commit))));
        }
        let Some(target) = self.target_of(branch).await? else {
            return Ok(Err(Told::new("git.no-remote")));
        };
        if target.as_configured {
            return Ok(Err(Told::new("git.push-up-to-configured")
                .with("remote", target.remote)
                .with(COMMIT, shown(commit))));
        }
        let later = self
            .count(&[&tip, &format!("^{commit}")])
            .await?
            .to_string();
        let there = format!("{REMOTE}{}", target.shown);
        let known = self.commit_named(there.clone()).await;
        let mut texts = vec![
            (BRANCH, branch.to_owned()),
            (COMMIT, shown(commit).to_owned()),
            ("upstream", target.shown.clone()),
            ("later", later),
        ];
        let question = match known {
            None => CONFIRM_PUSH_UP_TO_NEW,
            Some(_) => {
                let count = self.count(&[commit, &format!("^{there}")]).await?;
                if count == 0 {
                    return Ok(Err(Told::new("git.pushed-up-to-already")
                        .with(COMMIT, shown(commit))
                        .with("upstream", target.shown)));
                }
                texts.push(("count", count.to_string()));
                CONFIRM_PUSH_UP_TO
            }
        };
        let texts: Vec<(&str, &str)> = texts.iter().map(|(name, it)| (*name, &**it)).collect();
        Ok(Ok((question, words(&texts))))
    }

    /// Rebase onto Selected Commit: what is made anew, asked before it is.
    async fn ask_to_rebase_onto(&self, commit: String) -> Result<(), ApiError> {
        let Some(branch) = self.current_branch() else {
            return self.say("git.no-current-branch");
        };
        let step = Step::RebaseOnto {
            commit: commit.clone(),
        };
        let counted = async {
            let behind = self.count(&[&commit, "^HEAD"]).await?;
            let own = self.count(&["HEAD", &format!("^{commit}")]).await?;
            let pushed = match self.target_of(&branch).await? {
                Some(target) if !target.as_configured => {
                    let there = format!("{REMOTE}{}", target.shown);
                    match self.commit_named(there).await {
                        Some(there) => {
                            let (commit, there) = (format!("^{commit}"), format!("^{there}"));
                            own - self.count(&["HEAD", &commit, &there]).await?
                        }
                        None => 0,
                    }
                }
                _ => 0,
            };
            Ok::<_, Failure>((behind, own, pushed))
        };
        let (behind, own, pushed) = match counted.await {
            Ok(counted) => counted,
            Err(failure) => {
                self.tell(self.failed(&failure, &Operation::History(step)));
                return Ok(());
            }
        };
        if behind == 0 {
            self.tell(
                Told::new("git.rebase-onto-nothing")
                    .with("current", branch)
                    .with(COMMIT, shown(&commit)),
            );
            return Ok(());
        }
        // The branch only moves forward: nothing is made anew.
        if own == 0 {
            return self.step(step);
        }
        let question = match pushed {
            0 => CONFIRM_REBASE_ONTO,
            _ => CONFIRM_REBASE_ONTO_PUSHED,
        };
        let texts = words(&[
            ("current", &branch),
            (COMMIT, shown(&commit)),
            ("count", &own.to_string()),
            ("pushed", &pushed.to_string()),
        ]);
        let arguments = vec![Argument::new(BRANCH, branch), Argument::new(COMMIT, commit)];
        self.host.dialogs.confirm(question.into(), texts, arguments)
    }

    /// Runs a step in the queue of the operations.
    pub(crate) async fn history_operate(&self, operation: &Operation, step: &Step) -> Option<Told> {
        let done = match step {
            Step::Checkout { commit } => {
                let ran = self.git(operation, &["switch", "--detach", commit]).await;
                if let Err(failure) = &ran {
                    // Changes that are in the way can go along, as with any checkout (G2, `crate::smart`).
                    let branch = commit.clone();
                    return Some(self.failed(failure, &Operation::Checkout { branch }));
                }
                ran.map(|_| Told::new("git.checked-out-revision").with(COMMIT, shown(commit)))
            }
            Step::Tag { name, commit } => {
                // With `tag.gpgSign` git would ask for a message, which this tag has not.
                let ran = self
                    .git(operation, &["tag", "--no-sign", name, commit])
                    .await;
                ran.map(|_| {
                    Told::new("git.tagged")
                        .with("tag", name.as_str())
                        .with(COMMIT, shown(commit))
                })
            }
            Step::PushUpTo { branch, commit } => self.push_up_to(operation, branch, commit).await,
            Step::RebaseOnto { commit } => self.rebase_onto_commit(operation, commit).await,
            Step::Pick { pick, commits } => self.pick(operation, *pick, commits).await,
            Step::Reset { commit, way } => self.reset(operation, commit, *way).await,
            Step::Undo { commit } => self.undo(operation, commit).await,
            Step::PickFiles { pick, part } => self.pick_files(operation, *pick, part).await,
            Step::Rewrite(planned) => self.rewrite(operation, planned).await,
            Step::Get { commit, path } => self.get_file(operation, commit, path).await,
            Step::GoBack(rewritten) => self.go_back(operation, rewritten).await,
        };
        Some(done.unwrap_or_else(|failure| self.failed(&failure, operation)))
    }

    async fn git(
        &self,
        operation: &Operation,
        arguments: &[&str],
    ) -> Result<crate::run::Output, Failure> {
        let arguments = arguments.iter().map(|it| (*it).to_owned()).collect();
        self.run_git(operation, Access::Write, arguments).await
    }

    async fn push_up_to(
        &self,
        operation: &Operation,
        branch: &str,
        commit: &str,
    ) -> Result<Told, Failure> {
        let Some(target) = self.target_of(branch).await? else {
            return Ok(Told::new("git.no-remote"));
        };
        let what = format!("{commit}:{}", target.branch);
        let remote = target.remote.as_str();
        let arguments = ["push", "--porcelain", "--progress", remote, what.as_str()];
        let arguments = arguments.map(str::to_owned).to_vec();
        let output = self.run_git(operation, Access::Network, arguments).await?;
        if target.set_upstream {
            // `git push -u` takes only a branch. The push is done: without the upstream it stays so.
            let upstream = format!("--set-upstream-to={}", target.shown);
            let _ = self.git(operation, &["branch", &upstream, branch]).await;
        }
        let pushed = report::push_report(&String::from_utf8_lossy(&output.stdout));
        let mut pushed = pushed.into_iter();
        let pushed = pushed.find(|(reference, _)| *reference == target.branch);
        let outcome = |id: &'static str| {
            Told::new(id)
                .with(BRANCH, branch)
                .with(COMMIT, shown(commit))
                .with("upstream", target.shown.as_str())
        };
        Ok(match pushed.map(|(_, pushed)| pushed) {
            Some(Pushed::Created) => outcome("git.pushed-up-to-new"),
            Some(Pushed::UpToDate) => outcome("git.pushed-up-to-already"),
            Some(Pushed::FastForward { old, new }) => {
                let count = self.count_commits(old, new).await;
                let count = count.map_or_else(|| "?".into(), |count| count.to_string());
                outcome("git.pushed-up-to").with("count", count)
            }
            _ => outcome("git.pushed-up-to").with("count", "?"),
        })
    }

    async fn rebase_onto_commit(
        &self,
        operation: &Operation,
        commit: &str,
    ) -> Result<Told, Failure> {
        let before = self.read_snapshot_now().await.map(|now| now.head);
        self.git(operation, &["rebase", "--autostash", commit])
            .await?;
        let after = self.read_snapshot_now().await.map(|now| now.head);
        let Some(Head::Branch { name, commit: tip }) = before else {
            return Ok(Told::new("git.rebased")
                .with(BRANCH, shown(commit))
                .with("current", "HEAD"));
        };
        if let Some(after) = after.as_ref().and_then(Head::commit) {
            *self.branching.rewritten() = Some(Rewritten {
                branch: Some(name.clone()),
                before: tip,
                after: after.to_owned(),
                way: Way::Keep,
                message: None,
            });
        }
        Ok(Told::new("git.rebased-onto-commit")
            .with("current", name)
            .with(COMMIT, shown(commit)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G8, QA-4: every notification has its text.
    #[test]
    fn g8_qa4_the_texts_of_the_actions_of_a_commit_are_in_the_resources() {
        let resources = include_str!("../../locales/en.toml");
        for (_, key, _) in notifications() {
            let (table, name) = key.split_once('.').unwrap();
            let table = resources.split(&format!("\n[{table}]\n")).nth(1);
            let table = table.unwrap_or_default().split("\n[").next();
            let line = format!("\n{name} = ");
            assert!(table.unwrap_or_default().contains(&line), "{key}");
        }
    }
}
