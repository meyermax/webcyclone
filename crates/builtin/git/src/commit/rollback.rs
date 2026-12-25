//! Rollback of the window Commit (UI-27, docs/decisions/0153): the changes of the files under the selected row go back
//! to what HEAD has, after the person confirmed (`git.confirm-rollback`), as an operation of the queue: one at a time,
//! the open documents saved first (`Operation::changes_the_work_tree`), the outcome told.
//!
//! | The change | What git does | The file on the disk |
//! | --- | --- | --- |
//! | modified, deleted, in a conflict; the old name of a rename | `git restore --source=HEAD --staged --worktree` | as in HEAD |
//! | added; the new name of a rename | `git restore --source=HEAD --staged`: out of the index | stays, untracked |
//! | untracked | nothing: it is not in git | stays |
//!
//! Git deletes nothing from the disk. An added file goes to the Trash when the person asked for it where the files of the
//! rollback are chosen (`super::choosing`, G38).

use super::{Change, Kind};
use crate::{
    Git,
    files::run_about,
    operations::{Operation, Told},
};

/// The paths of the repository git takes back for these changes: with the files on the disk, and in the index only.
pub(crate) fn rollback_paths(changes: &[Change]) -> (Vec<String>, Vec<String>) {
    let (mut both, mut index_only) = (Vec::new(), Vec::new());
    for change in changes {
        match &change.kind {
            Kind::Modified | Kind::Deleted | Kind::Conflicted => both.push(change.path.clone()),
            Kind::Renamed { from } => {
                both.push(from.clone());
                index_only.push(change.path.clone());
            }
            Kind::Added => index_only.push(change.path.clone()),
            Kind::Untracked => {}
        }
    }
    (both, index_only)
}

impl Git {
    /// The operation: the changes of the files of the project `paths` that are tracked now go back to HEAD.
    pub(crate) async fn roll_back(
        &self,
        operation: &Operation,
        paths: &[String],
        deletes_added: bool,
    ) -> Option<Told> {
        let changes: Vec<Change> = {
            let state = self.commit.lock();
            let tree = state.tree.clone().unwrap_or_default();
            let changes = paths.iter().filter_map(|path| tree.change(path).cloned());
            changes.collect()
        };
        let (both, index_only) = rollback_paths(&changes);
        if both.is_empty() && index_only.is_empty() {
            return Some(Told::new("git.nothing-to-roll-back"));
        }
        for (paths, worktree) in [(both, true), (index_only, false)] {
            if paths.is_empty() {
                continue;
            }
            let restore = ["restore", "--source=HEAD", "--staged"].into_iter();
            let run = run_about(restore.chain(worktree.then_some("--worktree")), &paths);
            if let Err(failure) = self.run_git_as(operation, run).await {
                return Some(self.failed(&failure, operation));
            }
        }
        if deletes_added && let Err(error) = self.delete_the_added(&changes) {
            let files = Told::new("git.added-not-deleted");
            return Some(files.with("reason", error.message));
        }
        let files: Vec<&str> = changes
            .iter()
            .map(|change| change.in_project.as_str())
            .collect();
        Some(
            Told::new("git.rolled-back")
                .with("count", files.len().to_string())
                .with("files", files.join(", ")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: Kind) -> Change {
        Change {
            path: path.into(),
            in_project: path.into(),
            kind,
        }
    }

    /// UI-27: a rollback takes back the files of HEAD with their contents, and only takes an added file or the new name
    /// of a rename out of the index; it leaves an untracked file alone.
    #[test]
    fn ui27_a_rollback_deletes_no_file() {
        let changes = [
            change("m.ts", Kind::Modified),
            change("d.ts", Kind::Deleted),
            change("c.ts", Kind::Conflicted),
            change("a.ts", Kind::Added),
            change(
                "new.ts",
                Kind::Renamed {
                    from: "old.ts".into(),
                },
            ),
            change("u.ts", Kind::Untracked),
        ];
        let (both, index_only) = rollback_paths(&changes);
        assert_eq!(both, ["m.ts", "d.ts", "c.ts", "old.ts"]);
        assert_eq!(index_only, ["a.ts", "new.ts"]);
    }
}
