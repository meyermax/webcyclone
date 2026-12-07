//! `plugins.*`: the plugins of a project with their states, costs and console (AG-2, PL-18), and what an agent does
//! to a plugin (AG-3): create it from the template of the SDK, load it again, freeze and unfreeze it, run its
//! tests. The data is the one of the service `plugins` of the contract (`plugins.wit`, docs/decisions/0081), which
//! the application makes over the host of plugins.
//!
//! An agent acts on global plugins only, `<directory of the settings>/plugins/<id>/`: their changes are commits of
//! the repository of the configuration and roll back (AG-4). A plugin of a project is in the repository of the
//! project (plan of stage 5, decision 2). Turning a plugin on or off, its permissions and the trust of a project
//! are not here at all (AG-5).

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    table::{Effect, Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::{Error, Nothing},
};

/// The plugins of a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsListAnswer {
    /// The built-in ones first, then by id.
    pub plugins: Vec<Plugin>,
}

/// A plugin as the window Plugins shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Plugin {
    /// `<author>.<name>` of a third-party plugin, one word of a built-in one.
    pub id: String,
    /// In the language of the interface; the id while its manifest is not read.
    pub name: String,
    /// Absent while its manifest is not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub origin: Origin,
    pub state: State,
    /// Why it failed, with the place in its files: for the state `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
    /// It runs from its snapshot `frozen/`.
    pub frozen: bool,
    /// Frozen, and its sources were edited since.
    pub draft_differs: bool,
    /// The folder of a third-party plugin, absolute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// A plugin the application made for another one, such as the client of a language server a plugin
    /// describes: the id of that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// What is wrong while it works on: a new version that does not load while the one before answers, a
    /// handler its contributions need that its code does not have.
    pub problems: Vec<Error>,
    /// What a third-party plugin asks for, as the question to the person says it.
    pub permissions: Vec<Permission>,
    /// A person is being asked about its permissions now.
    pub asking: bool,
    pub account: Account,
}

/// Where a plugin comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    /// A part of the application.
    BuiltIn,
    /// The folder of the settings: in every project.
    Global,
    /// `.webcyclone/plugins` of the project, while it is trusted.
    Project,
}

/// Where a plugin is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// Its folder is found; its manifest is being read.
    Found,
    /// Registered; none of its code has run. The first event that needs it wakes it.
    Sleeping,
    /// Registered, and the window of the project has not drawn its first frame: no code of a third-party plugin
    /// runs before it, and a call that needs its code is refused with `plugin.not-now` after a few seconds. Call
    /// again later; if it stays so, ask the person to show the window of the project.
    WaitsForWindow,
    /// Its code is loaded and answers.
    Running,
    /// It asks for permissions and the person has not answered: nothing of it runs. Only a person answers, in
    /// WebCyclone.
    WaitsForPermissions,
    /// It cannot be registered or its code cannot be loaded: see `error`.
    Failed,
    /// A person turned it off. Only a person turns it on.
    Disabled,
    /// WebCyclone runs with `--safe-mode`.
    SafeMode,
    /// A plugin of a project that is not trusted.
    UntrustedProject,
}

/// One thing a plugin asks to be allowed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Permission {
    /// As the question says it: "Read the files of the project".
    pub text: String,
    /// The person allowed it.
    pub granted: bool,
    /// The person has not answered for it yet.
    pub new: bool,
    /// It reaches beyond the project or runs any code.
    pub dangerous: bool,
}

/// What the calls of the handlers of a plugin cost since it was registered in the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Account {
    pub calls: u64,
    /// The calls that ended with an error, a panic or a timeout.
    pub errors: u64,
    pub total_microseconds: u64,
    pub worst_microseconds: u64,
    /// Of the instance of a third-party plugin whose code is loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
    /// How many times a new version of its code replaced the one that answered.
    pub reloads: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<Error>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginsLogInput {
    /// The id of a plugin of the project.
    pub plugin: String,
    /// The last lines, at most this many: 100 without it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 1000))]
    pub count: Option<u32>,
}

/// The console of a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsLogAnswer {
    pub plugin: String,
    /// The oldest first. Empty while its code is not loaded; it starts anew when the plugin is loaded again.
    pub lines: Vec<LogLine>,
}

