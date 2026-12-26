//! The client of the socket for `ctl` and the bridge of MCP: blocking, one line out, one line in; and which process of
//! WebCyclone to talk to (docs/decisions/0091; 0093). Neither checks anything a method may do: the server does.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;
use webcyclone_core::{ErrorCode, api::errors::ApiError};

use crate::{
    errors, socket,
    wire::{self, Caller},
};

/// The longest a client waits for an answer: longer than the longest method (600 s, `tests.run`: the question to the person,
/// then the tests).
pub const ANSWER_LIMIT: Duration = Duration::from_secs(630);

pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    next: u64,
}

fn disconnected(error: impl std::fmt::Display) -> ApiError {
    ErrorCode::ControlDisconnected.error(
        "the connection",
        format!("the connection to WebCyclone ended before the answer: {error}"),
        "an answer",
        "check with app.info that WebCyclone runs, then call again",
    )
}

impl Client {
    pub fn connect(socket: &Path) -> std::io::Result<Self> {
        let writer = UnixStream::connect(socket)?;
        writer.set_read_timeout(Some(ANSWER_LIMIT))?;
        let reader = BufReader::new(writer.try_clone()?);
        Ok(Self {
            writer,
            reader,
            next: 1,
        })
    }

    pub fn send_line(&mut self, line: &str) -> std::io::Result<()> {
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")
    }

    /// The next line, without its `\n`; `None` at the end.
    pub fn read_line(&mut self) -> std::io::Result<Option<String>> {
        let mut line = String::new();
        match self.reader.read_line(&mut line)? {
            0 => Ok(None),
            _ => Ok(Some(line.trim_end_matches('\n').to_owned())),
        }
    }

    /// The socket itself: shutting it down ends a call that waits, and the server cancels what is in flight on it.
    pub fn stream(&self) -> std::io::Result<UnixStream> {
        self.writer.try_clone()
    }

    /// Calls `method` and waits for its answer: the result, or the class of JSON-RPC and the error.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, (i64, ApiError)> {
        let id = self.next;
        self.next += 1;
        let failed = |error| (errors::class::METHOD_FAILED, error);
        self.send_line(&wire::request(id, method, &params))
            .map_err(|error| failed(disconnected(error)))?;
        loop {
            let line = self
                .read_line()
                .map_err(|error| failed(disconnected(error)))?;
            let line = line.ok_or_else(|| failed(disconnected("closed by WebCyclone")))?;
            let value: Value =
                serde_json::from_str(&line).map_err(|error| failed(disconnected(error)))?;
            // An answer without an id is about the connection: the peer refused it, a message was too long.
            let answers_this = value.get("id") == Some(&Value::from(id));
            if !answers_this && value.get("id") != Some(&Value::Null) {
                continue;
            }
            if let Some(result) = value.get("result") {
                return Ok(result.clone());
            }
            let error = value.get("error").and_then(errors::from_rpc);
            return Err(error.unwrap_or_else(|| {
                failed(disconnected(
                    "an answer that is neither a result nor an error",
                ))
            }));
        }
    }
}

/// Which process to talk to.
#[derive(Clone, Debug, Default)]
pub struct Choice {
    /// `--pid`.
    pub pid: Option<u32>,
    /// `--project`: the process that has this project open.
    pub project: Option<PathBuf>,
    /// The current directory: when several processes run, the one with a project that contains it.
    pub cwd: Option<PathBuf>,
}

/// The process chosen and a connection to it.
pub struct Chosen {
    pub pid: u32,
    pub client: Client,
    /// The root of the project `--project` or the current directory named, as the process lists it: what a method
    /// of a project is about when its parameters do not say.
    pub project: Option<String>,
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

struct Live {
    pid: u32,
    client: Client,
    projects: Vec<String>,
}

fn not_running(data_dir: &Path) -> ApiError {
    ErrorCode::ControlNotRunning.error(
        format!("data directory {}", data_dir.display()),
        "no WebCyclone of this user runs with this data directory with its control API on",
        "a running WebCyclone",
        "ask the person to start WebCyclone (ctl starts nothing); if it runs, check that the setting \
         app.control-api is not false and that WEBCYCLONE_CONFIG_DIR is the same for both",
    )
}

fn listing<'a>(live: impl Iterator<Item = &'a Live>) -> String {
    let one = |live: &Live| format!("pid {} ({})", live.pid, live.projects.join(", "));
    live.map(one).collect::<Vec<_>>().join("; ")
}

