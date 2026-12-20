//! The list a tab of a difference goes through file by file, and Jump to Source (UI-28, decision 62 of
//! `docs/plans/stage-6b.md`, docs/decisions/0154).
//!
//! The list is the one the difference was opened from, found by what the tab compares:
//!
//! | The tab | Opened from | Its list |
//! | --- | --- | --- |
//! | [`DiffKey::for_commit`] | the window Commit | the files of the window, in its order with every folder open |
//! | [`DiffKey::in_commit`] | the files of a commit of the log | the files of the commit, by their paths |
//! | [`DiffKey::against_working`] | Show Diff with Working Tree of the tree of the branches | the files that differ, as `git diff` names them |
//! | [`DiffKey::working`], [`DiffKey::staged`] | Show Diff of an editor, of the window Project | none: one file |

use std::collections::BTreeSet;

use webcyclone_plugin_api::{commands::Argument, errors::ApiError};

use super::{DiffKey, Difference, Problem, Revision};
use crate::{
    Git,
    commit::{Commit, RowKind},
    worker,
};

/// The command of the core that opens a file of the project in the editor at a place.
const OPEN_FILE: &str = "editor.open-file";

/// The files of the window Commit in the order it shows them with every folder open: the changes of the repository,
/// then the files git does not track. A directory of untracked files has no difference of its own.
pub(crate) fn commit_window_files(commit: &Commit) -> Vec<DiffKey> {
    let state = commit.lock();
    let Some(tree) = state.tree.clone() else {
        return Vec::new();
    };
    let rows = tree.rows(&state.choice, state.is_locked(), &BTreeSet::new());
    let changes = tree.changes();
    rows.rows
        .iter()
        .filter_map(|row| match row.what {
            RowKind::File { change } => changes.get(change),
            _ => None,
        })
        .filter(|change| !change.in_project.ends_with('/'))
        .map(|change| DiffKey::for_commit(change.in_project.clone()))
        .collect()
}

impl Git {
    /// The list of the tab of `key` (`DiffSource::files`); `None` for a difference of one file, or a list that cannot
    /// be read.
    pub(crate) async fn diff_files(&self, key: &DiffKey) -> Option<Vec<DiffKey>> {
        if key.for_commit {
            return Some(commit_window_files(&self.commit));
        }
        match (&key.old, &key.new) {
            (Revision::ParentOf(parent), Revision::Commit(id)) if parent == id => {
                self.files_of_commit(id).await
            }
            (Revision::Commit(id), Revision::WorkingTree) => {
                let files = self.files_differing_from(id).await.ok()?;
                let keys = files
                    .into_iter()
                    .map(|(_, path)| DiffKey::against_working(id, path));
                Some(keys.collect())
            }
            _ => None,
        }
    }

    /// The files a commit changed, as the panel of the commit of the log reads them.
    async fn files_of_commit(&self, id: &str) -> Option<Vec<DiffKey>> {
        let (opened, _) = self.known_repository().await?;
        let commit = gix::ObjectId::from_hex(id.as_bytes()).ok()?;
        let read = self
            .read
            .run(move |_| {
                crate::log::details::details(&opened.repository.to_thread_local(), commit)
            })
            .await;
        let details = match read {
            Ok(Ok(details)) => details,
            Ok(Err(_)) | Err(worker::Gone) => return None,
        };
        let keys = details
            .files
            .iter()
            .map(|file| DiffKey::in_commit(id, file.path.as_str(), file.old_path.clone()));
        Some(keys.collect())
    }

    /// Jump to Source: the working file of `key` in the editor at `line` of the new side, from zero; for a new side
    /// that is a revision, at the line of the working file that is there now.
    pub(crate) async fn jump_to_source(&self, key: &DiffKey, line: usize) -> Result<(), ApiError> {
        let (path, line) = match key.is_working() {
            true => (key.path.clone(), line),
            false => {
                let location = self
                    .location()
                    .ok_or_else(|| not_there(key, "no repository"))?;
                let path = location
                    .in_project(&key.path)
                    .ok_or_else(|| not_there(key, "the file is outside of the project"))?;
                let to_working = key.to_the_working_tree(path.clone());
                let sides = self.sides(&to_working).await.map_err(|problem| {
                    let why = match problem {
                        Problem::Unreadable(reason) => reason,
                        other => format!("{other:?}"),
                    };
                    not_there(key, &why)
                })?;
                if sides.new.is_absent() {
                    return Err(not_there(key, "the file is not in the working tree"));
                }
                let difference = Difference::new(sides.old, sides.new);
                (path, difference.line_on_new(line))
            }
        };
        let line = i64::try_from(line).unwrap_or(i64::MAX);
        let arguments = vec![
            Argument::new("path", path),
            Argument::new("line", line),
            Argument::new("character", 0_i64),
        ];
        self.host.commands.execute(OPEN_FILE.into(), arguments)
    }
}

/// Jump to Source found no working file.
fn not_there(key: &DiffKey, why: &str) -> ApiError {
    ApiError {
        code: "git.no-working-file".into(),
        place: format!("plugin git, Jump to Source of {}", key.path),
        message: why.to_owned(),
        expected: "a file of the project in the working tree".into(),
        fix: "open the file from the window Project if it is there".into(),
        source: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::{Change, Kind};

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: path.into(),
            in_project: path.into(),
            kind,
        }
    }

    /// UI-28: the list of a tab of the window Commit is the files of the window in its order with every folder open —
    /// the changes of the repository, folders first, then the untracked files — also the ones of a folder the user
    /// collapsed; a directory of untracked files is not in it.
    #[test]
    fn ui28_the_list_of_the_window_commit() {
        let commit = Commit::new();
        commit.set_changes(vec![
            change("z.ts", Kind::Modified),
            change("src/b.ts", Kind::Added),
            change("src/a.ts", Kind::Deleted),
            change("new.txt", Kind::Untracked),
            change("cache/", Kind::Untracked),
        ]);
        commit.set_expanded("directory:section:changes:src", false);
        let paths: Vec<String> = commit_window_files(&commit)
            .into_iter()
            .map(|key| key.encode())
            .collect();
        assert_eq!(
            paths,
            [
                "commit HEAD WORKING src/a.ts",
                "commit HEAD WORKING src/b.ts",
                "commit HEAD WORKING z.ts",
                "commit HEAD WORKING new.txt",
            ]
        );
        assert!(commit_window_files(&Commit::new()).is_empty());
    }
}
