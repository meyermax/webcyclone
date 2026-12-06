//! What an action of the repository answers when it cannot be done (AG-6): the fields of `ApiError` of the core —
//! a code, the place, what happened, what was expected, how to fix it.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: &'static str,
    pub place: String,
    pub message: String,
    pub expected: String,
    pub fix: String,
}

impl Refusal {
    pub fn new(
        code: &'static str,
        place: impl Into<String>,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            place: place.into(),
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} at {}: {}; expected {}; fix: {}",
            self.code, self.place, self.message, self.expected, self.fix
        )
    }
}

impl std::error::Error for Refusal {}

/// The codes, one place for the report and the tests.
pub mod codes {
    /// No `git` that can write: not found, the stub of Apple without the developer tools, too old.
    pub const NO_GIT: &str = "changes.no-git";
    /// `git` ran and failed where it must not: its words are in the message.
    pub const GIT_FAILED: &str = "changes.git-failed";
    /// `git` did not end in time and was ended.
    pub const GIT_TIMEOUT: &str = "changes.git-timeout";
    /// Another process of WebCyclone changes the repository and did not finish in time.
    pub const BUSY: &str = "changes.busy";
    /// `index.lock` is there: a `git` of somebody else works in the repository, or one was killed.
    pub const INDEX_LOCKED: &str = "changes.index-locked";
    /// A merge, a rebase, a cherry-pick, a revert or a bisect of somebody else is not finished.
    pub const IN_THE_MIDDLE: &str = "changes.in-the-middle";
    /// The repository cannot be read: `HEAD` or the objects are broken.
    pub const BROKEN: &str = "changes.broken-repository";
    /// `.git` in the directory of the settings belongs to somebody else.
    pub const FOREIGN: &str = "changes.foreign-repository";
    /// A folder of a plugin is a git repository of its own: its files cannot be in this one.
    pub const NESTED: &str = "changes.nested-repository";
    /// The file is a symbolic link out of the directory of the settings: a change there cannot be rolled back.
    pub const OUTSIDE: &str = "changes.outside";
    /// A path that is not configuration (`rules`).
    pub const NOT_CONFIGURATION: &str = "changes.not-configuration";
    /// A file bigger than the limit of a change.
    pub const TOO_BIG: &str = "changes.too-big";
    /// `changes.commit` found nothing of the agent to commit.
    pub const NOTHING: &str = "changes.nothing";
    /// No change with that id.
    pub const UNKNOWN_CHANGE: &str = "changes.unknown-change";
    /// The change is not one the caller may roll back: a person's, found edits, the first snapshot.
    pub const NOT_ROLLABLE: &str = "changes.not-rollable";
    /// The change was rolled back already.
    pub const ALREADY_ROLLED_BACK: &str = "changes.already-rolled-back";
    /// No change of an agent to roll back.
    pub const NOTHING_TO_ROLL_BACK: &str = "changes.nothing-to-roll-back";
    /// The lines of the change were changed later: the rollback would take those along.
    pub const CONFLICT: &str = "changes.rollback-conflict";
    /// A file changed on the disk while the rollback wrote it: nothing was written.
    pub const CHANGED_MEANWHILE: &str = "changes.changed-meanwhile";
}
