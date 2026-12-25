//! Why a run of the system `git` failed, as a type the steps of Commit, the branches and the network act on
//! (GIT-2, GIT-4, GIT-5, GIT-7, AG-6); the words of `git` are kept for the user to read. The texts are the
//! ones of `git` with `LC_ALL=C` (`run`), as the probe recorded them: `docs/plans/stage-3/evidence/
//! step-1-git-writes.md`, table 1.5 of `docs/plans/stage-3/report-step-1-git.md`.
//!
//! Adapted in part from OpenIDEA (https://github.com/l0ng-ai/openidea, commit
//! 5006e1934da26a991b6369120aef39681755a997), `crates/ide-vcs/src/cli.rs` (`failure`: the `CONFLICT` lines of
//! the standard output next to the errors; `is_progress_line`) and `crates/ide-vcs/src/write.rs`
//! (`listed_files`, `overwritten_files`, `refused_untracked`, `branch_of_other_worktree`), Copyright 2026
//! OpenIDEA contributors, licensed under the Apache License, Version 2.0. Changed: the kinds of failures are a
//! type of their own instead of four kinds by words of the message; the lists are parsed into the reasons.

use webcyclone_plugin_api::texts::{Message, MessageArgument};

use crate::progress;

/// Why `git` did not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// There is no `git` at the path of the setting `git.path`, nor at the known places and in `PATH`.
    NoGit,
    /// The `git` that was found is older than [`crate::program::MINIMUM`].
    TooOld { version: String },
    /// A write or the network in a project that is not trusted (SEC-2): no hook of the project runs.
    Untrusted,
    /// Another `git` holds a lock, such as `index.lock`: the path of the lock.
    Locked { lock: String },
    /// `nothing to commit`, `no changes added to commit`.
    NothingToCommit,
    /// The message of the commit is empty.
    EmptyMessage,
    /// A hook of the repository refused, such as `pre-commit`, `commit-msg` or `pre-push`; its words are the
    /// text.
    HookRejected,
    /// The merge, the rebase, the cherry-pick, the `stash apply` or the pull stopped with conflicts in these
    /// files.
    Conflict { files: Vec<String> },
    /// Changes of these files would be lost by a checkout or a merge.
    LocalChanges { files: Vec<String> },
    /// These untracked files would be lost by a checkout or a merge.
    UntrackedFiles { files: Vec<String> },
    /// The index has unresolved conflicts: commit and continue are not possible yet.
    Unmerged,
    /// A rebase or a pull with rebase needs the changes committed or stashed first.
    UnstagedChanges,
    /// `git branch -d` of a branch that is not merged.
    NotFullyMerged { branch: String },
    /// The branch is checked out in a working tree, this one or another.
    BranchInWorktree { branch: String, worktree: String },
    /// The branch or the tag is there already.
    AlreadyExists,
    /// A pull when the branch and its upstream have both moved and nothing says how to join them, or a
    /// fast-forward that is not possible.
    Diverged,
    /// The remote has commits the branch does not have: fetch first.
    FetchFirst,
    /// The branch is behind the remote one: not a fast-forward.
    NonFastForward,
    /// The remote refused the update, such as its `pre-receive` hook.
    RemoteRejected,
    /// No access: authentication failed or was not possible without a question (docs/decisions/0049: the
    /// application asks for no password).
    NoAccess,
    /// There is no repository at the address.
    RepositoryNotFound,
    /// The host does not answer or is not found.
    Unreachable,
    /// A path or a revision that `git` does not know.
    UnknownPath,
    /// The run was cancelled.
    Cancelled,
    /// The service `processes` could not start `git`.
    CannotStart,
    /// More output than the plugin keeps.
    TooMuchOutput,
    // The refusals of a commit of the window Commit (step 6 of stage 3, docs/decisions/0058).
    /// `user.name` or `user.email` is not set: git would not say who made the commit.
    NoIdentity,
    /// Nothing is chosen for the commit.
    NothingChosen,
    /// These files still have the markers of a conflict.
    Unresolved { files: Vec<String> },
    /// The chosen groups of these files cannot be committed alone: in git the file is not what the editor
    /// shows, by its line breaks or its filters.
    PartialNotPossible { files: Vec<String> },
    /// A document of a chosen file could not be saved before the commit.
    NotSaved,
    /// HEAD moved while the commit was prepared, as by a commit in a terminal: nothing was committed, so the
    /// commit does not undo that one (review A, finding 8).
    HeadMoved,
    /// A group the user left out and a group he chose of these files became one group by an edit: the window does
    /// not decide for him, the user chooses the groups again (review C, finding 9).
    GroupsChanged { files: Vec<String> },
    /// Amend is on, and there is no commit to replace now: the branch has none yet, or a merge waits (UI-27).
    NothingToAmend,
    /// The checks before a commit found something (G40); `push`: it was to be pushed.
    Checks {
        found: Vec<crate::commit::checks::Finding>,
        push: bool,
    },
    /// Anything else: the text says what.
    Other,
}

