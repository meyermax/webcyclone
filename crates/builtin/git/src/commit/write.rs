//! The commit of what is chosen (GIT-2), the one place where it is made: through a temporary index, so that
//! what the user put into the index in a terminal is neither lost nor committed without being chosen
//! (question 2 of docs/decisions/0050, as recommended there; the probe of step 1, way C, 1.5 of
//! `docs/plans/stage-3/report-step-1-git.md`). Why each step: `docs/decisions/0058-commit.md`.
//!
//! 1. The documents of the chosen files are saved (`documents.save`): git reads the disk, the user sees the
//!    documents.
//! 2. `user.name` and `user.email` are set: else git makes them up from the account and the host.
//! 3. The groups chosen of a file are read again in the form of the documents, as the tab showed them.
//! 4. In one turn of the writes of the repository, no other write of the plugin between:
//!    - `git update-index --force-write-index`: the real index is written as it is, which another `git` that
//!      holds `index.lock` refuses — then nothing is committed, as the last step would fail;
//!    - `GIT_INDEX_FILE=<git dir>/webcyclone-commit.index git read-tree HEAD` (`--empty` before the first
//!      commit);
//!    - `git add -A` of the chosen files in it: the filters, the line breaks and the bit of a program as git
//!      has them, a deletion and the old name of a rename too;
//!    - a file with some of its groups, or of their lines: its text in HEAD and on the disk in the form of git, the same
//!      groups there as in the tab, or the commit is refused for it; HEAD with what is chosen is written as an
//!      object (`hash-object --no-filters`) and put into the temporary index (`update-index --index-info`);
//!    - what is seldom meant to be in git is looked for in that index (`checks`, G40): nothing is committed then;
//!    - `git commit -F -` with the temporary index: the hooks run as in a terminal;
//!    - `git reset -q` of the committed paths in the real index: it gets what the new HEAD has there, so
//!      `git status` shows no change backwards; what the user put there of other files stays.
//! 5. While a merge, a rebase, a cherry-pick or a revert waits, git commits all of its index: the real index
//!    then, every change of the repository with the chosen untracked files, which ends the merge.
//!
//! A file still with the markers of a conflict is not committed in either case.

use std::{collections::BTreeSet, ops::Range};

use webcyclone_plugin_api::texts::Message;

use super::{
    Change, GroupKey, Kind, Plan, Planned, Resolved, checks::Finding, group_keys, resolve,
};
use crate::{
    Git,
    diff::{DiffKey, Difference, Side, Takes},
    failure::{Failure, Reason},
    repository::{Opened, Snapshot},
    run::{Access, GitRun, Output, Target, WriteTurn},
};

/// The temporary index of a commit, in the directory of git of the working tree: on the disk of the
/// repository, next to the index of git; the next commit writes it over.
pub const TEMPORARY_INDEX: &str = "webcyclone-commit.index";

/// What a commit made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Committed {
    /// The short id of the commit.
    pub commit: String,
    /// The first line of the message.
    pub subject: String,
    /// The real index could not be set to the new HEAD for the committed files: why.
    pub index_not_updated: Option<Failure>,
    /// The short id of a commit that came between the last check of HEAD and the commit, which is its parent
    /// then instead of the HEAD the commit was prepared on (review A, finding 8).
    pub over_another: Option<String>,
    /// For a file committed in part, by its path in the project: the keys of the groups of its difference against the new
    /// HEAD, which are what was left out (review C, finding 2).
    pub left: std::collections::BTreeMap<String, Vec<GroupKey>>,
}

/// A chosen file with some of its groups or of their lines, in the order of its groups as the tab read them.
struct Partly {
    change: Change,
    /// The groups of the difference in the form of the document: the lines on each side.
    groups: Vec<(Range<usize>, Range<usize>)>,
    takes: Vec<Takes>,
    /// The groups there will be against the new HEAD.
    left: Vec<GroupKey>,
}

/// A chosen file with some of its groups or of their lines left out, as it is now.
pub(super) struct Part {
    pub change: Change,
    difference: Difference,
    takes: Vec<Takes>,
}

