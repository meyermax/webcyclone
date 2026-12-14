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
    /// What became of its version in Rust: a faster form of the same plugin, built from `rust/src/` of its folder and
    /// turned on only when it replays every recording of the plugin as its frozen TypeScript did.
    pub port: Port,
}

/// The port of a plugin to Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Port {
    pub state: PortState,
    /// Why, for `stale` — what changed since it was checked — and for `fell-back` — the error its call ended with,
    /// with its place in `rust/src/` in `source` when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Error>,
}

/// Where the port of a plugin to Rust is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PortState {
    /// No port: no `rust/` in its folder. So are a built-in plugin and one whose folder is not read.
    None,
    /// No port yet, and its own code was busy: within some ten seconds it ran at least the milliseconds of the setting
    /// `plugins.port-threshold`, without the waits for services. A port would make it faster. Any frozen plugin may be
    /// ported; this marks the ones it would help.
    Suggested,
    /// `rust/` is in its folder, and no version in Rust runs: its TypeScript does.
    Project,
    /// Its version in Rust runs in place of its TypeScript, which waits as the version to go back to.
    Active,
    /// Its version in Rust was checked against what the plugin is no more — another snapshot of the TypeScript,
    /// edited sources, another version of the contract: its TypeScript runs; `reason` says what changed.
    Stale,
    /// Its version in Rust failed in its work and WebCyclone went back to its TypeScript by itself: `reason` is why.
    /// It is not turned on again by itself, also after a restart.
    FellBack,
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
    /// Of a third-party plugin: how long its instances ran, every version of its code together — its code, the values
    /// it passes converted, the services that answer at once —, without the waits for a service or for the
    /// instance. What a faster form of the same code could win; `total_microseconds` has the waits too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_microseconds: Option<u64>,
    /// Of a third-party plugin: the most of `code_microseconds` within ten seconds since it was registered in the
    /// project — the measure the threshold of a suggested port compares (`port.state` `suggested`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busiest_code_microseconds: Option<u64>,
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
    /// Each one, in the order found: at most 20 a recording and what fits into the answer, the one that says where the
    /// replay stopped always; `not_shown` counts the rest. One difference does not hide the next.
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

/// The port of a plugin to Rust begun: what to do, where and against what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsPortAnswer {
    /// As `plugins.list` gives it now: frozen, with `port.state` `project`.
    pub plugin: Plugin,
    /// The change of the repository of the configuration — the snapshot of a draft frozen first, the start written
    /// into `rust/src/`, `rust/TASK.md` —: what `changes.rollback` takes. Absent when nothing changed: the plugin was
    /// frozen, its `rust/src/` was there and the task is the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    pub task: PortTask,
}

/// The task of a port: the TypeScript to port, the recordings it must replay, where the sources go, the rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PortTask {
    /// The task in a few sentences: what an agent a person starts from WebCyclone for the port gets too.
    pub text: String,
    /// The snapshot of its TypeScript, `frozen/` of its folder, absolute: the specification of the port. Read it; it
    /// is not changed.
    pub snapshot: String,
    /// The modules of the snapshot, relative to the folder of the plugin, in the order of their imports and the
    /// entry last: `frozen/src/main.ts`.
    pub modules: Vec<String>,
    /// Its recordings, absolute: every one is replayed against the version in Rust before it is turned on. Empty:
    /// record its scenarios first.
    pub recordings: Vec<String>,
    /// The handlers of the start of the port, as the recordings name them (`command-handler.run`): the ones the
    /// contributions of its manifest reach. Each one is ported — but an event the TypeScript does not listen to is
    /// removed from the sources — and each one is called by a recording, an event too.
    pub handlers: Vec<String>,
    /// The handlers of `handlers` no recording calls: record a scenario that reaches each — an event too, also one the
    /// TypeScript does not listen to: a change of the setting calls it all the same. A version in Rust is turned on
    /// only when none is left.
    pub uncovered: Vec<String>,
    /// Where the sources in Rust go, absolute: `rust/src/` of the folder of the plugin, files `.rs` only, `lib.rs`
    /// the root. WebCyclone writes everything else of the build itself.
    pub sources: String,
    /// The files written into `sources` as the start of the port, relative to it; empty when they were there.
    pub written: Vec<String>,
    /// The rules of the port: what the build refuses and what the replay compares.
    pub rules: Vec<String>,
    /// The methods to call once the sources are written, in order; empty while this WebCyclone has none for a port.
    pub next: Vec<String>,
}

