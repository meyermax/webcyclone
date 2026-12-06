//! The table of methods: each method is described once — its name, a line and a text, the schema of its input and
//! of its answer, whether it reads or acts, its limits, an example — and the socket, the tools of MCP, the
//! subcommands of `ctl` and the reference page come from here (AG-1, plan of stage 5, decision 1).

use std::time::Duration;

use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    error::ApiError,
    state::{PluginInfo, State},
};

/// The version of the control API. A method that changes its input or its answer in a way an old client breaks
/// on takes a new name (`plugins.list2`) or the major number moves; added optional fields do not.
pub const API_VERSION: &str = "0.1.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Changes nothing: allowed in `--safe-mode`.
    Read,
    /// Changes something: refused in `--safe-mode` (the interpretations of the plan of stage 5, decision of the owner 0089).
    Act,
}

/// Where a method runs.
#[derive(Clone, Copy)]
pub enum Runs {
    /// On the main thread, with the registry; must take microseconds there (AR-4).
    Main(fn(&mut State, Value) -> Result<Value, ApiError>),
    /// On the thread of the server, without the registry.
    Here(fn(Value) -> Result<Value, ApiError>),
    /// Waits on the thread of the server without holding it: the stand-in for a long method (the tests of a
    /// plugin). Probe only.
    Wait,
    /// On the thread of the server, from what the main thread last told it: `app.info`.
    Info,
}

#[derive(Clone, Copy)]
pub struct Method {
    /// `<area>.<verb>`, the name in the socket, the tool of MCP and the subcommand of `ctl`.
    pub name: &'static str,
    /// One line.
    pub summary: &'static str,
    /// What it does, what it refuses and why: the reference page and the description of the tool.
    pub text: &'static str,
    pub kind: Kind,
    pub input: fn() -> Value,
    pub output: fn() -> Value,
    pub runs: Runs,
    /// The largest line of a request with this method, in bytes.
    pub max_input: usize,
    /// The largest answer, in bytes: a bigger one is an error that says how to ask for less.
    pub max_output: usize,
    /// How long the method may take before the caller gets `call.timeout`.
    pub timeout: Duration,
    /// The parameters of an example call: on the reference page, and a test calls it.
    pub example: &'static str,
    /// Not a method of the product: a stand-in the tests of the probe need.
    pub probe_only: bool,
}