/// A line a plugin wrote with `console`, or an exception it did not catch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LogLine {
    pub level: Level,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

/// The lines `plugins.log` gives when `count` is not.
pub const DEFAULT_COUNT: u32 = 100;
/// The most `count` may be: the lines an instance keeps.
pub const MOST_COUNT: u32 = 1000;

impl PluginsLogInput {
    /// How many of the last lines to give: `count`, which is 1 to [`MOST_COUNT`].
    pub fn count(&self) -> Result<u32, ApiError> {
        match self.count.unwrap_or(DEFAULT_COUNT) {
            count @ 1..=MOST_COUNT => Ok(count),
            count => Err(crate::errors::invalid_params(
                <PluginsLog as crate::table::Spec>::METHOD.name,
                format!("`count` is {count}, not 1 to {MOST_COUNT}"),
            )),
        }
    }
}

/// The refusals of `plugins.list` and `plugins.log`, in the words of the control API.
pub mod log_refusals {
    use super::{ApiError, ErrorCode};

    /// The last `count` lines would make an answer longer than the method may give; `fits` of them would not.
    pub fn too_large(plugin: &str, count: u32, bytes: usize, most: usize, fits: usize) -> ApiError {
        ErrorCode::ControlAnswerTooLarge.error(
            format!("plugins.log, plugin {plugin}"),
            format!("the last {count} lines would make an answer of {bytes} bytes, more than {most}"),
            format!("an answer of at most {most} bytes"),
            match fits {
                0 => "the last line alone is too long to give: ask the person to look at the window Plugins"
                    .to_owned(),
                fits => format!("ask for fewer lines: `count` {fits} fits"),
            },
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginsCreateInput {
    /// `<author>.<name>`: lowercase Latin letters, digits and single dashes, the first part not a name of
    /// WebCyclone. Also the name of its folder.
    pub id: String,
    /// Its name in the window Plugins and in the titles of the template, one line. Without it: the id.
    #[serde(default)]
    pub name: Option<String>,
}

/// The new plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsCreateAnswer {
    pub id: String,
    /// Its folder, absolute: edit its files there.
    pub folder: String,
    /// What was written, relative to the folder.
    pub files: Vec<String>,
    /// The change of the repository of the configuration: what `changes.rollback` takes.
    pub change: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginInput {
    /// The id of a plugin.
    pub plugin: String,
}

/// A plugin after an action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginAnswer {
    /// As `plugins.list` gives it now.
    pub plugin: Plugin,
    /// The change of the repository of the configuration, when files changed: what `changes.rollback` takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginsTestInput {
    /// The id of a plugin with recordings.
    pub plugin: String,
    /// The names of its recordings to replay, as `recording.list` gives them. Without it: every one.
    #[serde(default)]
    pub recordings: Option<Vec<String>>,
}

/// What the replay of the recordings found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsTestAnswer {
    pub plugin: String,
    /// Every recording replayed without a difference that fails: `not-comparable` does not.
    pub passed: bool,
    /// What was replayed: `draft` — its sources as its folder has them now; `frozen` — its snapshot, which it runs from.
    pub code: TestedCode,
    /// Each recording, in the order of their names or as asked.
    pub recordings: Vec<Replayed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TestedCode {
    Draft,
    Frozen,
}

/// One recording replayed against the current code of the plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Replayed {
    pub name: String,
    pub passed: bool,
    /// The calls into the plugin the recording has, `activate` and `reload` too.
    pub calls: u32,
    /// The ones replayed: all of them, unless the replay stopped — then its last difference is `stopped`.
    pub replayed: u32,
    /// Each one, in the order found; at most a few per recording, the one that says where the replay stopped always.
    pub differences: Vec<Difference>,
    /// The differences found that are not in `differences`: past the limit of what an answer shows.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub not_shown: u32,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// Where the plugin did something other than the recording has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Difference {
    pub kind: DifferenceKind,
    /// `recordings/<name>.json:<line>: calls[<n>] <handler> [<command>][, host[<m>] <service>]`: the file of the
    /// recording in the folder of the plugin and the line where the call begins, the call into the plugin, and the
    /// call of a service its code made.
    pub place: String,
    /// The number of the call into the plugin in `calls` of the recording, from 0.
    pub call: u32,
    /// The number of the call of a service in `host` of that call, from 0, when the difference is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<u32>,
    /// The line of the file of the recording, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// What the recording has; absent for a call it does not have. Long texts are cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<serde_json::Value>,
    /// What the plugin did; absent for a call it did not make. An error of the plugin has its place in the code of
    /// the plugin in `source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<serde_json::Value>,
    /// The difference in a sentence.
    pub message: String,
    /// What to do: change the plugin, or the recording when the new behaviour is right.
    pub fix: String,
}

/// The kinds of differences, one list for the replay and for its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DifferenceKind {
    /// The plugin answered a call into it with another value or another error (an error by its code and texts, an
    /// error of the engine by its code).
    OtherAnswer,
    /// It called a service where the recording has the call next, with other arguments.
    OtherArguments,
    /// It called a service where the recording has no such call; it got an empty value or `replay.not-recorded`.
    ExtraCall,
    /// It did not make a call of a service the recording has.
    MissingCall,
    /// It made a recorded call of a service later than calls the recording has after it.
    OutOfOrder,
    /// A difference in a call where the plugin got a mark instead of a value the recording keeps out — a secret, the
    /// clipboard, what a person typed, a file outside of the project, a long text: what it made of the mark cannot be
    /// compared. It does not fail the test; put a value in place of the mark to check it.
    NotComparable,
    /// The replay stopped here, and the message says why: a call ran into its limit or broke the instance, the plugin
    /// did not load, the time ran out, too many differences, a cancellation.
    Stopped,
}

