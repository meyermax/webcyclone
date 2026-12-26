//! The stash (GIT-7), step 8 of stage 3, docs/decisions/0059.
//!
//! - Stash Changes… asks for a message (`dialogs.ask-text`) and puts the changes of the tracked files away,
//!   staged ones too; untracked files stay where they are, as `git stash` leaves them (the decision, with the
//!   reasons, is in 0059).
//! - Unstash Changes… shows the stashes in a list of the core, the newest first (docs/decisions/0049: the list
//!   of the stash is declarative); an entry leads to its actions in the same list: apply, apply and drop,
//!   drop, and apply with the index, a new branch from it (`crate::shelf::commands`, G41). Before a drop a confirmation of the
//!   core asks, with the entry (`dialogs.confirm`, docs/decisions/0073); Cancel keeps it. The tab Shelf brings a dropped
//!   entry back for a week (`crate::shelf::kept`).
//! - Every write is an operation of the queue of step 7 ([`crate::operations`]): one at a time, its status
//!   item, the outcome told; a conflict of an apply says which files. An entry is named by the id of its
//!   commit: `git stash apply <id>`; `git stash drop` takes only a place (`stash@{n}`), which a stash pushed
//!   meanwhile in a terminal moves, so what it says it dropped is checked, and an entry dropped instead goes
//!   back (`git stash store`, review A, finding 6). Apply and Drop is an apply by the id and that drop.
//! - SEC-2: in a project that is not trusted both actions say so with the button to trust it.

use std::collections::HashSet;

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    icons::{ActionIcon, Icon},
    manifest::Contribution,
    notifications::{Notification, NotificationAction},
    pick_lists::{PickAnchor, PickItem, PickList},
    search::CommandTarget,
    texts::{Label, Message, MessageArgument},
    values::{Value, ValueKind},
};

use crate::{
    Git,
    failure::{Failure, Reason},
    operations::{Operation, Told},
    repository::{Read, ReadError},
    run::{Access, GitRun, Output},
    shelf::{
        commands::{BRANCH, WITH_INDEX},
        kept::now,
        making::nul_separated,
    },
    worker,
};

/// Actions.
pub const STASH: &str = "git.stash";
pub const UNSTASH: &str = "git.unstash";
/// The commands of the prompt and of the lists, with the entry by the id of its commit.
pub const CREATE: &str = "git.stash-create";
pub const ENTRY_ACTIONS: &str = "git.stash-actions";
pub const APPLY: &str = "git.stash-apply";
pub const POP: &str = "git.stash-pop";
pub const DROP: &str = "git.stash-drop";
pub const DROP_CONFIRMED: &str = "git.stash-drop-confirmed";
/// The prompt of the message, the list and the question before a drop.
pub const MESSAGE: &str = "git.stash-message";
pub const STASHES: &str = "git.stashes";
pub const CONFIRM_DROP: &str = "git.stash-confirm-drop";
/// The options of [`CREATE`]: `true` or nothing.
const UNTRACKED: &str = "untracked";
const KEEP_INDEX: &str = "keep-index";

/// What the user asked to do with the stash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StashOperation {
    /// `git stash push`, with the message when there is one; with `paths` — of the repository, as git is told — only
    /// those files (Shelve of the window Commit, UI-27), and `untracked` ones among them with `--include-untracked`.
    Push {
        message: String,
        paths: Vec<String>,
        untracked: bool,
        /// What is staged stays in the files too (GT-63).
        keep_index: bool,
    },
    Apply {
        id: String,
    },
    /// Apply, then drop when it applied without conflicts.
    Pop {
        id: String,
    },
    Drop {
        id: String,
    },
}

impl StashOperation {
    /// Whether git changes the files of the working tree: all but the drop of an entry.
    pub(crate) fn changes_the_work_tree(&self) -> bool {
        !matches!(self, Self::Drop { .. })
    }

    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        Message::new(match self {
            Self::Push { .. } => "progress.stash",
            Self::Apply { .. } => "progress.stash-apply",
            Self::Pop { .. } => "progress.stash-pop",
            Self::Drop { .. } => "progress.stash-drop",
        })
    }
}

