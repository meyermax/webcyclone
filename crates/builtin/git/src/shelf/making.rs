//! Entries of the stash that the plugin makes itself (G41, docs/decisions/0196). An entry is a commit: its tree is the
//! working tree, its first parent the commit it was made on, its second one the index, its third one the untracked files.
//! `git stash apply` takes every commit of this form, so a part of an entry comes back as a whole one does, with its merge
//! and its conflicts, and a copy of the changes is made without touching a file.
//!
//! The trees are put together in an index of our own, so that the one of the person stays as it is.

use std::path::PathBuf;

use super::{ShelvedFile, ShelvedKind};
use crate::{
    Git,
    failure::{Failure, Reason},
    operations::Operation,
    patch::{applying::Applying, parse::PatchedFile},
    run::{Access, GitRun},
};

/// In the directory of git, beside its index.
const INDEX: &str = "webcyclone-shelf.index";
/// The one of a preview, which may be made while an operation has the other.
const PREVIEW_INDEX: &str = "webcyclone-preview.index";
/// Who makes the commits of an entry where nobody says who they are: what `git stash` writes then.
const NOBODY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "git stash"),
    ("GIT_AUTHOR_EMAIL", "git@stash"),
    ("GIT_COMMITTER_NAME", "git stash"),
    ("GIT_COMMITTER_EMAIL", "git@stash"),
];

/// What is put into a tree.
enum Filling {
    /// Records of `git update-index -z --index-info`.
    Entries(Vec<u8>),
    /// The files of the working tree as they are now, by their paths in the repository.
    Files(Vec<u8>),
}

pub(super) fn nul_separated(paths: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
    }
    bytes
}

