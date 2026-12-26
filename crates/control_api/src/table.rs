//! The table of methods: each method is described once — its name, a line and a text for an agent, whether it reads
//! or acts and what, where it runs, the Rust types of its input and of its answer, its limits, examples and the
//! version of the API it came with (AG-1, plan of stage 5, decision 1). The socket, the tools of MCP, the help of
//! `ctl` and the reference page come from here, and nothing else names the methods.
//!
//! A method is a type that implements [`Spec`]; the groups in `methods/` declare them with [`methods!`]. The
//! schemas are JSON Schema 2020-12 made by `schemars` from the types: an object, every subschema inline (no `$ref`),
//! and an input refuses a field it does not know.

use std::time::Duration;

use schemars::{
    JsonSchema, Schema,
    generate::{Contract, SchemaSettings},
    transform::RecursiveTransform,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use webcyclone_core::{ErrorCode, api::errors::ApiError};

/// The version of the control API: its own, not the one of the contract of plugins. Semantic: a method added, an
/// optional field added to an input or to an answer, a new value of an answer an old client may skip — the minor
/// number; anything an old client or an old agent breaks on — the major one, or a new name for the method
/// (`plugins.list2`). `methods.stamp` keeps the shapes of the methods of this version; a test fails when a shape
/// changes and this does not (docs/decisions/0092).
pub const API_VERSION: &str = "0.13.0";

/// The property of the input of a method of a project that names it; the server takes it out before the input is
/// read (see [`Scope::Project`]).
pub const PROJECT: &str = "project";

/// One method.
#[derive(Clone, Copy, Debug)]
pub struct Method {
    /// `<group>.<verb>`: lowercase Latin letters, digits and dashes, one dot. The name of the request of
    /// JSON-RPC, of the tool of MCP and of the subcommand of `ctl`.
    pub name: &'static str,
    /// One line: the description of the tool and the first line of the reference.
    pub summary: &'static str,
    /// What an agent that has no sources needs: what the method does, what has to be done before it, what it
    /// answers, which errors come and what to do about them.
    pub text: &'static str,
    pub kind: Kind,
    pub scope: Scope,
    pub runs: Runs,
    /// The schemas and the reader of the examples, made from the types of [`Spec`].
    pub types: Types,
    pub limits: Limits,
    pub example: Example,
    /// The codes this method itself answers with, besides the ones of every method (the reference lists those
    /// once).
    pub errors: &'static [ErrorCode],
    /// The version of the API the method came with.
    pub since: &'static str,
}

/// A method as a type: the types of its input and of its answer, and its row. [`methods!`] writes the impls.
pub trait Spec: 'static {
    /// Without `project`: the server takes it out (see [`Scope::Project`]).
    type Input: DeserializeOwned + JsonSchema + Send + 'static;
    type Output: Serialize + DeserializeOwned + JsonSchema + Send + 'static;
    const METHOD: Method;
}

/// Whether a method reads or acts, and on what. Both lists are closed (AG-5): no source is a secret of a plugin or
/// the clipboard, no effect gives a permission, trusts a project, turns on a plugin a person turned off or
/// answers a question of a person. A method that needs one of those cannot be described here; adding a variant is a
/// decision of the owner (docs/decisions/0092).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Changes nothing: it answers in `--safe-mode` too.
    Read(&'static [Source]),
    /// Changes something: refused in `--safe-mode` (decision of the owner 0089).
    Act(&'static [Effect]),
}

impl Kind {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read(_))
    }
}