/// The roots of the open projects `app.info` gave.
fn projects_of(info: &Value) -> Vec<String> {
    let projects = info.get("projects").and_then(Value::as_array);
    let roots = projects.into_iter().flatten().filter_map(Value::as_str);
    roots.map(str::to_owned).collect()
}

/// Finds the running processes of `data_dir` — each answers `app.info` from the thread of its server, also while it
/// is busy — and keeps the connection to the one `choice` names.
pub fn connect_chosen(
    data_dir: &Path,
    choice: &Choice,
    caller: &Caller,
) -> Result<Chosen, ApiError> {
    let mut live = Vec::new();
    for candidate in socket::candidates(data_dir) {
        if choice.pid.is_some_and(|pid| pid != candidate.pid) {
            continue;
        }
        let Ok(mut client) = Client::connect(&candidate.socket) else {
            continue;
        };
        let info = client.call("app.info", wire::with_meta(Value::Null, caller));
        let Ok(info) = info else { continue };
        live.push(Live {
            pid: candidate.pid,
            client,
            projects: projects_of(&info),
        });
    }
    if live.is_empty() {
        return Err(match choice.pid {
            Some(pid) => ErrorCode::ControlNoSuchProcess.error(
                format!("--pid {pid}"),
                format!("no WebCyclone with the pid {pid} runs with this data directory"),
                "the pid of a running WebCyclone",
                "leave out --pid, or take one from `webcyclone ctl app.info`",
            ),
            None => not_running(data_dir),
        });
    }
    // The root a process lists that is this directory or, for the current directory, contains it.
    let matching = |live: &Live, wanted: &Path, inside: bool| {
        let wanted = real(wanted);
        live.projects
            .iter()
            .find(|root| {
                let root = real(Path::new(root));
                match inside {
                    true => wanted.starts_with(&root),
                    false => wanted == root,
                }
            })
            .cloned()
    };
    let mut chosen: Vec<(usize, Option<String>)> = Vec::new();
    match (&choice.project, &choice.cwd) {
        (Some(project), _) => {
            for (at, live) in live.iter().enumerate() {
                if let Some(root) = matching(live, project, false) {
                    chosen.push((at, Some(root)));
                }
            }
            if chosen.is_empty() {
                return Err(ErrorCode::ControlNoSuchProcess.error(
                    format!("--project {}", project.display()),
                    "no running WebCyclone has this project open",
                    format!("a project that is open: {}", listing(live.iter())),
                    "pass a root app.info lists, or ask the person to open the project",
                ));
            }
        }
        (None, cwd) => {
            let only = live.len() == 1;
            for (at, one) in live.iter().enumerate() {
                let root = cwd.as_ref().and_then(|cwd| matching(one, cwd, true));
                if root.is_some() || only {
                    chosen.push((at, root));
                }
            }
        }
    }
    let [(at, project)] = chosen.as_slice() else {
        let among = match chosen.is_empty() {
            true => listing(live.iter()),
            false => listing(chosen.iter().map(|(at, _)| &live[*at])),
        };
        return Err(ErrorCode::ControlManyProcesses.error(
            format!("data directory {}", data_dir.display()),
            format!("several WebCyclone processes run: {among}"),
            "one process named by --pid or --project, or a current directory inside its project",
            "add --pid <pid> or --project <root of an open project>",
        ));
    };
    let (at, project) = (*at, project.clone());
    let one = live.swap_remove(at);
    Ok(Chosen {
        pid: one.pid,
        client: one.client,
        project,
    })
}
