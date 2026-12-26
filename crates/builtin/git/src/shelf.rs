//! The tab Shelf of the window Commit (UI-27, decision 56 of docs/plans/stage-6b.md, docs/decisions/0153): the entries
//! of the stash as the reference shows its shelf — the message, the branch, when — each with its files, and the actions
//! of an entry: Unshelve (apply), Unshelve and Drop (apply and drop), Drop (after a question), Show Diff of a file
//! against the commit it was shelved on. The others are in [`commands`]. No GPUI: the view is `crate::views::shelf`.
//!
//! The entries and the files are read with `gix` on a thread of the plugin (AR-4): the journal of `refs/stash`, and the
//! stash commit against its first parent — the changes of the tracked files — and its third parent, the untracked files
//! a shelve with `--include-untracked` took. The tab reads them again when the state of the repository is read again
//! (`Commit::shelf_changed`), as the list of the stash is.
//!
//! An action gets its entry as the `element` of the selected row (`<id of the stash commit>`, or `<id>:<path>` for a
//! file of it), which the core gives a command from the key context of the list, as it gives a branch of the tree of the
//! branches (docs/decisions/0149). The writes are the ones of Unstash Changes… (`crate::stash`): an entry by the id of
//! its commit, a conflict of an apply told with its files.

use std::{cmp::Reverse, sync::Arc};

use gix::bstr::ByteSlice as _;
use webcyclone_plugin_api::{BoxFuture, commands::Argument, errors::ApiError, values::Value};

use crate::{
    Git,
    commit::{DROP_SHELVED, SHOW_SHELVED_DIFF, UNSHELVE, UNSHELVE_AND_DROP, form::Limits},
    diff::{DiffKey, commands::DIFF},
    log::{ChangeKind, details::changed_files},
    operations::Operation,
    repository::{Read, ReadError},
    stash::StashOperation,
    worker,
};

pub mod commands;
pub(crate) mod kept;
pub(crate) mod making;

use commands::ShelfOperation;

/// What became of an entry (G41).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShelvedState {
    #[default]
    Shelved,
    /// Its changes came back into the files; the entry is still there.
    Unshelved,
    /// It was dropped lately and can be restored.
    Deleted,
}

/// An entry of the stash as the tab shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelvedEntry {
    /// The full id of its commit: the id of its row.
    pub id: String,
    /// What the person wrote, or what git wrote for a stash without a message: `WIP: <id> <subject>`.
    pub message: String,
    /// The branch it was shelved on; `None` when git did not say.
    pub branch: Option<String>,
    /// When: seconds since 1970-01-01 UTC.
    pub time: i64,
    pub state: ShelvedState,
}

/// A file of an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelvedFile {
    /// Of the repository.
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ShelvedKind,
    /// The commit its difference is of: the stash commit, or the one of its untracked files.
    pub commit: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelvedKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// It was not in git: shelved with `--include-untracked`.
    Untracked,
}

/// What the tab reads through: the plugin, or a test.
pub trait ShelfSource: Send + Sync {
    /// The entries, the newest first, then the ones that were dropped lately; `Ok(None)` without a repository.
    fn entries(&self) -> BoxFuture<'static, Result<Option<Vec<ShelvedEntry>>, String>>;

    /// The files of an entry.
    fn files(&self, id: &str) -> BoxFuture<'static, Result<Vec<ShelvedFile>, String>>;

    /// The path of the project of a path of the repository, for the folder a row shows; `None` outside the project.
    fn in_project(&self, path: &str) -> Option<String> {
        Some(path.to_owned())
    }

    /// Opens the difference of a file with the focus (G38).
    fn show_difference(&self, _key: &DiffKey) {}

    /// Whether Enter and a double click on a change open its file and not its difference (G38).
    fn opens_the_source(&self) -> bool {
        false
    }

    /// How long the lines of a message may be, for the tab Commit beside this one (G39).
    fn limits(&self) -> Limits {
        Limits::default()
    }
}

/// Without a repository: as the tests of the views that do not look at the shelf have it.
pub struct NoShelf;

impl ShelfSource for NoShelf {
    fn entries(&self) -> BoxFuture<'static, Result<Option<Vec<ShelvedEntry>>, String>> {
        Box::pin(async { Ok(None) })
    }

    fn files(&self, _: &str) -> BoxFuture<'static, Result<Vec<ShelvedFile>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// The source of the plugin.
pub(crate) struct GitShelf(pub(crate) Arc<Git>);

/// What the tab Shelf reads, as the plugin reads it: for the tests.
pub fn source(git: &Arc<Git>) -> Arc<dyn ShelfSource> {
    Arc::new(GitShelf(git.clone()))
}

impl ShelfSource for GitShelf {
    fn show_difference(&self, key: &DiffKey) {
        let _ = self.0.open_diff(key, true);
    }

    fn opens_the_source(&self) -> bool {
        self.0.changes_open_the_source()
    }

    fn limits(&self) -> Limits {
        self.0.limits()
    }

