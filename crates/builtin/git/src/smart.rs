//! Changes that are not committed do not keep a person from another branch (G2, GT-09, GT-158, docs/decisions/0195).
//!
//! - A checkout, a new branch from another commit and a merge that git refuses for these changes are told with the files
//!   and the ways on: Smart Checkout (Smart Merge) puts the changes into the stash, does it and brings them back; Force
//!   Checkout throws them away, after a question that names every file that loses something; Show Files lists the ones in
//!   the way. To close the notification is Don't Checkout.
//! - Update Project and a rebase, which a person started to get on, do it without a question: a rebase with
//!   `--autostash`, a merge as Smart Merge.
//! - While a merge or a rebase waits for its conflicts to be resolved, git keeps the changes itself and brings them back
//!   after Continue and after Abort, in a terminal too: a rebase has its autostash, a merge gets the entry as
//!   `MERGE_AUTOSTASH`, where `git merge --autostash` has it.
//! - Changes that come back with conflicts stay in the stash as well. What Force Checkout threw away can be put into the
//!   stash until the next one: git keeps the commit of the entry for weeks.
//!
//! `git merge` gives up with `stash failed`, before it did anything, where the files were written in the second of the
//! index, as after a stash or a checkout (seen with git 2.50): then the index is refreshed and the merge runs again. With
//! `git merge --autostash` the same failure takes the changes away with it, so it is not used.

use std::{
    path::PathBuf,
    sync::{MutexGuard, PoisonError},
};

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::Confirmation,
    errors::ApiError,
    icons::Icon,
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message, MessageArgument},
    values::ValueKind,
};

use crate::{
    Git,
    actions::text,
    diff::commands::SHOW_DIFF,
    failure::{Failure, Reason},
    merge::commands::RESOLVE,
    operations::{Operation, Told, is_commit, is_up_to_date, short},
    repository::Operation as InProgress,
    run::{Access, GitRun, Output},
    stash::{Entry, UNSTASH},
};

/// Smart Checkout and Smart Merge: what git refused, with the changes put away meanwhile.
pub const SMART: &str = "git.smart-checkout";
/// Force Checkout…: asks first.
pub const FORCE: &str = "git.force-checkout";
pub const FORCE_CONFIRMED: &str = "git.force-checkout-confirmed";
/// The files that keep git from it.
pub const SHOW_FILES: &str = "git.show-files-in-the-way";
/// What Force Checkout threw away last goes into the stash.
pub const KEEP: &str = "git.keep-thrown-away";
/// The list of [`SHOW_FILES`] and the question of [`FORCE`].
pub const FILES: &str = "git.files-in-the-way";
pub const CONFIRM: &str = "git.confirm-force-checkout";
/// The notifications of the refusals.
pub const CHECKOUT_REFUSED: &str = "git.checkout-refused";
pub const MERGE_REFUSED: &str = "git.merge-refused";
/// The changes met conflicts when they came back: the window of the conflicts opens too ([`crate::merge`]).
pub const CAME_BACK: &str = "git.changes-conflict";

/// The parameter of [`FORCE_CONFIRMED`]: which refusal the question was about.
const REFUSAL: &str = "refusal";
/// How many files a text names.
const NAMED: usize = 5;
/// The beginning of the message of an entry with changes that are put away: whoever finds one in the stash sees why.
const PUT_AWAY: &str = "Put away by WebCyclone before git";
/// Where `git merge` looks for the changes that it brings back when it is over.
const MERGE_AUTOSTASH: &str = "MERGE_AUTOSTASH";

// The words of git with `LC_ALL=C`.
const GAVE_UP: &str = "stash failed";
const INDEX_CONFLICT: &str = "conflicts in index";
const CAME_BACK_WITH_CONFLICTS: &str = "Applying autostash resulted in conflicts";
/// Of the standard output: a failure keeps it ([`crate::failure`]).
pub(crate) const AUTOSTASHED: &str = "Created autostash";

/// What is done about the changes in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The operation that git refused, again: the changes come back after it, or are thrown away.
    Again { operation: Operation, force: bool },
    /// The question of Force Checkout: which changes go. The number is the one of the refusal.
    AskToForce { operation: Operation, refusal: u64 },
    /// The commit of an entry goes back into the stash.
    Keep { id: String, message: String },
}

