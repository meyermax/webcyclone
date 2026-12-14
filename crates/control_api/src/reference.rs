//! The reference of the methods, `docs/agent/methods.md`, made from the table (AG-7; plan of stage 5, decision 4):
//! only the methods that answer, in English, the keys of the schemas sorted whatever the features of `serde_json`
//! (a crate of the build turns on `preserve_order`). A test compares the page in the repository with this, and
//! `sh scripts/update-plugin-api.sh` writes it.

use std::fmt::Write as _;

use serde_json::Value;
use webcyclone_core::ErrorCode;

use crate::{
    errors::class,
    methods::changes::REPOSITORY_ERRORS,
    table::{API_VERSION, KIB, Kind, Method, Scope},
};

/// Where the page is, from the root of the repository.
pub const PAGE: &str = "docs/agent/methods.md";

/// What any method may answer.
pub const EVERY_METHOD: [ErrorCode; 6] = [
    ErrorCode::ControlInvalidParams,
    ErrorCode::ControlAnswerTooLarge,
    ErrorCode::CallTimeout,
    ErrorCode::ControlCancelled,
    ErrorCode::AppQuitting,
    ErrorCode::ControlInternal,
];

/// What a method of a project may answer besides.
pub const EVERY_PROJECT_METHOD: [ErrorCode; 3] = [
    ErrorCode::ProjectNotOpen,
    ErrorCode::ProjectAmbiguous,
    ErrorCode::ProjectClosed,
];