    fn entries(&self) -> BoxFuture<'static, Result<Option<Vec<ShelvedEntry>>, String>> {
        let git = self.0.clone();
        Box::pin(async move {
            let Some((opened, _)) = git.known_repository().await else {
                return Ok(None);
            };
            let kept = git.shelf_kept();
            let read = git
                .read
                .run(move |_| -> Read<Vec<ShelvedEntry>> {
                    let repository = opened.repository.to_thread_local();
                    let mut entries = entries(&repository)?;
                    for entry in &mut entries {
                        if kept.unshelved.contains(&entry.id) {
                            entry.state = ShelvedState::Unshelved;
                        }
                    }
                    // One that came back in a terminal is no deleted one, and git may have thrown another away.
                    let is_there = |id: &str| {
                        let id = gix::ObjectId::from_hex(id.as_bytes());
                        id.is_ok_and(|id| repository.find_commit(id).is_ok())
                    };
                    let deleted = kept.deleted.into_iter().map(|deleted| deleted.entry);
                    let deleted: Vec<ShelvedEntry> = deleted
                        .filter(|entry| entries.iter().all(|other| other.id != entry.id))
                        .filter(|entry| is_there(&entry.id))
                        .map(|entry| {
                            let (message, branch) = parse_message(&entry.message);
                            ShelvedEntry {
                                id: entry.id,
                                message,
                                branch,
                                time: entry.time,
                                state: ShelvedState::Deleted,
                            }
                        })
                        .collect();
                    entries.extend(deleted);
                    Ok(entries)
                })
                .await;
            match read {
                Ok(Ok(entries)) => Ok(Some(entries)),
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading the stash panicked".into()),
            }
        })
    }

    fn files(&self, id: &str) -> BoxFuture<'static, Result<Vec<ShelvedFile>, String>> {
        let git = self.0.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let Some((opened, _)) = git.known_repository().await else {
                return Err("the project is not in a repository".into());
            };
            let read = git
                .read
                .run(move |_| files(&opened.repository.to_thread_local(), &id))
                .await;
            match read {
                Ok(Ok(files)) => Ok(files),
                Ok(Err(error)) => Err(error.0),
                Err(worker::Gone) => Err("reading the stash panicked".into()),
            }
        })
    }

    fn in_project(&self, path: &str) -> Option<String> {
        match self.0.location() {
            Some(location) => location.in_project(path),
            None => Some(path.to_owned()),
        }
    }
}

/// The message and the branch of a line of the journal of the stash: `On main: message`, `WIP on main: 1a2b3c4 Fix`.
pub fn parse_message(line: &str) -> (String, Option<String>) {
    let (wip, rest) = match line.strip_prefix("WIP on ") {
        Some(rest) => (true, rest),
        None => match line.strip_prefix("On ") {
            Some(rest) => (false, rest),
            None => return (line.to_owned(), None),
        },
    };
    let Some((branch, message)) = rest.split_once(": ") else {
        return (line.to_owned(), None);
    };
    let branch = (branch != "(no branch)").then(|| branch.to_owned());
    let message = match wip {
        true => format!("WIP: {message}"),
        false => message.to_owned(),
    };
    (message, branch)
}

/// The entries of the stash, the newest first.
pub fn entries(repository: &gix::Repository) -> Read<Vec<ShelvedEntry>> {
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
        let (message, branch) = parse_message(&line.message.to_str_lossy());
        entries.push(ShelvedEntry {
            id: line.new_oid.to_string(),
            message,
            branch,
            time: line.signature.time.seconds,
            state: ShelvedState::Shelved,
        });
    }
    // A renamed entry and a restored one are the last ones in the journal, with the time they had.
    entries.sort_by_key(|entry| Reverse(entry.time));
    Ok(entries)
}

/// The files of the entry `id`: its changes of the tracked files against the commit it was made on, then its untracked
/// files.
pub fn files(repository: &gix::Repository, id: &str) -> Read<Vec<ShelvedFile>> {
    let object = gix::ObjectId::from_hex(id.as_bytes()).map_err(ReadError::of)?;
    let commit = repository.find_commit(object).map_err(ReadError::of)?;
    let parents: Vec<gix::ObjectId> = commit.parent_ids().map(|parent| parent.detach()).collect();
    let mut files: Vec<ShelvedFile> = changed_files(repository, &commit, parents.first().copied())?
        .into_iter()
        .map(|file| ShelvedFile {
            kind: match file.kind {
                ChangeKind::Added | ChangeKind::Copied => ShelvedKind::Added,
                ChangeKind::Modified => ShelvedKind::Modified,
                ChangeKind::Deleted => ShelvedKind::Deleted,
                ChangeKind::Renamed => ShelvedKind::Renamed,
            },
            path: file.path,
            old_path: file.old_path,
            commit: id.to_owned(),
        })
        .collect();
    // `--include-untracked` keeps the untracked files in a third parent, a commit without parents.
    if let Some(untracked) = parents.get(2) {
        let untracked_commit = repository.find_commit(*untracked).map_err(ReadError::of)?;
        let shelved = changed_files(repository, &untracked_commit, None)?;
        files.extend(shelved.into_iter().map(|file| ShelvedFile {
            path: file.path,
            old_path: None,
            kind: ShelvedKind::Untracked,
            commit: untracked.to_string(),
        }));
    }
    Ok(files)
}

