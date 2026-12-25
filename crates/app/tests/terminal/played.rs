//! The shells of the terminal in the tests of the application: played by the test, not started, so that what the
//! screen shows is the same in every run (the file of `main`, `crates/app/tests/application/played_shells.rs`, for the
//! view on Rune of stage R, docs/decisions/0160). The real shell is tested in `main.rs` too, and in `crates/core`
//! (`processes::tests_terminal`).
//!
//! A played shell says `$ ` when it starts and echoes what is typed, `\r` as `\r\n`, as a terminal in its
//! cooked mode does; Ctrl+D (`close-input`) ends it with 0, `kill` without a code. A program without a terminal is a
//! script of the plugin: it runs for real in the home that the test gives.

use std::{
    collections::{BTreeMap, VecDeque},
    future::poll_fn,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    task::{Poll, Waker},
};

use webcyclone_core::{
    Registry,
    api::{
        BoxFuture, Host,
        errors::ApiError,
        processes::{ForegroundGroup, ProcessCommand, ProcessOutput, Processes, TerminalSize},
    },
};

/// What a played shell says first.
pub const PROMPT: &str = "$ ";

#[derive(Clone, Default)]
pub struct PlayedShells(Arc<Mutex<Shells>>);

#[derive(Default)]
struct Shells {
    last: u32,
    running: BTreeMap<u32, Shell>,
    /// The program in the foreground of every shell, when it is not the shell itself.
    foreground: Option<String>,
    /// The directory of every shell, when the system says it.
    directory: Option<String>,
    /// A shell that is to start here is not started, as when the directory is gone.
    missing: Option<String>,
    /// A write longer than this is refused, as the core refuses one to a program that does not read.
    refuse_over: Option<usize>,
    /// The home of the programs without a terminal, which run for real; without it they say nothing.
    home: Option<PathBuf>,
}

#[derive(Default)]
struct Shell {
    /// Everything that was typed into it.
    typed: Vec<u8>,
    output: VecDeque<u8>,
    exit: Option<Option<i32>>,
    reader: Option<Waker>,
    /// What it was started with, for the tests: the program and its size.
    command: Option<ProcessCommand>,
    size: Option<TerminalSize>,
}

impl Shell {
    fn say(&mut self, bytes: &[u8]) {
        self.output.extend(bytes);
        if let Some(reader) = self.reader.take() {
            reader.wake();
        }
    }
}

thread_local! {
    /// The shells of the applications of a thread of the tests: one test at a time runs in a thread.
    static PLAYED: PlayedShells = PlayedShells::default();
}

/// The shells played in this thread.
pub fn played() -> PlayedShells {
    PLAYED.with(Clone::clone)
}

/// The plugin of the terminal, its shells played: a `RegisterPluginsWithViews` of the test project.
pub fn terminal_with_played_shells(
    registry: &Registry,
    host: &Host,
) -> (Vec<webcyclone_view_api::NativeViews>, Vec<ApiError>) {
    let host = Host {
        processes: Arc::new(played()),
        ..host.clone()
    };
    let registered = webcyclone_app::register_views(
        registry,
        &host,
        [("terminal", webcyclone_builtin_terminal::plugin as _)],
    );
    (registered.views, registered.errors)
}

/// The plugin of the terminal with the processes of the core: real shells.
pub fn terminal_with_real_shells(
    registry: &Registry,
    host: &Host,
) -> (Vec<webcyclone_view_api::NativeViews>, Vec<ApiError>) {
    let registered = webcyclone_app::register_views(
        registry,
        host,
        [("terminal", webcyclone_builtin_terminal::plugin as _)],
    );
    (registered.views, registered.errors)
}

impl PlayedShells {
    /// The shells that run: what they were started with and their size now.
    pub fn running(&self) -> Vec<(ProcessCommand, Option<TerminalSize>)> {
        let shells = self.0.lock().unwrap();
        let running = shells.running.values();
        running
            .filter_map(|shell| Some((shell.command.clone()?, shell.size)))
            .collect()
    }

    /// What was typed into the shell that was started last.
    pub fn typed(&self) -> String {
        let shells = self.0.lock().unwrap();
        let typed = shells
            .running
            .values()
            .last()
            .map(|shell| shell.typed.clone());
        String::from_utf8_lossy(&typed.unwrap_or_default()).into_owned()
    }

    /// Says something in the shell that was started last, as its program does.
    pub fn say(&self, text: &str) {
        let mut shells = self.0.lock().unwrap();
        if let Some(shell) = shells.running.values_mut().last() {
            shell.say(text.as_bytes());
        }
    }

    /// A program runs in the foreground of every shell (`None`: the shell waits for a command).
    pub fn set_foreground(&self, program: Option<&str>) {
        self.0.lock().unwrap().foreground = program.map(str::to_owned);
    }

    /// Where every shell is.
    pub fn set_directory(&self, directory: Option<&str>) {
        self.0.lock().unwrap().directory = directory.map(str::to_owned);
    }

