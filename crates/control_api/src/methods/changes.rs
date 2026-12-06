//! `changes.*`: the repository of the configuration (AG-4, plan of stage 5, decision 2; report of the probe of the
//! repository, sections 3, 4 and 7). Every change an agent makes with a method that acts is a commit of its own;
//! the edits an agent makes with its own tools become one with `changes.commit`; any of them rolls back with
//! `changes.rollback`, which never writes over what a person did. What a person saved meanwhile is committed first,
//! as found edits no agent rolls back.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangesListInput {
    /// The last changes, at most this many: 20 without it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 1000))]
    pub limit: Option<u32>,
}

/// The history of the configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangesListAnswer {
    /// The latest first.
    pub changes: Vec<Change>,
}

/// A commit of the repository of the configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    /// What `changes.rollback` takes: the id of the commit, at least 7 characters.
    pub id: String,
    /// In UTC, RFC 3339: `2026-12-06T10:15:00Z`.
    pub time: String,
    pub kind: ChangeKind,
    /// Who made it.
    pub by: Author,
    /// The name of the agent, one line, for the changes of an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The method that made it: `settings.set`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// What changed, in a line: `editor.font-size`, `plugin acme.word-count`, or the message of `changes.commit`.
    pub subject: String,
    /// The files, relative to the directory of the settings.
    pub paths: Vec<String>,
    /// The change that rolled this one back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolled_back_by: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    /// The configuration as it was when the repository was made.
    Initial,
    /// Edits found on the disk before an operation: of a person, or an agent's own that it did not commit. No agent
    /// rolls them back.
    Found,
    /// A change of an agent.
    Agent,
    /// A rollback.
    Rollback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Author {
    Agent,
    Person,
    /// WebCyclone itself: the first snapshot, found edits.
    Webcyclone,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangesCommitInput {
    /// The id of a global plugin: commit what changed in its folder. Name this or `paths`.
    #[serde(default)]
    pub plugin: Option<String>,
    /// Files of the configuration, relative to the directory of the settings: `settings.toml`,
    /// `plugins/acme.word-count/src/main.ts`. Names, not patterns.
    #[serde(default)]
    pub paths: Option<Vec<String>>,
    /// What you changed and why, one line of at most 200 characters. WebCyclone adds who made it.
    pub message: String,
}

/// The commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangesCommitAnswer {
    /// What `changes.rollback` takes.
    pub change: String,
    /// The files in it.
    pub paths: Vec<String>,
    /// Files of the scope a person saved in WebCyclone since your last change: committed before yours as found
    /// edits, not as yours. Look at them before you go on.
    pub found: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangesRollbackInput {
    /// The id of one change of an agent to roll back. Name this, `since` or neither: then the last change of an
    /// agent that is not rolled back.
    #[serde(default)]
    pub change: Option<String>,
    /// Roll back every change of an agent after this one, the latest first.
    #[serde(default)]
    pub since: Option<String>,
}

/// The rollback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChangesRollbackAnswer {
    /// The commit of the rollback: a rollback is a change too, and rolls back.
    pub change: String,
    /// The changes rolled back.
    pub rolled_back: Vec<String>,
    /// The files written.
    pub paths: Vec<String>,
    /// The plugins loaded again, created ones removed, frozen ones unfrozen.
    pub plugins: Vec<String>,
}

/// What the repository answers to every operation when it cannot work (report of the probe of the repository,
/// question 7): reading still works.
pub const REPOSITORY_ERRORS: [ErrorCode; 9] = [
    ErrorCode::ChangesNoGit,
    ErrorCode::ChangesGitFailed,
    ErrorCode::ChangesGitTimeout,
    ErrorCode::ChangesBusy,
    ErrorCode::ChangesIndexLocked,
    ErrorCode::ChangesInTheMiddle,
    ErrorCode::ChangesBrokenRepository,
    ErrorCode::ChangesForeignRepository,
    ErrorCode::ChangesOutside,
];