const PLUGIN_EXAMPLE: &str = r#"{"plugin":{"id":"acme.word-count","name":"Word Count","version":"0.1.0","origin":"global","state":"running","frozen":false,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","problems":[],"permissions":[],"asking":false,"account":{"calls":3,"errors":0,"total_microseconds":1840,"worst_microseconds":1210,"memory_bytes":1048576,"reloads":1}},"change":"5f2c0d1"}"#;

methods! {
    PluginsList(Nothing) -> PluginsListAnswer {
        name: "plugins.list",
        summary: "The plugins of a project with their state, what they ask for, the costs of their calls.",
        text: "What the window Plugins shows: built-in plugins, global plugins (the folder of the settings) and the \
               plugins of the project. A plugin that `failed` has `error` with the place in its files. \
               `waits-for-permissions`, `disabled` and `untrusted-project` wait for a person: the control API \
               cannot grant permissions, turn a plugin on or trust a project, so tell the person what the plugin \
               needs. `waits-for-window`: the window of the project has not drawn its first frame yet, and no code \
               of a third-party plugin runs before it. `account` is per project: calls, errors, time in microseconds, memory. A plugin whose calls \
               are being recorded is in `recording.list` with a recording without `ended`. A project the person \
               does not trust is read as they see it: its plugins are `untrusted-project`. Reading changes nothing.",
        kind: Kind::Read(&[Source::Plugins]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: "{}",
            output: r#"{"plugins":[{"id":"acme.word-count","name":"Word Count","version":"0.1.0","origin":"global","state":"failed","error":{"code":"typescript.syntax","place":"plugin acme.word-count, src/main.ts","message":"Expected ';'","expected":"TypeScript that parses","fix":"correct the syntax at the place","source":{"path":"src/main.ts","position":{"line":11,"character":4}}},"frozen":false,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","problems":[],"permissions":[{"text":"Read the files of the project","granted":true,"new":false,"dangerous":false}],"asking":false,"account":{"calls":0,"errors":0,"total_microseconds":0,"worst_microseconds":0,"reloads":0}}]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    PluginsLog(PluginsLogInput) -> PluginsLogAnswer {
        name: "plugins.log",
        summary: "The last lines a plugin wrote with console, and the exceptions it did not catch.",
        text: "What the window Plugins shows of its console: the lines the instance of the plugin in the project \
               wrote with `console` and the exceptions it did not catch, the oldest first, the last `count` (1 to \
               1000). The instance keeps the last 1000 lines and 1 MiB of their text; it starts anew when the plugin \
               is loaded again. Empty while the plugin's code is not loaded, and for a built-in plugin. The lines \
               are the plugin's own: the control API adds nothing to them. Reading changes nothing.",
        kind: Kind::Read(&[Source::Plugins]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: r#"{"plugin":"acme.word-count","count":2}"#,
            output: r#"{"plugin":"acme.word-count","lines":[{"level":"info","text":"counted 120 words"},{"level":"error","text":"Uncaught TypeError: x is undefined\n    at count (src/main.ts:14:9)"}]}"#,
        },
        errors: &[ErrorCode::PluginNotFound, ErrorCode::ControlAnswerTooLarge],
        since: "0.1.0",
    }

    PluginsCreate(PluginsCreateInput) -> PluginsCreateAnswer {
        name: "plugins.create",
        summary: "Creates a global plugin from the template of the SDK: a command and a notification in TypeScript.",
        text: "Writes `plugins/<id>/` in the folder of the settings: `plugin.toml`, `src/main.ts`, `strings/en.toml`, \
               `tsconfig.json` and `webcyclone.d.ts` with the types of the contract, the id of the template replaced \
               by `id`. Every open project finds it within a second; see it with `plugins.list`. Then edit its files \
               and record your edits with `changes.commit`; the answer's `change` rolls the creation back. A plugin \
               that asks for permissions waits for a person. Refused: an invalid or reserved id, an existing folder \
               (`plugin.exists`).",
        kind: Kind::Act(&[Effect::PluginFolder]),
        scope: Scope::Application,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 64 * KIB, time: Duration::from_secs(30) },
        example: Example {
            input: r#"{"id":"acme.word-count","name":"Word Count"}"#,
            output: r#"{"id":"acme.word-count","folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","files":["plugin.toml","src/main.ts","strings/en.toml","tsconfig.json","webcyclone.d.ts"],"change":"5f2c0d1"}"#,
        },
        errors: &[
            ErrorCode::PluginInvalidId,
            ErrorCode::PluginShortId,
            ErrorCode::PluginReservedId,
            ErrorCode::PluginExists,
            ErrorCode::PluginInvalidName,
            ErrorCode::PathsNoConfigDirectory,
        ],
        since: "0.1.0",
    }

    PluginsReload(PluginInput) -> PluginAnswer {
        name: "plugins.reload",
        summary: "Loads a third-party plugin of a project again, from its files or its snapshot, and answers its state.",
        text: "Its `plugin.toml` is read again; its code, when it was loaded, is loaded anew in a new instance, also \
               when the files did not change and when it failed. Edits of a draft are loaded by themselves within a \
               second: use this to try a failed plugin again. The answer comes when the code is loaded anew, or \
               failed: the plugin after the reload, `running`, or `failed` with `error` that says what to fix; a \
               plugin that waits for the person's answer about its permissions is answered with \
               `waits-for-permissions`, and only the person changes that. Refused for a built-in plugin \
               (`plugin.built-in`), and for one that is turned off, of a project that is not trusted or in \
               `--safe-mode` (`plugin.not-now`, whose `fix` says who acts).",
        kind: Kind::Act(&[Effect::PluginCode]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(60) },
        example: Example { input: r#"{"plugin":"acme.word-count"}"#, output: PLUGIN_EXAMPLE },
        errors: &[ErrorCode::PluginNotFound, ErrorCode::PluginBuiltIn, ErrorCode::PluginNotNow],
        since: "0.1.0",
    }

    PluginsFreeze(PluginInput) -> PluginAnswer {
        name: "plugins.freeze",
        summary: "Freezes a global plugin: its draft, loaded without an error, becomes the snapshot it runs from.",
        text: "Writes `frozen/` in its folder with the bytecode, the version of the API and its permissions; \
               it runs from there until `plugins.unfreeze`. A draft with an error is not frozen: the error comes \
               with its place. Only a global plugin: the folder of a plugin of a project is not in the repository \
               of the configuration (`control.project-plugin`). The answer's `change` rolls it back.",
        kind: Kind::Act(&[Effect::PluginFolder]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(60) },
        example: Example { input: r#"{"plugin":"acme.word-count"}"#, output: PLUGIN_EXAMPLE },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginBuiltIn,
            ErrorCode::ControlProjectPlugin,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginAlreadyFrozen,
            ErrorCode::PluginFreezeFailed,
        ],
        since: "0.1.0",
    }

    PluginsUnfreeze(PluginInput) -> PluginAnswer {
        name: "plugins.unfreeze",
        summary: "Unfreezes a global plugin: it runs from its sources again and its snapshot is removed.",
        text: "Removes `frozen/` from its folder; the sources, edited since or not, are loaded. Only a global \
               plugin (`control.project-plugin`). The answer's `change` rolls it back, the snapshot with it.",
        kind: Kind::Act(&[Effect::PluginFolder]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(60) },
        example: Example { input: r#"{"plugin":"acme.word-count"}"#, output: PLUGIN_EXAMPLE },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginBuiltIn,
            ErrorCode::ControlProjectPlugin,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginNotFrozen,
        ],
        since: "0.1.0",
    }

    PluginsTest(PluginsTestInput) -> PluginsTestAnswer {
        name: "plugins.test",
        summary: "Replays the recordings of a plugin against its current code and gives every difference.",
        text: "The tests of a plugin are its recordings (`recording.start`, `recording.stop`). Each is replayed in a \
               new instance of the plugin, apart from the one that runs, which is not reloaded: it gets the recorded \
               calls in order — the calls that ran at once begin where they began —, the recording answers its calls \
               of services, with the recorded time and random numbers, and the permissions it had: no real service is \
               called and nothing is written. The code is the one of its folder now: its sources, or its snapshot when \
               it is frozen (`code`). Read a difference by `place`: `recordings/<name>.json:<line>` is the file in the \
               folder of the plugin and the line where the call begins, `calls[<n>]` the call into the plugin with its \
               command, `host[<m>]` the call of a service its code made; `expected` is what the recording has, `found` \
               what the plugin did — an exception has its place in the code in `found.error.source`. Kinds: \
               `other-answer`, `other-arguments`, `extra-call`, `missing-call`, `out-of-order`; `not-comparable` — the \
               plugin got a mark instead of a secret, the clipboard, typed text, a file outside of the project or a \
               long text, and what it made of it is not compared (put a value in place of the mark in the recording to \
               check it); `stopped` — the last one, where the replay stopped and why. One difference does not hide the \
               next. If the new behaviour is right, change the recording where `fix` says, or record again. A \
               recording that is not one — another version, damaged, too large, a link — is refused before anything \
               runs. At most 32 recordings at a time.",
        kind: Kind::Act(&[Effect::Replay]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 64 * KIB, output: 4 * MIB, time: Duration::from_secs(300) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":"acme.word-count","passed":false,"code":"draft","recordings":[{"name":"count-words","passed":false,"calls":4,"replayed":4,"differences":[{"kind":"other-arguments","place":"recordings/count-words.json:22: calls[2] command-handler.run acme.word-count.count, host[1] notifications.show","call":2,"host":1,"line":22,"expected":{"notification":"acme.word-count.counted","arguments":[{"name":"count","value":"120"}]},"found":{"notification":"acme.word-count.counted","arguments":[{"name":"count","value":"119"}]},"message":"the plugin calls notifications.show with other arguments","fix":"if the new arguments are right, write them into calls[2].host[1].args, or record the scenario again; else change the plugin"}]}]}"#,
        },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginNotNow,
            ErrorCode::RecordingNone,
            ErrorCode::RecordingNotFound,
            ErrorCode::RecordingInvalidName,
            ErrorCode::RecordingInvalid,
            ErrorCode::RecordingOtherVersion,
            ErrorCode::RecordingTooLarge,
            ErrorCode::RecordingOutside,
            ErrorCode::RecordingTooMany,
        ],
        since: "0.1.0",
    }
}