/// An entry of the stash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The full id of its commit.
    pub id: String,
    /// As `git stash list` shows it: `On main: message`, `WIP on main: <id> <subject>`.
    pub message: String,
    /// When it was made, in seconds since 1970-01-01 UTC.
    pub time: i64,
}

impl Entry {
    /// `stash@{2}: On main: message`.
    pub(crate) fn shown(&self, place: usize) -> String {
        format!("stash@{{{place}}}: {}", self.message)
    }
}

/// The entries of the stash, the newest first: their places are `stash@{0}`, `stash@{1}`…
pub fn list(repository: &gix::Repository) -> Read<Vec<Entry>> {
    let Some(reference) = repository
        .try_find_reference("refs/stash")
        .map_err(ReadError::of)?
    else {
        return Ok(Vec::new());
    };
    let mut platform = reference.log_iter();
    let Some(lines) = platform.rev().map_err(ReadError::of)? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    for line in lines {
        let line = line.map_err(ReadError::of)?;
        entries.push(Entry {
            id: line.new_oid.to_string(),
            message: line.message.to_string(),
            time: line.signature.time.seconds,
        });
    }
    Ok(entries)
}

/// The contributions of the stash, a block of their own in the manifest.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title: &str, parameter: Option<&str>| -> Contribution {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameter
                .map(|name| Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required: true,
                })
                .into_iter()
                .collect(),
        }
        .into()
    };
    let mut contributions = vec![
        command(STASH, "commands.stash", None),
        command(UNSTASH, "commands.unstash", None),
        Command {
            id: CREATE.into(),
            title_key: "commands.stash-create".into(),
            condition: None,
            parameters: [("text", true), (UNTRACKED, false), (KEEP_INDEX, false)]
                .map(|(name, required)| Parameter {
                    name: name.into(),
                    kind: ValueKind::Text,
                    required,
                })
                .to_vec(),
        }
        .into(),
        command(ENTRY_ACTIONS, "commands.stash-actions", Some("stash")),
        command(APPLY, "commands.stash-apply", Some("stash")),
        command(POP, "commands.stash-pop", Some("stash")),
        command(DROP, "commands.stash-drop", Some("stash")),
        command(
            DROP_CONFIRMED,
            "commands.stash-drop-confirmed",
            Some("stash"),
        ),
        TextPrompt {
            id: MESSAGE.into(),
            title_key: "stash.message-title".into(),
            placeholder_key: Some("stash.message-placeholder".into()),
            command: CREATE.into(),
        }
        .into(),
        PickList {
            id: STASHES.into(),
            title_key: "stash.title".into(),
            placeholder_key: Some("stash.filter".into()),
        }
        .into(),
        Confirmation {
            id: CONFIRM_DROP.into(),
            title_key: "stash.drop-title".into(),
            text_key: "stash.drop-question".into(),
            confirm_key: "stash.drop-button".into(),
            command: DROP_CONFIRMED.into(),
        }
        .into(),
    ];
    for (id, text_key, severity) in NOTIFICATIONS {
        let actions = match id {
            // The changes are in the files with markers now: the list of the stash is where to go on.
            "git.stash-conflict" | "git.stash-conflict-kept" => vec![NotificationAction {
                title_key: "notifications.stashes".into(),
                command: UNSTASH.into(),
            }],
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

const NOTIFICATIONS: [(&str, &str, Severity); 11] = [
    ("git.stashed", "outcomes.stashed", Severity::Information),
    (
        "git.stash-nothing",
        "outcomes.stash-nothing",
        Severity::Information,
    ),
    (
        "git.stash-applied",
        "outcomes.stash-applied",
        Severity::Information,
    ),
    (
        "git.stash-popped",
        "outcomes.stash-popped",
        Severity::Information,
    ),
    (
        "git.stash-dropped",
        "outcomes.stash-dropped",
        Severity::Information,
    ),
    (
        "git.stash-conflict",
        "outcomes.stash-conflict",
        Severity::Warning,
    ),
    (
        "git.stash-conflict-kept",
        "outcomes.stash-conflict-kept",
        Severity::Warning,
    ),
    ("git.stash-gone", "outcomes.stash-gone", Severity::Warning),
    (
        "git.no-stashes",
        "outcomes.no-stashes",
        Severity::Information,
    ),
    (
        "git.no-repository-stash",
        "outcomes.no-repository-stash",
        Severity::Warning,
    ),
    (
        "git.no-repository-unstash",
        "outcomes.no-repository-unstash",
        Severity::Warning,
    ),
];

/// The notification ids of the stash, for the test of the resources.
pub const NOTIFICATION_TEXTS: [&str; 11] = [
    "outcomes.stashed",
    "outcomes.stash-nothing",
    "outcomes.stash-applied",
    "outcomes.stash-popped",
    "outcomes.stash-dropped",
    "outcomes.stash-conflict",
    "outcomes.stash-conflict-kept",
    "outcomes.stash-gone",
    "outcomes.no-stashes",
    "outcomes.no-repository-stash",
    "outcomes.no-repository-unstash",
];

fn text(arguments: &[Argument], name: &str) -> Option<String> {
    let argument = arguments.iter().find(|argument| argument.name == name)?;
    match &argument.value {
        Value::Text(text) => Some(text.clone()),
        _ => None,
    }
}

fn target(command: &str, stash: &str) -> CommandTarget {
    CommandTarget {
        command: command.into(),
        arguments: vec![Argument::new("stash", stash)],
    }
}

fn item(label: Label, command: CommandTarget) -> PickItem {
    PickItem {
        label,
        detail: None,
        icon: None,
        group_key: None,
        pinned: false,
        command,
    }
}

/// A run with these files: paths of the repository, from the root of its working tree, where git runs. Literal: a name with
/// `*` is the file. Through the input: thousands of paths are no arguments.
fn with_the_files(
    arguments: impl IntoIterator<Item = impl Into<String>>,
    paths: &[String],
) -> GitRun {
    let mut run = GitRun::new(Access::Write, arguments).with_input(nul_separated(paths));
    let from_the_input = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    run.arguments.extend(from_the_input.map(str::to_owned));
    let literal = ("GIT_LITERAL_PATHSPECS".into(), "1".into());
    run.environment.push(literal);
    run
}

impl Git {
    /// Runs a command of the stash; `None` when it is not one.
    pub(crate) async fn stash_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let stash = text(arguments, "stash").unwrap_or_default();
        Some(match command {
            STASH => self.ask_stash_message(false, false).await,
            UNSTASH => self.show_stashes().await,
            CREATE => {
                let message = text(arguments, "text")
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                let is_on = |name| text(arguments, name).as_deref() == Some("true");
                self.enqueue(Operation::Stash(StashOperation::Push {
                    message,
                    paths: Vec::new(),
                    untracked: is_on(UNTRACKED),
                    keep_index: is_on(KEEP_INDEX),
                }))
            }
            ENTRY_ACTIONS => self.show_stash_list(STASHES, Some(stash)),
            DROP => self.ask_to_drop(stash).await,
            APPLY => self.enqueue(Operation::Stash(StashOperation::Apply { id: stash })),
            POP => self.enqueue(Operation::Stash(StashOperation::Pop { id: stash })),
            DROP_CONFIRMED => self.enqueue(Operation::Stash(StashOperation::Drop { id: stash })),
            _ => return None,
        })
    }

    /// The question names the entry, its button drops it by the id of its commit.
    pub(crate) async fn ask_to_drop(&self, stash: String) -> Result<(), ApiError> {
        let entries = self.read_stashes().await.unwrap_or_default();
        let Some(place) = entries.iter().position(|entry| entry.id == stash) else {
            // Dropped or moved meanwhile: there is nothing to ask about; the list shows what is there.
            return self.show_stash_list(STASHES, None);
        };
        let texts = vec![MessageArgument {
            name: "stash".into(),
            value: entries[place].shown(place),
        }];
        let arguments = vec![Argument::new("stash", stash)];
        self.host
            .dialogs
            .confirm(CONFIRM_DROP.into(), texts, arguments)
    }

    fn show_stash_list(&self, list: &str, context: Option<String>) -> Result<(), ApiError> {
        self.host
            .pick_lists
            .show(list.into(), context, PickAnchor::Center)
    }

    /// Stash Changes…: the message is asked when there is something to put away. The new files too with `untracked`; with
    /// `keep_index` what is staged stays in the files.
    pub(crate) async fn ask_stash_message(
        &self,
        untracked: bool,
        keep_index: bool,
    ) -> Result<(), ApiError> {
        if !self.repository_now().await {
            return self.say("git.no-repository-stash");
        }
        if !self.host.project.is_trusted() {
            let told = self.failed(
                &Failure::untrusted(),
                &Operation::Stash(StashOperation::Push {
                    message: String::new(),
                    paths: Vec::new(),
                    untracked,
                    keep_index,
                }),
            );
            self.tell(told);
            return Ok(());
        }
        let Some(opened) = self.state().repository.clone() else {
            return self.say("git.no-repository-stash");
        };
        let dirty = self
            .read
            .run(move |_| {
                opened
                    .repository
                    .to_thread_local()
                    .is_dirty()
                    .map_err(ReadError::of)
            })
            .await;
        // Git says itself when there are no new files either.
        if let (Ok(Ok(false)), false) = (dirty, untracked) {
            return self.say("git.stash-nothing");
        }
        let options = [(UNTRACKED, untracked), (KEEP_INDEX, keep_index)];
        let options = options.into_iter().filter(|(_, is_on)| *is_on);
        let arguments = options.map(|(name, _)| Argument::new(name, "true"));
        self.host
            .dialogs
            .ask_text(MESSAGE.into(), String::new(), None, arguments.collect())
    }

    /// Unstash Changes…: the list of the stashes, or why there is none.
    async fn show_stashes(&self) -> Result<(), ApiError> {
        if !self.repository_now().await {
            return self.say("git.no-repository-unstash");
        }
        if !self.host.project.is_trusted() {
            let told = self.failed(
                &Failure::untrusted(),
                &Operation::Stash(StashOperation::Apply { id: String::new() }),
            );
            self.tell(told);
            return Ok(());
        }
        match self.read_stashes().await {
            Ok(entries) if entries.is_empty() => self.say("git.no-stashes"),
            Ok(_) => self.show_stash_list(STASHES, None),
            Err(failure) => {
                let told = self.failed(
                    &failure,
                    &Operation::Stash(StashOperation::Apply { id: String::new() }),
                );
                self.tell(told);
                Ok(())
            }
        }
    }

    /// The entries now, read on the thread of the plugin.
    pub(crate) async fn read_stashes(&self) -> Result<Vec<Entry>, Failure> {
        let Some(opened) = self.state().repository.clone() else {
            return Err(Failure {
                reason: Reason::Other,
                text: "the project is not in a repository".into(),
                code: None,
            });
        };
        let read = self
            .read
            .run(move |_| list(&opened.repository.to_thread_local()))
            .await;
        let text = match read {
            Ok(Ok(entries)) => return Ok(entries),
            Ok(Err(error)) => error.0,
            Err(worker::Gone) => "reading the stash panicked".into(),
        };
        Err(Failure {
            reason: Reason::Other,
            text,
            code: None,
        })
    }

    /// The items of a list of the stash; `None` when it is not one.
    pub(crate) async fn stash_items(
        &self,
        list: &str,
        context: Option<String>,
    ) -> Option<Result<Vec<PickItem>, ApiError>> {
        if list != STASHES {
            return None;
        }
        let entries = match self.read_stashes().await {
            Ok(entries) => entries,
            Err(failure) => {
                return Some(Err(ApiError {
                    code: "git.unreadable".into(),
                    place: "plugin git, the list of the stash".into(),
                    message: failure.text,
                    expected: "a repository that git can read".into(),
                    fix: "check the repository with `git stash list` in a terminal".into(),
                    source: None,
                }));
            }
        };
        let found = context.as_ref().and_then(|id| {
            let place = entries.iter().position(|entry| entry.id == *id)?;
            Some((place, &entries[place]))
        });
        Some(Ok(match (list, context.as_ref(), found) {
            // Every entry; one leads to its actions.
            (STASHES, None, _) => entries
                .iter()
                .enumerate()
                .map(|(place, entry)| PickItem {
                    icon: Some(Icon::Action(ActionIcon::Stash)),
                    ..item(
                        Label::Data(entry.shown(place)),
                        target(ENTRY_ACTIONS, &entry.id),
                    )
                })
                .collect(),
            // The actions of an entry.
            (STASHES, Some(id), Some((place, entry))) => {
                let with =
                    |key: &str| Label::Message(Message::new(key).with("stash", entry.shown(place)));
                // The commands of the shelf get the entry as its row there.
                let of_the_shelf = |command: &str| CommandTarget {
                    command: command.into(),
                    arguments: vec![Argument::new("element", id.as_str())],
                };
                vec![
                    item(with("stash.apply"), target(APPLY, id)),
                    item(with("stash.apply-index"), of_the_shelf(WITH_INDEX)),
                    item(with("stash.pop"), target(POP, id)),
                    item(with("stash.branch"), of_the_shelf(BRANCH)),
                    item(with("stash.drop"), target(DROP, id)),
                ]
            }
            // The entry is gone: nothing to do with it.
            _ => Vec::new(),
        }))
    }

    /// `git stash push` of some files. Git takes no name that its index does not have, and with new files among them it
    /// stops half-way, with the entry made and the changes still there. So the files whose deletion is staged come back
    /// into the index first: the entry has them deleted all the same.
    async fn push_the_files(
        &self,
        operation: &Operation,
        push: Vec<String>,
        paths: &[String],
    ) -> Result<Output, Failure> {
        let deleted = "diff --cached --name-only --no-renames --diff-filter=D -z HEAD";
        let deleted = deleted.split(' ').map(str::to_owned).collect();
        // In a branch without a commit git says itself that there is nothing to put the changes away from.
        let deleted = self.run_git(operation, Access::Read, deleted).await;
        let deleted = deleted.map(|output| output.stdout).unwrap_or_default();
        let deleted = String::from_utf8_lossy(&deleted).into_owned();
        let deleted: HashSet<&str> = deleted.split_terminator('\0').collect();
        let deleted = paths.iter().filter(|path| deleted.contains(path.as_str()));
        let deleted: Vec<String> = deleted.cloned().collect();
        if !deleted.is_empty() {
            let back = with_the_files(["reset", "-q"], &deleted);
            self.run_git_as(operation, back).await?;
        }
        let pushed = self.run_git_as(operation, with_the_files(push, paths));
        let pushed = pushed.await;
        if pushed.is_err() && !deleted.is_empty() {
            let again = ["rm", "-q", "--cached", "--ignore-unmatch"];
            let again = self.run_git_as(operation, with_the_files(again, &deleted));
            // What the person is told is why nothing was put away.
            let _ = again.await;
        }
        pushed
    }

    /// Runs an operation of the stash.
    pub(crate) async fn stash_operate(
        &self,
        operation: &Operation,
        stash: &StashOperation,
    ) -> Option<Told> {
        let strings = |items: &[&str]| -> Vec<String> {
            items.iter().map(|item| (*item).to_owned()).collect()
        };
        let id = match stash {
            StashOperation::Push {
                message,
                paths,
                untracked,
                keep_index,
            } => {
                let mut arguments = strings(&["stash", "push"]);
                if *keep_index {
                    arguments.push("--keep-index".into());
                }
                if *untracked {
                    arguments.push("--include-untracked".into());
                }
                if !message.is_empty() {
                    arguments.extend(strings(&["-m", message]));
                }
                let pushed = match paths.is_empty() {
                    true => self.run_git(operation, Access::Write, arguments).await,
                    false => self.push_the_files(operation, arguments, paths).await,
                };
                return Some(match pushed {
                    Ok(output)
                        if String::from_utf8_lossy(&output.stdout).contains("No local changes") =>
                    {
                        Told::new("git.stash-nothing")
                    }
                    Ok(_) => {
                        let shown = match self.read_stashes().await {
                            Ok(entries) => entries.first().map(|entry| entry.shown(0)),
                            Err(_) => None,
                        };
                        Told::new("git.stashed").with("stash", shown.unwrap_or_default())
                    }
                    Err(failure) => self.failed(&failure, operation),
                });
            }
            StashOperation::Apply { id }
            | StashOperation::Pop { id }
            | StashOperation::Drop { id } => id,
        };
        // The entry by the id of its commit, not by a place that a stash pushed meanwhile moves (review A,
        // finding 6): `apply` takes the id; `drop` takes a place only, so what it dropped is checked.
        let entries = match self.read_stashes().await {
            Ok(entries) => entries,
            Err(failure) => return Some(self.failed(&failure, operation)),
        };
        let Some(place) = entries.iter().position(|entry| entry.id == *id) else {
            return Some(Told::new("git.stash-gone"));
        };
        let shown = entries[place].shown(place);
        if !matches!(stash, StashOperation::Drop { .. }) {
            let arguments = vec!["stash".into(), "apply".into(), id.clone()];
            if let Err(failure) = self.run_git(operation, Access::Write, arguments).await {
                return Some(match failure.reason {
                    Reason::Conflict { files } => {
                        let told = match stash {
                            // An entry that met conflicts stays, as `git stash pop` leaves it.
                            StashOperation::Pop { .. } => "git.stash-conflict-kept",
                            _ => "git.stash-conflict",
                        };
                        Told::new(told)
                            .with("stash", shown)
                            .with("files", files.join(", "))
                    }
                    _ => self.failed(&failure, operation),
                });
            }
            if matches!(stash, StashOperation::Apply { .. }) {
                self.keep(|kept| {
                    kept.unshelved.insert(id.clone());
                });
                return Some(Told::new("git.stash-applied").with("stash", shown));
            }
        }
        Some(match self.drop_stash(operation, id).await {
            Ok(()) => Told::new(match stash {
                StashOperation::Pop { .. } => "git.stash-popped",
                _ => "git.stash-dropped",
            })
            .with("stash", shown),
            Err(failure) => self.failed(&failure, operation),
        })
    }

    /// Drops the entry with the commit `id`. `git stash drop` takes a place, which a stash pushed meanwhile in
    /// a terminal moves; it says what it dropped, and an entry that was dropped instead is stored back with its
    /// message (`git stash store`) before the place is looked up again.
    /// The entry is among the ones that were dropped lately then (G41).
    pub(crate) async fn drop_stash(&self, operation: &Operation, id: &str) -> Result<(), Failure> {
        for _ in 0..DROP_TRIES {
            let entries = self.read_stashes().await?;
            let Some(place) = entries.iter().position(|entry| entry.id == id) else {
                return Err(Failure::new(
                    Reason::Other,
                    "the stash entry is not there any more",
                ));
            };
            let arguments = vec!["stash".into(), "drop".into(), format!("stash@{{{place}}}")];
            let output = self.run_git(operation, Access::Write, arguments).await?;
            let Some(dropped) = dropped_id(&String::from_utf8_lossy(&output.stdout)) else {
                return Err(Failure::new(
                    Reason::Other,
                    "git stash drop did not say which entry it dropped",
                ));
            };
            if dropped == id {
                let entry = entries[place].clone();
                self.keep(|kept| kept.delete(entry, now()));
                return Ok(());
            }
            // Another entry: back into the stash with its message.
            let message = self
                .run_git(
                    operation,
                    Access::Read,
                    vec![
                        "log".into(),
                        "-1".into(),
                        "--format=%B".into(),
                        dropped.clone(),
                    ],
                )
                .await?;
            let message = String::from_utf8_lossy(&message.stdout)
                .trim_end()
                .to_owned();
            let store = vec![
                "stash".into(),
                "store".into(),
                "-m".into(),
                message,
                dropped,
            ];
            self.run_git(operation, Access::Write, store).await?;
        }
        Err(Failure::new(
            Reason::Other,
            "the stash kept changing while the entry was dropped",
        ))
    }
}

/// How many times Drop looks for its entry again when another one was dropped instead.
const DROP_TRIES: usize = 3;

/// The id that `git stash drop` says it dropped: `Dropped stash@{0} (<id>)`.
fn dropped_id(output: &str) -> Option<String> {
    let line = output.lines().find(|line| line.starts_with("Dropped "))?;
    let id = line.rsplit_once('(')?.1.strip_suffix(')')?;
    Some(id.trim().to_owned())
}