methods! {
    ChangesList(ChangesListInput) -> ChangesListAnswer {
        name: "changes.list",
        summary: "The latest changes of the configuration: who, which method, which files, what rolled them back.",
        text: "The history of the repository of the configuration: changes of agents, edits found on the disk, \
               rollbacks. Take the `id` of a change of an agent to `changes.rollback`. It reads also while the \
               repository is in the middle of a merge of somebody else.",
        kind: Kind::Read(&[Source::History]),
        scope: Scope::Application,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 4 * MIB, time: Duration::from_secs(30) },
        example: Example {
            input: r#"{"limit":2}"#,
            output: r#"{"changes":[{"id":"9a41be7","time":"2026-12-06T10:15:00Z","kind":"agent","by":"agent","agent":"claude-code","method":"settings.set","subject":"editor.font-size","paths":["settings.toml"]},{"id":"77c1e05","time":"2026-12-06T10:14:58Z","kind":"found","by":"webcyclone","subject":"edits found","paths":["keymap.toml"]}]}"#,
        },
        errors: &[ErrorCode::ChangesNoGit, ErrorCode::ChangesBrokenRepository],
        since: "0.1.0",
    }

    ChangesCommit(ChangesCommitInput) -> ChangesCommitAnswer {
        name: "changes.commit",
        summary: "Commits what you changed with your own tools in the folder of a global plugin or in named files.",
        text: "Call it after you edit the files of a plugin (or `settings.toml`, `keymap.toml`) yourself, so that \
               the edit is a change you can roll back. Only the scope you name is yours: other edits on the disk are \
               committed before it as found edits. `found` names files of your scope a person saved meanwhile. \
               Nothing of yours to commit is `changes.nothing`. A plugin folder with its own `.git` cannot be \
               committed (`changes.nested-repository`); a file bigger than 32 MiB neither (`changes.too-big`).",
        kind: Kind::Act(&[Effect::AgentEdits]),
        scope: Scope::Application,
        runs: Runs::Long,
        limits: Limits { input: 64 * KIB, output: 256 * KIB, time: Duration::from_secs(30) },
        example: Example {
            input: r#"{"plugin":"acme.word-count","message":"count words of the selection"}"#,
            output: r#"{"change":"3e8f2a0","paths":["plugins/acme.word-count/src/main.ts"],"found":[]}"#,
        },
        errors: &[
            ErrorCode::ChangesNothing,
            ErrorCode::ChangesNotConfiguration,
            ErrorCode::ChangesNestedRepository,
            ErrorCode::ChangesTooBig,
            ErrorCode::PluginNotFound,
            ErrorCode::ControlProjectPlugin,
        ],
        since: "0.1.0",
    }

    ChangesRollback(ChangesRollbackInput) -> ChangesRollbackAnswer {
        name: "changes.rollback",
        summary: "Rolls back a change of an agent, or every one after a change, without touching what a person did.",
        text: "Writes the files back as they were before the change, as a new commit; the history is not rewritten, \
               and a rollback rolls back too. Plugins follow: a created one is removed, a frozen one unfrozen, a \
               changed one loaded again. Refused, with nothing written: when the lines of the change were changed \
               later (`changes.rollback-conflict`, with the paths and the later changes), when a file changes while \
               it is written (`changes.changed-meanwhile`), for found edits and the first snapshot \
               (`changes.not-rollable`).",
        kind: Kind::Act(&[Effect::Rollback]),
        scope: Scope::Application,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(60) },
        example: Example {
            input: r#"{"change":"9a41be7"}"#,
            output: r#"{"change":"d0c4f19","rolled_back":["9a41be7"],"paths":["settings.toml"],"plugins":[]}"#,
        },
        errors: &[
            ErrorCode::ChangesUnknownChange,
            ErrorCode::ChangesNotRollable,
            ErrorCode::ChangesAlreadyRolledBack,
            ErrorCode::ChangesNothingToRollBack,
            ErrorCode::ChangesRollbackConflict,
            ErrorCode::ChangesChangedMeanwhile,
        ],
        since: "0.1.0",
    }
}
