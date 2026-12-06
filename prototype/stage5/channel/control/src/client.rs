//! The client of the socket for `ctl` and the bridges: blocking, one line out, one line in.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;

use crate::{
    error::{ApiError, RpcError, rpc},
    jsonrpc,
    paths::{self, Candidate},
};

pub struct Client {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    next: u64,
}

fn disconnected(error: impl std::fmt::Display) -> RpcError {
    RpcError::new(
        rpc::INTERNAL_ERROR,
        ApiError::new(
            "control.disconnected",
            "the connection",
            format!("the connection to WebCyclone ended: {error}"),
            "an answer",
            "check that WebCyclone still runs, then repeat the request",
        ),
    )
}

impl Client {
    pub fn connect(socket: &Path) -> std::io::Result<Self> {
        let writer = UnixStream::connect(socket)?;
        // The longest method takes 61 s; a server that says nothing for longer is gone.
        writer.set_read_timeout(Some(Duration::from_secs(70)))?;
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

    /// The socket itself: shutting it down ends a call that waits (and the server cancels what is in flight).
    pub fn stream(&self) -> std::io::Result<UnixStream> {
        self.writer.try_clone()
    }

    /// The two ends, for a client that reads in a thread of its own.
    pub fn into_parts(self) -> (UnixStream, BufReader<UnixStream>) {
        (self.writer, self.reader)
    }

    /// Calls `method` and waits for its answer.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = self.next;
        self.next += 1;
        self.send_line(&jsonrpc::request(id, method, &params))
            .map_err(disconnected)?;
        loop {
            let line = self.read_line().map_err(disconnected)?;
            let line = line.ok_or_else(|| disconnected("closed by WebCyclone"))?;
            let value: Value = serde_json::from_str(&line).map_err(disconnected)?;
            // An answer without an id is about the connection: the peer refused it, a message was too long.
            let answers_this = value.get("id") == Some(&Value::from(id));
            if !answers_this && value.get("id") != Some(&Value::Null) {
                continue;
            }
            if let Some(result) = value.get("result") {
                return Ok(result.clone());
            }
            let error = value.get("error").and_then(RpcError::from_json);
            return Err(error.unwrap_or_else(|| {
                disconnected("an answer that is neither a result nor an error")
            }));
        }
    }
}

/// Which process `ctl` talks to.
#[derive(Clone, Debug, Default)]
pub struct Choice {
    /// `--pid`.
    pub pid: Option<u32>,
    /// `--project`: the process that has this project open.
    pub project: Option<PathBuf>,
    /// The current directory: when several processes run, the one with a project that contains it.
    pub cwd: Option<PathBuf>,
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

struct Live {
    candidate: Candidate,
    projects: Vec<PathBuf>,
}

fn not_running(data_dir: &Path) -> ApiError {
    ApiError::new(
        "control.not-running",
        format!("data directory {}", data_dir.display()),
        "no WebCyclone of this user runs with this data directory",
        "a running WebCyclone with the control API on",
        "start WebCyclone (ctl does not start it); if it runs, check that the setting control-api.enabled is not \
         false and that WEBCYCLONE_CONFIG_DIR is the same for both",
    )
}

fn listing(live: &[Live]) -> String {
    let one = |live: &Live| {
        let projects: Vec<String> = live
            .projects
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        format!("pid {} ({})", live.candidate.pid, projects.join(", "))
    };
    live.iter().map(one).collect::<Vec<_>>().join("; ")
}

/// Finds the running processes of `data_dir` and connects to the one `choice` names.
pub fn connect_chosen(data_dir: &Path, choice: &Choice) -> Result<(u32, Client), ApiError> {
    let candidates = paths::candidates(data_dir);
    let mut live = Vec::new();
    for candidate in candidates {
        if let Some(pid) = choice.pid
            && pid != candidate.pid
        {
            continue;
        }
        let Ok(mut client) = Client::connect(&candidate.socket) else {
            continue;
        };
        let projects = match client.call("app.info", Value::Null) {
            Ok(info) => info["projects"]
                .as_array()
                .map(|projects| {
                    projects
                        .iter()
                        .filter_map(Value::as_str)
                        .map(PathBuf::from)
                        .collect()
                })
                .unwrap_or_default(),
            Err(_) => continue,
        };
        live.push(Live {
            candidate,
            projects,
        });
    }
    if live.is_empty() {
        return Err(match choice.pid {
            Some(pid) => ApiError::new(
                "control.no-such-process",
                format!("--pid {pid}"),
                format!("no WebCyclone with the pid {pid} runs with this data directory"),
                "the pid of a running WebCyclone",
                "leave out --pid, or take one from `webcyclone ctl app.info`",
            ),
            None => not_running(data_dir),
        });
    }
    let chosen: Vec<&Live> = match (&choice.project, &choice.cwd) {
        (Some(project), _) => {
            let project = real(project);
            let has = |live: &&Live| live.projects.iter().any(|open| real(open) == project);
            let found: Vec<&Live> = live.iter().filter(has).collect();
            if found.is_empty() {
                return Err(ApiError::new(
                    "project.not-open",
                    format!("--project {}", project.display()),
                    "no running WebCyclone has this project open",
                    format!("a project that is open: {}", listing(&live)),
                    "open the project in WebCyclone first",
                ));
            }
            found
        }
        (None, _) if live.len() == 1 => live.iter().collect(),
        (None, Some(cwd)) => {
            let cwd = real(cwd);
            let inside =
                |live: &&Live| live.projects.iter().any(|open| cwd.starts_with(real(open)));
            live.iter().filter(inside).collect()
        }
        (None, None) => Vec::new(),
    };
    let [one] = chosen.as_slice() else {
        let among = match chosen.is_empty() {
            true => listing(&live),
            false => listing(
                &chosen
                    .into_iter()
                    .map(|live| Live {
                        candidate: live.candidate.clone(),
                        projects: live.projects.clone(),
                    })
                    .collect::<Vec<_>>(),
            ),
        };
        return Err(ApiError::new(
            "control.many-processes",
            format!("data directory {}", data_dir.display()),
            format!("several WebCyclone processes run: {among}"),
            "one process named",
            "add --pid <pid> or --project <root of an open project>",
        ));
    };
    let client = Client::connect(&one.candidate.socket).map_err(|_| not_running(data_dir))?;
    Ok((one.candidate.pid, client))
}
