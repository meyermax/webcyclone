//! Processes that the test plays: the service `processes` of the host for tests.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

use async_channel::{Receiver, Sender};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        processes::{
            ForegroundGroup, Process, ProcessCommand, ProcessOutput, Processes, TerminalSize,
        },
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    point::ExtensionPoint,
    project_paths::ProjectPaths,
    registry::{Change, Registry},
    runtime::Runtime,
    trust::ProjectTrust,
};

/// How much may wait in the input of a process (`processes.write`).
const MAX_WAITING: usize = 16 * 1024 * 1024;

/// The size of a part of the output.
const PART: usize = 64 * 1024;

/// The processes a plugin starts. A clone is the same.
#[derive(Clone)]
pub struct MemoryProcesses {
    registry: Registry,
    paths: Arc<ProjectPaths>,
    trust: ProjectTrust,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    programs: BTreeSet<String>,
    started: BTreeMap<u32, MemoryProcess>,
}

/// A process as the test sees it: from the inside. A clone is the same process.
#[derive(Clone)]
pub struct MemoryProcess {
    pub number: u32,
    pub command: ProcessCommand,
    /// Where it runs.
    pub directory: PathBuf,
    contribution: ContributionId,
    inside: Arc<Mutex<Inside>>,
    output: Sender<ProcessOutput>,
    outputs: Receiver<ProcessOutput>,
}

#[derive(Default)]
struct Inside {
    /// What the plugin wrote and the process has not read.
    input: Vec<u8>,
    input_is_closed: bool,
    has_exited: bool,
}

impl MemoryProcesses {
    /// The processes of a contribution that is removed are killed by a task on `runtime`.
    pub fn new(
        registry: Registry,
        paths: Arc<ProjectPaths>,
        trust: ProjectTrust,
        runtime: &dyn Runtime,
    ) -> Self {
        let mut changes = registry.subscribe();
        let state = Arc::<Mutex<State>>::default();
        let watched: Weak<Mutex<State>> = Arc::downgrade(&state);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(state) = watched.upgrade() else {
                    return;
                };
                if let Change::Removed {
                    point: ExtensionPoint::Processes,
                    id,
                    ..
                } = change
                {
                    let state = lock(&state);
                    let started = state.started.values();
                    for process in started.filter(|process| process.contribution == id) {
                        process.exit(None);
                    }
                }
            }
        }));
        Self {
            registry,
            paths,
            trust,
            state,
        }
    }

    /// From now on there is such a program: a path, or a name that is found in `PATH`.
    pub fn add_program(&self, program: &str) {
        lock(&self.state).programs.insert(program.to_owned());
    }

    /// What was started, in order.
    pub fn started(&self) -> Vec<MemoryProcess> {
        lock(&self.state).started.values().cloned().collect()
    }

    fn process(&self, number: u32) -> Result<MemoryProcess, ApiError> {
        let process = lock(&self.state).started.get(&number).cloned();
        process.ok_or_else(|| {
            not_running(
                number,
                "there is no such process",
                "the number that `start` gave",
            )
        })
    }

    fn start_one(&self, process: &str, command: ProcessCommand) -> Result<u32, ApiError> {
        let place = format!("process {process}, program {}", command.program);
        let entry = self.registry.find::<Process>(process).ok_or_else(|| {
            ErrorCode::ProcessesUnknown.error(
                place.clone(),
                "there is no such process contribution",
                "the id of a registered process",
                "correct the id or enable the plugin that has it",
            )
        })?;
        let mut state = lock(&self.state);
        let is_path = command.program.contains(std::path::is_separator);
        let program = match is_path {
            true => self.paths.name(&command.program)?,
            false => command.program.clone(),
        };
        let is_inside = is_path && !Path::new(&program).is_absolute();
        if is_inside && !self.trust.is_trusted() {
            return Err(ErrorCode::ProcessesUntrusted.error(
                place,
                "the program is in a project that is not trusted",
                "a trusted project",
                "run the command `app.trust-project`",
            ));
        }
        if !state.programs.contains(&program) {
            return Err(ErrorCode::ProcessesCannotStart.error(
                place,
                "there is no such program",
                "a program that exists",
                "install the program or correct the path",
            ));
        }
        let root = self.paths.real_root().unwrap_or(self.paths.root());
        let directory = match &command.directory {
            Some(directory) => self.paths.absolute(directory)?,
            None => root.to_owned(),
        };
        let number = state.started.len() as u32 + 1;
        let (output, outputs) = async_channel::unbounded();
        let started = MemoryProcess {
            number,
            command,
            directory,
            contribution: entry.id,
            inside: Arc::default(),
            output,
            outputs,
        };
        state.started.insert(number, started);
        Ok(number)
    }
}