impl Step {
    pub(crate) fn changes_the_work_tree(&self) -> bool {
        !matches!(self, Self::Keep { .. })
    }

    /// The operation it does again.
    pub(crate) fn operation(&self) -> Option<&Operation> {
        match self {
            Self::Again { operation, .. } | Self::AskToForce { operation, .. } => Some(operation),
            Self::Keep { .. } => None,
        }
    }
}

/// What the plugin remembers between a refusal, its answer and the way back.
#[derive(Default)]
pub(crate) struct Kept {
    refused: Option<Refused>,
    /// The number of the last refusal: an answer to an earlier one does nothing.
    last: u64,
    /// The message of the entry with the changes that are put away now.
    away: Option<String>,
    thrown: Option<Thrown>,
    /// What became of the changes, told after the operation.
    news: Vec<Told>,
}

/// An operation that git refused for the changes in these files.
#[derive(Clone)]
struct Refused {
    number: u64,
    operation: Operation,
    /// Of the repository.
    files: Vec<String>,
    repository: Option<PathBuf>,
}

/// What Force Checkout threw away.
struct Thrown {
    entry: Entry,
    repository: Option<PathBuf>,
}

/// Whether an operation that git refuses for the changes can be done with them put away. The others say what to do.
pub(crate) fn can_go_on(operation: &Operation) -> bool {
    matches!(
        operation,
        Operation::Checkout { .. }
            | Operation::CheckoutAndUpdate { .. }
            | Operation::Create { from: Some(_), .. }
            | Operation::Merge { .. }
    )
}

fn is_a_merge(operation: &Operation) -> bool {
    matches!(operation, Operation::Merge { .. })
}

/// The branch an operation goes to or merges, as a person reads it.
fn branch_of(operation: &Operation) -> &str {
    match operation {
        Operation::Create { name, .. } => name,
        Operation::Checkout { branch } if is_commit(branch) => &branch[..8],
        Operation::Checkout { branch }
        | Operation::CheckoutAndUpdate { branch }
        | Operation::Merge { branch } => short(branch),
        _ => "",
    }
}

/// The first files, and `…` when there are more.
fn named(files: &[String], between: &str) -> String {
    let mut named: Vec<&str> = files.iter().take(NAMED).map(String::as_str).collect();
    if files.len() > NAMED {
        named.push("…");
    }
    named.join(between)
}

/// The changes did not come back: where they are, and why in the words of git, if it said something.
fn in_the_stash(entry: &Entry, why: &str) -> Told {
    let why = match why.trim() {
        "" => String::new(),
        why => format!("\n{why}"),
    };
    Told::new("git.changes-in-stash")
        .with("stash", entry.message.as_str())
        .with("why", why)
}

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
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
    let refusal = Parameter {
        name: REFUSAL.into(),
        kind: ValueKind::Text,
        required: true,
    };
    let action = |title: &str, command: &str| NotificationAction {
        title_key: title.into(),
        command: command.into(),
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
        command(SMART, "commands.smart-checkout", Vec::new()),
        command(FORCE, "commands.force-checkout", Vec::new()),
        command(
            FORCE_CONFIRMED,
            "commands.force-checkout-confirmed",
            vec![refusal],
        ),
        command(SHOW_FILES, "commands.show-files-in-the-way", Vec::new()),
        command(KEEP, "commands.keep-thrown-away", Vec::new()),
        PickList {
            id: FILES.into(),
            title_key: "smart.files".into(),
            placeholder_key: Some("smart.filter".into()),
        }
        .into(),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "smart.force-title".into(),
            text_key: "smart.force-question".into(),
            confirm_key: "smart.force-button".into(),
            command: FORCE_CONFIRMED.into(),
        }
        .into(),
        notification(
            CHECKOUT_REFUSED,
            Severity::Error,
            "smart.checkout-refused",
            vec![
                action("smart.checkout", SMART),
                action("smart.force", FORCE),
                action("smart.show-files", SHOW_FILES),
            ],
        ),
        notification(
            MERGE_REFUSED,
            Severity::Error,
            "smart.merge-refused",
            vec![
                action("smart.merge", SMART),
                action("smart.show-files", SHOW_FILES),
            ],
        ),
        notification(
            CAME_BACK,
            Severity::Warning,
            "smart.changes-conflict",
            vec![
                action("commands.resolve-conflicts", RESOLVE),
                action("notifications.stashes", UNSTASH),
            ],
        ),
        notification(
            "git.changes-in-stash",
            Severity::Warning,
            "smart.changes-in-stash",
            vec![action("notifications.stashes", UNSTASH)],
        ),
        notification(
            "git.changes-wait",
            Severity::Information,
            "smart.changes-wait",
            Vec::new(),
        ),
        notification(
            "git.changes-thrown-away",
            Severity::Information,
            "smart.thrown-away",
            vec![action("smart.keep", KEEP)],
        ),
        notification(
            "git.nothing-refused",
            Severity::Information,
            "smart.nothing-refused",
            Vec::new(),
        ),
        notification(
            "git.nothing-thrown-away",
            Severity::Information,
            "smart.nothing-thrown-away",
            Vec::new(),
        ),
    ]
}

