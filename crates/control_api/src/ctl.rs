//! `webcyclone ctl`: the command of an agent (plan of stage 5, decision 1; docs/decisions/0091, question 5; 0093).
//!
//! `webcyclone ctl [--pid N] [--project <root>] [--agent <name>] <method> [--<parameter> <value>]… [--json '{…}']`
//! calls a method of the running WebCyclone and prints its answer as one line of JSON on the standard output; an
//! error is one line of JSON too, `{"error": {…}}` with the error of JSON-RPC, and the code of the exit says whose
//! it is: [`FAILED`] the method refused or failed, [`USAGE`] the command line is wrong, [`NO_PROCESS`] there is no
//! process to talk to. `webcyclone ctl [--pid N] [--project <root>] [--agent <name>] mcp` is the bridge of MCP.
//!
//! This is the part for agents: JSON, the parameters from the input schema, the process chosen. The help a person
//! reads is made by the application from its string resources and the table (`crates/app/src/ctl.rs`). Nothing here
//! starts GPUI, wasmtime or a window: `main` parses `ctl` before anything else.

use std::{
    io::Write as _,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};
use webcyclone_core::{ErrorCode, Paths, api::errors::ApiError};

use crate::{
    client::{self, Choice},
    errors::{self, class},
    handler::{Agent, Face},
    table::{self, Method, Scope},
    wire::{self, Caller},
};

pub const OK: u8 = 0;
pub const FAILED: u8 = 1;
pub const USAGE: u8 = 2;
pub const NO_PROCESS: u8 = 3;

/// The variable that names the agent when `--agent` does not.
pub const AGENT_VARIABLE: &str = "WEBCYCLONE_AGENT";

/// What the command line asks for.
#[derive(Debug)]
pub enum Command {
    /// `webcyclone ctl`, `webcyclone ctl --help`: the methods.
    Help,
    /// `webcyclone ctl <method> --help`.
    MethodHelp(&'static Method),
    /// `webcyclone ctl … mcp`.
    Mcp(Target),
    /// `webcyclone ctl … hook <event>`: what Claude Code runs by the folder of its session ([`crate::hook`]).
    Hook { target: Target, event: String },
    /// `webcyclone ctl … <method> …`.
    Call {
        target: Target,
        method: String,
        params: Value,
    },
}

/// Which process, and who asks.
#[derive(Clone, Debug)]
pub struct Target {
    pub choice: Choice,
    /// `--agent`; for MCP the name the client gives wins over the variable.
    pub agent: Option<Agent>,
}

pub fn usage(message: impl Into<String>, fix: impl Into<String>) -> ApiError {
    ErrorCode::ControlUsage.error(
        "the command line",
        message,
        "webcyclone ctl [--pid <pid>] [--project <root>] [--agent <name>] <method> [--<parameter> <value>]… \
         [--json '{…}']",
        fix,
    )
}

/// The code of the exit for an error.
pub fn exit_for(code: &str) -> u8 {
    match code {
        "control.not-running"
        | "control.no-such-process"
        | "control.many-processes"
        | "control.disconnected" => NO_PROCESS,
        "control.usage" | "control.invalid-agent" | "control.unknown-method" => USAGE,
        _ => FAILED,
    }
}

/// Prints an error as `ctl` does and gives the code of the exit.
pub fn fail(class: i64, error: &ApiError) -> u8 {
    print_line(&json!({"error": errors::to_rpc_of(class, error)}));
    exit_for(&error.code)
}

fn print_line(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn property_type(schema: &Value, key: &str) -> Option<String> {
    let kind = schema.pointer(&format!("/properties/{key}/type"))?;
    match kind {
        Value::String(kind) => Some(kind.clone()),
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null")
            .map(str::to_owned),
        _ => None,
    }
}

/// The type a parameter has in the help: the one of its schema, `json` for anything else.
pub fn parameter_type(schema: &Value, key: &str) -> String {
    property_type(schema, key).unwrap_or_else(|| "json".to_owned())
}

/// The parameters of a call from `--<name> <value>` and `--json`: a value becomes what the input schema says (a
/// string stays a string, `--limit 10` is a number); `--some-name` is `some_name`. A method the table does not know
/// takes each value as JSON, else as a string: the server answers it.
pub fn params(method: &str, args: &[String]) -> Result<Value, ApiError> {
    let schema = table::find(method).map(Method::input_schema);
    let help = format!("see `webcyclone ctl {method} --help`");
    let mut object = Map::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(name) = arg.strip_prefix("--").filter(|name| !name.is_empty()) else {
            return Err(usage(format!("{arg} is not a parameter"), help));
        };
        let Some(value) = args.next() else {
            return Err(usage(format!("{arg} needs a value"), help));
        };
        if name == "json" {
            match serde_json::from_str(value) {
                Ok(Value::Object(given)) => object.extend(given),
                _ => {
                    return Err(usage(
                        "--json is not a JSON object",
                        "pass --json '{\"name\": value}'",
                    ));
                }
            }
            continue;
        }
        let key = name.replace('-', "_");
        let kind = schema
            .as_ref()
            .and_then(|schema| property_type(schema, &key));
        let parsed = match kind.as_deref() {
            Some("string") => Value::String(value.clone()),
            Some("boolean") => match value.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => {
                    let message = format!("--{name} takes true or false, not {value}");
                    return Err(usage(message, "write true or false"));
                }
            },
            _ => serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.clone())),
        };
        object.insert(key, parsed);
    }
    Ok(Value::Object(object))
}

