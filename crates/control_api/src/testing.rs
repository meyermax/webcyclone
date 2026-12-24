//! A sample application for the tests of the channel, here and in the application: handlers of a few methods of the
//! table over a state of its own, a thread for its main thread, a server in a directory of the test, and a client
//! that writes a line and reads a line. Not for the product (the feature `testing`).
//!
//! What the sample methods do:
//! - `app.info` — as the application: from the snapshot.
//! - `documents.list` — on the main thread, writes down that it ran.
//! - `plugins.log` — on the main thread, `count` lines of 100 characters.
//! - `commands.execute` — starts on the main thread and writes down the command; `sample.wait` answers only when
//!   cancelled, `sample.after` answers after `arguments.ms` milliseconds, any other answers at once.
//! - `docs.get` — on the thread of the server: `path` `size:<n>` is a text of `n` characters.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_core::ErrorCode;

use crate::{
    API_VERSION, Handlers, Pending,
    app::{AppInfo, AppInfoAnswer},
    commands::{CommandsExecute, CommandsExecuteAnswer},
    docs::{DocsGet, DocsGetAnswer},
    documents::{DocumentsList, DocumentsListAnswer},
    plugins::{Level, LogLine, PluginsLog, PluginsLogAnswer},
    server::{self, MainThread as _, Options, Running, ThreadMain},
};

pub const PROJECT_A: &str = "/project/a";
pub const PROJECT_B: &str = "/project/b";

/// What the main thread of the sample owns: what it did, in order. Shared, so that a test reads it while the
/// application runs.
#[derive(Clone, Default)]
pub struct Sample {
    pub done: Arc<Mutex<Vec<String>>>,
}

impl Sample {
    pub fn done(&self) -> Vec<String> {
        self.done
            .lock()
            .map(|done| done.clone())
            .unwrap_or_default()
    }

    fn note(&self, what: String) {
        if let Ok(mut done) = self.done.lock() {
            done.push(what);
        }
    }
}

/// The handlers of the sample methods.
pub fn handlers() -> Handlers<Sample> {
    let mut handlers: Handlers<Sample> = Handlers::new();
    handlers.snapshot::<AppInfo>(|snapshot, _, _| {
        Ok(AppInfoAnswer {
            pid: std::process::id(),
            version: "0.0.0".to_owned(),
            api_version: API_VERSION.to_owned(),
            contract_version: "0.4.0".to_owned(),
            safe_mode: snapshot.safe_mode,
            projects: snapshot
                .projects
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
            trusted: snapshot
                .trusted
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
        })
    });
    handlers.main::<DocumentsList>(|sample, call, _| {
        let project = call.project().map(Path::display);
        sample.note(format!(
            "documents.list {} by {}",
            project.map(|root| root.to_string()).unwrap_or_default(),
            call.agent()
        ));
        Ok(DocumentsListAnswer {
            documents: Vec::new(),
            active: None,
        })
    });
    handlers.main::<PluginsLog>(|_, _, input| {
        let count = input.count.unwrap_or(100) as usize;
        let line = LogLine {
            level: Level::Info,
            text: "x".repeat(100),
        };
        Ok(PluginsLogAnswer {
            plugin: input.plugin,
            lines: vec![line; count],
        })
    });
    handlers.long::<CommandsExecute>(|sample, call, input| {
        let command = input.command;
        sample.note(command.clone());
        let answer = CommandsExecuteAnswer {
            command: command.clone(),
            milliseconds: 0,
            change: None,
        };
        match command.as_str() {
            "sample.wait" => Pending::new(async move {
                call.cancelled().await;
                Err(ErrorCode::ControlCancelled.error("sample", "cancelled", "—", "—"))
            }),
            "sample.after" => {
                let ms = match input.arguments.get("ms") {
                    Some(crate::types::Value::Integer(ms)) => u64::try_from(*ms).unwrap_or(0),
                    _ => 0,
                };
                let (reply, pending) = Pending::reply();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(ms));
                    reply.send(Ok(answer));
                });
                pending
            }
            _ => Pending::ready(Ok(answer)),
        }
    });
    handlers.server::<DocsGet>(|_, input| {
        let path = input.path.unwrap_or_else(|| "index.md".to_owned());
        let size = path
            .strip_prefix("size:")
            .and_then(|size| size.parse().ok());
        Ok(DocsGetAnswer {
            text: "x".repeat(size.unwrap_or(10)),
            path,
        })
    });
    handlers
}