/// What the compiler said of the sources in Rust of a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Build {
    /// The sources compile: no message of the level `error`.
    pub passed: bool,
    /// The messages of the compiler, the errors first, each in the order it said them; at most 50.
    pub messages: Vec<CompilerMessage>,
    /// The messages that are not in `messages`: past the limit of an answer.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub not_shown: u32,
}

/// A message of the compiler of Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CompilerMessage {
    pub level: CompilerLevel,
    /// Its code, such as `E0308`; absent for a message without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub message: String,
    /// Where, in the sources of the plugin; absent for a message of no place, such as a call of a function no file
    /// defines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CompilerPlace>,
    /// What the compiler says at the place: "expected `u32`, found `String`".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Its notes and hints.
    pub hints: Vec<CompilerHint>,
}

/// A note or a hint of a message of the compiler.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CompilerHint {
    pub level: CompilerLevel,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<CompilerPlace>,
    /// The text the compiler suggests putting in place of `place`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
}

/// A place in the sources of a plugin, as the compiler counts: lines and columns from 1, columns in characters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CompilerPlace {
    /// Relative to the folder of the plugin: `rust/src/lib.rs`.
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CompilerLevel {
    Error,
    Warning,
    Note,
    Help,
}

/// What the check of the sources found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsPortCheckAnswer {
    pub plugin: String,
    pub build: Build,
}

/// What became of turning the version in Rust of a plugin on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsPortActivateAnswer {
    /// As `plugins.list` gives it now: `port.state` is `active` when it was turned on.
    pub plugin: Plugin,
    /// Its version in Rust runs now.
    pub active: bool,
    /// Why it was not turned on, absent when it was: `port.build-failed` — the messages are in `build` —,
    /// `port.build-stopped`, `port.uncovered-handlers` — the handlers are in `uncovered` —,
    /// `port.recording-of-other-code` — the recordings its frozen TypeScript does not pass are in `recordings` —,
    /// `port.replay-differs` — the differences are in `recordings` —, `plugin.module-refused`, `port.stale` when the
    /// plugin changed while it was checked. Its TypeScript runs then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<Error>,
    /// What the compiler said when it built the module: the warnings too.
    pub build: Build,
    /// The handlers of the start of its port — the ones its contributions reach, as `plugins.port` names them — that no
    /// recording calls.
    pub uncovered: Vec<String>,
    /// Each recording replayed against the version in Rust, as `plugins.test` gives them; with
    /// `port.recording-of-other-code`, the ones its frozen TypeScript does not pass, replayed against it; empty when it
    /// did not get as far.
    pub recordings: Vec<Replayed>,
    /// When it was turned on: this same module failed in its work before and its TypeScript ran again (`fell-back`) —
    /// why, as `port.reason` said it. Its sources did not change since: it may fail again the same way. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_before: Option<Error>,
    /// The change of the repository of the configuration — the module and the mark of what was checked, written into
    /// its folder —: what `changes.rollback` takes, and the TypeScript runs again. Absent when nothing was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

/// The port of one plugin in detail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginsPortInfoAnswer {
    pub plugin: String,
    /// As `plugins.list` gives it.
    pub port: Port,
    /// `rust/src/` of its folder, absolute; absent without a port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<String>,
    /// What was checked when its version in Rust was turned on last; absent before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<PortChecked>,
    /// The handlers of the start of its port that no recording calls, as `plugins.port` says them: its version in Rust
    /// is not turned on while one is. Empty for a plugin that is not frozen.
    pub uncovered: Vec<String>,
    /// What this computer has for a port.
    pub machine: PortMachine,
}

