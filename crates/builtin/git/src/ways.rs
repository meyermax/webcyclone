//! Merge…, Rebase… and Pull… with a way of its own, and branches that went apart from the ones of a server (G33,
//! docs/decisions/0195).
//!
//! - Merge…, Rebase… and Pull… (GT-160, GT-161, GT-162) ask for a branch and then for the way: the list of the ways has the
//!   options of git with what they do. Pull… fetches the remote of the branch first; the menu of a branch of a remote has
//!   the two usual ways at once (GT-07).
//! - A checkout of a branch of a remote goes to the local branch of its name. When both have commits of their own the
//!   person says what is meant (GT-08): the local one as it is, the local one rebased, or the one of the remote.
//! - Reset to the tracked branch (GT-19) takes what the server has after somebody pushed by force. It asks with the names
//!   of the commits that go, keeps the changes that are not committed, and can be undone ([`crate::history`]).

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::Notification,
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message, MessageArgument},
    values::ValueKind,
};

use crate::{
    Git,
    actions::text,
    branches::{LOCAL, REMOTE},
    failure::{Failure, Reason},
    history::reset::Way as Reset,
    log::ObjectId,
    operations::{Operation, Told, is_up_to_date, short},
    push,
    run::{Access, GitRun},
};

pub const MERGE: &str = "git.merge-with-options";
pub const REBASE: &str = "git.rebase-with-options";
pub const PULL: &str = "git.pull-with-options";
/// What a row of [`WAYS`] runs.
pub const JOIN: &str = "git.join-branch";
/// What the second row of [`EXISTING`] runs: the local branch goes onto the one of the remote.
pub const CHECKOUT_REBASED: &str = "git.checkout-rebased";
/// What a row of [`EXISTING`] runs for the commits of the remote, and the answer to its question.
pub const TAKE_THEIRS: &str = "git.reset-to-remote-branch";
pub const CONFIRMED: &str = "git.reset-to-remote-confirmed";
pub const CONFIRM: &str = "git.confirm-reset-to-remote";
/// The lists: the branches for a kind, the ways for a kind and a branch, the ways to a local branch that went apart.
pub const BRANCHES: &str = "git.branches-to-join";
pub const WAYS: &str = "git.ways-to-join";
pub const EXISTING: &str = "git.checkout-of-existing";

const BRANCH: &str = "branch";
const KIND: &str = "kind";
const WAY: &str = "way";
const THEIRS: &str = "theirs";
const OURS_AT: &str = "ours-at";
const THEIRS_AT: &str = "theirs-at";

/// What is done with the branch; its id is a word of the arguments and of the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Merge,
    Rebase,
    /// The same after a fetch of its remote, by a merge or by a rebase.
    Pull,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Merge, Self::Rebase, Self::Pull];

    fn id(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::Pull => "pull",
        }
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    fn ways(self) -> &'static [Way] {
        match self {
            Self::Merge => &Way::ALL[..5],
            Self::Rebase => &Way::ALL[5..],
            // The rarer ways of a rebase are in Rebase….
            Self::Pull => &Way::ALL[..6],
        }
    }
}

/// How the commits come together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Merge,
    NoFastForward,
    FastForwardOnly,
    Squash,
    NoCommit,
    Rebase,
    RebaseMerges,
    UpdateRefs,
    Autosquash,
}

impl Way {
    const ALL: [Self; 9] = [
        Self::Merge,
        Self::NoFastForward,
        Self::FastForwardOnly,
        Self::Squash,
        Self::NoCommit,
        Self::Rebase,
        Self::RebaseMerges,
        Self::UpdateRefs,
        Self::Autosquash,
    ];