impl Plugin {
    /// A plugin as the service `plugins` of the contract says it (docs/decisions/0081): the state and its error apart.
    pub fn of(summary: webcyclone_core::api::plugins::PluginSummary) -> Self {
        use webcyclone_core::api::plugins::{PluginOrigin, PluginState};
        let (state, error) = match summary.state {
            PluginState::Found => (State::Found, None),
            PluginState::Sleeping => (State::Sleeping, None),
            PluginState::WaitsForWindow => (State::WaitsForWindow, None),
            PluginState::Running => (State::Running, None),
            PluginState::WaitsForPermissions => (State::WaitsForPermissions, None),
            PluginState::Failed(error) => (State::Failed, Some(Error::from(error))),
            PluginState::Disabled => (State::Disabled, None),
            PluginState::SafeMode => (State::SafeMode, None),
            PluginState::UntrustedProject => (State::UntrustedProject, None),
        };
        let account = summary.account;
        Self {
            id: summary.id,
            name: summary.name,
            version: summary.version,
            origin: match summary.origin {
                PluginOrigin::BuiltIn => Origin::BuiltIn,
                PluginOrigin::Global => Origin::Global,
                PluginOrigin::Project => Origin::Project,
            },
            state,
            error,
            frozen: summary.frozen,
            draft_differs: summary.draft_differs,
            folder: summary.folder,
            owner: summary.owner,
            problems: summary.problems.into_iter().map(Error::from).collect(),
            permissions: summary
                .permissions
                .into_iter()
                .map(|line| Permission {
                    text: line.text,
                    granted: line.granted,
                    new: line.new,
                    dangerous: line.dangerous,
                })
                .collect(),
            asking: summary.asking,
            account: Account {
                calls: account.calls,
                errors: account.errors,
                total_microseconds: account.total_microseconds,
                worst_microseconds: account.worst_microseconds,
                memory_bytes: account.memory_bytes,
                reloads: account.reloads,
                last_error: account.last_error.map(Error::from),
            },
        }
    }
}

