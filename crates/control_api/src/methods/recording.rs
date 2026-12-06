//! `recording.*`: the recording of the calls of a plugin at the border of the contract (AG-9, AG-10; plan of stage 5,
//! decision 3): what it got, what it answered, its calls of the host with their answers, in order. A recording is a
//! test that `plugins.test` replays (AG-11). Where the recordings are kept and their format are decided by step 7
//! (the report of the probe of the recording); these types name a recording by its name only.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::table::{Effect, Example, KIB, Kind, Limits, Runs, Scope, Source, methods};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordingStartInput {
    /// The id of a third-party plugin of the project.
    pub plugin: String,
    /// The name of the recording: lowercase Latin letters, digits and dashes. Without it: one made of the time.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecordingStartAnswer {
    pub plugin: String,
    /// The name of the recording that runs now.
    pub recording: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordingInput {
    /// The id of a third-party plugin.
    pub plugin: String,
}

/// The recording that was kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecordingStopAnswer {
    pub plugin: String,
    pub recording: Recording,
    /// The change of the repository of the configuration when the recording is kept there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

/// The recordings of a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecordingListAnswer {
    pub plugin: String,
    /// By name.
    pub recordings: Vec<Recording>,
}

/// A recording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Recording {
    /// What `plugins.test` takes.
    pub name: String,
    /// The calls of the plugin it has.
    pub calls: u32,
    pub bytes: u64,
    /// When it ended, in UTC, RFC 3339; absent while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
}

methods! {
    RecordingStart(RecordingStartInput) -> RecordingStartAnswer {
        name: "recording.start",
        summary: "Starts recording the calls of a plugin in a project, to replay them as its tests.",
        text: "From now on every call of the plugin in the project is recorded: what it got, what it answered, its \
               calls of the host with their answers. Secrets and the contents of files outside of the project are \
               not recorded. Run the plugin (for example with `commands.execute`), then `recording.stop`. The window \
               Plugins shows that it is being recorded. A plugin already being recorded is \
               `recording.already-on`.",
        kind: Kind::Act(&[Effect::Recording]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 4 * KIB, time: Duration::from_secs(10) },
        example: Example {
            input: r#"{"plugin":"acme.word-count","name":"count-words"}"#,
            output: r#"{"plugin":"acme.word-count","recording":"count-words"}"#,
        },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginBuiltIn,
            ErrorCode::PluginNotNow,
            ErrorCode::RecordingAlreadyOn,
        ],
        since: "0.1.0",
    }

    RecordingStop(RecordingInput) -> RecordingStopAnswer {
        name: "recording.stop",
        summary: "Stops recording a plugin in a project and keeps the recording as its test.",
        text: "The recording is kept with the plugin; `plugins.test` replays it. A plugin that is not being recorded \
               is `recording.not-on`.",
        kind: Kind::Act(&[Effect::Recording]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 4 * KIB, time: Duration::from_secs(30) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":"acme.word-count","recording":{"name":"count-words","calls":4,"bytes":2310,"ended":"2026-12-06T10:20:00Z"},"change":"aa01f3c"}"#,
        },
        errors: &[ErrorCode::PluginNotFound, ErrorCode::RecordingNotOn],
        since: "0.1.0",
    }

    RecordingList(RecordingInput) -> RecordingListAnswer {
        name: "recording.list",
        summary: "The recordings of a plugin: its tests for plugins.test.",
        text: "Every recording kept for the plugin, and the one being made, without `ended`.",
        kind: Kind::Read(&[Source::Recordings]),
        scope: Scope::Application,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(10) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":"acme.word-count","recordings":[{"name":"count-words","calls":4,"bytes":2310,"ended":"2026-12-06T10:20:00Z"}]}"#,
        },
        errors: &[ErrorCode::PluginNotFound],
        since: "0.1.0",
    }
}