/// The sample application with its server, until [`TestServer::quit`] or the end of the test.
pub struct TestServer {
    pub running: Option<Running>,
    pub main: Arc<ThreadMain<Sample>>,
    pub sample: Sample,
    thread: Option<JoinHandle<Sample>>,
    pub data_dir: PathBuf,
}

impl TestServer {
    /// Starts it in `data_dir` with the projects A and B open.
    pub fn start(data_dir: &Path, configure: impl FnOnce(&mut Options)) -> Self {
        let projects = vec![PathBuf::from(PROJECT_A), PathBuf::from(PROJECT_B)];
        Self::start_with(data_dir, projects, configure)
    }

    pub fn start_with(
        data_dir: &Path,
        projects: Vec<PathBuf>,
        configure: impl FnOnce(&mut Options),
    ) -> Self {
        let mut options = Options::new(data_dir.to_owned(), false);
        options.projects = projects;
        configure(&mut options);
        let sample = Sample::default();
        let (main, thread) = ThreadMain::start(sample.clone());
        let running =
            server::start(options, Arc::new(handlers()), main.clone()).expect("the server starts");
        Self {
            running: Some(running),
            main,
            sample,
            thread: Some(thread),
            data_dir: data_dir.to_owned(),
        }
    }

    pub fn running(&self) -> &Running {
        self.running.as_ref().expect("running")
    }

    pub fn connect(&self) -> Conn {
        Conn::to(self.running().socket())
    }

    /// Keeps the main thread busy for `time`, as a frame that takes long.
    pub fn stall(&self, time: Duration) {
        let job: server::Job<Sample> = Box::new(move |_| std::thread::sleep(time));
        self.main.post(None, job).expect("posted");
    }

    /// Stops the server and the main thread.
    pub fn quit(mut self) -> Sample {
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.main.quit();
        let thread = self.thread.take().expect("the main thread");
        thread.join().expect("the main thread ends")
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.main.quit();
    }
}

/// A connection of a test: a line out, a line in.
pub struct Conn {
    pub stream: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Conn {
    pub fn to(socket: &Path) -> Self {
        let stream = UnixStream::connect(socket).expect("connects");
        // A connection the server refused may be closed by now, and macOS refuses a timeout on it (EINVAL): what the
        // server wrote is there to read, and the end comes after it, so the read does not wait.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        let reader = BufReader::new(stream.try_clone().expect("a clone"));
        Self { stream, reader }
    }

    pub fn send(&mut self, line: &str) {
        self.stream.write_all(line.as_bytes()).expect("written");
        self.stream.write_all(b"\n").expect("written");
    }

    /// The next answer; `None` when the server closed the connection.
    pub fn read_next(&mut self) -> Option<Value> {
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => {
                Some(serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}")))
            }
            Err(error) => panic!("no answer: {error}"),
        }
    }

    pub fn answer(&mut self) -> Value {
        self.read_next()
            .expect("an answer, not the end of the connection")
    }

    pub fn request(&mut self, id: u64, method: &str, params: Value) {
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(&request.to_string());
    }

    pub fn call(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.request(id, method, params);
        let answer = self.answer();
        assert_eq!(answer["id"], json!(id), "{answer}");
        answer
    }
}

/// The code of the error in an answer, or "" for a result.
pub fn code(answer: &Value) -> String {
    let code = answer.pointer("/error/data/code").and_then(Value::as_str);
    code.unwrap_or("").to_owned()
}
