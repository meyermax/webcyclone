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
//! Nothing is deleted from the disk: the reference deletes an added file when the person ticks it in its question, which
//! is a decision of its own (a question to the owner in the report of the step).

use super::{Change, Kind};
use crate::{
    Git,
    operations::{Operation, Told},
    run::{Access, GitRun},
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
    pub(crate) async fn roll_back(&self, operation: &Operation, paths: &[String]) -> Option<Told> {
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
            let mut arguments = vec!["restore", "--source=HEAD", "--staged"];
            if worktree {
                arguments.push("--worktree");
            }
            arguments.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
            let mut input = Vec::new();
            for path in &paths {
                input.extend_from_slice(path.as_bytes());
                input.push(0);
            }
            let run = GitRun {
                environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                ..GitRun::new(Access::Write, arguments).with_input(input)
            };
            if let Err(failure) = self.run_git_as(operation, run).await {
                return Some(self.failed(&failure, operation));
            }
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