/// What a method that reads looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// The process: its id, versions, the open projects, the safe mode.
    Application,
    /// The pages of `docs/agent` in the binary.
    Documentation,
    /// The description of the contract of plugins that the generator makes from the WIT files.
    Contract,
    /// The registry of a project: its commands with their keys, its settings with their values.
    Registry,
    /// The open documents of a project: paths, versions, the selection, the texts that are not saved.
    Documents,
    /// What the providers of a project published about its files.
    Diagnostics,
    /// What the language servers of a project know about the names in its code, and what its own search finds in its files
    /// (the task L12 of the list of the owner; docs/decisions/0212). Never of a file with passwords and keys.
    Code,
    /// The plugins of a project: states, what they ask for and whether a person allowed it, the costs of their
    /// calls, their console.
    Plugins,
    /// The history of the repository of the configuration.
    History,
    /// The recordings of the calls of a plugin.
    Recordings,
    /// What the third-party plugins of a project show the person: the content of their tool windows and the
    /// results of their search sources — asked of their code the way the window asks, as a call of the agent —,
    /// their notifications and the ones WebCyclone showed about them, their items of the status bar (decision of
    /// the owner 0106, question 5; docs/decisions/0107).
    Shown,
    /// The runs that a project has a name for: their names and kinds, not what the person keeps in them (the task L13 of the
    /// list of the owner, decision of 2026-12-26; docs/decisions/0212, section 10).
    Runs,
    /// The window of a project as the person sees it: its elements and a picture of it, without the terminal and what
    /// the person typed into fields (the requirement RS-4 of stage S; docs/decisions/0165).
    Window,
}

impl Source {
    pub const ALL: [Self; 13] = [
        Self::Application,
        Self::Documentation,
        Self::Contract,
        Self::Registry,
        Self::Documents,
        Self::Diagnostics,
        Self::Code,
        Self::Plugins,
        Self::History,
        Self::Recordings,
        Self::Shown,
        Self::Runs,
        Self::Window,
    ];

    /// For the reference.
    pub fn words(self) -> &'static str {
        match self {
            Self::Application => "the process",
            Self::Documentation => "the documentation",
            Self::Contract => "the contract of plugins",
            Self::Registry => "the registry of the project",
            Self::Documents => "the open documents",
            Self::Diagnostics => "the diagnostics",
            Self::Code => "the code of the project",
            Self::Plugins => "the plugins",
            Self::History => "the history of the configuration",
            Self::Recordings => "the recordings of a plugin",
            Self::Shown => "what the third-party plugins show the person",
            Self::Runs => "the runs of the project",
            Self::Window => "the window as the person sees it",
        }
    }
}

/// What a method that acts changes. Each change of a file is in the directory of the settings and is a commit of
/// the repository of the configuration (AG-4, step 6): [`Effect::configuration`] says where.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effect {
    /// Writes `settings.toml` of the user.
    SettingsFile,
    /// Writes `keymap.toml` of the user.
    KeymapFile,
    /// Writes the folder of a global plugin, `plugins/<id>/`: its files, or its snapshot `frozen/`.
    PluginFolder,
    /// Commits what the agent changed itself in the folder of a global plugin or in the files of the settings;
    /// writes nothing.
    AgentEdits,
    /// Writes back the files of the configuration as they were before changes of an agent: a commit of its own.
    Rollback,
    /// Loads the code of a plugin again in the running application; writes nothing.
    PluginCode,
    /// Runs a command of the registry, as Find Action does, except the ones closed to an agent (step 5); what the
    /// command changes is the command's.
    Command,
    /// Ends the recording of the calls of a plugin and keeps it in `recordings/` of the folder of the plugin
    /// (docs/decisions/0095).
    Recording,
    /// Runs the code of a plugin in a new instance against its recordings; no service is really called.
    Replay,
    /// Calls the handler of a tool window of a plugin with what a person does there — Enter on an element, a selection,
    /// a check box —, as the window does (review B of stage 6, finding 12); writes nothing itself.
    WindowEvent,
    /// Compiles the sources in Rust of a plugin (stage 6, docs/decisions/0125): a copy of them, in the sandbox of the
    /// system, with the compiler WebCyclone installed when a person allowed it, without the network; the compiler
    /// runs, and nothing of the configuration is written. Installing the compiler is not one: only a person allows
    /// that (AG-5).
    Compile,
    /// Changes the code of the project as the person agreed: every call asks in the window, and nothing is remembered (the
    /// task L13 of the list of the owner, decision of 2026-12-26; docs/decisions/0212, section 10). One step of undo.
    ProjectFiles,
    /// Runs a program of the project as the person agreed (L13): a run that the project has a name for, its tests, its
    /// linters. Every call asks in the window with the whole command; there is no method for a command line.
    Program,
}