/// A schema of JSON Schema 2020-12 with the definitions inlined: a client of MCP need not follow `$ref`.
pub fn schema<T: JsonSchema>() -> Value {
    SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Reads the parameters of `method`: an object (by name), or nothing for `{}`.
pub fn parse<T: DeserializeOwned>(method: &str, params: Value) -> Result<T, ApiError> {
    let params = match params {
        Value::Null => json!({}),
        params @ Value::Object(_) => params,
        // serde would read a struct from an array too: the API names its parameters.
        _ => {
            return Err(ApiError::new(
                "control.invalid-params",
                format!("method {method}, params"),
                "the parameters are not an object",
                "parameters by name: an object, or no params",
                format!("send {{\"params\": {{…}}}}; see `webcyclone ctl {method} --help`"),
            ));
        }
    };
    serde_json::from_value(params).map_err(|error| {
        ApiError::new(
            "control.invalid-params",
            format!("method {method}, params"),
            error.to_string(),
            format!("parameters that match the input schema of {method}"),
            format!(
                "see `webcyclone ctl {method} --help` or the tool {method} of MCP for the schema"
            ),
        )
    })
}

fn to_value<T: Serialize>(value: T) -> Result<Value, ApiError> {
    serde_json::to_value(value).map_err(|error| {
        ApiError::new(
            "control.internal",
            "the answer",
            error.to_string(),
            "an answer that serializes",
            "report it: this is a mistake of WebCyclone",
        )
    })
}

// ---- app.info

/// No parameters.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

/// The process the client is connected to.
#[derive(Serialize, JsonSchema)]
pub struct AppInfo {
    /// The process: what `--pid` of `ctl` names.
    pub pid: u32,
    /// The version of the control API.
    pub api_version: String,
    /// Started with `--safe-mode`: only the methods that read answer.
    pub safe_mode: bool,
    /// The roots of the open projects: what `--project` of `ctl` names.
    pub projects: Vec<String>,
}

fn projects(state: &State) -> Vec<String> {
    let path = |path: &std::path::PathBuf| path.display().to_string();
    state.projects.iter().map(path).collect()
}

// ---- plugins.list

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginsListInput {
    /// The root of an open project: its plugins in `.webcyclone/plugins` too. Without it, the global ones only.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct PluginsList {
    /// The plugins in the order of their identifiers.
    pub plugins: Vec<PluginInfo>,
}

fn plugins_list(state: &mut State, params: Value) -> Result<Value, ApiError> {
    let input: PluginsListInput = parse("plugins.list", params)?;
    if let Some(project) = &input.project {
        open_project(state, "plugins.list", project)?;
    }
    let mut plugins = state.plugins.clone();
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    to_value(PluginsList { plugins })
}

fn open_project(state: &State, method: &str, project: &str) -> Result<(), ApiError> {
    if state
        .projects
        .iter()
        .any(|open| open.as_os_str() == project)
    {
        return Ok(());
    }
    Err(ApiError::new(
        "project.not-open",
        format!("method {method}, params.project"),
        format!("{project} is not open in this process"),
        format!("one of the open projects: {}", projects(state).join(", ")),
        "open it in WebCyclone, or name the process that has it open: `ctl --project <root>`",
    ))
}

// ---- commands.execute

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExecuteInput {
    /// The identifier of a command of the registry: `acme.hello.say-hello`.
    pub command: String,
    /// The root of the open project to run it in; without it, the project in front.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Executed {
    /// The command that ran.
    pub command: String,
    /// The project it ran in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

fn commands_execute(state: &mut State, params: Value) -> Result<Value, ApiError> {
    let input: ExecuteInput = parse("commands.execute", params)?;
    crate::policy::may_execute(state, &input.command)?;
    if let Some(project) = &input.project {
        open_project(state, "commands.execute", project)?;
    }
    state.executed.push(input.command.clone());
    to_value(Executed {
        command: input.command,
        project: input.project,
    })
}

// ---- docs.get

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocsInput {
    /// A page of `docs/agent`: `index.md`, `methods.md`. Without it, `index.md`.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Doc {
    /// The page.
    pub path: String,
    /// Its Markdown.
    pub text: String,
}

/// The pages, in the binary (plan of stage 5, decision 4): `docs.get` and the resources of MCP give the same.
pub fn doc_paths() -> [&'static str; 2] {
    ["index.md", "methods.md"]
}

pub fn doc(path: &str) -> Option<String> {
    match path {
        "index.md" => Some(INDEX.to_owned()),
        "methods.md" => Some(reference_page()),
        _ => None,
    }
}

const INDEX: &str = "# WebCyclone control API\n\nA probe. The methods are in `methods.md`.\n";

fn docs_get(params: Value) -> Result<Value, ApiError> {
    let input: DocsInput = parse("docs.get", params)?;
    let path = input.path.unwrap_or_else(|| "index.md".to_owned());
    match doc(&path) {
        Some(text) => to_value(Doc { path, text }),
        None => Err(ApiError::new(
            "docs.not-found",
            "method docs.get, params.path",
            format!("there is no page {path}"),
            format!("one of: {}", doc_paths().join(", ")),
            "call docs.get without a path for the index",
        )),
    }
}

// ---- probe.wait, probe.block-main

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitInput {
    /// How long, in milliseconds, at most 60000.
    #[schemars(range(max = 60000))]
    pub ms: u64,
    /// The root of an open project the wait belongs to: closing it ends the wait.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Waited {
    /// How long it waited.
    pub waited_ms: u64,
}

fn block_main(_: &mut State, params: Value) -> Result<Value, ApiError> {
    let input: WaitInput = parse("probe.block-main", params)?;
    std::thread::sleep(Duration::from_millis(input.ms.min(60_000)));
    to_value(Waited {
        waited_ms: input.ms,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CloseInput {
    /// The root of an open project.
    pub project: String,
}

/// What a person does when they close a project: the probe has no window to close it in.
fn close_project(state: &mut State, params: Value) -> Result<Value, ApiError> {
    let input: CloseInput = parse("probe.close-project", params)?;
    open_project(state, "probe.close-project", &input.project)?;
    state
        .projects
        .retain(|open| open.as_os_str() != input.project.as_str());
    if let Some(publish) = &state.on_projects {
        publish(projects(state));
    }
    Ok(json!({}))
}

#[derive(Serialize, JsonSchema)]
pub struct ExecutedList {
    /// What `commands.execute` ran, in order.
    pub executed: Vec<String>,
}

fn executed(state: &mut State, params: Value) -> Result<Value, ApiError> {
    let NoInput {} = parse("probe.executed", params)?;
    to_value(ExecutedList {
        executed: state.executed.clone(),
    })
}

const KIB: usize = 1024;

/// The methods. The order is the order of the reference page and of `tools/list` (MCP 2026-07-28 asks for a
/// stable order).
pub static METHODS: &[Method] = &[
    Method {
        name: "app.info",
        summary: "Which process this is: its pid, the version of the API, the safe mode, the open projects.",
        text: "Answers at once, also while the application is busy: the thread of the server keeps what the main \
               thread last told it. `ctl` asks every running process this to pick the one named by `--pid` or \
               `--project`.",
        kind: Kind::Read,
        input: schema::<NoInput>,
        output: schema::<AppInfo>,
        runs: Runs::Info,
        max_input: 4 * KIB,
        max_output: 256 * KIB,
        timeout: Duration::from_secs(2),
        example: "{}",
        probe_only: false,
    },
    Method {
        name: "plugins.list",
        summary: "The third-party plugins with their state, scope and number of calls.",
        text: "Global plugins always; the plugins of a project when `project` names an open one. In `--safe-mode` \
               the list is empty: no plugin is looked for (PL-19).",
        kind: Kind::Read,
        input: schema::<PluginsListInput>,
        output: schema::<PluginsList>,
        runs: Runs::Main(plugins_list),
        max_input: 4 * KIB,
        max_output: 1024 * KIB,
        timeout: Duration::from_secs(2),
        example: "{}",
        probe_only: false,
    },
    Method {
        name: "commands.execute",
        summary: "Runs a command of the registry, as Find Action does.",
        text: "Refuses the commands only a person runs (permissions, trust, switching plugins on and off), the \
               answers of confirmations and the commands of the clipboard (AG-5). Refused in `--safe-mode`.",
        kind: Kind::Act,
        input: schema::<ExecuteInput>,
        output: schema::<Executed>,
        runs: Runs::Main(commands_execute),
        max_input: 4 * KIB,
        max_output: 4 * KIB,
        timeout: Duration::from_secs(2),
        example: r#"{"command":"acme.hello.say-hello"}"#,
        probe_only: false,
    },
    Method {
        name: "docs.get",
        summary: "A page of the documentation for agents, from the binary.",
        text: "The same pages as the resources of MCP. Without `path`, the index.",
        kind: Kind::Read,
        input: schema::<DocsInput>,
        output: schema::<Doc>,
        runs: Runs::Here(docs_get),
        max_input: 4 * KIB,
        max_output: 4096 * KIB,
        timeout: Duration::from_secs(2),
        example: r#"{"path":"index.md"}"#,
        probe_only: false,
    },
    Method {
        name: "probe.wait",
        summary: "Probe only: waits without holding a thread, like a long method.",
        text: "Ends with `project.closed` when its project closes, with `app.quitting` when the application \
               quits, with the error -32800 when the client cancels it.",
        kind: Kind::Read,
        input: schema::<WaitInput>,
        output: schema::<Waited>,
        runs: Runs::Wait,
        max_input: 4 * KIB,
        max_output: 4 * KIB,
        timeout: Duration::from_secs(61),
        example: r#"{"ms":1}"#,
        probe_only: true,
    },
    Method {
        name: "probe.block-main",
        summary: "Probe only: holds the main thread, like a busy frame.",
        text: "What a method on the main thread meets when the application does not answer in time.",
        kind: Kind::Read,
        input: schema::<WaitInput>,
        output: schema::<Waited>,
        runs: Runs::Main(block_main),
        max_input: 4 * KIB,
        max_output: 4 * KIB,
        timeout: Duration::from_secs(61),
        example: r#"{"ms":1}"#,
        probe_only: true,
    },
    Method {
        name: "probe.close-project",
        summary: "Probe only: closes a project, as a person does.",
        text: "The requests that wait for the project end with `project.closed`.",
        kind: Kind::Act,
        input: schema::<CloseInput>,
        output: schema::<NoInput>,
        runs: Runs::Main(close_project),
        max_input: 4 * KIB,
        max_output: 4 * KIB,
        timeout: Duration::from_secs(2),
        example: r#"{"project":"/nowhere"}"#,
        probe_only: true,
    },
    Method {
        name: "probe.executed",
        summary: "Probe only: what commands.execute ran.",
        text: "For the tests of other processes.",
        kind: Kind::Read,
        input: schema::<NoInput>,
        output: schema::<ExecutedList>,
        runs: Runs::Main(executed),
        max_input: 4 * KIB,
        max_output: 64 * KIB,
        timeout: Duration::from_secs(2),
        example: "{}",
        probe_only: true,
    },
];

pub fn find(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|method| method.name == name)
}

/// The keys in the order of their names, whatever the features of serde_json: a crate that turns on
/// `preserve_order` elsewhere in the build (GPUI does) would change the page otherwise.
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut entries: Vec<(String, Value)> = object.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, sorted(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

/// The reference page of the methods, made from the table: what `docs.get` gives as `methods.md` and what
/// `docs/methods.md` of the probe keeps (a test compares them).
pub fn reference_page() -> String {
    let mut page = format!(
        "# Methods of the control API {API_VERSION}\n\nGenerated from the table of methods. Each method is a \
         request of JSON-RPC 2.0 on the socket, a tool of MCP with the same name, and `webcyclone ctl <method>`.\n"
    );
    for method in METHODS {
        let kind = match method.kind {
            Kind::Read => "reads",
            Kind::Act => "acts; refused in `--safe-mode`",
        };
        let pretty =
            |value: Value| serde_json::to_string_pretty(&sorted(value)).unwrap_or_default();
        page.push_str(&format!(
            "\n## `{}`\n\n{}\n\n{} Kind: {kind}. Limits: request {} KiB, answer {} KiB, {} s.\n\nExample: \
             `webcyclone ctl {} --json '{}'`\n\n### Input\n\n```json\n{}\n```\n\n### Answer\n\n```json\n{}\n```\n",
            method.name,
            method.summary,
            method.text,
            method.max_input / KIB,
            method.max_output / KIB,
            method.timeout.as_secs(),
            method.name,
            method.example,
            pretty((method.input)()),
            pretty((method.output)()),
        ));
    }
    page
}