/// A run of `git` that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub reason: Reason,
    /// The words of `git` for the user, without the lines of progress; empty when there are none.
    pub text: String,
    /// The exit code; `None` when there was no process or it was killed.
    pub code: Option<i32>,
}

impl Reason {
    /// The key of its text in the resources of the plugin: `failures.<reason>`.
    pub fn key(&self) -> &'static str {
        match self {
            Self::NoGit => "failures.no-git",
            Self::TooOld { .. } => "failures.too-old",
            Self::Untrusted => "failures.untrusted",
            Self::Locked { .. } => "failures.locked",
            Self::NothingToCommit => "failures.nothing-to-commit",
            Self::EmptyMessage => "failures.empty-message",
            Self::HookRejected => "failures.hook-rejected",
            Self::Conflict { .. } => "failures.conflict",
            Self::LocalChanges { .. } => "failures.local-changes",
            Self::UntrackedFiles { .. } => "failures.untracked-files",
            Self::Unmerged => "failures.unmerged",
            Self::UnstagedChanges => "failures.unstaged-changes",
            Self::NotFullyMerged { .. } => "failures.not-fully-merged",
            Self::BranchInWorktree { .. } => "failures.branch-in-worktree",
            Self::AlreadyExists => "failures.already-exists",
            Self::Diverged => "failures.diverged",
            Self::FetchFirst => "failures.fetch-first",
            Self::NonFastForward => "failures.non-fast-forward",
            Self::RemoteRejected => "failures.remote-rejected",
            Self::NoAccess => "failures.no-access",
            Self::RepositoryNotFound => "failures.repository-not-found",
            Self::Unreachable => "failures.unreachable",
            Self::UnknownPath => "failures.unknown-path",
            Self::Cancelled => "failures.cancelled",
            Self::CannotStart => "failures.cannot-start",
            Self::TooMuchOutput => "failures.too-much-output",
            Self::NoIdentity => "failures.no-identity",
            Self::NothingChosen => "failures.nothing-chosen",
            Self::Unresolved { .. } => "failures.unresolved",
            Self::PartialNotPossible { .. } => "failures.partial-not-possible",
            Self::NotSaved => "failures.not-saved",
            Self::HeadMoved => "failures.head-moved",
            Self::GroupsChanged { .. } => "failures.groups-changed",
            Self::NothingToAmend => "failures.nothing-to-amend",
            Self::Checks { .. } => "failures.checks",
            Self::Other => "failures.other",
        }
    }
}

/// The keys of [`Reason::key`], for the tests of the resources.
#[cfg(test)]
pub(crate) const ALL_KEYS: [&str; 36] = [
    "failures.no-git",
    "failures.too-old",
    "failures.untrusted",
    "failures.locked",
    "failures.nothing-to-commit",
    "failures.empty-message",
    "failures.hook-rejected",
    "failures.conflict",
    "failures.local-changes",
    "failures.untracked-files",
    "failures.unmerged",
    "failures.unstaged-changes",
    "failures.not-fully-merged",
    "failures.branch-in-worktree",
    "failures.already-exists",
    "failures.diverged",
    "failures.fetch-first",
    "failures.non-fast-forward",
    "failures.remote-rejected",
    "failures.no-access",
    "failures.repository-not-found",
    "failures.unreachable",
    "failures.unknown-path",
    "failures.cancelled",
    "failures.cannot-start",
    "failures.too-much-output",
    "failures.no-identity",
    "failures.nothing-chosen",
    "failures.unresolved",
    "failures.partial-not-possible",
    "failures.not-saved",
    "failures.head-moved",
    "failures.groups-changed",
    "failures.nothing-to-amend",
    "failures.checks",
    "failures.other",
];