/// What the gate checked when it turned the version in Rust of a plugin on: while all of it is what the plugin is,
/// the version runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PortChecked {
    /// The fingerprint of the snapshot of the TypeScript it was compared with.
    pub snapshot: String,
    /// The fingerprint of the sources in `rust/src/` it was built from.
    pub sources: String,
    /// The sha256 of the module, in hex.
    pub module: String,
    /// The version of the contract of plugins it was built for.
    pub contract: String,
    /// The version of the compiler of Rust that built it.
    pub compiler: String,
    /// The recordings it replayed, by name.
    pub recordings: Vec<String>,
}

/// What a port needs of the computer. Only a person installs what is missing, in WebCyclone: the control API does
/// not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PortMachine {
    pub compiler: CompilerState,
    /// The sandbox of the system that every build runs in works.
    pub sandbox: bool,
}

/// The compiler of Rust that WebCyclone builds ports with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CompilerState {
    Installed,
    /// Not installed: it is downloaded once, when a person allows it.
    Missing,
    /// Being downloaded now.
    Downloading,
}

const PLUGIN_EXAMPLE: &str = r#"{"plugin":{"id":"acme.word-count","name":"Word Count","version":"0.1.0","origin":"global","state":"running","frozen":false,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","problems":[],"permissions":[],"asking":false,"account":{"calls":3,"errors":0,"total_microseconds":1840,"worst_microseconds":1210,"memory_bytes":1048576,"reloads":1,"code_microseconds":610,"busiest_code_microseconds":420},"port":{"state":"none"}},"change":"5f2c0d1"}"#;

/// What `plugins.freeze` answers: the plugin frozen.
const FROZEN_EXAMPLE: &str = r#"{"plugin":{"id":"acme.word-count","name":"Word Count","version":"0.1.0","origin":"global","state":"running","frozen":true,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","problems":[],"permissions":[],"asking":false,"account":{"calls":3,"errors":0,"total_microseconds":1840,"worst_microseconds":1210,"memory_bytes":1048576,"reloads":1,"code_microseconds":610,"busiest_code_microseconds":420},"port":{"state":"none"}},"change":"5f2c0d1"}"#;