impl Part {
    /// HEAD and what the commit has of the file.
    pub fn chosen(&self) -> Difference {
        let (old, new) = (self.difference.old(), self.difference.new_side());
        let committed = self.difference.partial(&self.takes);
        let committed = Side::bytes(new.path.clone(), new.label.clone(), &committed);
        Difference::new(old.clone(), committed)
    }
}

fn other(text: impl Into<String>) -> Failure {
    Failure::new(Reason::Other, text)
}

fn nul_separated(paths: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in paths {
        bytes.extend_from_slice(path.as_bytes());
        bytes.push(0);
    }
    bytes
}

/// The first line of a message that is not empty.
pub(crate) fn subject(message: &str) -> String {
    let line = message.lines().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or_default().to_owned()
}

impl Git {
    /// Makes the commit of the plan in the repository the window works with; the window says why not.
    pub(crate) async fn commit_plan(&self, plan: &Plan) -> Result<Committed, Failure> {
        let opened = self.state().repository.clone();
        let opened = opened.ok_or_else(|| other("the project is not in a repository"))?;
        let snapshot = self.snapshot();
        self.commit_plan_in(&opened, snapshot.as_ref(), plan).await
    }

    /// The same in one of the repositories of the project, as its last snapshot has it (G51).
    pub(super) async fn commit_plan_in(
        &self,
        opened: &Opened,
        snapshot: Option<&Snapshot>,
        plan: &Plan,
    ) -> Result<Committed, Failure> {
        let target = opened.target();
        if !self.host.project.is_trusted() {
            return Err(Failure::untrusted());
        }
        let program = self.queue.program().await?;
        if !program.version.is_enough() {
            let version = program.version.to_string();
            return Err(Failure::new(Reason::TooOld { version }, ""));
        }
        self.save_chosen(plan).await?;
        self.check_identity(&target).await?;
        self.check_resolved(plan).await?;
        let (whole, partly) = match plan.operation {
            Some(_) => (plan.files.clone(), Vec::new()),
            None => self.partly(plan).await?,
        };
        // An amend may change the message alone (UI-27).
        if whole.is_empty() && partly.is_empty() && plan.amend.is_none() {
            return Err(Failure::new(Reason::NothingChosen, ""));
        }
        // The parent of the commit an amend replaces: the amended one has it too.
        let amended_parent = match plan.amend {
            Some(_) => self.head_now(&target, "HEAD^").await.ok().flatten(),
            None => None,
        };
        let found = self.found_before(plan, snapshot).await;
        if plan.operation.is_some() && !found.is_empty() {
            return Err(refused_by_checks(found, plan));
        }
        let turn = self.queue.write_turn(&target).await;
        let in_index = opened.location.git_dir.join(TEMPORARY_INDEX);
        let in_index = in_index.to_string_lossy().into_owned();
        let (paths, parent) = match plan.operation {
            Some(_) => {
                let paths = self
                    .commit_in_operation(&turn, &target, plan, &whole)
                    .await?;
                (paths, None)
            }
            None => {
                // The commit is prepared on this HEAD, and made only on it (review A, finding 8); an amend replaces
                // the commit the window showed, and no other.
                let parent = self.head_now(&target, "HEAD").await?;
                if plan.amend.is_some() && parent != plan.amend {
                    return Err(Failure::new(Reason::HeadMoved, ""));
                }
                let paths = self
                    .commit_through(
                        &turn,
                        &target,
                        &in_index,
                        plan,
                        &whole,
                        &partly,
                        &parent,
                        &amended_parent,
                        found,
                    )
                    .await?;
                (paths, Some(parent))
            }
        };
        let head = self
            .queue
            .run(
                &target,
                GitRun::new(Access::Read, ["rev-parse", "--short", "HEAD"]),
            )
            .await;
        let commit = head
            .map(|head| String::from_utf8_lossy(&head.stdout).trim().to_owned())
            .unwrap_or_default();
        let over_another = match (&parent, &plan.amend) {
            // The parent of an amended commit is the one of the commit it replaced.
            (Some(_), Some(_)) => {
                let now = self.head_now(&target, "HEAD^").await.ok().flatten();
                match now != amended_parent {
                    true => Some(short_id(now.as_deref().unwrap_or("none"))),
                    false => None,
                }
            }
            (Some(parent), None) => {
                let now = self.head_now(&target, "HEAD^").await.ok().flatten();
                match now != *parent {
                    true => Some(short_id(now.as_deref().unwrap_or("none"))),
                    false => None,
                }
            }
            (None, _) => None,
        };
        // The real index gets what HEAD has now for the committed files and for every file the commit changed,
        // such as one a hook added (review A, finding 12); without the temporary index there is nothing to set.
        let index_not_updated = match (plan.operation, paths.is_empty() && plan.amend.is_none()) {
            (None, false) => {
                let mut paths: BTreeSet<String> = paths.into_iter().collect();
                // After an amend: what changed against the commit it replaced, not against its parent, whose files
                // the index has had all along.
                let changed = match (&plan.amend, &parent) {
                    (Some(_), Some(Some(replaced))) => {
                        self.changed_between(&target, replaced).await
                    }
                    _ => self.changed_by_head(&target).await,
                };
                if let Ok(changed) = changed {
                    paths.extend(changed);
                }
                let paths: Vec<String> = paths.into_iter().collect();
                // Nothing to set, as after an amend of the message alone: `git reset` without a path would take back
                // everything the person staged.
                let reset = match paths.is_empty() {
                    true => Ok(()),
                    false => self.reset_index(&turn, &target, &paths).await,
                };
                // Set: the mark goes; not set: it stays, and the next opening tries again.
                if reset.is_ok() {
                    self.unmark_commit(&turn, &target).await;
                }
                reset.err()
            }
            _ => None,
        };
        drop(turn);
        let left = partly.into_iter();
        let left = left.map(|partly| (partly.change.in_project, partly.left));
        Ok(Committed {
            commit,
            subject: subject(&plan.message),
            index_not_updated,
            over_another,
            left: left.collect(),
        })
    }

