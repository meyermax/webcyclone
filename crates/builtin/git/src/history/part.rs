//! Cherry-Pick Selected Changes and Revert Selected Changes (G43, GT-114, docs/decisions/0197): what a commit did to some
//! of its files is done in the working tree, or taken back there. `git diff-tree` makes the patch and `git apply` puts it
//! on the files; it does all of it or nothing. No commit is made and the index stays: the person sees usual changes.

use webcyclone_plugin_api::{diagnostics::Severity, manifest::Contribution, texts::Message};

use super::{COMMIT, Step, command, pick::Pick, shown};
use crate::{
    Git,
    failure::Failure,
    log::Combined,
    operations::{Operation, Told},
    run::{Access, GitRun},
};

pub const TAKE_FILES: &str = "git.log-files-cherry-pick";
pub const REVERT_FILES: &str = "git.log-files-revert";
/// The commands of the selected files, or of the ones in the selected folder: the view gives them the files.
pub const OF_FILES: [&str; 2] = [TAKE_FILES, REVERT_FILES];

/// The tree of the files of the commit has the focus.
const IN_THE_FILES: &str = "tool-window == git.log && git-log-files";

pub(super) fn contributions() -> Vec<Contribution> {
    let action = |id: &str, title: &str| command(id, title, Some(IN_THE_FILES), &[]);
    vec![
        action(TAKE_FILES, "commands.log-files-cherry-pick"),
        action(REVERT_FILES, "commands.log-files-revert"),
    ]
}

pub(super) const NOTIFICATIONS: [(&str, &str, Severity); 5] = [
    (
        "git.changes-taken",
        "outcomes.changes-taken",
        Severity::Information,
    ),
    (
        "git.changes-reverted",
        "outcomes.changes-reverted",
        Severity::Information,
    ),
    (
        "git.no-changes-to-apply",
        "outcomes.no-changes-to-apply",
        Severity::Information,
    ),
    (
        "git.changes-do-not-apply",
        "outcomes.changes-do-not-apply",
        Severity::Warning,
    ),
    (
        "git.changes-of-one-commit",
        "outcomes.changes-of-one-commit",
        Severity::Warning,
    ),
];

/// What a commit did to some files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub commit: String,
    /// The parent it is compared with; `None`: the first one, or nothing for the first commit.
    pub parent: Option<String>,
    /// From the root of the repository, the names before a rename too.
    pub paths: Vec<String>,
    /// How many files the person chose.
    pub count: usize,
}

impl Part {
    /// The files of one commit against one parent; `None` when they are of several.
    fn of(files: &[Combined]) -> Option<Self> {
        let first = files.first()?;
        let is_same = |it: &Combined| {
            it.oldest == it.newest && it.newest == first.newest && it.parent == first.parent
        };
        if !files.iter().all(is_same) {
            return None;
        }
        let paths = files.iter().flat_map(|combined| {
            let file = &combined.file;
            [Some(file.path.clone()), file.old_path.clone()]
        });
        Some(Self {
            commit: first.newest.to_string(),
            parent: first.parent.map(|parent| parent.to_string()),
            paths: paths.flatten().collect(),
            count: files.len(),
        })
    }
}

impl Git {
    /// Runs a command of [`OF_FILES`] with the files that the view has selected.
    pub(crate) async fn change_files(&self, command: &str, files: &[Combined]) {
        let commits = files.iter().map(|file| file.newest.to_string());
        let commits: Vec<String> = commits.collect();
        if !matches!(self.work_with_the_one_with(&commits).await, Ok(true)) {
            return;
        }
        let pick = match command {
            TAKE_FILES => Pick::Take,
            _ => Pick::Revert,
        };
        let told = match Part::of(files) {
            Some(part) => self.step(Step::PickFiles { pick, part }),
            None if files.is_empty() => Ok(()),
            None => self.say("git.changes-of-one-commit"),
        };
        // The person is told by the operation itself.
        let _ = told;
    }

