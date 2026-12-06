//! A server of the probe in the process of the test: a thread for the main thread, a temporary data directory.

#![allow(dead_code)]

use std::{
    io::{BufRead as _, BufReader, Write as _},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};

use serde_json::{Value, json};
use webcyclone_stage5_control_probe::{
    server::{self, MainThread as _, Options, Running, ThreadHost},
    state::State,
};

pub const PROJECT_A: &str = "/project/a";
pub const PROJECT_B: &str = "/project/b";

pub struct App {
    pub running: Option<Running>,
    pub host: Arc<ThreadHost>,
    main: Option<JoinHandle<State>>,
    pub dir: tempfile::TempDir,
}

impl App {
    pub fn start(configure: impl FnOnce(&mut Options)) -> Self {
        let dir = tempfile::tempdir().expect("a temporary directory");
        Self::start_in(dir, configure)
    }

    pub fn start_in(dir: tempfile::TempDir, configure: impl FnOnce(&mut Options)) -> Self {
        Self::start_with(
            dir,
            vec![PathBuf::from(PROJECT_A), PathBuf::from(PROJECT_B)],
            configure,
        )
    }

    pub fn start_with(
        dir: tempfile::TempDir,
        projects: Vec<PathBuf>,
        configure: impl FnOnce(&mut Options),
    ) -> Self {
        let mut options = Options::new(dir.path().join("data"), false);
        options.projects = projects
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        configure(&mut options);
        let state = State::sample(std::process::id(), options.safe_mode, projects);
        let (host, main) = ThreadHost::start(state);
        let running = server::start(options, host.clone()).expect("the server starts");
        let publish = running.publisher();
        host.post(Box::new(move |state: &mut State| {
            state.on_projects = Some(Box::new(publish))
        }))
        .expect("posted");
        Self {
            running: Some(running),
            host,
            main: Some(main),
            dir,
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    pub fn running(&self) -> &Running {
        self.running.as_ref().expect("running")
    }

    pub fn connect(&self) -> Conn {
        Conn::to(self.running().socket())
    }

    /// Stops the server and the main thread; gives the state back.
    pub fn quit(mut self) -> State {
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.host.quit();
        self.main
            .take()
            .expect("the main thread")
            .join()
            .expect("the main thread ends")
    }
}

pub struct Conn {
    pub stream: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Conn {
    pub fn to(socket: &Path) -> Self {
        let stream = UnixStream::connect(socket).expect("connects");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("a timeout");
        let reader = BufReader::new(stream.try_clone().expect("a clone"));
        Self { stream, reader }
    }

    pub fn send(&mut self, line: &str) {
        self.stream.write_all(line.as_bytes()).expect("written");
        self.stream.write_all(b"\n").expect("written");
    }

    /// The next answer; `None` when the server closed the connection.
    pub fn next(&mut self) -> Option<Value> {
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
        self.next()
            .expect("an answer, not the end of the connection")
    }

    pub fn request(&mut self, id: u64, method: &str, params: Value) {
        self.send(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
    }

    pub fn call(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.request(id, method, params);
        let answer = self.answer();
        assert_eq!(answer["id"], json!(id), "{answer}");
        answer
    }
}

/// The code of the `ApiError` in an answer, or "" for a result.
pub fn code(answer: &Value) -> String {
    answer
        .pointer("/error/data/code")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// The application of the probe as a process of its own: the real binary, until its standard input closes.
pub struct Process {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub socket: PathBuf,
}

impl Process {
    pub fn start(binary: &str, data_dir: &Path, args: &[&str]) -> Self {
        let mut child = Command::new(binary)
            .arg("app")
            .arg("--data-dir")
            .arg(data_dir)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the probe starts");
        let stdin = child.stdin.take();
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("stdout"))
            .read_line(&mut line)
            .expect("a line");
        let socket = PathBuf::from(
            line.trim()
                .strip_prefix("listening ")
                .unwrap_or_else(|| panic!("{line}")),
        );
        Self {
            child,
            stdin,
            socket,
        }
    }

    /// Ends it as a person quits: the standard input closes.
    pub fn quit(mut self) {
        self.stdin.take();
        let _ = self.child.wait();
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
