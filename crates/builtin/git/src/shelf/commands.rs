//! What is done with the entries of the tab Shelf beside Unshelve, Drop and Show Diff (G41, GT-59, GT-61–GT-65,
//! docs/decisions/0196):
//!
//! - Unshelve of a row of a file brings that file alone back, and Unshelve and Drop takes it out of its entry;
//! - `git.save-to-shelf` keeps a copy of the checked files and leaves them as they are;
//! - `git.rename-shelved`, `git.unshelve-with-index`, `git.branch-from-shelved` and `git.compare-shelved-with-local` are about
//!   the selected row;
//! - a dropped entry is among the recently deleted ones for a week, `git.show-deleted-shelved` shows them and
//!   `git.restore-shelved` brings one back; `git.drop-unshelved` drops the entries that came back already, and
//!   `git.clear-stashes` all of them, both after a question;
//! - `git.stash-with-untracked`, `git.stash-keep-index` and `git.stash-silently` are Stash Changes… with its options.
//!
//! The writes are operations of the queue ([`ShelfOperation`]), as the ones of [`crate::stash`]; the entries they make are in
//! [`super::making`].

use webcyclone_plugin_api::{
    commands::{Argument, Command, Parameter},
    diagnostics::Severity,
    dialogs::{Confirmation, TextPrompt},
    errors::ApiError,
    manifest::Contribution,
    notifications::Notification,
    texts::{Message, MessageArgument},
    values::ValueKind,
};

use super::{GitShelf, ShelvedFile, element, split_row};
use crate::{
    Git,
    commit::{
        Change, Kind,
        commands::{IN_THE_COMMIT_TAB, IN_THE_SHELF_TAB, lines, shown_files, text},
    },
    diff::DiffKey,
    failure::{Failure, Reason},
    operations::{Operation, Told},
    repository::Head,
    run::Access,
    stash::{Entry, StashOperation},
};

/// Of the selected row, its `element`.
pub const RENAME: &str = "git.rename-shelved";
pub const RESTORE: &str = "git.restore-shelved";
pub const WITH_INDEX: &str = "git.unshelve-with-index";
pub const BRANCH: &str = "git.branch-from-shelved";
pub const COMPARE: &str = "git.compare-shelved-with-local";
/// Of the tab.
pub const SHOW_DELETED: &str = "git.show-deleted-shelved";
pub const DROP_UNSHELVED: &str = "git.drop-unshelved";
pub const CLEAR: &str = "git.clear-stashes";
/// Of the checked files.
pub const SAVE: &str = "git.save-to-shelf";
/// Stash Changes… with its options.
pub const STASH_UNTRACKED: &str = "git.stash-with-untracked";
pub const STASH_KEEP_INDEX: &str = "git.stash-keep-index";
pub const STASH_SILENTLY: &str = "git.stash-silently";
/// The answers of the fields and of the questions.
pub const RENAME_TO: &str = "git.rename-shelved-to";
pub const BRANCH_TO: &str = "git.branch-from-stash";
pub const SAVE_AS: &str = "git.save-to-shelf-as";
pub const DROP_ALL: &str = "git.drop-stashes-confirmed";
const NAME: &str = "git.shelved-name";
const BRANCH_NAME: &str = "git.stash-branch-name";
const SAVED_NAME: &str = "git.saved-name";
pub const CONFIRM_CLEAR: &str = "git.confirm-clear-stashes";
pub const CONFIRM_DROP_UNSHELVED: &str = "git.confirm-drop-unshelved";

const TEXT: &str = "text";
const STASH: &str = "stash";
/// The ids of entries, one a line.
const STASHES: &str = "stashes";
const TRACKED: &str = "tracked";
const UNTRACKED: &str = "untracked";

/// What is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShelfOperation {
    /// One file of an entry comes back; `drops`: and is taken out of it.
    UnshelveFile {
        id: String,
        path: String,
        drops: bool,
    },
    /// A copy of these files of the working tree, by their paths in the repository.
    Save {
        name: String,
        tracked: Vec<String>,
        untracked: Vec<String>,
    },
    Rename {
        id: String,
        name: String,
    },
    Restore {
        id: String,
    },
    /// A new branch where the entry was made, with its changes; the entry is dropped then.
    Branch {
        id: String,
        name: String,
    },
    /// What was staged is staged again.
    WithIndex {
        id: String,
    },
    DropAll {
        ids: Vec<String>,
    },
}