impl Effect {
    pub const ALL: [Self; 13] = [
        Self::SettingsFile,
        Self::KeymapFile,
        Self::PluginFolder,
        Self::AgentEdits,
        Self::Rollback,
        Self::PluginCode,
        Self::Command,
        Self::Recording,
        Self::Replay,
        Self::Compile,
        Self::WindowEvent,
        Self::ProjectFiles,
        Self::Program,
    ];

    /// What may change in the directory of the settings, relative to it; `<plugin>` is the plugin the method
    /// names. Empty: no file of the configuration. A command may change the settings or the keymap through the
    /// service `settings` (report of the probe of the repository, section 7). A recording is kept in the folder of
    /// its plugin (docs/decisions/0095).
    pub fn configuration(self) -> &'static [&'static str] {
        match self {
            Self::SettingsFile => &["settings.toml"],
            Self::KeymapFile => &["keymap.toml"],
            Self::PluginFolder => &["plugins/<plugin>/"],
            Self::AgentEdits => &["plugins/<plugin>/", "settings.toml", "keymap.toml"],
            Self::Rollback => &["plugins/", "settings.toml", "keymap.toml"],
            Self::Command => &["settings.toml", "keymap.toml"],
            Self::Recording => &["plugins/<plugin>/recordings/"],
            Self::PluginCode
            | Self::Replay
            | Self::WindowEvent
            | Self::Compile
            | Self::ProjectFiles
            | Self::Program => &[],
        }
    }

    /// For the reference.
    pub fn words(self) -> &'static str {
        match self {
            Self::SettingsFile => "the settings file of the user",
            Self::KeymapFile => "the keymap file of the user",
            Self::PluginFolder => "the folder of a global plugin",
            Self::AgentEdits => "commits the edits of the agent",
            Self::Rollback => "rolls back changes of agents",
            Self::PluginCode => "loads the code of a plugin again",
            Self::Command => "runs a command",
            Self::Recording => "keeps the recording of a plugin in its folder",
            Self::Replay => "replays recordings in a new instance",
            Self::WindowEvent => {
                "tells the plugin of a tool window what a person does with an element"
            }
            Self::Compile => {
                "compiles the sources in Rust of a plugin in the sandbox of the system"
            }
            Self::ProjectFiles => "changes the files of the project when the person agrees",
            Self::Program => "runs a program of the project when the person agrees",
        }
    }
}

/// What a method is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The process or the configuration of the user.
    Application,
    /// One open project: the input has the optional property `project`, the root of an open project as
    /// `app.info` lists it; without it, the only open project. The server takes it out of the input, finds the
    /// project ([`crate::project::resolve`]) and gives it to the handler in [`crate::Call`]; the call ends with
    /// `project.closed` when the project closes.
    Project,
}

/// Where a method runs (plan of stage 5, report of the probe of the channel, question 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// On the main thread, with the registry, and answers there in microseconds (AR-4). A call the main thread
    /// did not take before its time is never done.
    Main,
    /// On the thread of the server, from what the main thread last told it: answers while the application is busy.
    Snapshot,
    /// On the thread of the server, without the state of the application: what is in the binary.
    Server,
    /// Starts on the main thread and answers later without holding a thread: waits for a plugin, the disk, `git`
    /// or a copy of a large text. Ends with a cancellation, the end of the application and the closing of its
    /// project.
    Long,
}

impl Runs {
    pub fn words(self) -> &'static str {
        match self {
            Self::Main => "the main thread",
            Self::Snapshot => "the thread of the server, from a snapshot",
            Self::Server => "the thread of the server",
            Self::Long => "starts on the main thread, answers later",
        }
    }
}

/// The limits of a method: a longer request is refused before it is read (`control.too-large`), a longer answer
/// becomes an error that says how to ask for less (`control.answer-too-large`), a longer call ends with
/// `call.timeout` and what did not start is never done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of the parameters of the request as one line of JSON, without `_meta`: the same through every face.
    pub input: usize,
    /// Bytes of the answer.
    pub output: usize,
    pub time: Duration,
}