    /// The operation: the patch of the files goes on the working tree.
    pub(super) async fn pick_files(
        &self,
        operation: &Operation,
        pick: Pick,
        part: &Part,
    ) -> Result<Told, Failure> {
        let patch = self.patch_of(part).await?;
        if patch.is_empty() {
            return Ok(Told::new("git.no-changes-to-apply").with(COMMIT, shown(&part.commit)));
        }
        let mut arguments = vec!["apply", "--whitespace=nowarn"];
        if pick == Pick::Revert {
            arguments.push("--reverse");
        }
        arguments.push("-");
        let run = GitRun::new(Access::Write, arguments).with_input(patch);
        let outcome = |id: &'static str| {
            Told::new(id)
                .with(COMMIT, shown(&part.commit))
                .with("count", part.count.to_string())
        };
        match self.run_git_as(operation, run).await {
            Ok(_) => Ok(outcome(match pick {
                Pick::Take => "git.changes-taken",
                Pick::Revert => "git.changes-reverted",
            })),
            // The files are not as they were around the changes, or the change is there already.
            Err(failure) if failure.code.is_some() => {
                let reason = failure.text.lines().next().unwrap_or_default();
                let reason = reason.trim_start_matches("error: ").to_owned();
                Ok(outcome("git.changes-do-not-apply").with("reason", reason))
            }
            Err(failure) => Err(failure),
        }
    }

    async fn patch_of(&self, part: &Part) -> Result<Vec<u8>, Failure> {
        let parent = match &part.parent {
            Some(parent) => Some(parent.clone()),
            None => self.first_parent(&part.commit).await,
        };
        let mut arguments = vec!["diff-tree", "-p", "--binary", "--full-index", "-M"];
        match &parent {
            Some(parent) => arguments.push(parent),
            None => arguments.extend(["--root", "--no-commit-id"]),
        }
        arguments.extend([part.commit.as_str(), "--"]);
        arguments.extend(part.paths.iter().map(String::as_str));
        self.read_git(&arguments).await
    }

    async fn first_parent(&self, commit: &str) -> Option<String> {
        self.commit_named(format!("{commit}^")).await
    }
}

/// What the status item says meanwhile.
pub(super) fn progress(pick: Pick) -> Message {
    Message::new(match pick {
        Pick::Take => "progress.take-changes",
        Pick::Revert => "progress.revert-changes",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{ChangeKind, ChangedFile, ObjectId};

    /// G43, GT-114: the files are of one commit and against one parent; a renamed one has both of its names in the patch.
    #[test]
    fn g43_gt114_the_files_of_one_commit() {
        let id = |byte: u8| ObjectId::from_bytes_or_panic(&[byte; 20]);
        let file = |path: &str, old_path: Option<&str>, oldest, newest, parent| Combined {
            file: ChangedFile {
                kind: ChangeKind::Modified,
                path: path.into(),
                old_path: old_path.map(str::to_owned),
            },
            oldest: id(oldest),
            newest: id(newest),
            parent,
        };
        let a = file("a", None, 1, 1, None);
        let b = file("b", Some("old"), 1, 1, None);
        let part = Part::of(&[a.clone(), b]).unwrap();
        assert_eq!(part.commit, id(1).to_string());
        assert_eq!((part.parent, part.count), (None, 2));
        assert_eq!(part.paths, ["a", "b", "old"]);
        let against = file("a", None, 1, 1, Some(id(7)));
        let parent = Part::of(std::slice::from_ref(&against)).unwrap().parent;
        assert_eq!(parent, Some(id(7).to_string()));
        assert_eq!(
            Part::of(&[a.clone(), against]),
            None,
            "against another parent"
        );
        assert_eq!(Part::of(&[a.clone(), file("c", None, 2, 2, None)]), None);
        assert_eq!(Part::of(&[a, file("c", None, 1, 2, None)]), None);
        assert_eq!(Part::of(&[]), None);
    }
}