/// The keys of every object in the order of their names.
pub fn sorted(value: Value) -> Value {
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

fn pretty(value: Value) -> String {
    serde_json::to_string_pretty(&sorted(value)).unwrap_or_default()
}

fn codes(codes: &[ErrorCode]) -> String {
    let codes: Vec<String> = codes
        .iter()
        .map(|code| format!("`{}`", code.as_str()))
        .collect();
    codes.join(", ")
}

fn size(bytes: usize) -> String {
    if bytes >= 1024 * KIB {
        format!("{} MiB", bytes / (1024 * KIB))
    } else {
        format!("{} KiB", bytes / KIB)
    }
}

/// Whether the method writes files of the configuration, so that the refusals of the repository reach it.
fn changes_files(method: &Method) -> bool {
    match method.kind {
        Kind::Act(effects) => effects
            .iter()
            .any(|effect| !effect.configuration().is_empty()),
        Kind::Read(_) => false,
    }
}

/// The page for these methods.
pub fn page<'a>(methods: impl IntoIterator<Item = &'a Method>) -> String {
    let methods: Vec<&Method> = methods.into_iter().collect();
    let mut page = String::new();
    let _ = write!(
        page,
        "# Methods of the control API {API_VERSION}\n\n\
         <!-- Generated from the table of methods of WebCyclone; do not edit. -->\n\n\
         Each method is a request of JSON-RPC 2.0 on the socket of WebCyclone, a tool of MCP with the same name \
         (`webcyclone ctl mcp`) and a command, `webcyclone ctl <method>`. The parameters are an object by name, \
         the answer is an object. Only the methods that answer in this version are here.\n\n\
         ## Connecting\n\n\
         A running WebCyclone listens on `<data directory>/control/<pid>.sock`, which only the user who runs it can \
         reach; the data directory is `~/Library/Application Support/webcyclone-data` on macOS, or \
         `$WEBCYCLONE_CONFIG_DIR` when it is set. `webcyclone ctl` and its bridge of MCP find the process themselves: \
         `--pid` or `--project` choose one when several run. The API is on unless the person set `app.control-api` \
         to `false`.\n\n\
         On the socket every message is one line of JSON: a request \
         `{{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"app.info\", \"params\": {{}}}}` and its answer, in any \
         order while several requests are in flight; batches are not taken. \
         `{{\"jsonrpc\": \"2.0\", \"method\": \"rpc.cancel\", \"params\": {{\"id\": 1}}}}` cancels a request, which \
         is then answered once with `control.cancelled`; closing the connection cancels its requests. A request that \
         timed out, was cancelled or lost its connection before it started is never done. A line may be 1 MiB long, \
         a connection may have 8 requests in flight and a process 16 connections; a message must end within 10 s \
         and its answer be read within 10 s.\n\n\
         Who calls goes in the parameters: `\"_meta\": {{\"agent\": \"<your name>\"}}`, one printable line of at \
         most 64 characters that the person sees with the changes you make. `webcyclone ctl` takes it from \
         `--agent` or `$WEBCYCLONE_AGENT`, the bridge of MCP from `--agent`, then the name its client gives, then \
         `$WEBCYCLONE_AGENT`. Without it the agent is named after the way it came: `socket`, `ctl` or `mcp`.\n\n\
         ## Versions\n\n\
         `app.info` gives `api_version`. A new method, a new optional parameter, a new field of an answer or a new \
         value an answer may have raise the minor number: read answers so that a field you do not know does not \
         matter. Anything an agent written for an older version breaks on raises the major number or gives the \
         method a new name. A code of an error never changes its meaning and is never given to another error.\n\n\
         ## Errors\n\n\
         An error is an error of JSON-RPC: `error.code` is its class — {} and {} the message is not JSON-RPC, {} the method \
         is unknown, {} the parameters do not fit, {} the method refused or failed, {} it was cancelled; \
         `error.message` is `<code>: <message>`; `error.data` is the error itself: `code`, `place`, `message`, \
         `expected`, `fix`. Act on `code` and `fix`. In MCP the tool answers with `isError` and the same text.\n\n\
         Every method may answer {}. A method that acts is refused with `control.safe-mode` while WebCyclone runs \
         with `--safe-mode`. A method of a project may answer {}. A method that changes files of the configuration \
         may answer the refusals of its repository: {}.\n\n\
         ## Projects\n\n\
         A method of a project has the parameter `project`: the root of an open project as `app.info` lists it. \
         Without it the only open project is meant.\n\n\
         ## Methods\n",
        class::PARSE_ERROR,
        class::INVALID_REQUEST,
        class::METHOD_NOT_FOUND,
        class::INVALID_PARAMS,
        class::METHOD_FAILED,
        class::CANCELLED,
        codes(&EVERY_METHOD),
        codes(&EVERY_PROJECT_METHOD),
        codes(&REPOSITORY_ERRORS),
    );
    if methods.is_empty() {
        page.push_str("\nNo method answers in this version yet.\n");
    }
    for method in methods {
        let kind = match method.kind {
            Kind::Read(sources) => {
                let what: Vec<&str> = sources.iter().map(|source| source.words()).collect();
                format!("reads {}", what.join(", "))
            }
            Kind::Act(effects) => {
                let what: Vec<&str> = effects.iter().map(|effect| effect.words()).collect();
                format!("acts: {}; refused in `--safe-mode`", what.join(", "))
            }
        };
        let scope = match method.scope {
            Scope::Project => "of a project",
            Scope::Application => "of the application",
        };
        let errors = if method.errors.is_empty() {
            "only the ones of every method".to_owned()
        } else {
            codes(method.errors)
        };
        let repository = if changes_files(method) {
            " and the refusals of the repository"
        } else {
            ""
        };
        let _ = write!(
            page,
            "\n### `{name}`\n\n{summary}\n\n{text}\n\n\
             - Kind: {kind}.\n\
             - Scope: {scope}.\n\
             - Limits: request {input}, answer {output}, {time} s.\n\
             - Since: {since}.\n\
             - Errors: {errors}{repository}.\n\n\
             Example: `webcyclone ctl {name} --json '{example}'` answers\n\n\
             ```json\n{answer}\n```\n\n\
             Parameters:\n\n```json\n{input_schema}\n```\n\n\
             Answer:\n\n```json\n{output_schema}\n```\n",
            name = method.name,
            summary = method.summary,
            text = method.text,
            input = size(method.limits.input),
            output = size(method.limits.output),
            time = method.limits.time.as_secs(),
            since = method.since,
            example = method.example.input,
            answer = pretty(serde_json::from_str(&method.example.answer()).unwrap_or(Value::Null)),
            input_schema = pretty(method.input_schema()),
            output_schema = pretty(method.output_schema()),
        );
    }
    page
}

/// The page of this build: the methods that answer.
pub fn methods_page() -> String {
    page(crate::table::answering())
}

/// Where the shapes of the methods of [`API_VERSION`] are kept, from the root of the repository.
pub const STAMP: &str = "crates/control_api/methods.stamp";