pub const KIB: usize = 1024;
pub const MIB: usize = 1024 * KIB;

impl Limits {
    /// What most methods need.
    pub const SMALL: Self = Self {
        input: 4 * KIB,
        output: 64 * KIB,
        time: Duration::from_secs(2),
    };
}

/// An example of a call: on the reference page, and a test reads both with the types of the method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Example {
    /// The parameters, without `project`.
    pub input: &'static str,
    /// The answer as written in the row: a version the build knows is named by [`Example::VERSIONS`]; read it with
    /// [`Example::answer`].
    pub output: &'static str,
}

impl Example {
    /// The names an example writes for the versions of this build, and the versions: an example never names a
    /// version that went stale (step 4 of stage 5, docs/decisions/0096).
    pub const VERSIONS: [(&str, &str); 2] = [
        ("<API_VERSION>", API_VERSION),
        ("<CONTRACT_VERSION>", webcyclone_core::api::VERSION),
    ];

    /// The answer of the example as an agent reads it: with the versions of this build.
    pub fn answer(&self) -> String {
        Self::VERSIONS
            .iter()
            .fold(self.output.to_owned(), |answer, (name, version)| {
                answer.replace(name, version)
            })
    }
}

/// What the table knows of the types of a method.
#[derive(Clone, Copy)]
pub struct Types {
    /// The schema of the input as the type has it, without `project`: see [`Method::input_schema`].
    pub input: fn() -> Value,
    pub output: fn() -> Value,
    /// Reads the example of the method with its types: `Err` says what does not fit.
    pub check: fn(&Example) -> Result<(), String>,
}

impl std::fmt::Debug for Types {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Types")
    }
}

impl Types {
    pub const fn of<I, O>() -> Self
    where
        I: DeserializeOwned + JsonSchema,
        O: Serialize + DeserializeOwned + JsonSchema,
    {
        Self {
            input: input_schema::<I>,
            output: output_schema::<O>,
            check: check_example::<I, O>,
        }
    }
}

/// JSON Schema 2020-12 with every subschema inline: a client of MCP need not follow `$ref`. A `format` is only one
/// JSON Schema defines ([`standard_formats`]).
fn settings(contract: Contract) -> SchemaSettings {
    SchemaSettings::draft2020_12()
        .with(|settings| {
            settings.inline_subschemas = true;
            settings.contract = contract;
        })
        .with_transform(RecursiveTransform(standard_formats))
}

/// The values of `format` that JSON Schema 2020-12 defines (its section "Vocabularies for Semantic Content With
/// format").
const STANDARD_FORMATS: [&str; 19] = [
    "date-time",
    "date",
    "time",
    "duration",
    "email",
    "idn-email",
    "hostname",
    "idn-hostname",
    "ipv4",
    "ipv6",
    "uri",
    "uri-reference",
    "iri",
    "iri-reference",
    "uuid",
    "uri-template",
    "json-pointer",
    "relative-json-pointer",
    "regex",
];

/// Takes out a `format` JSON Schema does not define: `schemars` names the Rust type of a number (`uint32`, `uint64`,
/// `int64`, `double`), and the validators of clients of MCP warn about each (review B of stage 5). The range of
/// the type stays in `minimum` and `maximum`, which every validator knows.
fn standard_formats(schema: &mut Schema) {
    let Some(object) = schema.as_object_mut() else {
        return;
    };
    let Some(format) = object.get("format").and_then(Value::as_str) else {
        return;
    };
    if STANDARD_FORMATS.contains(&format) {
        return;
    }
    let range: Option<(i64, i64)> = match format {
        "uint32" => Some((0, i64::from(u32::MAX))),
        "int32" => Some((i64::from(i32::MIN), i64::from(i32::MAX))),
        _ => None,
    };
    object.remove("format");
    if let Some((least, most)) = range {
        object.entry("minimum").or_insert(least.into());
        object.entry("maximum").or_insert(most.into());
    }
}

