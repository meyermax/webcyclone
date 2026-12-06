//! `recording.*`: the recording of the calls of a plugin at the border of the contract (AG-9, AG-10; plan of stage 5,
//! decision 3): what it got, what it answered, its calls of the host with their answers, in order. A recording is a
//! test that `plugins.test` replays (AG-11). It is kept in `recordings/<name>.json` of the folder of the plugin, in
//! the format `webcyclone-recording/1` (docs/decisions/0095); these types name a recording by its name.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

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
        text: "The plugin is loaded again, and from its new instance on every call of the plugin in the project is \
               recorded: what its module did when it loaded (`activate`), what it got, what it answered, its calls \
               of the host with their answers, refusals too, in the order its code ran. Secrets and the clipboard — \
               its own and the ones any plugin got while a recording runs —, what a person types into its windows \
               and the contents of files outside of the project, by their real paths, are kept out: placeholders \
               and marks. Run the plugin (for example with `commands.execute`), then `recording.stop`. The person \
               sees a notification while it is being recorded. The file keeps what the plugin read with the \
               permissions a person gave it — texts of files of the project among it — where you read it: a \
               recording gives you nothing the plugin was not given. What the plugin made of a secret by itself (a \
               part of it, another case) is not caught. A plugin already being recorded is `recording.already-on`; \
               a name a recording of the plugin has is `recording.exists`; a plugin of a project is \
               `control.project-plugin`. A change of the code of the plugin ends the recording and keeps it; so \
               does quitting WebCyclone.",
        kind: Kind::Act(&[Effect::PluginCode]),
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
            ErrorCode::RecordingInvalidName,
            ErrorCode::RecordingExists,
            ErrorCode::ControlProjectPlugin,
        ],
        since: "0.1.0",
    }

    RecordingStop(RecordingInput) -> RecordingStopAnswer {
        name: "recording.stop",
        summary: "Stops recording a plugin in a project and keeps the recording as its test.",
        text: "The recording is kept in `recordings/<name>.json` of the folder of the plugin, written when it ends \
               and never over another one: a file of that name that came meanwhile gives the recording the name \
               `<name>-2`, which the answer says. `plugins.test` replays it. A plugin that is not being recorded is \
               `recording.not-on`. The file is JSON to read and edit: each call into the plugin with the calls of \
               services its code made, the values as `webcyclone.d.ts` declares them — bytes are a string when they \
               are UTF-8 text and `{\"base64\": \"…\"}` when not; the recipe record-and-test describes it whole.",
        kind: Kind::Act(&[Effect::Recording]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 4 * KIB, time: Duration::from_secs(30) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":"acme.word-count","recording":{"name":"count-words","calls":4,"bytes":2310,"ended":"2026-12-06T10:20:00Z"},"change":"aa01f3c"}"#,
        },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::RecordingNotOn,
            ErrorCode::RecordingUnwritable,
            ErrorCode::ControlProjectPlugin,
        ],
        since: "0.1.0",
    }

    RecordingList(RecordingInput) -> RecordingListAnswer {
        name: "recording.list",
        summary: "The recordings of a plugin: its tests for plugins.test.",
        text: "Every recording kept in `recordings/` of the folder of the plugin, and the one being made in an open \
               project, without `ended`.",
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

/// What the handlers of the recording answer besides the errors of the host of plugins, for an agent.
pub mod refusals {
    use super::{ApiError, ErrorCode};

    /// A plugin of a project: its folder is in the repository of the project.
    pub fn of_a_project(plugin: &str) -> ApiError {
        ErrorCode::ControlProjectPlugin.error(
            format!("plugin {plugin}"),
            "the plugin is a plugin of the project: its recordings would be written into the repository of the project",
            "a global plugin, in the folder of the settings",
            "record a global plugin; a person records a plugin of a project from the window Plugins",
        )
    }

    /// A built-in plugin is a part of the application: nothing of it is recorded.
    pub fn built_in(plugin: &str) -> ApiError {
        ErrorCode::PluginBuiltIn.error(
            format!("plugin {plugin}"),
            "the plugin is a part of the application: its calls are not recorded",
            "a third-party plugin, Global in plugins.list",
            "record a third-party plugin",
        )
    }

    /// No plugin of this id in the project, nor in the folder of the global plugins; `known` are the ids of the
    /// third-party plugins of the project.
    pub fn not_found<'a>(plugin: &str, known: impl IntoIterator<Item = &'a str>) -> ApiError {
        crate::plugins::acting::not_found(plugin, known)
    }

    /// The project of the call closed before the method started.
    pub fn project_closed(root: &std::path::Path) -> ApiError {
        ErrorCode::ProjectClosed.error(
            format!("project {}", root.display()),
            "the project closed before the method started",
            "an open project",
            "call app.info for the open projects",
        )
    }

    /// The thread that reads the recordings could not be made.
    pub fn not_read(plugin: &str) -> ApiError {
        ErrorCode::ControlInternal.error(
            format!("plugin {plugin}"),
            "the recordings could not be read: no thread could be made",
            "a list of the recordings",
            "call again",
        )
    }
}