    /// The commit `revision` names now (`HEAD`, `HEAD^`); `None` when it names none, as before the first commit.
    pub(super) async fn head_now(
        &self,
        target: &Target,
        revision: &str,
    ) -> Result<Option<String>, Failure> {
        let verify = format!("{revision}^{{commit}}");
        let run = GitRun::new(
            Access::Read,
            ["rev-parse", "--verify", "-q", verify.as_str()],
        );
        match self.queue.run(target, run).await {
            Ok(output) => Ok(Some(
                String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            )),
            // `--verify -q` says 1 and nothing when there is no such commit.
            Err(failure) if failure.code == Some(1) => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    /// The paths that differ between `commit` and HEAD.
    async fn changed_between(&self, target: &Target, commit: &str) -> Result<Vec<String>, Failure> {
        let arguments = [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            commit,
            "HEAD",
        ];
        let output = self
            .queue
            .run(target, GitRun::new(Access::Read, arguments))
            .await?;
        Ok(records(&output.stdout).collect())
    }

    /// The paths the commit of HEAD changed against its first parent, every one of the first commit.
    async fn changed_by_head(&self, target: &Target) -> Result<Vec<String>, Failure> {
        let arguments = [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            "--no-commit-id",
            "--root",
            "HEAD",
        ];
        let output = self
            .queue
            .run(target, GitRun::new(Access::Read, arguments))
            .await?;
        Ok(records(&output.stdout).collect())
    }

    /// Saves the open documents of the chosen files, and of the files in a chosen directory of untracked files.
    async fn save_chosen(&self, plan: &Plan) -> Result<(), Failure> {
        let mut paths = Vec::new();
        let open = self.host.documents.open_documents();
        for planned in &plan.files {
            let path = &planned.change.in_project;
            match path.ends_with('/') {
                true => paths.extend(
                    open.iter()
                        .filter(|document| document.path.starts_with(path.as_str()))
                        .map(|document| document.path.clone()),
                ),
                false => paths.push(path.clone()),
            }
        }
        self.host
            .documents
            .save(paths)
            .await
            .map_err(|error| Failure::new(Reason::NotSaved, error.message))
    }

    /// `user.name` and `user.email` of the configuration: git would make them up from the account and the
    /// name of the host (`Your name and email address were configured automatically`).
    async fn check_identity(&self, target: &Target) -> Result<(), Failure> {
        let run = GitRun::new(
            Access::Read,
            ["config", "--get-regexp", r"^user\.(name|email)$"],
        );
        let output = match self.queue.run(target, run).await {
            Ok(output) => output,
            // `git config` says 1 when nothing matches.
            Err(failure) if failure.code == Some(1) => Output::default(),
            Err(failure) => return Err(failure),
        };
        let text = String::from_utf8_lossy(&output.stdout);
        let has = |key: &str| {
            text.lines().any(|line| {
                line.split_once(' ')
                    .is_some_and(|(name, value)| name == key && !value.trim().is_empty())
            })
        };
        match has("user.name") && has("user.email") {
            true => Ok(()),
            false => Err(Failure::new(Reason::NoIdentity, "")),
        }
    }

    /// A chosen file in a conflict is committed only without its markers, by the rule of Continue too
    /// (`crate::markers`, review A, findings 9 and 17).
    async fn check_resolved(&self, plan: &Plan) -> Result<(), Failure> {
        let conflicted: Vec<&Change> = plan
            .files
            .iter()
            .map(|planned| &planned.change)
            .filter(|change| change.kind == Kind::Conflicted)
            .collect();
        let paths: Vec<String> = conflicted
            .iter()
            .map(|change| change.path.clone())
            .collect();
        let with_markers = self.with_markers(&paths).await?;
        let unresolved: Vec<String> = conflicted
            .iter()
            .filter(|change| with_markers.contains(&change.path))
            .map(|change| change.in_project.clone())
            .collect();
        match unresolved.is_empty() {
            true => Ok(()),
            false => Err(Failure::new(Reason::Unresolved { files: unresolved }, "")),
        }
    }

    /// The files that go whole, and the ones with some of their groups left out, read again now. A file whose groups are all
    /// left out is in neither.
    pub(super) async fn chosen_parts(
        &self,
        files: &[Planned],
    ) -> Result<(Vec<Planned>, Vec<Part>), Failure> {
        let mut whole = Vec::new();
        let mut parts = Vec::new();
        let mut undecided = Vec::new();
        for planned in files {
            let has_choice = planned
                .before
                .iter()
                .any(|(_, state)| *state != Resolved::In);
            if !has_choice || !planned.change.has_groups() {
                whole.push(planned.clone());
                continue;
            }
            let key = DiffKey::for_commit(planned.change.in_project.clone());
            let sides = self.sides(&key).await.map_err(|problem| {
                other(format!(
                    "the difference of {} cannot be read: {problem:?}",
                    planned.change.in_project
                ))
            })?;
            let difference = Difference::new(sides.old, sides.new);
            // A group left out and edited since is still out (review A, finding 7), one that moved too (review C,
            // finding 2); one of a left-out group and a chosen one is not decided here (finding 9).
            let keys = group_keys(&difference);
            let resolved = resolve(&planned.before, &keys);
            if resolved.contains(&Resolved::Undecided) {
                undecided.push(planned.change.in_project.clone());
                continue;
            }
            let takes = resolved.into_iter().map(|state| match state {
                Resolved::In => Takes::All,
                Resolved::Part(left_out) => Takes::Without(left_out),
                Resolved::Out | Resolved::Undecided => Takes::Nothing,
            });
            let takes: Vec<Takes> = takes.collect();
            if takes.iter().all(|takes| *takes == Takes::All) {
                whole.push(planned.clone());
            } else if takes.iter().any(|takes| *takes != Takes::Nothing) {
                parts.push(Part {
                    change: planned.change.clone(),
                    difference,
                    takes,
                });
            }
        }
        if !undecided.is_empty() {
            return Err(Failure::new(Reason::GroupsChanged { files: undecided }, ""));
        }
        Ok((whole, parts))
    }

    /// See [`Git::chosen_parts`]: with the groups that are left of each part against the new HEAD.
    async fn partly(&self, plan: &Plan) -> Result<(Vec<Planned>, Vec<Partly>), Failure> {
        let (whole, parts) = self.chosen_parts(&plan.files).await?;
        let partly = parts.into_iter().map(|part| {
            let (old, new) = (part.difference.old(), part.difference.new_side());
            let committed = part.difference.partial(&part.takes);
            let committed = Side::bytes(old.path.clone(), old.label.clone(), &committed);
            let left = group_keys(&Difference::new(committed, new.clone()));
            let groups = part.difference.groups().iter();
            Partly {
                groups: groups
                    .map(|group| (group.old.clone(), group.new.clone()))
                    .collect(),
                change: part.change,
                takes: part.takes,
                left,
            }
        });
        Ok((whole, partly.collect()))
    }

    /// The commit through the temporary index, on `parent`, the commit HEAD named when the turn began (`None`
    /// before the first commit); the paths it took, for the real index.
    #[allow(clippy::too_many_arguments)]
    async fn commit_through(
        &self,
        turn: &WriteTurn,
        target: &Target,
        in_index: &str,
        plan: &Plan,
        whole: &[Planned],
        partly: &[Partly],
        parent: &Option<String>,
        amended_parent: &Option<String>,
        mut found: Vec<Finding>,
    ) -> Result<Vec<String>, Failure> {
        let temporary = |run: GitRun| GitRun {
            environment: vec![
                ("GIT_INDEX_FILE".into(), in_index.to_owned()),
                ("GIT_LITERAL_PATHSPECS".into(), "1".into()),
            ],
            ..run
        };
        // Another git holds the real index: the commit would be made, and the index not set to it after.
        let free = GitRun::new(Access::Write, ["update-index", "--force-write-index"]);
        self.queue.run_in_turn(turn, target, free).await?;
        let read_tree = match parent {
            None => vec!["read-tree", "--empty"],
            Some(parent) => vec!["read-tree", parent.as_str()],
        };
        let run = temporary(GitRun::new(Access::Write, read_tree));
        self.queue.run_in_turn(turn, target, run).await?;
        let mut paths: Vec<String> = whole
            .iter()
            .flat_map(|planned| planned.change.paths())
            .collect();
        paths.extend(partly.iter().flat_map(|partly| partly.change.paths()));
        // An amend of the message alone adds nothing.
        if !paths.is_empty() {
            let add = ["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"];
            let run = temporary(GitRun::new(Access::Write, add).with_input(nul_separated(&paths)));
            self.queue.run_in_turn(turn, target, run).await?;
        }
        if !partly.is_empty() {
            self.put_partly(turn, target, &temporary, partly, parent)
                .await?;
        }
        if !plan.without.is_empty() {
            self.leave_out(turn, target, &temporary, plan, amended_parent)
                .await?;
        }
        // The index is the commit now: what git would keep is seen in it (G40).
        let in_the_index = self
            .found_in_the_index(turn, target, &temporary, plan, &paths, parent)
            .await?;
        found.extend(in_the_index);
        if !found.is_empty() {
            return Err(refused_by_checks(found, plan));
        }
        // A commit made meanwhile, as in a terminal, would be undone by this one, whose files are of `parent`.
        // `git commit` itself refuses when HEAD moves after it read it.
        if self.head_now(target, "HEAD").await? != *parent {
            return Err(Failure::new(Reason::HeadMoved, ""));
        }
        // Cut after `git commit` and before the real index is set, the commit would leave the index of before it:
        // the mark says so to the next opening of the repository (review C, finding 1; `crate::repair`). A mark of
        // an earlier commit whose index was not set is not replaced before that index is set.
        self.repair_before_a_commit(turn, target).await?;
        self.mark_commit(turn, target, parent).await?;
        let commit = GitRun::new(Access::Write, plan.arguments()).with_input(plan.message.clone());
        if let Err(failure) = self
            .queue
            .run_in_turn(turn, target, temporary(commit))
            .await
        {
            // A hook that failed after the commit was made still leaves a commit whose index is to be set.
            if self.head_now(target, "HEAD").await.ok().as_ref() == Some(parent) {
                self.unmark_commit(turn, target).await;
            }
            return Err(failure);
        }
        self.mark_committed(turn, target).await;
        Ok(paths)
    }

    /// The files of the last commit that its amend does not take, into the temporary index as they were before it (GT-47).
    async fn leave_out(
        &self,
        turn: &WriteTurn,
        target: &Target,
        temporary: &(dyn Fn(GitRun) -> GitRun + Sync),
        plan: &Plan,
        before: &Option<String>,
    ) -> Result<(), Failure> {
        let list = ["--pathspec-from-file=-", "--pathspec-file-nul"].map(str::to_owned);
        let mut arguments: Vec<String> = match before {
            Some(before) => ["restore", "--staged"]
                .map(str::to_owned)
                .into_iter()
                .chain([format!("--source={before}")])
                .collect(),
            // The first commit: nothing was there before it.
            None => ["rm", "--cached", "-q"].map(str::to_owned).to_vec(),
        };
        arguments.extend(list);
        let run = GitRun::new(Access::Write, arguments).with_input(nul_separated(&plan.without));
        self.queue.run_in_turn(turn, target, temporary(run)).await?;
        Ok(())
    }

    /// HEAD with the chosen groups of each file, into the temporary index, in the form of git.
    async fn put_partly(
        &self,
        turn: &WriteTurn,
        target: &Target,
        temporary: &(dyn Fn(GitRun) -> GitRun + Sync),
        partly: &[Partly],
        parent: &Option<String>,
    ) -> Result<(), Failure> {
        let new_paths: Vec<String> = partly
            .iter()
            .map(|partly| partly.change.path.clone())
            .collect();
        let mut listing = vec!["ls-files".to_owned(), "-s".into(), "-z".into(), "--".into()];
        listing.extend(new_paths.iter().cloned());
        let run = temporary(GitRun::new(Access::Read, listing));
        let listed = self.queue.run(target, run).await?;
        // `<mode> <id> <stage>\t<path>`.
        let new: Vec<(String, String, String)> = records(&listed.stdout)
            .filter_map(|record| {
                let (head, path) = record.split_once('\t')?;
                let mut head = head.split(' ');
                let (mode, id) = (head.next()?.to_owned(), head.next()?.to_owned());
                Some((path.to_owned(), mode, id))
            })
            .collect();
        let old_paths: Vec<String> = partly
            .iter()
            .map(|partly| match &partly.change.kind {
                Kind::Renamed { from } => from.clone(),
                _ => partly.change.path.clone(),
            })
            .collect();
        // `<mode> <type> <id>\t<path>`.
        let old: Vec<(String, String)> = match parent {
            None => Vec::new(),
            Some(parent) => {
                let mut listing = vec![
                    "ls-tree".to_owned(),
                    "-z".into(),
                    parent.clone(),
                    "--".into(),
                ];
                listing.extend(old_paths.iter().cloned());
                let run = GitRun {
                    environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
                    ..GitRun::new(Access::Read, listing)
                };
                let listed = self.queue.run(target, run).await?;
                records(&listed.stdout)
                    .filter_map(|record| {
                        let (head, path) = record.split_once('\t')?;
                        Some((path.to_owned(), head.split(' ').nth(2)?.to_owned()))
                    })
                    .collect()
            }
        };
        let mut entries = Vec::new();
        let mut not_alone = Vec::new();
        for ((partly, new_path), old_path) in partly.iter().zip(&new_paths).zip(&old_paths) {
            let Some((_, mode, new_id)) = new.iter().find(|(path, ..)| path == new_path) else {
                return Err(other(format!("{new_path} is not in the temporary index")));
            };
            let old_id = old
                .iter()
                .find(|(path, _)| path == old_path)
                .map(|(_, id)| id);
            let old_bytes = match old_id {
                Some(id) => self.blob(target, id).await?,
                None => Vec::new(),
            };
            let new_bytes = self.blob(target, new_id).await?;
            let label = || Message::new("diff.side.head");
            let in_git = Difference::new(
                Side::bytes(old_path.clone(), label(), &old_bytes),
                Side::bytes(new_path.clone(), label(), &new_bytes),
            );
            let same_groups = in_git
                .groups()
                .iter()
                .map(|group| (group.old.clone(), group.new.clone()))
                .eq(partly.groups.iter().cloned());
            if !same_groups || in_git.is_binary() {
                not_alone.push(partly.change.in_project.clone());
                continue;
            }
            let bytes = in_git.partial(&partly.takes);
            let hash = GitRun::new(
                Access::Write,
                ["hash-object", "-w", "--no-filters", "--stdin"],
            )
            .with_input(bytes);
            let hashed = self.queue.run_in_turn(turn, target, hash).await?;
            let id = String::from_utf8_lossy(&hashed.stdout).trim().to_owned();
            entries.extend_from_slice(format!("{mode} {id}\t{new_path}").as_bytes());
            entries.push(0);
        }
        if !not_alone.is_empty() {
            return Err(Failure::new(
                Reason::PartialNotPossible { files: not_alone },
                "",
            ));
        }
        let update =
            GitRun::new(Access::Write, ["update-index", "-z", "--index-info"]).with_input(entries);
        self.queue
            .run_in_turn(turn, target, temporary(update))
            .await?;
        Ok(())
    }

    /// The bytes of an object of the repository, as git stores them.
    pub(super) async fn blob(&self, target: &Target, id: &str) -> Result<Vec<u8>, Failure> {
        let run = GitRun::new(Access::Read, ["cat-file", "blob", id]);
        Ok(self.queue.run(target, run).await?.stdout)
    }

    /// While an operation waits: every change of the repository and the chosen untracked files into the real
    /// index, and the commit of all of it, which ends a merge, a cherry-pick or a revert.
    async fn commit_in_operation(
        &self,
        turn: &WriteTurn,
        target: &Target,
        plan: &Plan,
        whole: &[Planned],
    ) -> Result<Vec<String>, Failure> {
        let mut paths: BTreeSet<String> = plan
            .changes
            .iter()
            .filter(|change| change.kind != Kind::Untracked)
            .flat_map(Change::paths)
            .collect();
        paths.extend(whole.iter().flat_map(|planned| planned.change.paths()));
        let paths: Vec<String> = paths.into_iter().collect();
        let add = GitRun {
            environment: vec![("GIT_LITERAL_PATHSPECS".into(), "1".into())],
            ..GitRun::new(
                Access::Write,
                ["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"],
            )
            .with_input(nul_separated(&paths))
        };
        self.queue.run_in_turn(turn, target, add).await?;
        let commit = GitRun::new(Access::Write, plan.arguments()).with_input(plan.message.clone());
        self.queue.run_in_turn(turn, target, commit).await?;
        Ok(Vec::new())
    }

    /// The real index gets the entries of HEAD for the committed paths. Tried three times: another `git` may
    /// hold the index for a moment.
    async fn reset_index(
        &self,
        turn: &WriteTurn,
        target: &Target,
        paths: &[String],
    ) -> Result<(), Failure> {
        let mut last = None;
        for attempt in 0..3 {
            if attempt > 0 {
                self.host.background.sleep(200).await;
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
                .with_input(nul_separated(paths))
            };
            match self.queue.run_in_turn(turn, target, reset).await {
                Ok(_) => return Ok(()),
                Err(failure) => last = Some(failure),
            }
        }
        Err(last.unwrap_or_else(|| other("the index was not updated")))
    }
}

/// Nothing is committed for what the checks found, until the person says so (G40).
pub(super) fn refused_by_checks(found: Vec<Finding>, plan: &Plan) -> Failure {
    let push = plan.push;
    Failure::new(Reason::Checks { found, push }, "")
}

/// The short form of a full id, as `git rev-parse --short` writes it at least.
fn short_id(id: &str) -> String {
    id.chars().take(7).collect()
}

/// The records of an output of `-z`.
fn records(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    bytes
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .map(|record| String::from_utf8_lossy(record).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIT-2: the subject of a commit is its first line that is not empty.
    #[test]
    fn git2_the_subject_is_the_first_line() {
        assert_eq!(subject("\n  Fix the parser \n\nwhy\n"), "Fix the parser");
        assert_eq!(subject(""), "");
    }
}