    /// The word of the arguments.
    fn id(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::NoFastForward => "no-ff",
            Self::FastForwardOnly => "ff-only",
            Self::Squash => "squash",
            Self::NoCommit => "no-commit",
            Self::Rebase => "rebase",
            Self::RebaseMerges => "rebase-merges",
            Self::UpdateRefs => "update-refs",
            Self::Autosquash => "autosquash",
        }
    }

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|way| way.id() == id)
    }

    /// The key of its words.
    fn title(self) -> &'static str {
        match self {
            Self::Merge => "ways.merge",
            Self::NoFastForward => "ways.no-ff",
            Self::FastForwardOnly => "ways.ff-only",
            Self::Squash => "ways.squash",
            Self::NoCommit => "ways.no-commit",
            Self::Rebase => "ways.rebase",
            Self::RebaseMerges => "ways.rebase-merges",
            Self::UpdateRefs => "ways.update-refs",
            Self::Autosquash => "ways.autosquash",
        }
    }

    fn is_a_rebase(self) -> bool {
        matches!(
            self,
            Self::Rebase | Self::RebaseMerges | Self::UpdateRefs | Self::Autosquash
        )
    }

    fn options(self) -> &'static [&'static str] {
        match self {
            Self::Merge | Self::Rebase => &[],
            Self::NoFastForward => &["--no-ff"],
            Self::FastForwardOnly => &["--ff-only"],
            Self::Squash => &["--squash"],
            // A branch that only moves forward has no commit to wait with.
            Self::NoCommit => &["--no-commit", "--no-ff"],
            Self::RebaseMerges => &["--rebase-merges"],
            Self::UpdateRefs => &["--update-refs"],
            // Only the rebase with a list knows it in older git; the list is taken as git proposes it.
            Self::Autosquash => &["--interactive", "--autosquash"],
        }
    }
}

/// An operation of this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The branch, by its full name, comes into the current one; `fetch`: its remote first.
    Join {
        branch: String,
        way: Way,
        fetch: bool,
    },
    /// The local branch, short, is checked out and becomes what the branch of the remote, full, is.
    TakeTheirs { local: String, theirs: String },
}

impl Step {
    pub(crate) fn message(&self) -> Message {
        let (key, branch) = match self {
            Self::Join { fetch: true, .. } => return Message::new("progress.pull"),
            Self::Join { branch, way, .. } if way.is_a_rebase() => ("progress.rebase", branch),
            Self::Join { branch, .. } => ("progress.merge", branch),
            Self::TakeTheirs { local, .. } => ("progress.checkout", local),
        };
        Message::new(key).with("branch", short(branch))
    }

    pub(crate) fn is_of_the_network(&self) -> bool {
        matches!(self, Self::Join { fetch: true, .. })
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let given = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title: &str, parameters: Vec<Parameter>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters,
        }
        .into()
    };
    let list = |id: &str, title: &str, filter: Option<&str>| -> Contribution {
        PickList {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: filter.map(str::to_owned),
        }
        .into()
    };
    let notification = |id: &str, severity, text: &str| -> Contribution {
        Notification {
            id: id.into(),
            severity,
            text_key: text.into(),
            actions: Vec::new(),
        }
        .into()
    };
    let branch = || vec![given(BRANCH, false)];
    vec![
        command(MERGE, "commands.merge-with-options", branch()),
        command(REBASE, "commands.rebase-with-options", branch()),
        command(PULL, "commands.pull-with-options", branch()),
        command(
            JOIN,
            "commands.join-branch",
            vec![given(BRANCH, true), given(KIND, true), given(WAY, true)],
        ),
        command(
            CHECKOUT_REBASED,
            "commands.checkout-rebased",
            vec![given(BRANCH, true), given(THEIRS, true)],
        ),
        command(
            TAKE_THEIRS,
            "commands.reset-to-remote-branch",
            vec![given(BRANCH, true), given(THEIRS, true)],
        ),
        command(
            CONFIRMED,
            "commands.reset-to-remote-confirmed",
            [BRANCH, THEIRS, OURS_AT, THEIRS_AT]
                .map(|name| given(name, true))
                .into(),
        ),
        list(BRANCHES, "ways.branches", Some("branches.filter")),
        list(WAYS, "ways.title", None),
        list(EXISTING, "ways.existing", None),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "ways.theirs-title".into(),
            text_key: "ways.theirs-question".into(),
            confirm_key: "ways.theirs-button".into(),
            command: CONFIRMED.into(),
        }
        .into(),
        notification("git.squashed", Severity::Information, "ways.squashed"),
        notification(
            "git.merged-not-committed",
            Severity::Information,
            "ways.not-committed",
        ),
        notification(
            "git.not-fast-forward",
            Severity::Error,
            "ways.not-fast-forward",
        ),
    ]
}