impl Failure {
    /// What the user reads (QA-4): the text of the reason from the resources, with its data, such as the files
    /// of a conflict; the words of `git` are [`Failure::text`], shown with it.
    pub fn message(&self) -> Message {
        let argument = |name: &str, value: String| MessageArgument {
            name: name.into(),
            value,
        };
        let files = |files: &[String]| argument("files", files.join(", "));
        let arguments = match &self.reason {
            Reason::TooOld { version } => vec![
                argument("version", version.clone()),
                argument("minimum", crate::program::MINIMUM.to_string()),
            ],
            Reason::Locked { lock } => vec![argument("lock", lock.clone())],
            Reason::Conflict { files: conflicted } => vec![files(conflicted)],
            Reason::LocalChanges { files: changed } => vec![files(changed)],
            Reason::UntrackedFiles { files: untracked } => vec![files(untracked)],
            Reason::Unresolved { files: unresolved } => vec![files(unresolved)],
            Reason::PartialNotPossible { files: whole } => vec![files(whole)],
            Reason::GroupsChanged { files: changed } => vec![files(changed)],
            Reason::Checks { found, .. } => vec![argument("count", found.len().to_string())],
            Reason::NotFullyMerged { branch } => vec![argument("branch", branch.clone())],
            Reason::BranchInWorktree { branch, worktree } => vec![
                argument("branch", branch.clone()),
                argument("worktree", worktree.clone()),
            ],
            _ => Vec::new(),
        };
        Message {
            key: self.reason.key().into(),
            arguments,
        }
    }

    /// A write or the network in a project that is not trusted (SEC-2).
    pub(crate) fn untrusted() -> Self {
        Self::new(Reason::Untrusted, "")
    }

    pub(crate) fn new(reason: Reason, text: impl Into<String>) -> Self {
        Self {
            reason,
            text: text.into(),
            code: None,
        }
    }

    /// Why `git <arguments>` ended with `code`, from what it wrote.
    pub(crate) fn of_run(
        arguments: &[String],
        code: Option<i32>,
        stdout: &[u8],
        stderr: &[u8],
    ) -> Self {
        let stdout = String::from_utf8_lossy(stdout);
        let stderr = String::from_utf8_lossy(stderr);
        Self {
            reason: reason(subcommand(arguments), &stdout, &stderr),
            text: text(&stdout, &stderr),
            code,
        }
    }
}

/// The subcommand of `git`: the first argument that is not an option or the value of `-c`.
fn subcommand(arguments: &[String]) -> &str {
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        if argument == "-c" {
            arguments.next();
        } else if !argument.starts_with('-') {
            return argument;
        }
    }
    ""
}

/// What the user reads: the conflicts of the standard output, its line about an autostash and the error output without its progress;
/// the standard output when there is no error output, as for `nothing to commit`.
fn text(stdout: &str, stderr: &str) -> String {
    let errors: Vec<&str> = stderr
        .split(['\n', '\r'])
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && progress::Progress::parse(line).is_none())
        .collect();
    // That git put the changes away says that they come back (`crate::smart`).
    let conflicts = stdout
        .lines()
        .filter(|line| line.starts_with("CONFLICT") || line.starts_with(crate::smart::AUTOSTASHED));
    let lines: Vec<&str> = conflicts.chain(errors.iter().copied()).collect();
    match lines.is_empty() {
        true => stdout.trim().to_owned(),
        false => lines.join("\n"),
    }
}