impl ShelfOperation {
    pub(crate) fn changes_the_work_tree(&self) -> bool {
        match self {
            Self::UnshelveFile { .. } | Self::Branch { .. } | Self::WithIndex { .. } => true,
            // The copy has what the documents say.
            Self::Save { .. } => true,
            Self::Rename { .. } | Self::Restore { .. } | Self::DropAll { .. } => false,
        }
    }

    /// What the status item says while it runs.
    pub(crate) fn message(&self) -> Message {
        Message::new(match self {
            Self::UnshelveFile { .. } | Self::WithIndex { .. } => "progress.stash-apply",
            Self::Save { .. } => "progress.shelf-save",
            Self::Rename { .. } => "progress.shelf-rename",
            Self::Restore { .. } => "progress.shelf-restore",
            Self::Branch { .. } => "progress.stash-branch",
            Self::DropAll { .. } => "progress.stash-drop",
        })
    }
}

const NOTIFICATIONS: [(&str, &str, Severity); 9] = [
    (
        "git.unshelved-file",
        "shelf.outcomes.file",
        Severity::Information,
    ),
    (
        "git.unshelved-file-taken-out",
        "shelf.outcomes.file-taken-out",
        Severity::Information,
    ),
    (
        "git.saved-to-shelf",
        "shelf.outcomes.saved",
        Severity::Information,
    ),
    (
        "git.restored-shelved",
        "shelf.outcomes.restored",
        Severity::Information,
    ),
    (
        "git.shelved-is-gone",
        "shelf.outcomes.gone",
        Severity::Warning,
    ),
    (
        "git.branched-from-stash",
        "shelf.outcomes.branched",
        Severity::Information,
    ),
    (
        "git.stashes-dropped",
        "shelf.outcomes.dropped",
        Severity::Information,
    ),
    (
        "git.no-unshelved",
        "shelf.outcomes.no-unshelved",
        Severity::Information,
    ),
    (
        "git.nothing-to-save",
        "shelf.outcomes.nothing-to-save",
        Severity::Information,
    ),
];

pub(crate) fn contributions() -> Vec<Contribution> {
    let parameter = |name: &str, required| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required,
    };
    let command = |id: &str, title_key: &str, condition: Option<&str>, parameters| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: condition.map(str::to_owned),
            parameters,
        })
    };
    let of_a_row = [
        (RENAME, "commands.rename-shelved"),
        (RESTORE, "commands.restore-shelved"),
        (WITH_INDEX, "commands.unshelve-with-index"),
        (BRANCH, "commands.branch-from-shelved"),
        (COMPARE, "commands.compare-shelved-with-local"),
    ];
    let of_a_row = of_a_row.map(|(id, title)| {
        let element = vec![parameter("element", false)];
        command(id, title, Some(IN_THE_SHELF_TAB), element)
    });
    let without = [
        (
            SHOW_DELETED,
            "commands.show-deleted-shelved",
            Some(IN_THE_SHELF_TAB),
        ),
        (DROP_UNSHELVED, "commands.drop-unshelved", None),
        (CLEAR, "commands.clear-stashes", None),
        (SAVE, "commands.save-to-shelf", Some(IN_THE_COMMIT_TAB)),
        (STASH_UNTRACKED, "commands.stash-with-untracked", None),
        (STASH_KEEP_INDEX, "commands.stash-keep-index", None),
        (STASH_SILENTLY, "commands.stash-silently", None),
    ];
    let without = without.map(|(id, title, condition)| command(id, title, condition, Vec::new()));
    let prompt = |id: &str, title_key: &str, placeholder_key: &str, command: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title_key.into(),
            placeholder_key: Some(placeholder_key.into()),
            command: command.into(),
        })
    };
    let question = |id: &str, title_key: &str, text_key: &str| {
        Contribution::from(Confirmation {
            id: id.into(),
            title_key: title_key.into(),
            text_key: text_key.into(),
            confirm_key: "stash.drop-button".into(),
            command: DROP_ALL.into(),
        })
    };
    let named = || vec![parameter(TEXT, true), parameter(STASH, true)];
    let mut contributions = vec![
        command(RENAME_TO, "commands.rename-shelved-to", None, named()),
        command(BRANCH_TO, "commands.branch-from-stash", None, named()),
        command(
            SAVE_AS,
            "commands.save-to-shelf-as",
            None,
            vec![
                parameter(TEXT, true),
                parameter(TRACKED, false),
                parameter(UNTRACKED, false),
            ],
        ),
        command(
            DROP_ALL,
            "commands.drop-stashes-confirmed",
            None,
            vec![parameter(STASHES, true)],
        ),
        prompt(
            NAME,
            "shelf.rename-title",
            "shelf.rename-placeholder",
            RENAME_TO,
        ),
        prompt(
            BRANCH_NAME,
            "shelf.branch-title",
            "shelf.branch-placeholder",
            BRANCH_TO,
        ),
        prompt(
            SAVED_NAME,
            "shelf.save-title",
            "shelf.save-placeholder",
            SAVE_AS,
        ),
        question(CONFIRM_CLEAR, "shelf.clear-title", "shelf.clear-question"),
        question(
            CONFIRM_DROP_UNSHELVED,
            "shelf.drop-unshelved-title",
            "shelf.drop-unshelved-question",
        ),
    ];
    contributions.extend(of_a_row);
    contributions.extend(without);
    contributions.extend(NOTIFICATIONS.map(|(id, text_key, severity)| {
        Contribution::from(Notification {
            id: id.into(),
            severity,
            text_key: text_key.into(),
            actions: Vec::new(),
        })
    }));
    contributions
}