fn row(label: Label, command: &str, arguments: Vec<Argument>) -> PickItem {
    PickItem {
        label,
        detail: None,
        icon: None,
        group_key: None,
        pinned: false,
        command: CommandTarget {
            command: command.into(),
            arguments,
        },
    }
}

/// The ways for a branch, with the option of git beside the words.
fn ways(kind: Kind, branch: &str) -> Vec<PickItem> {
    let rows = kind.ways().iter().map(|way| {
        let title = Message::new(way.title());
        let arguments = vec![
            Argument::new(BRANCH, branch),
            Argument::new(KIND, kind.id()),
            Argument::new(WAY, way.id()),
        ];
        let options = way.options().join(" ");
        PickItem {
            detail: (!options.is_empty()).then_some(options),
            ..row(Label::Message(title), JOIN, arguments)
        }
    });
    rows.collect()
}

/// The commits of the two branches at the moment of a question.
struct Apart {
    ours: ObjectId,
    theirs: ObjectId,
    /// The subjects of the commits that only the local one has.
    lost: Vec<String>,
}

fn apart(
    repository: &gix::Repository,
    local: &str,
    theirs: &str,
) -> crate::repository::Read<Apart> {
    use crate::repository::ReadError;
    let tip = |name: &str| {
        let mut reference = repository.find_reference(name).map_err(ReadError::of)?;
        let id = reference.peel_to_id().map_err(ReadError::of)?;
        Ok(id.detach())
    };
    let (ours, theirs) = (tip(&format!("{LOCAL}{local}"))?, tip(theirs)?);
    let (commits, _) = push::outgoing(repository, ours, vec![theirs])?;
    Ok(Apart {
        ours,
        theirs,
        lost: commits.into_iter().map(|commit| commit.subject).collect(),
    })
}