    /// A directory that is not there any more.
    pub fn set_missing(&self, directory: &str) {
        self.0.lock().unwrap().missing = Some(directory.to_owned());
    }

    /// The programs without a terminal, such as the scripts of the plugin, run in this home from now on (U55).
    pub fn set_home(&self, home: &Path) {
        self.0.lock().unwrap().home = Some(home.to_owned());
    }

    /// Writes longer than `limit` are refused with `processes.queue-full`.
    pub fn refuse_writes_over(&self, limit: usize) {
        self.0.lock().unwrap().refuse_over = Some(limit);
    }

    /// Ends the shell that was started last, as its program does.
    pub fn exit(&self, code: Option<i32>) {
        let mut shells = self.0.lock().unwrap();
        if let Some(shell) = shells.running.values_mut().last() {
            shell.exit.get_or_insert(code);
            shell.say(b"");
        }
    }
}

fn not_running(process: u32) -> ApiError {
    ApiError {
        code: "processes.not-running".into(),
        place: format!("process {process}"),
        message: "the played shell has ended".into(),
        expected: "a shell that runs".into(),
        fix: "start it again".into(),
        source: None,
    }
}

impl Processes for PlayedShells {
    fn start(&self, _: String, command: ProcessCommand) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async move {
            let mut shells = self.0.lock().unwrap();
            if command.directory.is_some() && command.directory == shells.missing {
                return Err(ApiError {
                    code: "processes.cannot-start".into(),
                    place: format!("directory {:?}", command.directory),
                    message: "the directory is not there".into(),
                    expected: "a directory".into(),
                    fix: "make it".into(),
                    source: None,
                });
            }
            shells.last += 1;
            let number = shells.last;
            if command.terminal.is_none() {
                let mut shell = Shell {
                    exit: Some(Some(0)),
                    ..Shell::default()
                };
                if let Some(home) = &shells.home {
                    let mut program = std::process::Command::new(&command.program);
                    let done = program.args(&command.arguments).env("HOME", home).output();
                    shell.say(&done.expect("a program of the system").stdout);
                }
                shells.running.insert(number, shell);
                return Ok(number);
            }
            let mut shell = Shell {
                size: command.terminal,
                command: Some(command),
                ..Shell::default()
            };
            shell.say(PROMPT.as_bytes());
            shells.running.insert(number, shell);
            Ok(number)
        })
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        let mut shells = self.0.lock().unwrap();
        if shells.refuse_over.is_some_and(|limit| data.len() > limit) {
            return Err(ApiError {
                code: "processes.queue-full".into(),
                place: format!("process {process}"),
                message: format!("{} bytes wait to be written", data.len()),
                expected: "a process that reads its input".into(),
                fix: "kill the process and start it again".into(),
                source: None,
            });
        }
        let shell = shells
            .running
            .get_mut(&process)
            .ok_or_else(|| not_running(process))?;
        shell.typed.extend(&data);
        let echo: Vec<u8> = data
            .iter()
            .flat_map(|&byte| match byte {
                b'\r' => vec![b'\r', b'\n'],
                byte => vec![byte],
            })
            .collect();
        shell.say(&echo);
        Ok(())
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        let mut shells = self.0.lock().unwrap();
        let shell = shells
            .running
            .get_mut(&process)
            .ok_or_else(|| not_running(process))?;
        shell.exit.get_or_insert(Some(0));
        shell.say(b"");
        Ok(())
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(poll_fn(move |cx| {
            let mut shells = self.0.lock().unwrap();
            let Some(shell) = shells.running.get_mut(&process) else {
                return Poll::Ready(Err(not_running(process)));
            };
            if !shell.output.is_empty() {
                let bytes = shell.output.drain(..).collect();
                return Poll::Ready(Ok(ProcessOutput::Standard(bytes)));
            }
            if let Some(code) = shell.exit {
                shells.running.remove(&process);
                return Poll::Ready(Ok(ProcessOutput::Exited(code)));
            }
            shell.reader = Some(cx.waker().clone());
            Poll::Pending
        }))
    }

    fn finish_before_leaving(
        &self,
        _process: u32,
        _doing: webcyclone_core::api::texts::Message,
    ) -> Result<(), ApiError> {
        Ok(())
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        let mut shells = self.0.lock().unwrap();
        if let Some(shell) = shells.running.get_mut(&process) {
            shell.output.clear();
            shell.exit.get_or_insert(None);
            shell.say(b"");
        }
        Ok(())
    }

    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        let mut shells = self.0.lock().unwrap();
        let shell = shells
            .running
            .get_mut(&process)
            .ok_or_else(|| not_running(process))?;
        shell.size = Some(size);
        Ok(())
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        let shells = self.0.lock().unwrap();
        let foreground = shells.foreground.clone();
        Ok(shells.running.get(&process).map(|_| ForegroundGroup {
            program: foreground.clone().unwrap_or_else(|| "zsh".into()),
            directory: shells.directory.clone(),
            leader: foreground.is_none(),
        }))
    }
}