/// The entry of the stash whose commit is `id`, or whose untracked files are in the commit `id`; `None` for another
/// commit. A few entries, a commit each: read when a tab of a difference asks for its list.
pub fn entry_of(repository: &gix::Repository, id: &str) -> Read<Option<String>> {
    for entry in entries(repository)? {
        if entry.id == id {
            return Ok(Some(entry.id));
        }
        let object = gix::ObjectId::from_hex(entry.id.as_bytes()).map_err(ReadError::of)?;
        let commit = repository.find_commit(object).map_err(ReadError::of)?;
        let untracked = commit.parent_ids().nth(2).map(|parent| parent.to_string());
        if untracked.as_deref() == Some(id) {
            return Ok(Some(entry.id));
        }
    }
    Ok(None)
}

/// The id of the row of a file of an entry.
pub fn file_row(id: &str, path: &str) -> String {
    format!("{id}:{path}")
}

/// The entry and the file a row names: `<id>` or `<id>:<path>`; the id of a commit has no `:`.
pub fn split_row(row: &str) -> (&str, Option<&str>) {
    match row.split_once(':') {
        Some((id, path)) => (id, Some(path)),
        None => (row, None),
    }
}

fn element(arguments: &[Argument]) -> Option<String> {
    let argument = arguments
        .iter()
        .find(|argument| argument.name == "element")?;
    match &argument.value {
        Value::Text(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

impl Git {
    /// Runs an action of the tab Shelf; `None` when it is not one.
    pub(crate) async fn shelf_command(
        &self,
        command: &str,
        arguments: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        if let Some(done) = self.more_shelf_command(command, arguments).await {
            return Some(done);
        }
        if ![UNSHELVE, UNSHELVE_AND_DROP, DROP_SHELVED, SHOW_SHELVED_DIFF].contains(&command) {
            return None;
        }
        if !self.repository_now().await {
            return Some(self.say("git.no-repository-commit-window"));
        }
        let Some(row) = element(arguments) else {
            return Some(self.say("git.no-shelved-selected"));
        };
        let (id, path) = split_row(&row);
        let id = id.to_owned();
        // A row of a file is about that file alone (GT-59).
        if let (UNSHELVE | UNSHELVE_AND_DROP, Some(path)) = (command, path) {
            return Some(self.enqueue(Operation::Shelf(ShelfOperation::UnshelveFile {
                id,
                path: path.to_owned(),
                drops: command == UNSHELVE_AND_DROP,
            })));
        }
        Some(match command {
            UNSHELVE => self.enqueue(Operation::Stash(StashOperation::Apply { id })),
            UNSHELVE_AND_DROP => self.enqueue(Operation::Stash(StashOperation::Pop { id })),
            DROP_SHELVED => self.ask_to_drop(id).await,
            _ => match path {
                Some(path) => self.show_shelved_diff(&id, path).await,
                None => self.say("git.no-shelved-file-selected"),
            },
        })
    }

    /// The difference of a shelved file against the commit it was shelved on, in a tab of the editor (decision 55).
    async fn show_shelved_diff(&self, id: &str, path: &str) -> Result<(), ApiError> {
        let files = GitShelf::files_now(self, id).await;
        let Some(file) = files.into_iter().find(|file| file.path == path) else {
            return self.say("git.stash-gone");
        };
        let key = DiffKey::in_commit(&file.commit, &file.path, file.old_path.clone());
        self.host.native_views.open(DIFF.into(), key.encode(), true)
    }
}

impl GitShelf {
    /// The files of an entry now, none when they cannot be read.
    async fn files_now(git: &Git, id: &str) -> Vec<ShelvedFile> {
        let Some(opened) = git.state().repository.clone() else {
            return Vec::new();
        };
        let id = id.to_owned();
        let read = git
            .read
            .run(move |_| files(&opened.repository.to_thread_local(), &id))
            .await;
        match read {
            Ok(Ok(files)) => files,
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-27: the message and the branch of an entry, from what git writes in the journal of the stash.
    #[test]
    fn ui27_the_message_and_the_branch_of_an_entry() {
        assert_eq!(
            parse_message("On main: Before the release"),
            ("Before the release".into(), Some("main".into()))
        );
        assert_eq!(
            parse_message("WIP on feature/a: 1a2b3c4 Fix the parser"),
            (
                "WIP: 1a2b3c4 Fix the parser".into(),
                Some("feature/a".into())
            )
        );
        assert_eq!(parse_message("On (no branch): x"), ("x".into(), None));
        assert_eq!(
            parse_message("something else"),
            ("something else".into(), None)
        );
        assert_eq!(split_row("abc"), ("abc", None));
        assert_eq!(
            split_row(&file_row("abc", "src/a:b.ts")),
            ("abc", Some("src/a:b.ts"))
        );
    }
}