impl Git {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.changes_kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn working_tree(&self) -> Option<PathBuf> {
        self.location().map(|location| location.workdir)
    }

    /// Git refused an operation for the changes in these files: it can be done with them put away.
    pub(crate) fn refused_for_changes(&self, operation: &Operation, files: &[String]) -> Told {
        let repository = self.working_tree();
        let mut kept = self.kept();
        kept.last += 1;
        kept.refused = Some(Refused {
            number: kept.last,
            operation: operation.clone(),
            files: files.to_vec(),
            repository,
        });
        let id = match is_a_merge(operation) {
            true => MERGE_REFUSED,
            false => CHECKOUT_REFUSED,
        };
        Told::new(id)
            .with("branch", branch_of(operation))
            .with("files", named(files, ", "))
    }

    /// What git refused last in the repository that the window works with.
    fn refused_here(&self) -> Option<Refused> {
        let here = self.working_tree();
        let refused = self.kept().refused.clone();
        refused.filter(|refused| refused.repository == here)
    }

    /// Runs a command of the answers; `None` for another command.
    pub(crate) fn smart_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if command == KEEP {
            return Some(self.keep_the_thrown());
        }
        if ![SMART, FORCE, FORCE_CONFIRMED, SHOW_FILES].contains(&command) {
            return None;
        }
        let refused = self.refused_here().filter(|refused| match command {
            FORCE => !is_a_merge(&refused.operation),
            FORCE_CONFIRMED => text(arguments, REFUSAL) == Some(refused.number.to_string()),
            _ => true,
        });
        let Some(Refused {
            number, operation, ..
        }) = refused
        else {
            return Some(self.say("git.nothing-refused"));
        };
        let step = match command {
            SHOW_FILES => {
                let lists = &self.host.pick_lists;
                let context = Some(number.to_string());
                return Some(lists.show(FILES.into(), context, PickAnchor::Center));
            }
            FORCE => Step::AskToForce {
                operation,
                refusal: number,
            },
            _ => {
                self.kept().refused = None;
                Step::Again {
                    operation,
                    force: command == FORCE_CONFIRMED,
                }
            }
        };
        Some(self.enqueue(Operation::Changes(Box::new(step))))
    }

    fn keep_the_thrown(&self) -> Result<(), ApiError> {
        let here = self.working_tree();
        let thrown = {
            let mut kept = self.kept();
            kept.thrown.take_if(|thrown| thrown.repository == here)
        };
        match thrown {
            Some(Thrown { entry, .. }) => {
                let Entry { id, message, .. } = entry;
                self.enqueue(Operation::Changes(Box::new(Step::Keep { id, message })))
            }
            None => self.say("git.nothing-thrown-away"),
        }
    }

    /// The items of the list of the files in the way; `None` for another list.
    pub(crate) fn smart_items(&self, list: &str, context: Option<&str>) -> Option<Vec<PickItem>> {
        if list != FILES {
            return None;
        }
        let refused = self
            .refused_here()
            .filter(|refused| context == Some(refused.number.to_string().as_str()));
        let (Some(refused), Some(location)) = (refused, self.location()) else {
            return Some(Vec::new());
        };
        let action = |key: &str, command: &str| PickItem {
            label: Label::Message(Message::new(key)),
            detail: None,
            icon: None,
            group_key: None,
            pinned: true,
            command: CommandTarget {
                command: command.into(),
                arguments: Vec::new(),
            },
        };
        let mut items = match is_a_merge(&refused.operation) {
            true => vec![action("smart.merge", SMART)],
            false => vec![
                action("smart.checkout", SMART),
                action("smart.force", FORCE),
            ],
        };
        items.extend(refused.files.into_iter().map(|path| {
            // The difference of a file outside of the project is not shown: such a row leads back to the list.
            let shown = location.in_project(&path);
            let command = match &shown {
                Some(path) => CommandTarget {
                    command: SHOW_DIFF.into(),
                    arguments: vec![Argument::new("path", path.as_str())],
                },
                None => CommandTarget {
                    command: SHOW_FILES.into(),
                    arguments: Vec::new(),
                },
            };
            let path = shown.unwrap_or(path);
            PickItem {
                icon: Some(Icon::File(path.clone())),
                group_key: Some("smart.changed".into()),
                pinned: false,
                label: Label::Data(path),
                command,
                ..action("smart.checkout", SMART)
            }
        }));
        Some(items)
    }

    /// Runs a step.
    pub(crate) async fn smart_operate(&self, operation: &Operation, step: &Step) -> Option<Told> {
        match step {
            Step::Again {
                operation: Operation::Merge { branch },
                ..
            } => self.merge_branch(operation, branch, true).await,
            Step::Again {
                operation: again,
                force,
            } => self.switch_again(operation, again, *force).await,
            Step::AskToForce {
                operation: again,
                refusal,
            } => self.ask_to_force_checkout(operation, again, *refusal).await,
            Step::Keep { id, message } => {
                let store = words(&["stash", "store", "-m", message, id]);
                match self.run_git(operation, Access::Write, store).await {
                    Ok(_) => Some(Told::new("git.stashed").with("stash", message.as_str())),
                    Err(failure) => Some(self.failed(&failure, operation)),
                }
            }
        }
    }

    /// The question of Force Checkout: it names the files of every change that goes, not only the ones in the way.
    async fn ask_to_force_checkout(
        &self,
        operation: &Operation,
        again: &Operation,
        refusal: u64,
    ) -> Option<Told> {
        let files = match self.changed_files(operation).await {
            Ok(files) => files,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let argument = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let texts = vec![
            argument("branch", branch_of(again).to_owned()),
            argument("count", files.len().to_string()),
            argument("files", named(&files, "\n")),
        ];
        let arguments = vec![Argument::new(REFUSAL, refusal.to_string())];
        let dialogs = &self.host.dialogs;
        let _ = dialogs.confirm(CONFIRM.into(), texts, arguments);
        None
    }

    /// The files git knows that are not as in HEAD, in the index or on the disk: what a stash takes.
    async fn changed_files(&self, operation: &Operation) -> Result<Vec<String>, Failure> {
        let arguments = words(&["diff", "--name-only", "-z", "HEAD"]);
        let output = self.run_git(operation, Access::Read, arguments).await?;
        let names = String::from_utf8_lossy(&output.stdout).into_owned();
        let names = names.split('\0').filter(|name| !name.is_empty());
        Ok(names.map(str::to_owned).collect())
    }

    /// A checkout that git refused, with the changes put away: then they come back, or are thrown away.
    async fn switch_again(
        &self,
        operation: &Operation,
        again: &Operation,
        force: bool,
    ) -> Option<Told> {
        let arguments = match self.switch_arguments(again).await {
            Ok(arguments) => arguments,
            Err(told) => return Some(told),
        };
        let away = match self.put_away(operation, &arguments).await {
            Ok(away) => away,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let ran = self.run_git(operation, Access::Write, arguments).await;
        match away {
            Some(away) if force && ran.is_ok() => self.throw_away(operation, again, away).await,
            Some(away) => self.bring_back(operation, away).await,
            None => {}
        }
        if let Err(failure) = ran {
            return Some(self.failed(&failure, again));
        }
        match again {
            Operation::CheckoutAndUpdate { .. } => {
                let now = self.read_snapshot_now().await;
                self.pull(operation, self.update_way(), now.as_ref()).await
            }
            _ => None,
        }
    }

    /// Merges a branch into the current one; `apart`: with the changes put away, as the person said.
    pub(crate) async fn merge_branch(
        &self,
        operation: &Operation,
        branch: &str,
        apart: bool,
    ) -> Option<Told> {
        let current = self.current_branch().unwrap_or_else(|| "HEAD".to_owned());
        let name = self.name_for_git(branch).await;
        let run = GitRun::new(Access::Write, ["merge", "--no-edit", name.as_str()]);
        let ran = match apart {
            true => self.run_apart_from_changes(operation, run).await,
            false => self.run_merge(operation, run).await,
        };
        match ran {
            Ok(output) => {
                let id = match is_up_to_date(&output) {
                    true => "git.merge-up-to-date",
                    false => "git.merged",
                };
                Some(
                    Told::new(id)
                        .with("branch", short(branch))
                        .with("current", current),
                )
            }
            Err(failure) => {
                let merge = Operation::Merge {
                    branch: branch.to_owned(),
                };
                Some(self.failed(&failure, &merge))
            }
        }
    }

    /// Runs a merge, or a pull that merges, and once more with the changes put away when git refuses it for them.
    pub(crate) async fn run_with_changes(
        &self,
        operation: &Operation,
        run: GitRun,
    ) -> Result<Output, Failure> {
        match self.run_merge(operation, run.clone()).await {
            Err(Failure {
                reason: Reason::LocalChanges { .. } | Reason::UnstagedChanges,
                ..
            }) => self.run_apart_from_changes(operation, run).await,
            ran => ran,
        }
    }

    /// Runs a merge; once more when git gave up before it began (the module says why).
    async fn run_merge(&self, operation: &Operation, run: GitRun) -> Result<Output, Failure> {
        match self.run_git_as(operation, run.clone()).await {
            Err(failure) if failure.text.contains(GAVE_UP) => {
                self.refresh_the_index(operation).await;
                self.run_git_as(operation, run).await
            }
            ran => ran,
        }
    }

    async fn refresh_the_index(&self, operation: &Operation) {
        let arguments = words(&["update-index", "-q", "--refresh"]);
        // It fails where a file has changes, and has read the others then.
        let _ = self.run_git(operation, Access::Write, arguments).await;
    }

    async fn run_apart_from_changes(
        &self,
        operation: &Operation,
        run: GitRun,
    ) -> Result<Output, Failure> {
        let away = self.put_away(operation, &run.arguments).await?;
        self.refresh_the_index(operation).await;
        let ran = self.run_merge(operation, run).await;
        let Some(away) = away else {
            return ran;
        };
        let waits = match &ran {
            Err(Failure {
                reason: Reason::Conflict { .. },
                ..
            }) => {
                let now = self.read_snapshot_now().await;
                now.and_then(|now| now.operation)
            }
            _ => None,
        };
        match (&ran, waits) {
            (_, Some(InProgress::Merge)) => self.give_to_the_merge(operation, away).await,
            // Conflicts of something else, such as a rebase that the configuration of the branch wants: the changes
            // cannot come back into the files that wait.
            (
                Err(Failure {
                    reason: Reason::Conflict { .. },
                    ..
                }),
                _,
            ) => self.leave_in_the_stash(&away, ""),
            _ => self.bring_back(operation, away).await,
        }
        ran
    }

    /// The changes of the files git knows go into the stash, the staged ones too; `None`: there are none.
    async fn put_away(
        &self,
        operation: &Operation,
        before: &[String],
    ) -> Result<Option<Entry>, Failure> {
        let words_for_a_person = before
            .iter()
            .filter(|word| !word.starts_with("--") && *word != ".");
        let mut message = PUT_AWAY.to_owned();
        for word in words_for_a_person {
            message.push(' ');
            message.push_str(word);
        }
        // Known before git runs: a person may stop it between the entry and its end.
        self.kept().away = Some(message.clone());
        let push = words(&["stash", "push", "-m", &message]);
        let pushed = self.run_git(operation, Access::Write, push).await;
        let is_there = matches!(&pushed, Ok(output)
            if !String::from_utf8_lossy(&output.stdout).contains("No local changes"));
        if !is_there {
            self.kept().away = None;
            return pushed.map(|_| None);
        }
        // The newest with the message: another program may have stashed something since.
        let entries = self.read_stashes().await?;
        let mut entries = entries.into_iter();
        Ok(entries.find(|entry| entry.message.ends_with(&message)))
    }

    /// The changes come back with what was staged of them; the entry goes when they came without conflicts.
    async fn bring_back(&self, operation: &Operation, away: Entry) {
        let apply = |with_the_index: bool| {
            let mut arguments = words(&["stash", "apply"]);
            if with_the_index {
                arguments.push("--index".into());
            }
            arguments.push(away.id.clone());
            self.run_git(operation, Access::Write, arguments)
        };
        let mut ran = apply(true).await;
        // The new branch has something else where a change was staged: git changed nothing yet.
        if matches!(&ran, Err(failure) if failure.text.contains(INDEX_CONFLICT)) {
            ran = apply(false).await;
        }
        let failure = match ran {
            Ok(_) => match self.drop_stash(operation, &away.id).await {
                Ok(()) => {
                    self.keep(|shelf| shelf.restore(&away.id));
                    self.kept().away = None;
                    return;
                }
                Err(failure) => failure,
            },
            Err(failure) => failure,
        };
        match &failure.reason {
            Reason::Conflict { files } => self.came_back_with_conflicts(files),
            _ => self.leave_in_the_stash(&away, &failure.text),
        }
    }

    fn came_back_with_conflicts(&self, files: &[String]) {
        let mut kept = self.kept();
        kept.away = None;
        let told = Told::new(CAME_BACK).with("files", named(files, ", "));
        kept.news.push(told);
    }

    fn leave_in_the_stash(&self, away: &Entry, why: &str) {
        let mut kept = self.kept();
        kept.away = None;
        kept.news.push(in_the_stash(away, why));
    }

    /// The merge stopped with conflicts: git brings the changes back when it is committed or aborted.
    async fn give_to_the_merge(&self, operation: &Operation, away: Entry) {
        let give = words(&["update-ref", MERGE_AUTOSTASH, &away.id]);
        if let Err(failure) = self.run_git(operation, Access::Write, give).await {
            return self.leave_in_the_stash(&away, &failure.text);
        }
        // An entry that is not dropped is one too many, not a loss.
        let _ = self.drop_stash(operation, &away.id).await;
        // Nobody deleted it: the tab Shelf does not offer it again (G41).
        self.keep(|shelf| shelf.restore(&away.id));
        let mut kept = self.kept();
        kept.away = None;
        kept.news.push(Told::new("git.changes-wait"));
    }

    /// Force Checkout is done: the entry goes, and the person can still have it.
    async fn throw_away(&self, operation: &Operation, again: &Operation, away: Entry) {
        let files = words(&["stash", "show", "--name-only", "-z", &away.id]);
        let files = self.run_git(operation, Access::Read, files).await;
        let count = files.map_or(0, |output| {
            output.stdout.iter().filter(|byte| **byte == 0).count()
        });
        if let Err(failure) = self.drop_stash(operation, &away.id).await {
            return self.leave_in_the_stash(&away, &failure.text);
        }
        let repository = self.working_tree();
        let mut kept = self.kept();
        kept.away = None;
        kept.thrown = Some(Thrown {
            entry: away,
            repository,
        });
        let told = Told::new("git.changes-thrown-away")
            .with("branch", branch_of(again))
            .with("count", count.to_string());
        kept.news.push(told);
    }

    /// What a run says of the changes that git put away itself (`--autostash`).
    pub(crate) async fn look_at_the_autostash(&self, ran: &Result<Output, Failure>) {
        match ran {
            Ok(output) => {
                let has_words = |bytes: &[u8]| {
                    String::from_utf8_lossy(bytes).contains(CAME_BACK_WITH_CONFLICTS)
                };
                if has_words(&output.stdout) || has_words(&output.stderr) {
                    let files = self.read_conflicted().await;
                    self.came_back_with_conflicts(&files);
                }
            }
            Err(failure) => {
                let waits = matches!(failure.reason, Reason::Conflict { .. });
                if waits && failure.text.contains(AUTOSTASHED) {
                    self.kept().news.push(Told::new("git.changes-wait"));
                }
            }
        }
    }

    /// After an operation: what became of the changes. One that was stopped in the middle left them in the stash.
    pub(crate) async fn tell_of_the_changes(&self) {
        let (news, away) = {
            let mut kept = self.kept();
            (std::mem::take(&mut kept.news), kept.away.take())
        };
        for told in news {
            self.after_an_operation(&told);
            self.tell(told);
        }
        let Some(message) = away else { return };
        let entries = self.read_stashes().await.unwrap_or_default();
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.message.ends_with(&message))
        {
            self.tell(in_the_stash(entry, ""));
        }
    }
}