methods! {
    PluginsList(Nothing) -> PluginsListAnswer {
        name: "plugins.list",
        summary: "The plugins of a project with their state, what they ask for, the costs of their calls.",
        text: "What the window Plugins shows: built-in plugins, global plugins (the folder of the settings) and the \
               plugins of the project. A plugin that `failed` has `error` with the place in its files. \
               `waits-for-permissions`, `disabled` and `untrusted-project` wait for a person: the control API \
               cannot grant permissions, turn a plugin on or trust a project, so tell the person what the plugin \
               needs. `waits-for-window`: the window of the project has not drawn its first frame yet, and no code \
               of a third-party plugin runs before it. `account` is per project: calls, errors, time in microseconds, memory; \
               `code_microseconds` is the part of the time its code ran, without the waits for services, \
               `busiest_code_microseconds` the most of it within ten seconds. `port` is \
               its version in Rust: `none`, `suggested` — within some ten seconds its own code ran at least the \
               milliseconds of the setting `plugins.port-threshold` —, \
               `project` — `rust/` is in its folder, its TypeScript runs —, `active`, `stale` and `fell-back` with \
               `reason`. A plugin whose calls \
               are being recorded is in `recording.list` with a recording without `ended`. A project the person \
               does not trust is read as they see it: its plugins are `untrusted-project`. Reading changes nothing.",
        kind: Kind::Read(&[Source::Plugins]),
        scope: Scope::Project,
        runs: Runs::Main,
        limits: Limits { output: 4 * MIB, ..Limits::SMALL },
        example: Example {
            input: "{}",
            output: r#"{"plugins":[{"id":"acme.word-count","name":"Word Count","version":"0.1.0","origin":"global","state":"failed","error":{"code":"typescript.syntax","place":"plugin acme.word-count, src/main.ts","message":"Expected ';'","expected":"TypeScript that parses","fix":"correct the syntax at the place","source":{"path":"src/main.ts","position":{"line":11,"character":4}}},"frozen":false,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","problems":[],"permissions":[{"text":"Read the files of the project","granted":true,"new":false,"dangerous":false}],"asking":false,"account":{"calls":0,"errors":0,"total_microseconds":0,"worst_microseconds":0,"reloads":0,"code_microseconds":0,"busiest_code_microseconds":0},"port":{"state":"none"}}]}"#,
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
        example: Example { input: r#"{"plugin":"acme.word-count"}"#, output: FROZEN_EXAMPLE },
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
               plugin (`control.project-plugin`). The answer's `change` rolls it back, the snapshot with it. A version \
               in Rust is turned off with the snapshot — `port.state` is `stale` —; its sources in `rust/src/` stay: \
               after the edit, `plugins.port` — it freezes the draft —, `plugins.port-check` and \
               `plugins.port-activate`, as often as needed.",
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

    PluginsPort(PluginInput) -> PluginsPortAnswer {
        name: "plugins.port",
        summary: "Begins the port of a global plugin to Rust: freezes its draft, writes the start of `rust/src/`, answers the task.",
        text: "A port is a version of the plugin in Rust that runs in place of its TypeScript — faster where the time is \
               its own code — and only once it replays every recording of the plugin as the TypeScript did; the \
               TypeScript stays the specification and the version to go back to. A draft is frozen first, as \
               `plugins.freeze` does: a draft with an error is not, and the error comes with its place. Then \
               `rust/src/lib.rs` of its folder gets the start of the port — a function for each handler its \
               contributions reach, which answers `port.not-ported` until it is ported — unless it is there: a port \
               again keeps the sources and writes only `rust/TASK.md` anew. The answer is the task, the text of \
               `rust/TASK.md` too: the snapshot to port and its modules, the recordings to pass, the handlers and the \
               ones no recording calls, where the sources go and the rules — a panic loses the instance and its \
               memory, so an exception of the TypeScript becomes an `Err`, never an `unwrap`; the texts of the \
               plugin's own errors are repeated word for word; the services are called in the same order. Write only \
               `.rs` files into `rust/src/`: WebCyclone writes the rest of the build. `next` names the methods that \
               come after, as far as this WebCyclone has them. Only a global plugin (`control.project-plugin`). \
               The answer's `change` rolls it back.",
        kind: Kind::Act(&[Effect::PluginFolder]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 256 * KIB, time: Duration::from_secs(60) },
        example: Example {
            input: r#"{"plugin":"acme.letters"}"#,
            output: r#"{"change":"ec21aac","plugin":{"account":{"busiest_code_microseconds":420,"calls":3,"code_microseconds":640,"errors":0,"memory_bytes":1441792,"reloads":1,"total_microseconds":1200,"worst_microseconds":1200},"asking":false,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.letters","frozen":true,"id":"acme.letters","name":"Letters","origin":"global","permissions":[],"port":{"state":"project"},"problems":[],"state":"running","version":"0.1.0"},"task":{"handlers":["command-handler.run","settings-handler.changed"],"modules":["frozen/src/main.ts"],"next":["plugins.port-check","plugins.port-activate"],"recordings":["/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/recordings/counts.json"],"rules":["write only files `.rs` into `rust/src/`, `lib.rs` the root, other files modules of it; WebCyclone writes `Cargo.toml` and the rest of the build itself, in a copy of its own, and reads nothing else of `rust/`","the crate has one dependency, `webcyclone_plugin_sdk`: no other crate, no build script, no procedural macro, no `unsafe`","the version in Rust is the same plugin: the manifest, the permissions, the contributions and the texts of the snapshot are its own; it calls the same services, through `webcyclone_plugin_sdk::api`, and has no file, network, environment, program or thread but the ones the services give","a panic ends the instance and loses its memory: an exception of the TypeScript becomes an `Err`, never an `unwrap`, an `expect` or an index that may be out of bounds","the errors of the plugin itself — `throw new ApiError(…)` — are repeated with the same code, message, expected and fix, word for word: `webcyclone_plugin_sdk::error(code, message, fix)`, or an `ApiError { … }` of its own when the TypeScript gives `expected` too; the replay compares them","the services are called in the order the TypeScript calls them, with the same arguments, and the arguments are computed in the same order: the replay compares the calls of each handler in order","the answers of the handlers are compared as values, an error by its code and its texts, an error of the host by its code; places are not compared","what the plugin reads of the clocks comes back from the recording, reading after reading of each clock in each call: read the time where and as often as the TypeScript reads `Date.now()` and `performance.now()`; past the readings of a call the clocks go on; what it makes of random numbers is not compared","the strings and the positions of the services are in units of UTF-16, as in TypeScript: count and cut text where the TypeScript does with `encode_utf16`; a `Map` and a `Set` keep the order things were put in; sorting strings in TypeScript compares units of UTF-16","the limit of a call is checked at every `.await`: long work without one is stopped by the host with `call.timeout` and ends the instance; while a handler waits at an `.await`, another call of the same instance may run, as in the engine of JavaScript: keep the state of the module in a `thread_local!` and hold no borrow of it across an `.await`","a handler of the start answers `port.not-ported` until it is ported: replace each; you remove an event whose method the default export of the TypeScript does not have, with its line in `activate`","the gate checks that a recording reaches every handler, not every branch of it: record every branch of the TypeScript the work of the plugin depends on — what no recording reaches is not checked"],"snapshot":"/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/frozen","sources":"/Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/src","text":"Port the plugin Letters (acme.letters) to Rust: write `rust/src/` of its folder /Users/me/Library/Application Support/webcyclone/plugins/acme.letters so that the version in Rust does what the TypeScript of its snapshot `frozen/` does, as its recording shows. The task in full — the modules, the handlers, the recordings, the rules — is /Users/me/Library/Application Support/webcyclone/plugins/acme.letters/rust/TASK.md; `rust/src/lib.rs` has a function for each handler, which answers `port.not-ported` until it is ported. Check the sources with `plugins.port-check`: it compiles them as the build of the version in Rust does and answers each message of the compiler with its place in `rust/src/`; correct them until `passed` is true. Turn the version in Rust on with `plugins.port-activate`: it builds the module, replays every recording against it in an instance of its own and turns it on, in place of the TypeScript and without a restart, only when every handler of the start is called by a recording and none of them differs; otherwise `active` is false and `refused` says why, with the messages of the compiler or each difference and its place in the recording, and the TypeScript runs on. A refusal of the gate is an answer; an error of the call means it did not get as far.","uncovered":[],"written":["lib.rs"]}}"#,
        },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginBuiltIn,
            ErrorCode::ControlProjectPlugin,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginFreezeFailed,
            ErrorCode::PortUnwritable,
        ],
        since: "0.10.0",
    }

    PluginsPortCheck(PluginInput) -> PluginsPortCheckAnswer {
        name: "plugins.port-check",
        summary: "Compiles the sources in Rust of a plugin and answers the messages of the compiler with their places.",
        text: "Compiles a copy of `rust/src/` of the folder of the plugin as the build of its version in Rust does, \
               without making the module: in the sandbox of the system, without the network, with the compiler \
               WebCyclone installed, stopped after 60 seconds of the processor, 1 GiB of memory or 10 minutes on the clock \
               (`port.build-stopped`). The answer is \
               `build`: `passed`, and each message with its level, its code (`E0308`), its place in the folder of the \
               plugin (`rust/src/lib.rs`, line and column from 1), what it says at the place and its hints, with the \
               text to put there when the compiler has one. Nothing is written, and the plugin runs on as it did. What \
               the computer lacks is not installed through the control API: the compiler (`port.toolchain-missing`) \
               waits for the person; without the sandbox of the system nothing is compiled (`port.no-sandbox`).",
        kind: Kind::Act(&[Effect::Compile]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: MIB, time: Duration::from_secs(120) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":"acme.word-count","build":{"passed":false,"messages":[{"level":"error","code":"E0433","message":"cannot find module or crate `notifcations` in this scope","place":{"path":"rust/src/lib.rs","line":17,"column":9,"end_line":17,"end_column":21},"hints":[{"level":"help","message":"there is a crate or module with a similar name","place":{"path":"rust/src/lib.rs","line":17,"column":9,"end_line":17,"end_column":21},"replacement":"notifications"}]}]}}"#,
        },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginBuiltIn,
            ErrorCode::PluginNotNow,
            ErrorCode::PortNoProject,
            ErrorCode::PortToolchainMissing,
            ErrorCode::PortNoSandbox,
            ErrorCode::PortBuildStopped,
            ErrorCode::PortBuildFailed,
        ],
        since: "0.10.0",
    }

    PluginsPortActivate(PluginInput) -> PluginsPortActivateAnswer {
        name: "plugins.port-activate",
        summary: "Builds the version in Rust of a plugin, replays every recording against it, turns it on only when all pass.",
        text: "For a frozen global plugin with `rust/src/`. Builds the module as `plugins.port-check` compiles, then \
               replays every recording of the plugin against it in a new instance, as `plugins.test` does. The \
               version in Rust is turned on only when the module built, every handler of the start of the port — the \
               ones its contributions reach — is called by a recording and no recording differs: then it runs in place of the TypeScript without a restart — the \
               instance of the TypeScript ends first, so what the plugin keeps in memory starts anew — and the module \
               and the mark of what was checked are written into its folder (`change`), for the person and for another \
               computer: WebCyclone turns on only what its own gate passed, so a module brought from elsewhere is \
               replayed again first. Every recording is replayed against the frozen TypeScript first: one it does \
               not pass was made on other code than its snapshot and checks nothing. Otherwise `active` is false, \
               `refused` says why and the TypeScript runs on: `port.build-failed` with the messages in `build`, \
               `port.build-stopped`, `port.uncovered-handlers` with `uncovered`, `port.recording-of-other-code` with \
               the replays of the frozen TypeScript in `recordings`, `port.replay-differs` with each \
               difference in `recordings`, read as the ones of `plugins.test`, `plugin.module-refused`. Without \
               recordings nothing is built (`recording.none`). The gate checks an honest port on the recorded \
               scenarios, not a proof: what the version in Rust does on inputs no recording has, or otherwise when it \
               is not replayed, is not checked — tell the person to read `rust/src/` when they did not write the port \
               themselves. A module that failed in its work before is turned on again all the same, and \
               `failed_before` says why it failed. The version in Rust runs until the plugin changes — \
               its snapshot, its sources in Rust, the version of WebCyclone: `port.state` `stale` — or fails in its \
               work: `fell-back`, and its TypeScript runs again by itself. `changes.rollback` of `change` turns it off. \
               A refusal of the gate is an answer, never an error of the call: `active` is false and `refused` has the \
               code. An error of the call means the gate did not get as far: the plugin (`plugin.not-found`, \
               `plugin.not-frozen`, `control.project-plugin`, `port.no-project`), its recordings (`recording.*`), the \
               computer (`port.toolchain-missing`, `port.no-sandbox`) or the disk of WebCyclone (`port.build-failed` \
               that says so). The version in Rust is code you wrote: once it is on, the plugin no longer gets the \
               clipboard and the secrets the person allowed it until they answer again, as after any change of its \
               code by an agent.",
        kind: Kind::Act(&[Effect::Compile, Effect::Replay, Effect::PluginFolder, Effect::PluginCode]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 4 * MIB, time: Duration::from_secs(360) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":{"id":"acme.word-count","name":"Word Count","version":"0.1.0","origin":"global","state":"running","frozen":true,"draft_differs":false,"folder":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count","problems":[],"permissions":[],"asking":false,"account":{"calls":3,"errors":0,"total_microseconds":1840,"worst_microseconds":1210,"memory_bytes":1048576,"reloads":1,"code_microseconds":610,"busiest_code_microseconds":420},"port":{"state":"project"}},"active":false,"refused":{"code":"port.replay-differs","place":"plugin acme.word-count, recordings/count-words.json","message":"the version in Rust differs from 1 recording of 1","expected":"a version in Rust that does what the recordings have","fix":"make the sources in Rust do what the TypeScript did at each difference, then turn it on again"},"build":{"passed":true,"messages":[]},"uncovered":[],"recordings":[{"name":"count-words","passed":false,"calls":4,"replayed":4,"differences":[{"kind":"other-arguments","place":"recordings/count-words.json:22: calls[2] command-handler.run acme.word-count.count, host[1] notifications.show","call":2,"host":1,"line":22,"expected":{"notification":"acme.word-count.counted","arguments":[{"name":"count","value":"120"}]},"found":{"notification":"acme.word-count.counted","arguments":[{"name":"count","value":"119"}]},"message":"the plugin calls notifications.show with other arguments","fix":"if the new arguments are right, write them into calls[2].host[1].args, or record the scenario again; else change the plugin"}]}]}"#,
        },
        errors: &[
            ErrorCode::PluginNotFound,
            ErrorCode::PluginBuiltIn,
            ErrorCode::ControlProjectPlugin,
            ErrorCode::PluginNotNow,
            ErrorCode::PluginNotFrozen,
            ErrorCode::PortNoProject,
            ErrorCode::RecordingNone,
            ErrorCode::RecordingInvalid,
            ErrorCode::RecordingOtherVersion,
            ErrorCode::RecordingTooLarge,
            ErrorCode::RecordingOutside,
            ErrorCode::RecordingTooMany,
            ErrorCode::PortToolchainMissing,
            ErrorCode::PortNoSandbox,
            ErrorCode::PortBuildFailed,
        ],
        since: "0.10.0",
    }

    PluginsPortInfo(PluginInput) -> PluginsPortInfoAnswer {
        name: "plugins.port-info",
        summary: "The port of a plugin in detail: its state and why, what was checked, handlers no recording calls, the computer.",
        text: "What `plugins.list` says of the port of the plugin, and more: `rust/src/` of its folder; what the gate \
               checked when it turned the version in Rust on last — the fingerprints of the snapshot and of the \
               sources, the module, the versions of the contract and of the compiler, the recordings —; the handlers \
               of the start of the port that no recording calls, which keep the version in Rust off; what the computer has for a \
               port: the compiler of WebCyclone and the sandbox of the system. What is missing only the person \
               installs, in WebCyclone. Reading changes nothing.",
        kind: Kind::Read(&[Source::Application, Source::Plugins, Source::Recordings]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 64 * KIB, time: Duration::from_secs(10) },
        example: Example {
            input: r#"{"plugin":"acme.word-count"}"#,
            output: r#"{"plugin":"acme.word-count","port":{"state":"fell-back","reason":{"code":"plugin.trap","place":"plugin acme.word-count, command acme.word-count.count","message":"panicked at rust/src/lib.rs:33:32: index out of bounds","expected":"a call that returns","fix":"return an error instead of the panic","source":{"path":"rust/src/lib.rs","position":{"line":32,"character":31}}}},"sources":"/Users/me/Library/Application Support/webcyclone/plugins/acme.word-count/rust/src","checked":{"snapshot":"9c1f0e2b7a3d4c55","sources":"41aa07e9c2d3b810","module":"5e0f7c1d9a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5","contract":"<CONTRACT_VERSION>","compiler":"1.100.0","recordings":["count-words"]},"uncovered":[],"machine":{"compiler":"installed","sandbox":true}}"#,
        },
        errors: &[ErrorCode::PluginNotFound, ErrorCode::PluginBuiltIn],
        since: "0.10.0",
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
                code_microseconds: account.code_microseconds,
                busiest_code_microseconds: account.busiest_code_microseconds,
            },
            port: Port::of(summary.port),
        }
    }
}

impl Port {
    /// The state of the contract (`plugins.port-state`), the reason apart.
    pub fn of(state: webcyclone_core::api::plugins::PortState) -> Self {
        use webcyclone_core::api::plugins::PortState as Of;
        let (state, reason) = match state {
            Of::None => (PortState::None, None),
            Of::Suggested => (PortState::Suggested, None),
            Of::Project => (PortState::Project, None),
            Of::Active => (PortState::Active, None),
            Of::Stale(error) => (PortState::Stale, Some(Error::from(error))),
            Of::FellBack(error) => (PortState::FellBack, Some(Error::from(error))),
        };
        Self { state, reason }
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
