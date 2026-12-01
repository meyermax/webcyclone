//! The index after a commit of the window Commit that was cut between `git commit` and the setting of the real
//! index (review C of stage 3, finding 1; `docs/decisions/0064`).
//!
//! The commit of the window goes through a temporary index (`crate::commit::write`); after `git commit` the real
//! index gets what the new HEAD has for the committed paths. Cut in between — the project closed and the user did
//! not wait, the limit of the wait, the system ended the application — the real index keeps the files as they were
//! before the commit, `git status` shows them changed back (`MM`), and the next `git commit` in a terminal would
//! undo the commit of the window. So the commit leaves a mark in the repository before `git commit` — the root
//! reference [`MARKER`], at the commit it is made on (the empty tree before the first commit) — and takes it away
//! once the index is set. A mark that is there when the plugin opens the repository is such a cut commit: the
//! entries of the index that still have what they had before it, on the paths it changed and nothing changed
//! since, are set to HEAD, and the user is told. The state is read from the repository, not from the memory of
//! a process, so a restart finds it.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    Git,
    failure::Failure,
    operations::{Operation, Told},
    run::{Access, GitRun, Output, Target, WriteTurn},
};

/// The mark of a commit of the window that has not set the real index yet: a root reference of the working
/// tree (`.git/WEBCYCLONE_COMMIT_HEAD`, as `ORIG_HEAD`), which `git log --all` and the lists of branches do not
/// show.
pub const MARKER: &str = "WEBCYCLONE_COMMIT_HEAD";

/// The commit the window made, once `git commit` made it: the repair takes it, not a guess. Without it — cut
/// between `git commit` and this mark — the commit of the window is the first one after [`MARKER`] on the line of
/// first parents of HEAD, which a commit of another branch that starts at the same commit may also be (the look
/// of step 12 at the review C).
pub const COMMITTED: &str = "WEBCYCLONE_COMMITTED_HEAD";

/// An entry of a tree or of the index: its mode and its object.
type Entry = (String, String);

impl Git {
    /// Before `git commit` of the temporary index: the mark, at `parent`, the commit HEAD named when the commit
    /// began, or the empty tree before the first commit.
    pub(crate) async fn mark_commit(
        &self,
        turn: &WriteTurn,
        target: &Target,
        parent: &Option<String>,
    ) -> Result<(), Failure> {
        let at = match parent {
            Some(parent) => parent.clone(),
            None => {
                let empty = GitRun::new(
                    Access::Write,
                    ["hash-object", "-w", "-t", "tree", "--stdin"],
                );
                let output = self.queue.run_in_turn(turn, target, empty).await?;
                text(&output)
            }
        };
        // A commit of an earlier mark that was taken away by hand is not this one.
        let earlier = GitRun::new(Access::Write, ["update-ref", "-d", COMMITTED]);
        let _ = self.queue.run_in_turn(turn, target, earlier).await;
        let mark = GitRun::new(Access::Write, ["update-ref", MARKER, at.as_str()]);
        self.queue.run_in_turn(turn, target, mark).await.map(drop)
    }

    /// After `git commit` made the commit of the window: which commit it is, for the repair. Not written, the
    /// repair finds it as before.
    pub(crate) async fn mark_committed(&self, turn: &WriteTurn, target: &Target) {
        let mark = GitRun::new(Access::Write, ["update-ref", COMMITTED, "HEAD"]);
        let _ = self.queue.run_in_turn(turn, target, mark).await;
    }

    /// The real index is set, or the commit was not made: the marks go.
    pub(crate) async fn unmark_commit(&self, turn: &WriteTurn, target: &Target) {
        for mark in [COMMITTED, MARKER] {
            let unmark = GitRun::new(Access::Write, ["update-ref", "-d", mark]);
            let _ = self.queue.run_in_turn(turn, target, unmark).await;
        }
    }

    /// Whether a commit of the window left its mark: read when the repository is opened.
    pub(crate) fn has_commit_mark(repository: &gix::Repository) -> bool {
        repository
            .try_find_reference(MARKER)
            .ok()
            .flatten()
            .is_some()
    }

    /// The operation that sets the index after a cut commit ([`Operation::RepairIndex`]); what to tell.
    pub(crate) async fn repair_index(&self, operation: &Operation) -> Option<Told> {
        let target = self.target()?;
        let turn = self.queue.write_turn(&target).await;
        let told = self.repair_in_turn(&turn, &target).await;
        drop(turn);
        match told {
            Ok(told) => told,
            Err(failure) => Some(self.failed(&failure, operation)),
        }
    }