/// What the handlers of the methods that act on plugins refuse with: the texts for agents are in this crate (QA-4).
pub mod acting {
    use webcyclone_core::{ErrorCode, api::errors::ApiError};

    /// The folder of the global plugins has a folder with this id.
    pub fn exists(id: &str, folder: &std::path::Path) -> ApiError {
        ErrorCode::PluginExists.error(
            format!("plugins.create: id {id}"),
            format!(
                "the folder {} is there already; nothing was written",
                folder.display()
            ),
            "an id no global plugin has",
            "choose another id, or edit the plugin that is there and call changes.commit",
        )
    }

    /// No third-party plugin of this id in the project; `known` are the ids of the plugins that are, of which the
    /// fix names the nearest (AG-6, review B of stage 5).
    pub fn not_found<'a>(id: &str, known: impl IntoIterator<Item = &'a str>) -> ApiError {
        let near = webcyclone_core::nearest::nearest(id, known, 3);
        let fix = match near.is_empty() {
            true => {
                "take the id from plugins.list, where the project has no third-party plugin now: \
                     plugins.create makes one"
                    .to_owned()
            }
            false => format!(
                "take the id from plugins.list — it is the name of the folder of the plugin; {}",
                webcyclone_core::nearest::the_nearest(&near)
            ),
        };
        ErrorCode::PluginNotFound.error(
            format!("plugin {id}"),
            format!("no third-party plugin `{id}` is in the project"),
            "the id of a plugin of plugins.list",
            fix,
        )
    }

    /// A built-in plugin is a part of the application.
    pub fn built_in(id: &str) -> ApiError {
        ErrorCode::PluginBuiltIn.error(
            format!("plugin {id}"),
            "the plugin is a part of the application: it is not reloaded, frozen or unfrozen",
            "a third-party plugin, `global` or `project` in plugins.list",
            "act on a third-party plugin",
        )
    }

    /// A plugin of the project: its folder is in the repository of the project.
    pub fn of_a_project(id: &str) -> ApiError {
        ErrorCode::ControlProjectPlugin.error(
            format!("plugin {id}"),
            "the plugin is a plugin of the project: its snapshot would be written into the repository of the project, \
             which the rollback of the configuration does not reach",
            "a global plugin, in the folder of the settings",
            "freeze a global plugin; a person freezes a plugin of a project in the window Plugins",
        )
    }
}