/// How an input is read.
pub fn input_schema<T: JsonSchema>() -> Value {
    settings(Contract::Deserialize)
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// How an answer is written: a field that is left out when it is absent is not required.
pub fn output_schema<T: JsonSchema>() -> Value {
    settings(Contract::Serialize)
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

fn check_example<I, O>(example: &Example) -> Result<(), String>
where
    I: DeserializeOwned,
    O: Serialize + DeserializeOwned,
{
    let input: Value =
        serde_json::from_str(example.input).map_err(|error| format!("input: {error}"))?;
    serde_json::from_value::<I>(input).map_err(|error| format!("input: {error}"))?;
    let output: Value =
        serde_json::from_str(&example.answer()).map_err(|error| format!("output: {error}"))?;
    let read: O =
        serde_json::from_value(output.clone()).map_err(|error| format!("output: {error}"))?;
    // A field the type does not have would be dropped on the way: the example would show an answer that never comes.
    let written = serde_json::to_value(read).map_err(|error| format!("output: {error}"))?;
    if written != output {
        return Err(format!(
            "output: the type writes {written}, the example is {output}"
        ));
    }
    Ok(())
}

impl Method {
    /// The schema of the input an agent sends: the one of the type, with `project` for a method of a project.
    pub fn input_schema(&self) -> Value {
        let mut schema = (self.types.input)();
        if self.scope == Scope::Project
            && let Some(object) = schema.as_object_mut()
        {
            // An input of no parameters of its own still takes `project`: the schema says so (review B of stage 5).
            if !object.contains_key("properties") {
                object.insert("properties".to_owned(), Value::Object(Map::new()));
                if object.get("description").and_then(Value::as_str) == Some("No parameters.") {
                    object.insert(
                        "description".to_owned(),
                        "No parameters but `project`.".into(),
                    );
                }
            }
            let Some(properties) = object.get_mut("properties").and_then(Value::as_object_mut)
            else {
                return schema;
            };
            properties.insert(
                PROJECT.to_owned(),
                serde_json::json!({
                    "description": "The root of an open project, as app.info lists it. Without it: the only open \
                                    project.",
                    "type": "string",
                }),
            );
        }
        schema
    }

    pub fn output_schema(&self) -> Value {
        (self.types.output)()
    }

    pub fn is_project(&self) -> bool {
        self.scope == Scope::Project
    }

    /// Takes `project` out of the parameters of a method of a project; the rest is the input of the type. A
    /// method of the application leaves them as they are: its type refuses `project` as any unknown field.
    pub fn take_project(&self, params: &mut Value) -> Result<Option<String>, ApiError> {
        if self.scope != Scope::Project {
            return Ok(None);
        }
        let Some(object) = params.as_object_mut() else {
            return Ok(None);
        };
        match object.remove(PROJECT) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(root)) => Ok(Some(root)),
            Some(other) => Err(crate::errors::invalid_params(
                self.name,
                format!("params.{PROJECT} is {other}, not a string"),
            )),
        }
    }
}

/// Reads the parameters of `method` into its input: an object (by name), or nothing for `{}`.
pub fn parse<T: DeserializeOwned>(method: &str, params: Value) -> Result<T, ApiError> {
    let params = match params {
        Value::Null => Value::Object(Map::new()),
        params @ Value::Object(_) => params,
        // serde would read a struct from an array too: the API names its parameters.
        other => {
            let shown = match other {
                Value::Array(_) => "an array",
                Value::String(_) => "a string",
                Value::Number(_) => "a number",
                _ => "a boolean",
            };
            return Err(crate::errors::invalid_params(
                method,
                format!("the parameters are {shown}, not an object"),
            ));
        }
    };
    out_of_range(method, &params)?;
    serde_json::from_value(params)
        .map_err(|error| crate::errors::invalid_params(method, error.to_string()))
}