/// What a client depends on in a method: its name, kind, scope, version and the schemas without their words
/// (`description`, `title`). A new word in a text is no change of the API; a new field, type or value is.
pub fn shape(method: &Method) -> Value {
    fn without_words(value: Value) -> Value {
        match value {
            Value::Object(object) => Value::Object(
                object
                    .into_iter()
                    .filter(|(key, _)| key != "description" && key != "title")
                    .map(|(key, value)| (key, without_words(value)))
                    .collect(),
            ),
            Value::Array(items) => Value::Array(items.into_iter().map(without_words).collect()),
            other => other,
        }
    }
    let kind = match method.kind {
        Kind::Read(sources) => serde_json::json!({
            "read": sources.iter().map(|source| format!("{source:?}")).collect::<Vec<_>>(),
        }),
        Kind::Act(effects) => serde_json::json!({
            "act": effects.iter().map(|effect| format!("{effect:?}")).collect::<Vec<_>>(),
        }),
    };
    sorted(serde_json::json!({
        "name": method.name,
        "kind": kind,
        "scope": format!("{:?}", method.scope),
        "since": method.since,
        "input": without_words(method.input_schema()),
        "output": without_words(method.output_schema()),
    }))
}

/// FNV-1a of 64 bits: the same on every machine and version of Rust, enough to see that a shape changed.
fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The stamp of `methods` at `version`: the version, then a fingerprint of the shape of each method by name.
pub fn stamp<'a>(version: &str, methods: impl IntoIterator<Item = &'a Method>) -> String {
    let mut lines: Vec<String> = methods
        .into_iter()
        .map(|method| {
            let shape = serde_json::to_string(&shape(method)).unwrap_or_default();
            format!("{}  {}", fingerprint(&shape), method.name)
        })
        .collect();
    lines.sort_by(|a, b| a[18..].cmp(&b[18..]));
    format!(
        "# The shapes of the methods of the control API (docs/decisions/0092): written by sh \
         scripts/update-plugin-api.sh,\n# compared by a test. A changed shape needs a new API_VERSION.\napi {version}\n{}\n",
        lines.join("\n")
    )
}

fn version_of(stamp: &str) -> Option<(u64, u64, u64)> {
    let line = stamp.lines().find_map(|line| line.strip_prefix("api "))?;
    let mut parts = line.trim().split('.').map(str::parse::<u64>);
    let version = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    parts.next().is_none().then_some(version)
}

fn shapes_of(stamp: &str) -> std::collections::BTreeMap<&str, &str> {
    stamp
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("api "))
        .filter_map(|line| line.split_once("  "))
        .map(|(fingerprint, name)| (name, fingerprint))
        .collect()
}

/// Whether `now` may follow `recorded`: the same shapes, or a greater version. `Err` names what changed.
pub fn version_moved(recorded: &str, now: &str) -> Result<(), String> {
    let (Some(before), Some(after)) = (version_of(recorded), version_of(now)) else {
        return Err("a stamp without a line `api <major>.<minor>.<patch>`".to_owned());
    };
    if after < before {
        return Err(format!(
            "API_VERSION went back from {}.{}.{} to {}.{}.{}: it only grows",
            before.0, before.1, before.2, after.0, after.1, after.2
        ));
    }
    let (old, new) = (shapes_of(recorded), shapes_of(now));
    let mut changed: Vec<String> = Vec::new();
    for (name, fingerprint) in &new {
        match old.get(name) {
            None => changed.push(format!("{name} is new")),
            Some(before) if before != fingerprint => changed.push(format!("{name} changed")),
            Some(_) => {}
        }
    }
    for name in old.keys().filter(|name| !new.contains_key(*name)) {
        changed.push(format!("{name} is gone"));
    }
    if after == before && !changed.is_empty() {
        return Err(format!(
            "the methods changed and API_VERSION is still {}.{}.{}: {}. Raise it in crates/control_api/src/table.rs \
             — the minor number for what an old client does not notice (a new method, a new optional field), the \
             major one for anything else — give new methods `since` of the new version and run sh \
             scripts/update-plugin-api.sh",
            after.0,
            after.1,
            after.2,
            changed.join(", ")
        ));
    }
    Ok(())
}