    /// Before a commit of the window sets its own mark: a mark that is there already is of a commit of the window
    /// whose real index was not set in this session — the index was held, or the user stopped the commit after
    /// `git commit` — so that index is set first. Replaced by the new mark, it would be forgotten and stay as it
    /// was before that commit (the look of step 12 at the review C).
    pub(crate) async fn repair_before_a_commit(
        &self,
        turn: &WriteTurn,
        target: &Target,
    ) -> Result<(), Failure> {
        if let Some(told) = self.repair_in_turn(turn, target).await? {
            self.tell(told);
        }
        Ok(())
    }

    async fn repair_in_turn(
        &self,
        turn: &WriteTurn,
        target: &Target,
    ) -> Result<Option<Told>, Failure> {
        let read = |arguments: Vec<String>| GitRun::new(Access::Read, arguments);
        let Some(mark) = self.object(target, &format!("{MARKER}^{{object}}")).await? else {
            return Ok(None);
        };
        let kind = self
            .queue
            .run(target, read(strings(&["cat-file", "-t", mark.as_str()])))
            .await?;
        let before_the_first = text(&kind) == "tree";
        let Some(head) = self.object(target, "HEAD^{commit}").await? else {
            // Nothing was committed: no index to set.
            self.unmark_commit(turn, target).await;
            return Ok(None);
        };
        if !before_the_first && head == mark {
            self.unmark_commit(turn, target).await;
            return Ok(None);
        }
        // The commit of the window: the one it marked; it is under HEAD, or the branch changed since.
        let committed = self
            .object(target, &format!("{COMMITTED}^{{commit}}"))
            .await?;
        if let Some(committed) = &committed
            && !self.is_under_head(target, committed).await?
        {
            self.unmark_commit(turn, target).await;
            return Ok(Some(Told::new("git.index-not-checked")));
        }
        // Cut before it was marked: the first one after the mark on the line of first parents of HEAD.
        let line = match before_the_first {
            true => strings(&["rev-list", "--first-parent", "HEAD"]),
            false => strings(&[
                "rev-list",
                "--first-parent",
                "--ancestry-path",
                &format!("{mark}..HEAD"),
            ]),
        };
        let listed = self.queue.run(target, read(line)).await;
        let commits = listed.map(|output| text(&output)).unwrap_or_default();
        let Some(window) = committed.or_else(|| commits.lines().last().map(str::to_owned)) else {
            // The commit of the mark is not below HEAD any more (another branch, a rebase): nothing to compare.
            self.unmark_commit(turn, target).await;
            return Ok(Some(Told::new("git.index-not-checked")));
        };
        let mut changed = vec![
            "diff-tree".to_owned(),
            "-r".into(),
            "-z".into(),
            "--no-renames".into(),
        ];
        match before_the_first {
            true => changed.push("--root".into()),
            false => changed.push(mark.clone()),
        }
        changed.push(window.clone());
        let changed = self.queue.run(target, read(changed)).await?;
        let changed = raw_entries(&changed.stdout);
        // Paths that changed again after the commit of the window: their index is the user's.
        let later: BTreeSet<String> = match head == window {
            true => BTreeSet::new(),
            false => {
                let arguments = strings(&[
                    "diff-tree",
                    "-r",
                    "-z",
                    "--no-renames",
                    "--name-only",
                    &window,
                    "HEAD",
                ]);
                let output = self.queue.run(target, read(arguments)).await?;
                records(&output.stdout).map(str::to_owned).collect()
            }
        };
        let index = self
            .queue
            .run(target, read(strings(&["ls-files", "-s", "-z"])))
            .await?;
        let index = index_entries(&index.stdout);
        let stale: Vec<String> = changed
            .into_iter()
            .filter(|(path, _)| !later.contains(path))
            .filter(|(path, (old, _))| index.get(path) == old.as_ref())
            .map(|(path, _)| path)
            .collect();
        if !stale.is_empty() {
            let mut input = Vec::new();
            for path in &stale {
                input.extend_from_slice(path.as_bytes());
                input.push(0);
            }
            let reset = GitRun {
                environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                ..GitRun::new(
                    Access::Write,
                    [
                        "reset",
                        "-q",
                        "--pathspec-from-file=-",
                        "--pathspec-file-nul",
                    ],
                )
                .with_input(input)
            };
            self.queue.run_in_turn(turn, target, reset).await?;
        }
        self.unmark_commit(turn, target).await;
        Ok((!stale.is_empty()).then(|| {
            let short = window.chars().take(7).collect::<String>();
            Told::new("git.index-repaired")
                .with("commit", short)
                .with("files", stale.join(", "))
        }))
    }