/// Reads the command line after `ctl`.
pub fn parse(args: &[String]) -> Result<Command, ApiError> {
    let mut choice = Choice {
        cwd: std::env::current_dir().ok(),
        ..Choice::default()
    };
    let mut agent = None;
    let mut rest = args;
    loop {
        match rest {
            [flag, value, tail @ ..] if flag == "--project" => {
                (choice.project, rest) = (Some(PathBuf::from(value)), tail);
            }
            [flag, value, tail @ ..] if flag == "--pid" => match value.parse() {
                Ok(pid) => (choice.pid, rest) = (Some(pid), tail),
                Err(_) => {
                    let message = format!("--pid {value} is not a number");
                    return Err(usage(message, "pass the pid of a process from app.info"));
                }
            },
            [flag, value, tail @ ..] if flag == "--agent" => {
                (agent, rest) = (Some(Agent::new(value)?), tail);
            }
            [flag] if ["--project", "--pid", "--agent"].contains(&flag.as_str()) => {
                return Err(usage(
                    format!("{flag} needs a value"),
                    "see `webcyclone ctl --help`",
                ));
            }
            _ => break,
        }
    }
    let target = Target { choice, agent };
    match rest {
        [] => Ok(Command::Help),
        [flag, ..] if flag == "--help" || flag == "-h" => Ok(Command::Help),
        [name] if name == "mcp" => Ok(Command::Mcp(target)),
        [name, event] if name == "hook" => Ok(Command::Hook {
            target,
            event: event.clone(),
        }),
        [name, ..] if name.starts_with('-') => Err(usage(
            format!("unknown option {name}"),
            "options of ctl come before the method; see `webcyclone ctl --help`",
        )),
        [name, tail @ ..] => {
            // A method that waits for its handler is no method here: its help and its call are refused alike.
            if tail.iter().any(|arg| arg == "--help" || arg == "-h") {
                return match table::find_answering(name) {
                    Some(method) => Ok(Command::MethodHelp(method)),
                    None => Err(errors::unknown_method(name)),
                };
            }
            if table::find_answering(name).is_none() {
                return Err(errors::unknown_method(name));
            }
            Ok(Command::Call {
                params: params(name, tail)?,
                method: name.clone(),
                target,
            })
        }
    }
}

/// Who calls through `face`: `--agent`, else the name `given` by the client of MCP, else [`AGENT_VARIABLE`], else
/// the face. A name that cannot be shown is not taken from the client or the variable.
pub fn caller(face: Face, flag: Option<&Agent>, given: Option<&str>) -> Caller {
    let variable = std::env::var(AGENT_VARIABLE).ok();
    let named = || {
        let names = given.into_iter().chain(variable.as_deref());
        names.filter_map(|name| Agent::new(name).ok()).next()
    };
    let agent = flag
        .cloned()
        .or_else(named)
        .unwrap_or_else(|| face.unnamed());
    Caller { agent, face }
}

/// The data directory of the user: where the sockets are. Nothing is created.
pub fn data_dir() -> Result<PathBuf, ApiError> {
    Paths::of_user().map(|paths| paths.data_dir().to_owned())
}

/// Calls the method, prints the answer and gives the code of the exit.
pub fn call(data_dir: &Path, target: &Target, method: &str, params: Value) -> u8 {
    let caller = caller(Face::Ctl, target.agent.as_ref(), None);
    let chosen = match client::connect_chosen(data_dir, &target.choice, &caller) {
        Ok(chosen) => chosen,
        Err(error) => return fail(class::METHOD_FAILED, &error),
    };
    let params = with_project(method, params, chosen.project.as_deref());
    let mut client = chosen.client;
    match client.call(method, wire::with_meta(params, &caller)) {
        Ok(result) => {
            print_line(&result);
            OK
        }
        Err((class, error)) => match fail(class, &error) {
            OK => FAILED,
            code => code,
        },
    }
}

/// The parameters of a method of a project name the project `--project` or the current directory chose, unless they
/// name one themselves.
pub fn with_project(method: &str, params: Value, project: Option<&str>) -> Value {
    let of_project = table::find(method).is_some_and(|method| method.scope == Scope::Project);
    match (params, project) {
        (Value::Object(mut object), Some(root)) if of_project => {
            object
                .entry(table::PROJECT)
                .or_insert_with(|| Value::String(root.to_owned()));
            Value::Object(object)
        }
        (params, _) => params,
    }
}