/// A number of the parameters outside the range the input schema of `method` names (`minimum`, `maximum` of a
/// parameter): serde reads any number of the type, and the schema the agent reads promises the range — each method
/// has it checked here, before its handler, in the same words (`changes.list` took `limit: 0` before).
fn out_of_range(method: &str, params: &Value) -> Result<(), ApiError> {
    static RANGES: std::sync::OnceLock<Vec<(&'static str, String, f64, f64)>> =
        std::sync::OnceLock::new();
    let ranges = RANGES.get_or_init(|| {
        let mut ranges = Vec::new();
        for method in all() {
            let schema = method.input_schema();
            let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
                continue;
            };
            for (name, property) in properties {
                let least = property.get("minimum").and_then(Value::as_f64);
                let most = property.get("maximum").and_then(Value::as_f64);
                if least.is_some() || most.is_some() {
                    let least = least.unwrap_or(f64::NEG_INFINITY);
                    let most = most.unwrap_or(f64::INFINITY);
                    ranges.push((method.name, name.clone(), least, most));
                }
            }
        }
        ranges
    });
    for (_, name, least, most) in ranges.iter().filter(|(of, ..)| *of == method) {
        let Some(number) = params.get(name).filter(|value| value.is_number()) else {
            continue;
        };
        if number
            .as_f64()
            .is_some_and(|value| value < *least || value > *most)
        {
            return Err(crate::errors::invalid_params(
                method,
                format!("`{name}` is {number}, not {least} to {most}"),
            ));
        }
    }
    Ok(())
}

/// Declares the methods of a group: for each, a type that implements [`Spec`] with its row, and the constant
/// `METHODS` of the group, in the order of the reference.
macro_rules! methods {
    ($(
        $(#[$meta:meta])*
        $marker:ident($input:ty) -> $output:ty {
            $($field:ident: $value:expr,)*
        }
    )*) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy, Debug)]
            pub struct $marker;

            impl $crate::table::Spec for $marker {
                type Input = $input;
                type Output = $output;
                const METHOD: $crate::table::Method = $crate::table::Method {
                    types: $crate::table::Types::of::<$input, $output>(),
                    $($field: $value,)*
                };
            }
        )*

        /// The methods of this group, in the order of the reference.
        pub const METHODS: &[$crate::table::Method] =
            &[$(<$marker as $crate::table::Spec>::METHOD),*];
    };
}

pub(crate) use methods;

/// Every method, group after group in the order of the reference and of `tools/list` (MCP asks for a stable order).
pub fn all() -> impl Iterator<Item = &'static Method> {
    crate::methods::GROUPS.iter().flat_map(|group| group.iter())
}

pub fn find(name: &str) -> Option<&'static Method> {
    all().find(|method| method.name == name)
}

/// The method `name` when it answers: what a face that an agent reads — the help of `ctl`, the tools of MCP — looks a
/// name up in, so that a method waiting for its handler is as unknown there as a name of no method.
pub fn find_answering(name: &str) -> Option<&'static Method> {
    answering().find(|method| method.name == name)
}

/// The methods that answer: the ones with a handler, that is every one that is not in [`crate::NOT_YET`]. The
/// reference, the tools of MCP and the help of `ctl` name only these: an agent never sees a method that does not
/// answer.
pub fn answering() -> impl Iterator<Item = &'static Method> {
    all().filter(|method| !crate::not_yet::is_waiting(method.name))
}

/// Why `name` is not a name of a method: lowercase Latin letters, digits and single dashes in two parts joined by
/// a dot, each part starting with a letter, at most 64 characters. It fits the names of the tools of MCP (1–128 of
/// `A-Za-z0-9_.-`) and leaves the mangling of a client (`.` to `_`) unique.
pub fn name_problem(name: &str) -> Option<String> {
    if name.len() > 64 {
        return Some(format!("{name}: longer than 64 characters"));
    }
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() != 2 {
        return Some(format!("{name}: not `<group>.<verb>`"));
    }
    for part in parts {
        let words_valid = part.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        });
        if !words_valid || !part.starts_with(|first: char| first.is_ascii_lowercase()) {
            return Some(format!(
                "{name}: `{part}` is not lowercase Latin letters, digits and single dashes starting with a letter"
            ));
        }
    }
    None
}
