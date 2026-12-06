//! `webcyclone-probe app …`: the application of the probe without windows (a thread for the main thread), and
//! `webcyclone-probe ctl …`: the command of the agent. In the product both are `webcyclone`: `ctl` is parsed
//! before anything of GPUI starts.
//!
//! `ctl` prints the answer as one line of JSON on the standard output and ends with 0; an error is one line of
//! JSON too, `{"error": {…}}`, and the code says whose it is: 1 the method refused or failed, 2 the command line
//! is wrong, 3 there is no process to talk to.

use std::{
    io::{Read as _, Write as _},
    path::PathBuf,
};

use serde_json::{Map, Value, json};

use crate::{
    client::{self, Choice},
    error::{ApiError, RpcError, rpc},
    mcp, paths,
    server::{self, MainThread as _, Options, ThreadHost},
    state::State,
    table::{self, Kind, Method},
};

pub const OK: u8 = 0;
pub const FAILED: u8 = 1;
pub const USAGE: u8 = 2;
pub const NO_PROCESS: u8 = 3;

fn usage(message: impl Into<String>, fix: impl Into<String>) -> ApiError {
    ApiError::new(
        "control.usage",
        "the command line",
        message,
        "webcyclone ctl [--pid <pid>] [--project <root>] <method> [--<parameter> <value>]… [--json '{…}']",
        fix,
    )
}

fn print_error(error: &RpcError) {
    println!("{}", json!({"error": error.to_json()}));
}

fn exit_for(error: &ApiError) -> u8 {
    match error.code.as_str() {
        "control.not-running"
        | "control.no-such-process"
        | "control.many-processes"
        | "project.not-open"
        | "control.disconnected" => NO_PROCESS,
        "control.usage" => USAGE,
        _ => FAILED,
    }
}

fn fail(error: ApiError) -> u8 {
    let code = exit_for(&error);
    print_error(&RpcError::new(rpc::METHOD_FAILED, error));
    code
}

/// The data directory: `--data-dir`, else `WEBCYCLONE_CONFIG_DIR`. The probe never takes the data directory of
/// the user (the product does: `Paths::of_user`).
fn data_dir(flag: Option<String>) -> Result<PathBuf, ApiError> {
    let from_variable = std::env::var_os("WEBCYCLONE_CONFIG_DIR").filter(|dir| !dir.is_empty());
    match flag
        .map(PathBuf::from)
        .or_else(|| from_variable.map(PathBuf::from))
    {
        Some(dir) => Ok(std::path::absolute(&dir).unwrap_or(dir)),
        None => Err(usage(
            "the probe needs a data directory",
            "pass --data-dir <dir> or set WEBCYCLONE_CONFIG_DIR",
        )),
    }
}

pub fn run(args: &[String]) -> u8 {
    match args.first().map(String::as_str) {
        Some("app") => app(&args[1..]),
        Some("ctl") => ctl(&args[1..]),
        _ => {
            eprintln!(
                "usage: webcyclone-probe app --data-dir <dir> [--safe-mode] [--project <root>]…\n       \
                 webcyclone-probe ctl …"
            );
            USAGE
        }
    }
}

/// The application of the probe: the server and a main thread with the sample state, until the standard input
/// ends. Prints `listening <socket>` once the socket takes connections.
fn app(args: &[String]) -> u8 {
    let (mut dir, mut safe_mode, mut projects, mut short_dir) = (None, false, Vec::new(), None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => dir = args.next().cloned(),
            "--safe-mode" => safe_mode = true,
            "--project" => projects.extend(args.next().map(PathBuf::from)),
            "--short-dir" => short_dir = args.next().map(PathBuf::from),
            other => return fail(usage(format!("unknown argument {other}"), "see the usage")),
        }
    }
    let data_dir = match data_dir(dir) {
        Ok(dir) => dir,
        Err(error) => return fail(error),
    };
    let pid = std::process::id();
    let mut options = Options::new(data_dir, safe_mode);
    options.projects = projects
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let (host, main) = ThreadHost::start(State::sample(pid, safe_mode, projects));
    if let Some(short_dir) = short_dir {
        options.short_dir = short_dir;
    }
    let running = match server::start(options, host.clone()) {
        Ok(running) => running,
        Err(error) => return fail(error),
    };
    let publish = running.publisher();
    let _ = host.post(Box::new(move |state: &mut State| {
        state.on_projects = Some(Box::new(publish))
    }));
    println!("listening {}", running.name().display());
    let _ = std::io::stdout().flush();
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    running.stop();
    host.quit();
    let _ = main.join();
    OK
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