    /// Whether `commit` is HEAD or under it.
    async fn is_under_head(&self, target: &Target, commit: &str) -> Result<bool, Failure> {
        let run = GitRun::new(
            Access::Read,
            ["merge-base", "--is-ancestor", commit, "HEAD"],
        );
        match self.queue.run(target, run).await {
            Ok(_) => Ok(true),
            // `--is-ancestor` says 1 when it is not.
            Err(failure) if failure.code == Some(1) => Ok(false),
            Err(failure) => Err(failure),
        }
    }

    /// The full id `revision` names now; `None` when it names nothing.
    async fn object(&self, target: &Target, revision: &str) -> Result<Option<String>, Failure> {
        let run = GitRun::new(Access::Read, ["rev-parse", "--verify", "-q", revision]);
        match self.queue.run(target, run).await {
            Ok(output) => Ok(Some(text(&output))),
            // `--verify -q` says 1 and nothing when there is no such object.
            Err(failure) if failure.code == Some(1) => Ok(None),
            Err(failure) => Err(failure),
        }
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// The records of an output of `-z`.
fn records(bytes: &[u8]) -> impl Iterator<Item = &str> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .filter_map(|record| std::str::from_utf8(record).ok())
}

/// `git diff-tree -r -z --no-renames` with its raw output: by path, the entry before (none for an added file) and
/// after (none for a deleted one).
fn raw_entries(bytes: &[u8]) -> BTreeMap<String, (Option<Entry>, Option<Entry>)> {
    let mut entries = BTreeMap::new();
    let mut records = records(bytes);
    while let Some(meta) = records.next() {
        let Some(meta) = meta.strip_prefix(':') else {
            // The id of the commit `--root` writes first.
            continue;
        };
        let Some(path) = records.next() else {
            break;
        };
        let fields: Vec<&str> = meta.split(' ').collect();
        let [old_mode, new_mode, old_id, new_id, _status] = fields[..] else {
            continue;
        };
        let entry =
            |mode: &str, id: &str| (mode != "000000").then(|| (mode.to_owned(), id.to_owned()));
        entries.insert(
            path.to_owned(),
            (entry(old_mode, old_id), entry(new_mode, new_id)),
        );
    }
    entries
}

/// `git ls-files -s -z`: the entries of stage 0 by path; a path in a conflict has none.
fn index_entries(bytes: &[u8]) -> BTreeMap<String, Entry> {
    let mut entries = BTreeMap::new();
    let mut conflicted = BTreeSet::new();
    for record in records(bytes) {
        let Some((head, path)) = record.split_once('\t') else {
            continue;
        };
        let fields: Vec<&str> = head.split(' ').collect();
        let [mode, id, stage] = fields[..] else {
            continue;
        };
        match stage {
            "0" => {
                entries.insert(path.to_owned(), (mode.to_owned(), id.to_owned()));
            }
            _ => {
                conflicted.insert(path.to_owned());
            }
        }
    }
    entries.retain(|path, _| !conflicted.contains(path));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-2: the raw records of `git diff-tree -z` and of `git ls-files -s -z` are read by path.
    #[test]
    fn git2_the_records_of_a_tree_and_of_the_index_are_read() {
        let raw =
            b"abc123\x00:100644 100644 1111 2222 M\x00a.txt\x00:000000 100644 0000 3333 A\x00new.txt\x00\
                    :100644 000000 4444 0000 D\x00gone.txt\x00";
        let entries = raw_entries(raw);
        let entry = |mode: &str, id: &str| Some((mode.to_owned(), id.to_owned()));
        assert_eq!(
            entries.get("a.txt"),
            Some(&(entry("100644", "1111"), entry("100644", "2222")))
        );
        assert_eq!(
            entries.get("new.txt"),
            Some(&(None, entry("100644", "3333")))
        );
        assert_eq!(
            entries.get("gone.txt"),
            Some(&(entry("100644", "4444"), None))
        );
        let index = index_entries(
            b"100644 1111 0\ta.txt\x00100644 5555 1\tb.txt\x00100644 6666 2\tb.txt\x00",
        );
        assert_eq!(
            index.get("a.txt"),
            Some(&("100644".to_owned(), "1111".to_owned()))
        );
        assert_eq!(index.get("b.txt"), None, "in a conflict");
    }
}