fn reason(subcommand: &str, stdout: &str, stderr: &str) -> Reason {
    let both = || stdout.lines().chain(stderr.lines());
    let has = |words: &str| stderr.contains(words) || stdout.contains(words);
    if let Some(lock) = lock(stderr) {
        return Reason::Locked { lock };
    }
    let conflicts: Vec<String> = stdout.lines().filter_map(conflicted_file).collect();
    if !conflicts.is_empty() {
        return Reason::Conflict { files: conflicts };
    }
    if let Some(files) = listed_files(
        stderr,
        "local changes to the following files would be overwritten",
    ) {
        return Reason::LocalChanges { files };
    }
    // The words of `git reset --keep`.
    if let Some(file) = between(stderr, "error: Entry '", "' not uptodate") {
        return Reason::LocalChanges { files: vec![file] };
    }
    if let Some(files) = listed_files(stderr, "untracked working tree files would be") {
        return Reason::UntrackedFiles { files };
    }
    if let Some((branch, worktree)) = branch_in_worktree(stderr) {
        return Reason::BranchInWorktree { branch, worktree };
    }
    if let Some(branch) = between(stderr, "error: the branch '", "' is not fully merged") {
        return Reason::NotFullyMerged { branch };
    }
    if has("Committing is not possible because you have unmerged files")
        || has("you need to resolve your current index first")
        || has("Exiting because of an unresolved conflict")
        || has("because you have unmerged files")
    {
        return Reason::Unmerged;
    }
    // The second one is of a cherry-pick and a revert when something is staged.
    if has("You have unstaged changes") || has("local changes would be overwritten by") {
        return Reason::UnstagedChanges;
    }
    if has("Need to specify how to reconcile divergent branches")
        || has("Not possible to fast-forward")
    {
        return Reason::Diverged;
    }
    if has("Aborting commit due to empty commit message") {
        return Reason::EmptyMessage;
    }
    // A commit of a user who did not say who they are (step 6).
    if has("Author identity unknown")
        || has("Committer identity unknown")
        || has("unable to auto-detect email address")
        || has("empty ident name")
        || has("no email was given and auto-detection is disabled")
        || has("no name was given and auto-detection is disabled")
    {
        return Reason::NoIdentity;
    }
    if both().any(|line| {
        line.starts_with("nothing to commit")
            || line.starts_with("no changes added to commit")
            || line.starts_with("nothing added to commit")
    }) {
        return Reason::NothingToCommit;
    }
    // A repository of the remote that may not be written, such as a directory without the rights: before the
    // refused reference, which says only `unpacker error`.
    if has("unable to create temporary object directory")
        || has("insufficient permission for adding an object")
    {
        return Reason::NoAccess;
    }
    if let Some(reason) = refused_push(stdout, stderr) {
        return reason;
    }
    if has("Permission denied")
        || has("Authentication failed")
        || has("could not read Username")
        || has("could not read Password")
        || has("terminal prompts disabled")
        || has("unable to read askpass response")
        || has("Host key verification failed")
        || has("The requested URL returned error: 403")
        || has("The requested URL returned error: 401")
    {
        return Reason::NoAccess;
    }
    if has("Could not resolve hostname")
        || has("Could not resolve host")
        || has("Connection refused")
        || has("Connection timed out")
        || has("Operation timed out")
        || has("Network is unreachable")
        || has("Failed to connect to")
    {
        return Reason::Unreachable;
    }
    if has("does not appear to be a git repository")
        || has("Repository not found")
        || has("The requested URL returned error: 404")
    {
        return Reason::RepositoryNotFound;
    }
    if has("already exists") {
        return Reason::AlreadyExists;
    }
    if has("did not match any file(s) known to git")
        || has("unknown revision or path not in the working tree")
        || has("bad revision '")
        || has("ambiguous argument '")
        || has("invalid reference:")
        || has("not a valid object name")
    {
        return Reason::UnknownPath;
    }
    // A hook writes what it likes and git adds nothing: a commit that failed for none of its own reasons
    // above was refused by `pre-commit` or `commit-msg`; a push without a refused reference, by `pre-push`.
    if subcommand == "commit" || (subcommand == "push" && has("failed to push some refs")) {
        return Reason::HookRejected;
    }
    Reason::Other
}