/// The parameters of a call from `--<name> <value>` and `--json`: a value becomes what the input schema says
/// (a string stays a string, `--ms 10` is a number); `--some-name` is `some_name`.
pub fn params(method: &Method, args: &[String]) -> Result<Value, ApiError> {
    let schema = (method.input)();
    let mut object = Map::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(name) = arg.strip_prefix("--") else {
            return Err(usage(
                format!("{arg} is not a parameter"),
                format!("see `webcyclone ctl {} --help`", method.name),
            ));
        };
        let Some(value) = args.next() else {
            return Err(usage(
                format!("{arg} needs a value"),
                format!("see `webcyclone ctl {} --help`", method.name),
            ));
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
        let parsed = match property_type(&schema, &key).as_deref() {
            Some("string") => Value::String(value.clone()),
            Some("boolean") => match value.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => {
                    return Err(usage(
                        format!("--{name} takes true or false"),
                        "write true or false",
                    ));
                }
            },
            _ => serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.clone())),
        };
        object.insert(key, parsed);
    }
    Ok(Value::Object(object))
}

/// `webcyclone ctl --help`: the methods.
pub fn help() -> String {
    let mut text = String::from(
        "webcyclone ctl [--pid <pid>] [--project <root>] <method> [--<parameter> <value>]… [--json '{…}']\n\n\
         Calls a method of the running WebCyclone and prints its answer as JSON. `webcyclone ctl <method> --help` \
         describes one; `webcyclone ctl mcp` is the same methods as a server of MCP on the standard streams.\n\n\
         Methods:\n",
    );
    for method in table::METHODS {
        text.push_str(&format!("  {:<22} {}\n", method.name, method.summary));
    }
    text
}

/// `webcyclone ctl <method> --help`: from the table.
pub fn method_help(method: &Method) -> String {
    let schema = (method.input)();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut line = format!("webcyclone ctl {}", method.name);
    let mut described = String::new();
    if let Some(properties) = schema["properties"].as_object() {
        for (name, property) in properties {
            let flag = name.replace('_', "-");
            let kind = property_type(&schema, name).unwrap_or_else(|| "json".to_owned());
            let needed = required.contains(&name.as_str());
            match needed {
                true => line.push_str(&format!(" --{flag} <{kind}>")),
                false => line.push_str(&format!(" [--{flag} <{kind}>]")),
            }
            let text = property["description"].as_str().unwrap_or("");
            let needed = if needed { "required" } else { "optional" };
            described.push_str(&format!("  --{flag} <{kind}>  {needed}. {text}\n"));
        }
    }
    let kind = match method.kind {
        Kind::Read => "Reads.",
        Kind::Act => "Acts: refused in --safe-mode.",
    };
    format!(
        "{line} [--json '{{…}}']\n\n{}\n{}\n{kind}\n\nParameters:\n{}\nExample: webcyclone ctl {} --json '{}'\n",
        method.summary, method.text, described, method.name, method.example
    )
}

fn ctl(args: &[String]) -> u8 {
    let mut choice = Choice {
        cwd: std::env::current_dir().ok(),
        ..Choice::default()
    };
    let mut dir = None;
    let mut rest = args;
    loop {
        match rest {
            [flag, value, tail @ ..] if flag == "--data-dir" => {
                (dir, rest) = (Some(value.clone()), tail)
            }
            [flag, value, tail @ ..] if flag == "--project" => {
                (choice.project, rest) = (Some(PathBuf::from(value)), tail)
            }
            [flag, value, tail @ ..] if flag == "--pid" => match value.parse() {
                Ok(pid) => (choice.pid, rest) = (Some(pid), tail),
                Err(_) => {
                    return fail(usage(
                        format!("--pid {value} is not a number"),
                        "pass the pid of a process",
                    ));
                }
            },
            _ => break,
        }
    }
    let (name, tail) = match rest {
        [] => {
            print!("{}", help());
            return OK;
        }
        [flag, ..] if flag == "--help" || flag == "-h" => {
            print!("{}", help());
            return OK;
        }
        [name, tail @ ..] => (name.as_str(), tail),
    };
    let data_dir = match data_dir(dir) {
        Ok(dir) => dir,
        Err(error) => return fail(error),
    };
    if name == "mcp" {
        mcp::run(
            data_dir,
            choice,
            std::env::var_os("WEBCYCLONE_PROBE_TOOLS").is_some(),
        );
        return OK;
    }
    let Some(method) = table::find(name) else {
        let error = ApiError::new(
            "control.unknown-method",
            format!("method {name}"),
            format!("there is no method {name}"),
            "a method of `webcyclone ctl --help`",
            "list the methods with `webcyclone ctl --help`",
        );
        print_error(&RpcError::new(rpc::METHOD_NOT_FOUND, error));
        return USAGE;
    };
    if tail.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{}", method_help(method));
        return OK;
    }
    let params = match params(method, tail) {
        Ok(params) => params,
        Err(error) => return fail(error),
    };
    let (_, mut client) = match client::connect_chosen(&data_dir, &choice) {
        Ok(chosen) => chosen,
        Err(error) => return fail(error),
    };
    match client.call(method.name, params) {
        Ok(result) => {
            println!("{result}");
            OK
        }
        Err(error) => {
            let code = match exit_for(&error.error) {
                OK => FAILED,
                code => code,
            };
            print_error(&error);
            code
        }
    }
}

/// For the tests: where `ctl` would look.
pub fn sockets(data_dir: &std::path::Path) -> Vec<paths::Candidate> {
    paths::candidates(data_dir)
}