fn variable(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

/// The first line of what a run wrote: an id.
fn id_of(stdout: &[u8]) -> String {
    String::from_utf8_lossy(stdout).trim().to_owned()
}

impl Git {
    async fn tree_with(
        &self,
        operation: &Operation,
        start: Option<&str>,
        filling: Filling,
    ) -> Result<String, Failure> {
        let location = self
            .location()
            .ok_or_else(|| Failure::new(Reason::Other, "the project is not in a repository"))?;
        let index: PathBuf = location.git_dir.join(INDEX);
        let own = |run: GitRun| GitRun {
            environment: vec![
                variable("GIT_INDEX_FILE", &index.to_string_lossy()),
                variable("GIT_LITERAL_PATHSPECS", "1"),
            ],
            ..run
        };
        let start = ["read-tree", start.unwrap_or("--empty")];
        self.run_git_as(operation, own(GitRun::new(Access::Write, start)))
            .await?;
        let fill = match filling {
            Filling::Entries(entries) => {
                let update = ["update-index", "-z", "--index-info"];
                GitRun::new(Access::Write, update).with_input(entries)
            }
            Filling::Files(paths) => {
                let add = ["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"];
                GitRun::new(Access::Write, add).with_input(paths)
            }
        };
        if !fill.input.is_empty() {
            self.run_git_as(operation, own(fill)).await?;
        }
        let tree = GitRun::new(Access::Write, ["write-tree"]);
        let tree = self.run_git_as(operation, own(tree)).await?;
        Ok(id_of(&tree.stdout))
    }

    async fn commit_of_an_entry(
        &self,
        operation: &Operation,
        tree: &str,
        parents: &[&str],
        message: &str,
    ) -> Result<String, Failure> {
        let mut arguments = vec!["commit-tree", tree];
        for parent in parents {
            arguments.extend(["-p", parent]);
        }
        arguments.extend(["-F", "-"]);
        let run = GitRun {
            environment: NOBODY.map(|(name, value)| variable(name, value)).to_vec(),
            ..GitRun::new(Access::Write, arguments).with_input(message)
        };
        let made = self.run_git_as(operation, run).await?;
        Ok(id_of(&made.stdout))
    }

    /// The commit of an entry made on `base`, which nothing names yet.
    async fn make_an_entry(
        &self,
        operation: &Operation,
        base: &str,
        tree: &str,
        untracked: Option<&str>,
        message: &str,
    ) -> Result<String, Failure> {
        let tree_of_base = format!("{base}^{{tree}}");
        let index = self
            .commit_of_an_entry(operation, &tree_of_base, &[base], message)
            .await?;
        let untracked = match untracked {
            Some(tree) => Some(
                self.commit_of_an_entry(operation, tree, &[], message)
                    .await?,
            ),
            None => None,
        };
        let parents = [base, &index].into_iter();
        let parents: Vec<&str> = parents.chain(untracked.as_deref()).collect();
        self.commit_of_an_entry(operation, tree, &parents, message)
            .await
    }

    /// An entry with some files of another one only.
    pub(super) async fn part_of_an_entry(
        &self,
        operation: &Operation,
        id: &str,
        files: &[ShelvedFile],
        message: &str,
    ) -> Result<String, Failure> {
        let is_untracked = |file: &&ShelvedFile| file.kind == ShelvedKind::Untracked;
        let (untracked, tracked): (Vec<_>, Vec<_>) = files.iter().partition(is_untracked);
        let base = format!("{id}^1");
        let mut paths: Vec<String> = tracked.iter().map(|file| file.path.clone()).collect();
        // The old name of a renamed file goes with the new one.
        paths.extend(tracked.iter().filter_map(|file| file.old_path.clone()));
        let entries = self.entries_of(operation, id, &paths).await?;
        let tree = self
            .tree_with(operation, Some(&base), Filling::Entries(entries))
            .await?;
        let new = match untracked.first() {
            Some(first) => {
                let paths: Vec<String> = untracked.iter().map(|file| file.path.clone()).collect();
                let entries = self.entries_of(operation, &first.commit, &paths).await?;
                let tree = self.tree_with(operation, None, Filling::Entries(entries));
                Some(tree.await?)
            }
            None => None,
        };
        self.make_an_entry(operation, &base, &tree, new.as_deref(), message)
            .await
    }

    /// The files of a commit as `git update-index --index-info` takes them; one that is not there is taken away.
    async fn entries_of(
        &self,
        operation: &Operation,
        commit: &str,
        paths: &[String],
    ) -> Result<Vec<u8>, Failure> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let list = ["ls-tree", "-z", commit, "--"].map(str::to_owned);
        let run = GitRun {
            environment: vec![variable("GIT_LITERAL_PATHSPECS", "1")],
            ..GitRun::new(Access::Read, list.into_iter().chain(paths.iter().cloned()))
        };
        let mut entries = self.run_git_as(operation, run).await?.stdout;
        let there: Vec<String> = entries
            .split(|byte| *byte == 0)
            .filter_map(|record| {
                let record = String::from_utf8_lossy(record).into_owned();
                record.split_once('\t').map(|(_, path)| path.to_owned())
            })
            .collect();
        for path in paths.iter().filter(|path| !there.contains(path)) {
            entries.extend_from_slice(format!("0 {}\t{path}", "0".repeat(40)).as_bytes());
            entries.push(0);
        }
        Ok(entries)
    }

    /// The tree of HEAD with these files as the working tree has them, by their paths in the repository.
    pub(crate) async fn tree_of_files(
        &self,
        operation: &Operation,
        paths: &[String],
    ) -> Result<String, Failure> {
        let files = Filling::Files(nul_separated(paths));
        self.tree_with(operation, Some("HEAD"), files).await
    }

    /// The text of a file once git put a patch of it over `old`, in an index of our own. `Err`: its words.
    pub(crate) async fn patched(
        &self,
        applying: &Applying,
        file: &PatchedFile,
        old: Option<&str>,
    ) -> Result<String, String> {
        let target = self.target().ok_or("the project is not in a repository")?;
        let location = self
            .location()
            .ok_or("the project is not in a repository")?;
        let index = location.git_dir.join(PREVIEW_INDEX);
        let own = |run: GitRun| GitRun {
            environment: vec![variable("GIT_INDEX_FILE", &index.to_string_lossy())],
            ..run
        };
        let run = async |run: GitRun| {
            let ran = self.queue.run(&target, own(run)).await;
            ran.map_err(|failure| failure.text)
        };
        let (before, after) = file.paths(applying.strip(), applying.is_reversed());
        run(GitRun::new(Access::Write, ["read-tree", "--empty"])).await?;
        if let (Some(before), Some(old)) = (before, old) {
            let hash = ["hash-object", "-w", "--no-filters", "--stdin"];
            let hashed = run(GitRun::new(Access::Write, hash).with_input(old)).await?;
            let entry = format!("100644 {}\t{before}\0", id_of(&hashed.stdout));
            let update = ["update-index", "-z", "--index-info"];
            run(GitRun::new(Access::Write, update).with_input(entry)).await?;
        }
        let mut arguments = vec!["apply".to_owned(), "--cached".into()];
        arguments.push(format!("-p{}", applying.strip()));
        arguments.push("--whitespace=nowarn".into());
        arguments.extend(applying.is_reversed().then(|| "--reverse".to_owned()));
        arguments.push("-".into());
        run(GitRun::new(Access::Write, arguments).with_input(file.text.as_str())).await?;
        let Some(after) = after else {
            return Ok(String::new());
        };
        let shown = run(GitRun::new(Access::Read, ["show", &format!(":0:{after}")])).await?;
        Ok(String::from_utf8_lossy(&shown.stdout).into_owned())
    }

    /// An entry with a copy of these files of the working tree, by their paths in the repository.
    pub(super) async fn entry_of_the_files(
        &self,
        operation: &Operation,
        tracked: &[String],
        untracked: &[String],
        message: &str,
    ) -> Result<String, Failure> {
        let head = ["rev-parse", "--verify", "HEAD^{commit}"].map(str::to_owned);
        let head = self.run_git(operation, Access::Read, head.to_vec()).await?;
        let head = id_of(&head.stdout);
        let files = |paths: &[String]| Filling::Files(nul_separated(paths));
        let tree = self
            .tree_with(operation, Some(&head), files(tracked))
            .await?;
        let new = match untracked.is_empty() {
            true => None,
            false => Some(self.tree_with(operation, None, files(untracked)).await?),
        };
        self.make_an_entry(operation, &head, &tree, new.as_deref(), message)
            .await
    }

    /// Puts an entry into the stash, with the line git shows for it and the time it was made at.
    pub(super) async fn store_an_entry(
        &self,
        operation: &Operation,
        id: &str,
        line: &str,
        time: Option<i64>,
    ) -> Result<(), Failure> {
        let mut environment = NOBODY.map(|(name, value)| variable(name, value)).to_vec();
        if let Some(time) = time {
            environment.push(variable("GIT_COMMITTER_DATE", &format!("@{time} +0000")));
        }
        let store = ["stash", "store", "-m", line, id];
        let run = GitRun {
            environment,
            ..GitRun::new(Access::Write, store)
        };
        self.run_git_as(operation, run).await.map(drop)
    }
}