/// The lock another `git` holds: `fatal: Unable to create '<path>.lock': File exists.`
fn lock(stderr: &str) -> Option<String> {
    let line = stderr
        .lines()
        .find(|line| line.contains("': File exists."))?;
    let (_, path) = line.split_once("Unable to create '")?;
    let path = path.strip_suffix("': File exists.")?;
    path.ends_with(".lock").then(|| path.to_owned())
}

/// The file of a line `CONFLICT (content): Merge conflict in a.txt`, `CONFLICT (modify/delete): a.txt deleted
/// in …`, `CONFLICT (add/add): Merge conflict in b.txt`, `CONFLICT (rename/delete): a.txt renamed to …`.
fn conflicted_file(line: &str) -> Option<String> {
    let rest = line.strip_prefix("CONFLICT (")?;
    let (_, rest) = rest.split_once("): ")?;
    if let Some(file) = rest.strip_prefix("Merge conflict in ") {
        return Some(file.to_owned());
    }
    let file = rest.split(' ').next()?;
    (!file.is_empty()).then(|| file.to_owned())
}

/// The files listed after a line with `header`, each after a tab, as `git` lists them in its refusals.
fn listed_files(stderr: &str, header: &str) -> Option<Vec<String>> {
    let mut files = Vec::new();
    let mut in_list = false;
    for line in stderr.lines() {
        match line.strip_prefix('\t') {
            Some(path) if in_list => files.push(path.to_owned()),
            Some(_) => {}
            None => in_list = line.contains(header),
        }
    }
    files.sort_unstable();
    files.dedup();
    (!files.is_empty()).then_some(files)
}

/// The branch that a working tree has, and where that is: `'<branch>' is already used by worktree at
/// '<path>'`, `cannot delete branch '<branch>' used by worktree at '<path>'`, before git 2.42 `'<branch>' is
/// already checked out at '<path>'`.
fn branch_in_worktree(stderr: &str) -> Option<(String, String)> {
    const MARKERS: [&str; 3] = [
        "' is already used by worktree at '",
        "' used by worktree at '",
        "' is already checked out at '",
    ];
    let (before, path) = stderr
        .lines()
        .find_map(|line| MARKERS.iter().find_map(|marker| line.split_once(marker)))?;
    let branch = before.rsplit('\'').next()?.to_owned();
    Some((branch, path.strip_suffix('\'').unwrap_or(path).to_owned()))
}

fn between(text: &str, before: &str, after: &str) -> Option<String> {
    let (_, rest) = text.split_once(before)?;
    let (inside, _) = rest.split_once(after)?;
    Some(inside.to_owned())
}

/// The reason of a refused reference of `push --porcelain`: `!<TAB>src:dst<TAB>[rejected] (fetch first)`; the
/// human form `! [rejected] main -> main (non-fast-forward)` too.
fn refused_push(stdout: &str, stderr: &str) -> Option<Reason> {
    let refused = stdout
        .lines()
        .chain(stderr.lines())
        .filter(|line| line.starts_with('!') || line.trim_start().starts_with("! ["));
    let mut found = None;
    for line in refused {
        let reason = if line.contains("[remote rejected]") {
            Reason::RemoteRejected
        } else if line.contains("(fetch first)") || line.contains("(stale info)") {
            // The second one is of a push with a lease: the server has not what was seen there.
            Reason::FetchFirst
        } else if line.contains("(non-fast-forward)") {
            Reason::NonFastForward
        } else if line.contains("[rejected]") {
            Reason::RemoteRejected
        } else {
            continue;
        };
        // The one to act on first: what the user can fix from here.
        found = Some(match (found, reason) {
            (Some(Reason::FetchFirst), _) | (_, Reason::FetchFirst) => Reason::FetchFirst,
            (Some(Reason::NonFastForward), _) | (_, Reason::NonFastForward) => {
                Reason::NonFastForward
            }
            (_, reason) => reason,
        });
    }
    found
}

#[cfg(test)]
mod tests;