impl Git {
    /// Runs a command of the module; `None` for another one.
    pub(crate) async fn ways_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let kind = match command {
            MERGE => Some(Kind::Merge),
            REBASE => Some(Kind::Rebase),
            PULL => Some(Kind::Pull),
            JOIN | CHECKOUT_REBASED | TAKE_THEIRS | CONFIRMED => None,
            _ => return None,
        };
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-branches"));
        }
        let branch = text(arguments, BRANCH);
        let lists = &self.host.pick_lists;
        if let Some(kind) = kind {
            if self.current_branch().is_none() {
                return Some(self.say("git.no-current-branch"));
            }
            let (list, context) = match branch {
                Some(branch) => (WAYS, format!("{} {branch}", kind.id())),
                None => (BRANCHES, kind.id().to_owned()),
            };
            return Some(lists.show(list.into(), Some(context), PickAnchor::Center));
        }
        let branch = branch.unwrap_or_default();
        if command == JOIN {
            let kind = text(arguments, KIND).and_then(|kind| Kind::of(&kind));
            let way = text(arguments, WAY).and_then(|way| Way::of(&way));
            return Some(match (kind, way) {
                (Some(kind), Some(way)) => {
                    let fetch = kind == Kind::Pull;
                    self.join(branch, way, fetch)
                }
                _ => Ok(()),
            });
        }
        let theirs = text(arguments, THEIRS).unwrap_or_default();
        if command == CHECKOUT_REBASED {
            let onto = theirs;
            return Some(self.enqueue(Operation::CheckoutAndRebase { branch, onto }));
        }
        let id = |name: &str| text(arguments, name).and_then(|id| id.parse::<ObjectId>().ok());
        let seen = id(OURS_AT).zip(id(THEIRS_AT));
        Some(self.take_theirs_or_ask(branch, theirs, seen).await)
    }

    /// Puts the merge or the rebase of a branch into the current one into the queue.
    pub(crate) fn join(&self, branch: String, way: Way, fetch: bool) -> Result<(), ApiError> {
        self.enqueue(Operation::Join(Box::new(Step::Join { branch, way, fetch })))
    }

    /// The local branch becomes what the one of the remote is: at once when it has nothing of its own, or when the person
    /// said yes to these very commits.
    pub(crate) async fn take_theirs_or_ask(
        &self,
        local: String,
        theirs: String,
        seen: Option<(ObjectId, ObjectId)>,
    ) -> Result<(), ApiError> {
        let (ours, there) = (local.clone(), theirs.clone());
        let read = self.read_now(move |repository| apart(repository, &ours, &there));
        let apart = match read.await {
            Ok(apart) => apart,
            Err(failure) => {
                self.tell(self.failed(&failure, &Operation::Fetch));
                return Ok(());
            }
        };
        if apart.lost.is_empty() || seen == Some((apart.ours, apart.theirs)) {
            return self.enqueue(Operation::Join(Box::new(Step::TakeTheirs {
                local,
                theirs,
            })));
        }
        let given = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let texts = vec![
            given(BRANCH, local.clone()),
            given(THEIRS, short(&theirs).to_owned()),
            given("count", apart.lost.len().to_string()),
            given("commits", push::force::named(&apart.lost)),
        ];
        let arguments = vec![
            Argument::new(BRANCH, local),
            Argument::new(THEIRS, theirs),
            Argument::new(OURS_AT, apart.ours.to_string()),
            Argument::new(THEIRS_AT, apart.theirs.to_string()),
        ];
        let dialogs = &self.host.dialogs;
        dialogs.confirm(CONFIRM.into(), texts, arguments)
    }

    /// Reset to the branch of the remote that a local one tracks.
    pub(crate) async fn reset_to_tracked(&self, local: &str) -> Result<(), ApiError> {
        let branches = self.read_branches().await.unwrap_or_default();
        let tracked = branches.local(local).and_then(|it| it.upstream.as_deref());
        let Some(tracked) = tracked.and_then(|tracked| branches.remote(tracked)) else {
            self.tell(self.no_upstream(local.to_owned()).await);
            return Ok(());
        };
        let theirs = format!("{REMOTE}{}", tracked.name);
        self.take_theirs_or_ask(local.to_owned(), theirs, None)
            .await
    }

    /// Checks out a branch; when it is one of a remote and the local one of its name went another way, asks what is meant.
    pub(crate) async fn checkout_or_ask(&self, branch: String) -> Result<(), ApiError> {
        let Some(name) = branch.strip_prefix(REMOTE) else {
            return self.enqueue(Operation::Checkout { branch });
        };
        let branches = self.read_branches().await.unwrap_or_default();
        let local = branches.remote(name).map(|remote| remote.branch.clone());
        let local = local.filter(|local| branches.local(local).is_some());
        let went_apart = match local {
            None => false,
            Some(local) => {
                let theirs = branch.clone();
                let counts = self.read_now(move |repository| {
                    use crate::repository::ReadError;
                    let id = |name: &str| repository.rev_parse_single(name).map_err(ReadError::of);
                    let ours = id(format!("{LOCAL}{local}").as_str())?.detach();
                    let theirs = id(theirs.as_str())?.detach();
                    let counts = repository.ahead_behind_counts(ours, theirs);
                    let counts = counts.map_err(ReadError::of)?;
                    Ok(counts.ahead > 0 && counts.behind > 0)
                });
                counts.await.unwrap_or(false)
            }
        };
        match went_apart {
            true => {
                let lists = &self.host.pick_lists;
                lists.show(EXISTING.into(), Some(branch), PickAnchor::Center)
            }
            false => self.enqueue(Operation::Checkout { branch }),
        }
    }

    /// The items of a list of the module; `None` for another one.
    pub(crate) async fn ways_items(
        &self,
        list: &str,
        context: Option<&str>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        let context = context.unwrap_or_default();
        Some(Ok(match list {
            WAYS => {
                let of = context.split_once(' ');
                let of = of.and_then(|(kind, branch)| Some((Kind::of(kind)?, branch)));
                of.map_or_else(Vec::new, |(kind, branch)| ways(kind, branch))
            }
            EXISTING => self.ways_to_existing(context).await,
            BRANCHES => {
                let Some(kind) = Kind::of(context) else {
                    return Some(Ok(Vec::new()));
                };
                let refs = self.read_now(crate::branch_tree::read).await;
                let refs = self.with_favorites(refs.unwrap_or_default());
                let current = refs.current.branch().map(|name| format!("{LOCAL}{name}"));
                let local = refs.local.iter().map(|it| format!("{LOCAL}{}", it.name));
                let remote = refs.remote.iter().map(|it| format!("{REMOTE}{}", it.name));
                let local = local.filter(|_| kind != Kind::Pull);
                let all = local
                    .chain(remote)
                    .filter(|full| Some(full) != current.as_ref());
                let mut all: Vec<String> = all.collect();
                // Stable: in each group and half they stay by their names.
                all.sort_by_key(|full| (full.starts_with(REMOTE), !refs.favorites.contains(full)));
                let command = match kind {
                    Kind::Merge => MERGE,
                    Kind::Rebase => REBASE,
                    Kind::Pull => PULL,
                };
                let rows = all.into_iter().map(|full| PickItem {
                    icon: Some(Icon::Action(ActionIcon::Branch)),
                    group_key: Some(match full.starts_with(LOCAL) {
                        true => "branches.local".into(),
                        false => "branches.remote".into(),
                    }),
                    ..row(
                        Label::Data(short(&full).to_owned()),
                        command,
                        vec![Argument::new(BRANCH, full.as_str())],
                    )
                });
                rows.collect()
            }
            _ => return None,
        }))
    }

    async fn ways_to_existing(&self, theirs: &str) -> Vec<PickItem> {
        let branches = self.read_branches().await.unwrap_or_default();
        let Some(remote) = branches.remote(short(theirs)) else {
            return Vec::new();
        };
        let local = remote.branch.as_str();
        let words = |key: &str| {
            let message = Message::new(key).with(BRANCH, local);
            Label::Message(message.with(THEIRS, remote.name.as_str()))
        };
        vec![
            row(
                words("ways.as-it-is"),
                crate::actions::CHECKOUT,
                vec![Argument::new(BRANCH, format!("{LOCAL}{local}"))],
            ),
            row(
                words("ways.rebased"),
                CHECKOUT_REBASED,
                vec![
                    Argument::new(BRANCH, format!("{LOCAL}{local}")),
                    Argument::new(THEIRS, remote.name.as_str()),
                ],
            ),
            row(
                words("ways.theirs"),
                TAKE_THEIRS,
                vec![Argument::new(BRANCH, local), Argument::new(THEIRS, theirs)],
            ),
        ]
    }

    /// Runs a step of the queue.
    pub(crate) async fn join_operate(&self, operation: &Operation, step: &Step) -> Option<Told> {
        let (branch, way, fetch) = match step {
            Step::Join { branch, way, fetch } => (branch, *way, *fetch),
            Step::TakeTheirs { local, theirs } => {
                let ran = self.take_theirs(operation, local, theirs).await;
                let checkout = Operation::Checkout {
                    branch: format!("{LOCAL}{local}"),
                };
                return Some(ran.unwrap_or_else(|failure| self.failed(&failure, &checkout)));
            }
        };
        let current = self.current_branch().unwrap_or_else(|| "HEAD".to_owned());
        if fetch {
            let branches = self.read_branches().await.unwrap_or_default();
            let Some(remote) = branches.remote(short(branch)) else {
                return Some(Told::new("git.failed.no-branch").with(BRANCH, short(branch)));
            };
            if let Err(failure) = self.fetch_from(operation, &remote.remote).await {
                return Some(self.failed(&failure, operation));
            }
            // From here on the files change: it is stopped only after a question.
            self.branching.operations.set_cancellable(false);
            self.finishing(Some(operation.message()));
        }
        let name = self.name_for_git(branch).await;
        let begins: &[&str] = match way.is_a_rebase() {
            true => &["rebase", "--autostash"],
            false => &["merge", "--no-edit"],
        };
        let words = begins.iter().chain(way.options()).copied();
        let run = GitRun::new(Access::Write, words.chain([name.as_str()]));
        let outcome = |id: &'static str| {
            Told::new(id)
                .with(BRANCH, short(branch))
                .with("current", current.as_str())
        };
        Some(match self.run_with_changes(operation, run).await {
            Ok(_) if way.is_a_rebase() => outcome("git.rebased"),
            Ok(output) if is_up_to_date(&output) => outcome("git.merge-up-to-date"),
            Ok(_) => outcome(match way {
                Way::Squash => "git.squashed",
                Way::NoCommit => "git.merged-not-committed",
                _ => "git.merged",
            }),
            Err(failure) if failure.reason == Reason::Diverged => outcome("git.not-fast-forward"),
            Err(failure) => {
                let branch = branch.clone();
                let as_what = match way.is_a_rebase() {
                    true => Operation::Rebase { branch },
                    false => Operation::Merge { branch },
                };
                self.failed(&failure, &as_what)
            }
        })
    }

    async fn take_theirs(
        &self,
        operation: &Operation,
        local: &str,
        theirs: &str,
    ) -> Result<Told, Failure> {
        if self.current_branch().as_deref() != Some(local) {
            let arguments = ["switch", local].map(str::to_owned).to_vec();
            self.run_git(operation, Access::Write, arguments).await?;
        }
        let tip = theirs.to_owned();
        let tip = self.read_now(move |repository| {
            let id = repository.rev_parse_single(tip.as_str());
            let id = id.map_err(crate::repository::ReadError::of)?;
            Ok(id.to_string())
        });
        let tip = tip.await?;
        // The changes that are not committed stay, or git refuses.
        let mut told = self.reset(operation, &tip, Reset::Keep).await?;
        // The state that the plugin read last is from before the checkout.
        if let Some(rewritten) = self.branching.rewritten().as_mut() {
            rewritten.branch = Some(local.to_owned());
        }
        let current = told.arguments.iter_mut().find(|it| it.name == "current");
        if let Some(current) = current {
            local.clone_into(&mut current.value);
        }
        Ok(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G33, GT-160, GT-161, GT-162: the ways of each kind, with the options of git; the words of the arguments are
    /// understood again.
    #[test]
    fn g33_the_ways_of_a_merge_a_rebase_and_a_pull() {
        let shown = |kind: Kind| -> Vec<String> {
            let rows = ways(kind, "refs/heads/a").into_iter().map(|item| {
                let Label::Message(title) = item.label else {
                    panic!("a text of the resources");
                };
                format!("{} {}", title.key, item.detail.unwrap_or_default())
            });
            rows.collect()
        };
        let merge = [
            "ways.merge ",
            "ways.no-ff --no-ff",
            "ways.ff-only --ff-only",
            "ways.squash --squash",
            "ways.no-commit --no-commit --no-ff",
        ];
        assert_eq!(shown(Kind::Merge), merge);
        assert_eq!(
            shown(Kind::Rebase),
            [
                "ways.rebase ",
                "ways.rebase-merges --rebase-merges",
                "ways.update-refs --update-refs",
                "ways.autosquash --interactive --autosquash",
            ]
        );
        let pull = shown(Kind::Pull);
        assert_eq!(
            (&pull[..5], pull[5].as_str()),
            (&merge.map(str::to_owned)[..], "ways.rebase ")
        );
        assert_eq!(pull.len(), 6);
        for way in Way::ALL {
            assert_eq!(Way::of(way.id()), Some(way));
        }
        for kind in Kind::ALL {
            assert_eq!(Kind::of(kind.id()), Some(kind));
        }
    }
}