impl MemoryProcess {
    /// Reads everything the plugin wrote. A process that does not call it is one that hangs.
    pub fn read_input(&self) -> Vec<u8> {
        std::mem::take(&mut lock(&self.inside).input)
    }

    pub fn input_is_closed(&self) -> bool {
        lock(&self.inside).input_is_closed
    }

    pub fn has_exited(&self) -> bool {
        lock(&self.inside).has_exited
    }

    /// Writes to the standard output.
    pub fn write(&self, data: impl AsRef<[u8]>) {
        for part in data.as_ref().chunks(PART) {
            self.send(ProcessOutput::Standard(part.to_owned()));
        }
    }

    /// Writes to the error output.
    pub fn write_error(&self, data: impl AsRef<[u8]>) {
        for part in data.as_ref().chunks(PART) {
            self.send(ProcessOutput::Error(part.to_owned()));
        }
    }

    /// Ends; without a code, as if it was killed.
    pub fn exit(&self, code: Option<i32>) {
        let mut inside = lock(&self.inside);
        if !inside.has_exited {
            inside.has_exited = true;
            inside.input.clear();
            self.send(ProcessOutput::Exited(code));
            self.output.close();
        }
    }

    fn send(&self, output: ProcessOutput) {
        let _ = self.output.try_send(output);
    }
}

/// The service of the host.
impl Processes for MemoryProcesses {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async move { self.start_one(&process, command) })
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        let started = self.process(process)?;
        let mut inside = lock(&started.inside);
        if inside.has_exited || inside.input_is_closed {
            return Err(not_running(
                process,
                "the process has ended or its input is closed",
                "a process that reads its input",
            ));
        }
        if inside.input.len() > MAX_WAITING {
            return Err(ErrorCode::ProcessesQueueFull.error(
                format!("process {process}"),
                format!("{} bytes wait to be written", inside.input.len()),
                "a process that reads its input",
                "kill the process and start it again",
            ));
        }
        inside.input.extend(data);
        Ok(())
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        let started = self.process(process)?;
        lock(&started.inside).input_is_closed = true;
        Ok(())
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(async move {
            let started = self.process(process)?;
            let output = started.outputs.recv().await;
            output.map_err(|_| {
                ErrorCode::ProcessesEnded.error(
                    format!("process {process}"),
                    "everything the process wrote was read",
                    "no reading after `exited`",
                    "stop reading when the process has exited",
                )
            })
        })
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        self.process(process)?.exit(None);
        Ok(())
    }

    fn finish_before_leaving(
        &self,
        process: u32,
        _doing: crate::api::texts::Message,
    ) -> Result<(), ApiError> {
        self.process(process).map(|_| ())
    }

    fn resize(&self, process: u32, _size: TerminalSize) -> Result<(), ApiError> {
        Err(self.not_a_terminal(process))
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        Err(self.not_a_terminal(process))
    }
}

impl MemoryProcesses {
    /// The processes of a test have no pseudoterminals yet (step 9 of stage 3).
    fn not_a_terminal(&self, process: u32) -> ApiError {
        if let Err(error) = self.process(process) {
            return error;
        }
        ErrorCode::ProcessesNotATerminal.error(
            format!("process {process}"),
            "the process has no pseudoterminal",
            "a process that was started with a `terminal`",
            "start the program with a `terminal`",
        )
    }
}

fn not_running(number: u32, message: &str, expected: &str) -> ApiError {
    ErrorCode::ProcessesNotRunning.error(
        format!("process {number}"),
        message,
        expected,
        "read the output until `exited` says that it has ended",
    )
}