/// `On main: Before the release` with another name: the branch stays.
fn renamed(line: &str, name: &str) -> String {
    let (_, branch) = super::parse_message(line);
    line_of(branch.as_deref(), name)
}

/// The line git shows for an entry: `On main: name`.
fn line_of(branch: Option<&str>, name: &str) -> String {
    format!("On {}: {name}", branch.unwrap_or("(no branch)"))
}

impl Git {
    /// Runs a command of the shelf that is here; `None` when it is not one.
    pub(super) async fn more_shelf_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let of_a_row = [RENAME, RESTORE, WITH_INDEX, BRANCH, COMPARE].contains(&command);
        let others = [
            SHOW_DELETED,
            DROP_UNSHELVED,
            CLEAR,
            SAVE,
            STASH_UNTRACKED,
            STASH_KEEP_INDEX,
            STASH_SILENTLY,
            RENAME_TO,
            BRANCH_TO,
            SAVE_AS,
            DROP_ALL,
        ];
        if !of_a_row && !others.contains(&command) {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-commit-window"));
        }
        if of_a_row {
            return Some(match element(arguments) {
                Some(row) => self.shelf_command_of_a_row(command, &row).await,
                None => self.say("git.no-shelved-selected"),
            });
        }
        let name = text(arguments, TEXT).unwrap_or_default().trim().to_owned();
        let id = text(arguments, STASH).unwrap_or_default();
        Some(match command {
            SHOW_DELETED => {
                let mut state = self.commit.lock();
                state.shows_deleted = !state.shows_deleted;
                self.commit.changed(state);
                Ok(())
            }
            DROP_UNSHELVED => {
                let unshelved = self.shelf_kept().unshelved;
                self.ask_to_drop_all(CONFIRM_DROP_UNSHELVED, |entry| {
                    unshelved.contains(&entry.id)
                })
                .await
            }
            CLEAR => self.ask_to_drop_all(CONFIRM_CLEAR, |_| true).await,
            SAVE => self.save_to_shelf(),
            STASH_UNTRACKED => self.ask_stash_message(true, false).await,
            STASH_KEEP_INDEX => self.ask_stash_message(false, true).await,
            STASH_SILENTLY => self.enqueue(Operation::Stash(StashOperation::Push {
                message: String::new(),
                paths: Vec::new(),
                untracked: false,
                keep_index: false,
            })),
            // An entry without a name keeps the one it has.
            RENAME_TO if name.is_empty() => Ok(()),
            RENAME_TO => self.enqueue(Operation::Shelf(ShelfOperation::Rename { id, name })),
            BRANCH_TO if name.is_empty() => Ok(()),
            BRANCH_TO => self.enqueue(Operation::Shelf(ShelfOperation::Branch { id, name })),
            SAVE_AS => self.enqueue(Operation::Shelf(ShelfOperation::Save {
                name,
                tracked: lines(arguments, TRACKED),
                untracked: lines(arguments, UNTRACKED),
            })),
            _ => self.enqueue(Operation::Shelf(ShelfOperation::DropAll {
                ids: lines(arguments, STASHES),
            })),
        })
    }

    async fn shelf_command_of_a_row(&self, command: &str, row: &str) -> Result<(), ApiError> {
        let (id, path) = split_row(row);
        let named = |initial: String, prompt: &str| {
            let arguments = vec![Argument::new(STASH, id)];
            let dialogs = &self.host.dialogs;
            dialogs.ask_text(prompt.into(), initial, None, arguments)
        };
        let id = id.to_owned();
        match command {
            RENAME => {
                let entries = self.read_stashes().await.unwrap_or_default();
                let entry = entries.iter().find(|entry| entry.id == id);
                match entry {
                    Some(entry) => named(super::parse_message(&entry.message).0, NAME),
                    None => self.say("git.stash-gone"),
                }
            }
            RESTORE => self.enqueue(Operation::Shelf(ShelfOperation::Restore { id })),
            WITH_INDEX => self.enqueue(Operation::Shelf(ShelfOperation::WithIndex { id })),
            BRANCH => named(String::new(), BRANCH_NAME),
            _ => match path {
                Some(path) => self.compare_with_local(&id, path).await,
                None => self.say("git.no-shelved-file-selected"),
            },
        }
    }

    /// A shelved file against the file of the project as it is now.
    async fn compare_with_local(&self, id: &str, path: &str) -> Result<(), ApiError> {
        let files = GitShelf::files_now(self, id).await;
        let Some(file) = files.into_iter().find(|file| file.path == path) else {
            return self.say("git.stash-gone");
        };
        let location = self.location();
        match location.and_then(|location| location.in_project(&file.path)) {
            Some(path) => self.open_diff(&DiffKey::against_working(&file.commit, path), true),
            None => self.say("git.no-source"),
        }
    }

    /// The question before entries are dropped, with the first of them.
    async fn ask_to_drop_all(
        &self,
        question: &str,
        is_meant: impl Fn(&Entry) -> bool,
    ) -> Result<(), ApiError> {
        let entries = self.read_stashes().await.unwrap_or_default();
        let meant: Vec<&Entry> = entries.iter().filter(|entry| is_meant(entry)).collect();
        if meant.is_empty() {
            let is_clear = question == CONFIRM_CLEAR;
            return self.say(if is_clear {
                "git.no-stashes"
            } else {
                "git.no-unshelved"
            });
        }
        let names: Vec<String> = meant.iter().map(|entry| entry.message.clone()).collect();
        let ids: Vec<&str> = meant.iter().map(|entry| entry.id.as_str()).collect();
        let argument = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let texts = vec![
            argument("count", meant.len().to_string()),
            argument("names", shown_files(&names)),
        ];
        let arguments = vec![Argument::new(STASHES, ids.join("\n"))];
        self.host.dialogs.confirm(question.into(), texts, arguments)
    }

    /// Save to Shelf: the checked files, by the message of the commit or by a name that is asked for.
    fn save_to_shelf(&self) -> Result<(), ApiError> {
        let (chosen, name, is_locked) = {
            let state = self.commit.lock();
            let name = match state.is_blank() {
                true => String::new(),
                false => state.start.without_hints(&state.message),
            };
            let name = crate::commit::write::subject(&name);
            (state.chosen_changes(), name, state.is_locked())
        };
        if is_locked {
            return self.say("git.not-during-operation");
        }
        if chosen.is_empty() {
            return self.say("git.nothing-to-save");
        }
        let (untracked, tracked): (Vec<Change>, Vec<Change>) = chosen
            .into_iter()
            .partition(|change| change.kind == Kind::Untracked);
        let paths = |changes: &[Change]| -> Vec<String> {
            changes.iter().flat_map(Change::paths).collect()
        };
        let (tracked, untracked) = (paths(&tracked), paths(&untracked));
        if !name.is_empty() {
            return self.enqueue(Operation::Shelf(ShelfOperation::Save {
                name,
                tracked,
                untracked,
            }));
        }
        let arguments = vec![
            Argument::new(TRACKED, tracked.join("\n")),
            Argument::new(UNTRACKED, untracked.join("\n")),
        ];
        self.host
            .dialogs
            .ask_text(SAVED_NAME.into(), String::new(), None, arguments)
    }

    pub(crate) async fn shelf_operate(
        &self,
        operation: &Operation,
        what: &ShelfOperation,
    ) -> Option<Told> {
        let done = match what {
            ShelfOperation::UnshelveFile { id, path, drops } => {
                self.unshelve_a_file(operation, id, path, *drops).await
            }
            ShelfOperation::Save {
                name,
                tracked,
                untracked,
            } => self.save_files(operation, name, tracked, untracked).await,
            ShelfOperation::Rename { id, name } => self.rename_an_entry(operation, id, name).await,
            ShelfOperation::Restore { id } => self.restore_an_entry(operation, id).await,
            ShelfOperation::Branch { id, name } => {
                self.branch_from_an_entry(operation, id, name).await
            }
            ShelfOperation::WithIndex { id } => self.unshelve_with_index(operation, id).await,
            ShelfOperation::DropAll { ids } => {
                let mut done = Ok(());
                for id in ids {
                    done = done.and(self.drop_stash(operation, id).await);
                }
                let count = ids.len().to_string();
                done.map(|()| Some(Told::new("git.stashes-dropped").with("count", count)))
            }
        };
        match done {
            Ok(told) => told,
            Err(failure) => Some(match (&failure.reason, what) {
                (
                    Reason::Conflict { files },
                    ShelfOperation::UnshelveFile { id, .. }
                    | ShelfOperation::WithIndex { id }
                    | ShelfOperation::Branch { id, .. },
                ) => {
                    let told = match what {
                        ShelfOperation::UnshelveFile { drops: false, .. }
                        | ShelfOperation::WithIndex { .. } => "git.stash-conflict",
                        _ => "git.stash-conflict-kept",
                    };
                    Told::new(told)
                        .with("stash", self.name_of_an_entry(id).await)
                        .with("files", files.join(", "))
                }
                _ => self.failed(&failure, operation),
            }),
        }
    }

    /// `stash@{1}: On main: Before the release`; the id when it is not there.
    async fn name_of_an_entry(&self, id: &str) -> String {
        let entries = self.read_stashes().await.unwrap_or_default();
        let place = entries.iter().position(|entry| entry.id == id);
        place.map_or_else(|| id.to_owned(), |place| entries[place].shown(place))
    }

    async fn the_entry(&self, id: &str) -> Result<Option<Entry>, Failure> {
        let entries = self.read_stashes().await?;
        Ok(entries.into_iter().find(|entry| entry.id == id))
    }

    async fn unshelve_a_file(
        &self,
        operation: &Operation,
        id: &str,
        path: &str,
        drops: bool,
    ) -> Result<Option<Told>, Failure> {
        let files = GitShelf::files_now(self, id).await;
        let (wanted, others): (Vec<ShelvedFile>, Vec<ShelvedFile>) =
            files.into_iter().partition(|file| file.path == path);
        // An entry that was dropped lately gives its files too.
        let deleted = self.shelf_kept().deleted.into_iter();
        let mut deleted = deleted.map(|deleted| deleted.entry);
        let alive = self.the_entry(id).await?;
        let entry = alive
            .clone()
            .or_else(|| deleted.find(|entry| entry.id == id));
        let (Some(entry), false) = (entry, wanted.is_empty()) else {
            return Ok(Some(Told::new("git.stash-gone")));
        };
        let part = self
            .part_of_an_entry(operation, id, &wanted, &entry.message)
            .await?;
        let apply = ["stash", "apply", &part].map(str::to_owned).to_vec();
        self.run_git(operation, Access::Write, apply).await?;
        let name = super::parse_message(&entry.message).0;
        let done = |id| Told::new(id).with("file", path).with("stash", name);
        if !drops || alive.is_none() {
            return Ok(Some(done("git.unshelved-file")));
        }
        // The rest is made before the entry goes: whatever fails, the changes are somewhere.
        let rest = match others.is_empty() {
            true => None,
            false => Some(
                self.part_of_an_entry(operation, id, &others, &entry.message)
                    .await?,
            ),
        };
        self.drop_stash(operation, id).await?;
        if let Some(rest) = rest {
            self.store_an_entry(operation, &rest, &entry.message, Some(entry.time))
                .await?;
        }
        Ok(Some(done("git.unshelved-file-taken-out")))
    }

    async fn save_files(
        &self,
        operation: &Operation,
        name: &str,
        tracked: &[String],
        untracked: &[String],
    ) -> Result<Option<Told>, Failure> {
        let branch = match self.snapshot().map(|snapshot| snapshot.head) {
            Some(Head::Branch { name, .. } | Head::Unborn { name }) => Some(name),
            _ => None,
        };
        let line = match name.is_empty() {
            true => {
                let last = ["log", "-1", "--format=%h %s"].map(str::to_owned).to_vec();
                let last = self.run_git(operation, Access::Read, last).await?;
                let last = String::from_utf8_lossy(&last.stdout).trim().to_owned();
                format!(
                    "WIP on {}: {last}",
                    branch.as_deref().unwrap_or("(no branch)")
                )
            }
            false => line_of(branch.as_deref(), name),
        };
        let id = self
            .entry_of_the_files(operation, tracked, untracked, &line)
            .await?;
        self.store_an_entry(operation, &id, &line, None).await?;
        let count = (tracked.len() + untracked.len()).to_string();
        let name = super::parse_message(&line).0;
        let told = Told::new("git.saved-to-shelf").with("count", count);
        Ok(Some(told.with("stash", name)))
    }

    /// The name of an entry is in the journal of the stash, not in its commit: the entry is dropped and stored again, with the
    /// time it had. Between the two it is among the deleted ones.
    async fn rename_an_entry(
        &self,
        operation: &Operation,
        id: &str,
        name: &str,
    ) -> Result<Option<Told>, Failure> {
        let Some(entry) = self.the_entry(id).await? else {
            return Ok(Some(Told::new("git.stash-gone")));
        };
        let was_unshelved = self.shelf_kept().unshelved.contains(id);
        self.drop_stash(operation, id).await?;
        let line = renamed(&entry.message, name);
        self.store_an_entry(operation, id, &line, Some(entry.time))
            .await?;
        self.keep(|kept| {
            kept.restore(id);
            if was_unshelved {
                kept.unshelved.insert(id.to_owned());
            }
        });
        Ok(None)
    }

    async fn restore_an_entry(
        &self,
        operation: &Operation,
        id: &str,
    ) -> Result<Option<Told>, Failure> {
        let deleted = self.shelf_kept().deleted.into_iter();
        let mut deleted = deleted.map(|deleted| deleted.entry);
        let Some(entry) = deleted.find(|entry| entry.id == id) else {
            return Ok(Some(Told::new("git.shelved-is-gone")));
        };
        let there = format!("{id}^{{commit}}");
        let there = ["cat-file", "-e", &there].map(str::to_owned).to_vec();
        if self.run_git(operation, Access::Read, there).await.is_err() {
            self.keep(|kept| kept.restore(id));
            return Ok(Some(Told::new("git.shelved-is-gone")));
        }
        self.store_an_entry(operation, id, &entry.message, Some(entry.time))
            .await?;
        self.keep(|kept| kept.restore(id));
        let name = super::parse_message(&entry.message).0;
        Ok(Some(Told::new("git.restored-shelved").with("stash", name)))
    }

    async fn branch_from_an_entry(
        &self,
        operation: &Operation,
        id: &str,
        name: &str,
    ) -> Result<Option<Told>, Failure> {
        let Some(entry) = self.the_entry(id).await? else {
            return Ok(Some(Told::new("git.stash-gone")));
        };
        // By its id, git leaves the entry where it is: it is dropped as any other.
        let branch = ["stash", "branch", name, id].map(str::to_owned).to_vec();
        self.run_git(operation, Access::Write, branch).await?;
        self.drop_stash(operation, id).await?;
        let stash = super::parse_message(&entry.message).0;
        let told = Told::new("git.branched-from-stash").with("branch", name);
        Ok(Some(told.with("stash", stash)))
    }

    async fn unshelve_with_index(
        &self,
        operation: &Operation,
        id: &str,
    ) -> Result<Option<Told>, Failure> {
        if self.the_entry(id).await?.is_none() {
            return Ok(Some(Told::new("git.stash-gone")));
        }
        let apply = ["stash", "apply", "--index", id]
            .map(str::to_owned)
            .to_vec();
        self.run_git(operation, Access::Write, apply).await?;
        self.keep(|kept| {
            kept.unshelved.insert(id.to_owned());
        });
        let stash = self.name_of_an_entry(id).await;
        Ok(Some(Told::new("git.stash-applied").with("stash", stash)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-62: another name leaves the branch of an entry as it was.
    #[test]
    fn g41_gt62_the_line_of_a_renamed_entry() {
        assert_eq!(renamed("On main: Old", "New"), "On main: New");
        assert_eq!(renamed("WIP on a/b: 12ab Fix", "New"), "On a/b: New");
        assert_eq!(renamed("On (no branch): x", "New"), "On (no branch): New");
        assert_eq!(renamed("something else", "New"), "On (no branch): New");
        let (name, branch) = super::super::parse_message(&renamed("On main: Old", "a: b"));
        assert_eq!((name.as_str(), branch.as_deref()), ("a: b", Some("main")));
    }
}
