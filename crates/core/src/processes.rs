//! Other programs: the service `processes` of the host (SEC-2, REL-1, AR-4).
//!
//! Every process has threads of its own: one starts it, waits for its end and kills it, one writes its
//! input, two read its outputs. The functions of the service only put bytes into queues and take them out
//! under short locks, so nobody who calls them waits for a process or for the system (AR-4). Why this
//! way: `docs/decisions/0025`. A process with a pseudoterminal — a shell, a program that draws on the screen
//! — has the same threads around its master (`terminal`, docs/decisions/0055).

use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    future::poll_fn,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    task::Poll,
    time::Duration,
};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        processes::{
            EnvironmentVariable, ForegroundGroup, Process, ProcessCommand, ProcessOutput,
            Processes, TerminalSize,
        },
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    point::{ExtensionPoint, TrustLevel},
    project_paths::ProjectPaths,
    registry::{Change, Registry},
    runtime::Runtime,
    trust::ProjectTrust,
};

mod child;
#[cfg(unix)]
mod terminal;

/// What a process of a third-party plugin keeps of the environment of the application (PL-12, `processes.wit`,
/// docs/decisions/0073): what a program needs to run. The application may have been started from a terminal
/// with tokens in its environment (`GITHUB_TOKEN`, `NPM_TOKEN`, `AWS_*`); a third-party program gets none of
/// them, only what its command sets itself.
pub const KEPT_VARIABLES: [&str; 10] = [
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM",
];

/// The changes of the environment that make it clean for a third-party plugin: every variable of the
/// application but [`KEPT_VARIABLES`] and `also_kept` removed, then `changes` of the command in their order. A
/// name that is not UTF-8 cannot be named in a change and stays; such names are not made by the shells.
pub fn clean_environment(
    changes: Vec<EnvironmentVariable>,
    also_kept: &[&str],
) -> Vec<EnvironmentVariable> {
    let names = env::vars_os().filter_map(|(name, _)| name.into_string().ok());
    let removed = names.filter(|name| {
        !KEPT_VARIABLES.contains(&name.as_str()) && !also_kept.contains(&name.as_str())
    });
    let removed = removed.map(|name| EnvironmentVariable { name, value: None });
    removed.chain(changes).collect()
}
#[cfg(test)]
mod tests;
#[cfg(all(test, unix))]
mod tests_terminal;

/// Windows: no pseudoterminal yet (ConPTY, docs/decisions/0050); `start` refuses a `terminal`, so there is
/// never one of these.
#[cfg(not(unix))]
mod terminal {
    use std::io;

    use crate::api::processes::{ForegroundGroup, TerminalSize};

    pub(super) enum Terminal {}

    impl Terminal {
        pub(super) fn resize(&self, _: TerminalSize) -> io::Result<()> {
            match *self {}
        }

        pub(super) fn foreground(&self) -> Option<ForegroundGroup> {
            match *self {}
        }
    }
}

use child::{Child, Slot};

/// How much may wait in the input of a process before `write` refuses more.
const MAX_WAITING: usize = 16 * 1024 * 1024;

/// The biggest part of an output that `read` gives.
const PART: usize = 64 * 1024;

/// How much of each output the core keeps while the plugin does not read: then the process waits.
const KEPT: usize = 256 * 1024;

/// How long a process may go on with its input closed when its contribution is removed or the application
/// quits, and how old it is before it gets a signal at the earliest (the kill of a process in its first
/// milliseconds may hang for 12 s, docs/plans/stage-0/report-lsp.md; a process that is still starting waits
/// longer, `child::SILENCE`).
const GRACE: Duration = Duration::from_millis(50);

/// How long after the end of the process a pipe that another process still holds keeps `exited` back.
const PIPE_GRACE: Duration = Duration::from_secs(1);

/// The processes that plugins start. A clone is the same service.
#[derive(Clone)]
pub struct SystemProcesses {
    inner: Arc<Inner>,
}

struct Inner {
    registry: Registry,
    paths: Arc<ProjectPaths>,
    trust: ProjectTrust,
    state: Mutex<State>,
    /// The times between the soft signal and the hard one (`child::Timing`); other ones only in the tests.
    timing: Mutex<child::Timing>,
}

#[derive(Default)]
struct State {
    last_number: u32,
    /// Until their `exited` is read. A number up to `last_number` that is not here has ended.
    children: BTreeMap<u32, Arc<Child>>,
    is_quitting: bool,
}

/// What `start` checked before a thread looks at the disk.
struct Plan {
    place: String,
    contribution: ContributionId,
    program: Program,
    arguments: Vec<String>,
    directory: PathBuf,
    /// Set or, without a value, removed, in this order.
    environment: Vec<(String, Option<String>)>,
    argv0: Option<String>,
    /// The size of the pseudoterminal of a program that has one.
    terminal: Option<TerminalSize>,
}

enum Program {
    /// A path, absolute by now.
    Path(PathBuf),
    /// A name to look for in `PATH`.
    Name(String),
}

impl SystemProcesses {
    /// The processes of a contribution that is removed are ended by a task on `runtime`.
    pub fn new(
        registry: Registry,
        paths: Arc<ProjectPaths>,
        trust: ProjectTrust,
        runtime: &dyn Runtime,
    ) -> Self {
        let inner = Arc::new(Inner {
            registry: registry.clone(),
            paths,
            trust,
            state: Mutex::default(),
            timing: Mutex::new(child::Timing::PRODUCT),
        });
        let watched: Weak<Inner> = Arc::downgrade(&inner);
        let mut changes = registry.subscribe();
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(inner) = watched.upgrade() else {
                    return;
                };
                if let Change::Removed {
                    point: ExtensionPoint::Processes,
                    id,
                    ..
                } = change
                {
                    for child in inner.running() {
                        if child.contribution == id {
                            child.end();
                        }
                    }
                }
            }
        }));
        Self { inner }
    }

    /// The application quits: no process starts any more, the running ones get their input closed and
    /// 50 ms later a signal. The future completes when all of them are gone; GPUI waits for it 200 ms at
    /// most, the threads that kill do not need it.
    pub fn quit(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        let running = {
            let mut state = lock(&self.inner.state);
            state.is_quitting = true;
            state.children.values().cloned().collect::<Vec<_>>()
        };
        let ended: Vec<_> = running
            .iter()
            .map(|child| {
                // Only a built-in plugin gets the time to finish when the application quits (`git` cleans up its
                // `index.lock`, docs/decisions/0064); a process of a third-party plugin ends with the application,
                // whatever it asked (review B, finding 3).
                if !self.inner.is_built_in(child.contribution) {
                    child.forget_finishing();
                }
                child.quit();
                child.ended()
            })
            .collect();
        async move {
            for ended in ended {
                // Nothing is ever sent: the channel is closed when the process is gone.
                let _ = ended.recv().await;
            }
        }
    }

    /// The processes that a plugin asked to let finish (`processes.finish-before-leaving`) and that run now:
    /// what each does, by its plugin; and a future that completes when all of them have ended. The application
    /// waits for it before a project closes and before it quits by its command (review A, findings 3 and 4,
    /// docs/decisions/0062).
    pub fn finishing(
        &self,
    ) -> (
        Vec<Finishing>,
        impl Future<Output = ()> + Send + 'static + use<>,
    ) {
        let mut finishing = Vec::new();
        let mut ended = Vec::new();
        for child in self.inner.running() {
            let Some(doing) = child.finishing() else {
                continue;
            };
            let plugin = self
                .inner
                .registry
                .get::<Process>(child.contribution)
                .map(|entry| entry.plugin.as_str().to_owned())
                .unwrap_or_default();
            finishing.push(Finishing { plugin, doing });
            ended.push(child.ended());
        }
        let all = async move {
            for ended in ended {
                // Nothing is ever sent: the channel is closed when the process is gone.
                let _ = ended.recv().await;
            }
        };
        (finishing, all)
    }

    /// Other times between the soft signal and the hard one for the processes started from now on: for the tests
    /// of the core, which must not depend on how busy the machine is.
    #[cfg(test)]
    fn set_timing(&self, change: impl FnOnce(&mut child::Timing)) {
        change(&mut lock(&self.inner.timing));
    }

    /// The processes that have not ended yet: for the tests of the application.
    pub fn running_count(&self) -> usize {
        let running = self.inner.running();
        running.iter().filter(|child| !child.has_ended()).count()
    }
}

impl Inner {
    fn timing(&self) -> child::Timing {
        *lock(&self.timing)
    }

    fn running(&self) -> Vec<Arc<Child>> {
        lock(&self.state).children.values().cloned().collect()
    }

    /// Whether the contribution that owns a process is a built-in plugin's.
    fn is_built_in(&self, contribution: ContributionId) -> bool {
        let owner = self.registry.get::<Process>(contribution);
        let info = owner.and_then(|entry| self.registry.plugin(entry.plugin.as_str()));
        info.is_some_and(|info| info.trust == TrustLevel::BuiltIn)
    }

    /// The checks that need no disk.
    fn plan(&self, process: &str, command: ProcessCommand) -> Result<Plan, ApiError> {
        let ProcessCommand {
            program,
            arguments,
            directory,
            environment,
            argv0,
            terminal,
        } = command;
        let place = format!("process {process}, program {program}");
        let entry = self.registry.find::<Process>(process).ok_or_else(|| {
            ErrorCode::ProcessesUnknown.error(
                place.clone(),
                "there is no such process contribution",
                "the id of a registered process",
                "correct the id or enable the plugin that has it",
            )
        })?;
        let program = if program.contains(std::path::is_separator) {
            let name = self.paths.name(&program)?;
            self.check_trust(&place, &name)?;
            Program::Path(self.paths.absolute(&name)?)
        } else if program.is_empty() {
            return Err(ErrorCode::ProcessesCannotStart.error(
                place,
                "the name of the program is empty",
                "a path or the name of a program",
                "pass the program to run",
            ));
        } else {
            Program::Name(program)
        };
        let root = self.paths.real_root().unwrap_or(self.paths.root());
        let directory = match directory {
            Some(directory) => self.paths.absolute(&directory)?,
            None => root.to_owned(),
        };
        // PL-12: a program of a third-party plugin gets a clean environment.
        let plugin = self.registry.plugin(entry.plugin.as_str());
        let environment = match plugin.is_some_and(|plugin| plugin.trust == TrustLevel::ThirdParty)
        {
            true => clean_environment(environment, &[]),
            false => environment,
        };
        let environment = environment
            .into_iter()
            .map(|variable| (variable.name, variable.value));
        if lock(&self.state).is_quitting {
            return Err(cannot_start(&place, "the application is quitting".into()));
        }
        Ok(Plan {
            place,
            contribution: entry.id,
            program,
            arguments,
            directory,
            environment: environment.collect(),
            argv0,
            terminal,
        })
    }

    /// SEC-2: nothing of a project that is not trusted runs. `name` is the name `ProjectPaths` gives.
    fn check_trust(&self, place: &str, name: &str) -> Result<(), ApiError> {
        let is_inside = !Path::new(name).is_absolute();
        if is_inside && !self.trust.is_trusted() {
            return Err(ErrorCode::ProcessesUntrusted.error(
                place,
                "the program is in a project that is not trusted",
                "a trusted project",
                "run the command `app.trust-project`",
            ));
        }
        Ok(())
    }

    /// The program to run: a name is looked for in the directories of `PATH`, the one the process gets.
    /// Reads the disk: for the thread of the process.
    fn find(&self, plan: &Plan) -> Result<PathBuf, ApiError> {
        let name = match &plan.program {
            Program::Path(path) => {
                // Through any symbolic link: the program is where it really is.
                let real = path.canonicalize().unwrap_or_else(|_| path.clone());
                self.check_trust(&plan.place, &self.paths.name(&real.to_string_lossy())?)?;
                return Ok(path.clone());
            }
            Program::Name(name) => name,
        };
        // The last change of `PATH` decides; a removed one has no directories.
        let path = plan
            .environment
            .iter()
            .rev()
            .find(|(name, _)| name == "PATH");
        let path = match path {
            Some((_, value)) => value.as_ref().map(OsString::from),
            None => env::var_os("PATH"),
        };
        let found = path.and_then(|path| find_in_path(name, &path));
        let found = found.ok_or_else(|| {
            ErrorCode::ProcessesCannotStart.error(
                plan.place.clone(),
                format!("there is no program `{name}` in the directories of PATH"),
                "a program that is installed",
                "install the program or pass its path",
            )
        })?;
        // Through any symbolic link: the program is where it really is. It runs by the name it was found
        // by, which some programs look at.
        let real = found.canonicalize().unwrap_or_else(|_| found.clone());
        self.check_trust(&plan.place, &self.paths.name(&real.to_string_lossy())?)?;
        Ok(found)
    }

    /// Gives the process its number. During the quit it is ended at once.
    fn register(&self, child: impl FnOnce(u32) -> Arc<Child>) -> Arc<Child> {
        let mut state = lock(&self.state);
        state.last_number += 1;
        let child = child(state.last_number);
        state.children.insert(child.number, child.clone());
        if state.is_quitting {
            child.quit();
        }
        child
    }

    fn child(&self, number: u32) -> Result<Arc<Child>, Missing> {
        let state = lock(&self.state);
        match state.children.get(&number) {
            Some(child) => Ok(child.clone()),
            None if number != 0 && number <= state.last_number => Err(Missing::Ended),
            None => Err(Missing::Unknown),
        }
    }

    fn forget(&self, number: u32) {
        lock(&self.state).children.remove(&number);
    }
}

/// Why there is no process with a number.
enum Missing {
    Ended,
    Unknown,
}

impl Missing {
    fn not_running(self, number: u32) -> ApiError {
        match self {
            Self::Ended => not_running(
                number,
                "the process has ended",
                "a process that runs",
                "start the process again",
            ),
            Self::Unknown => not_running(
                number,
                "there is no such process",
                "the number that `start` gave",
                "pass the number that `start` returned",
            ),
        }
    }
}

/// The first file with the name in the absolute directories of `path`; with the extensions of `PATHEXT` on
/// Windows. Relative directories are skipped: what they name depends on the current directory.
fn find_in_path(name: &str, path: &OsString) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        let pathext = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        pathext.split(';').map(str::to_owned).collect()
    } else {
        vec![String::new()]
    };
    env::split_paths(path)
        .filter(|directory| directory.is_absolute())
        .flat_map(|directory| {
            let names = extensions
                .iter()
                .map(|extension| format!("{name}{extension}"));
            names
                .map(move |name| directory.join(name))
                .collect::<Vec<_>>()
        })
        .find(|candidate| candidate.is_file())
}

/// The service of the host.
/// A process the application waits for before it leaves a project (`SystemProcesses::finishing`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finishing {
    /// The plugin, whose resources have the text of `doing`.
    pub plugin: String,
    /// What it does, such as "Checking out topic…".
    pub doing: crate::api::texts::Message,
}

impl Processes for SystemProcesses {
    fn start(
        &self,
        process: String,
        command: ProcessCommand,
    ) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async move {
            let plan = self.inner.plan(&process, command)?;
            let place = plan.place.clone();
            let slot = Slot::new();
            let mut taken = slot.taken_on_drop(self.inner.clone());
            child::start(self.inner.clone(), plan, slot.clone())
                .map_err(|error| cannot_start(&place, format!("no thread for it: {error}")))?;
            poll_fn(|cx| match taken.poll(cx) {
                Poll::Ready(result) => Poll::Ready(result),
                Poll::Pending => Poll::Pending,
            })
            .await
        })
    }

    fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
        let child = self
            .inner
            .child(process)
            .map_err(|missing| missing.not_running(process))?;
        child.write(data)
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        let child = self
            .inner
            .child(process)
            .map_err(|missing| missing.not_running(process))?;
        child.close_input();
        Ok(())
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(async move {
            let child = match self.inner.child(process) {
                Ok(child) => child,
                Err(Missing::Ended) => return Err(ended(process)),
                Err(Missing::Unknown) => return Err(Missing::Unknown.not_running(process)),
            };
            let output = poll_fn(|cx| child.poll_read(cx)).await;
            match output {
                Some(output) => {
                    if let ProcessOutput::Exited(_) = output {
                        self.inner.forget(process);
                    }
                    Ok(output)
                }
                None => Err(ended(process)),
            }
        })
    }

    fn finish_before_leaving(
        &self,
        process: u32,
        doing: crate::api::texts::Message,
    ) -> Result<(), ApiError> {
        match self.inner.child(process) {
            Ok(child) => {
                child.finish_before_leaving(doing);
                Ok(())
            }
            // Does nothing to a process that has ended.
            Err(Missing::Ended) => Ok(()),
            Err(missing) => Err(missing.not_running(process)),
        }
    }

    fn kill(&self, process: u32) -> Result<(), ApiError> {
        match self.inner.child(process) {
            Ok(child) => {
                child.kill();
                Ok(())
            }
            // Does nothing to a process that has ended.
            Err(Missing::Ended) => Ok(()),
            Err(missing) => Err(missing.not_running(process)),
        }
    }

    fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
        let child = self.terminal_child(process)?;
        let terminal = child
            .terminal
            .as_ref()
            .ok_or_else(|| not_a_terminal(process))?;
        if child.has_ended() {
            return Err(Missing::Ended.not_running(process));
        }
        terminal.resize(size).map_err(|error| {
            not_running(
                process,
                &format!("the system did not resize the pseudoterminal: {error}"),
                "a process whose pseudoterminal is open",
                "start the program again",
            )
        })
    }

    fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
        let child = match self.inner.child(process) {
            Ok(child) => child,
            // After its end nothing runs in it.
            Err(Missing::Ended) => return Ok(None),
            Err(missing) => return Err(missing.not_running(process)),
        };
        let terminal = child
            .terminal
            .as_ref()
            .ok_or_else(|| not_a_terminal(process))?;
        if child.has_ended() {
            return Ok(None);
        }
        Ok(terminal.foreground())
    }
}

impl SystemProcesses {
    fn terminal_child(&self, process: u32) -> Result<Arc<child::Child>, ApiError> {
        self.inner
            .child(process)
            .map_err(|missing| missing.not_running(process))
    }
}

fn not_a_terminal(process: u32) -> ApiError {
    ErrorCode::ProcessesNotATerminal.error(
        format!("process {process}"),
        "the process has no pseudoterminal",
        "a process that was started with a `terminal`",
        "start the program with a `terminal` to resize it or to ask what runs in it",
    )
}

fn cannot_start(place: &str, message: String) -> ApiError {
    ErrorCode::ProcessesCannotStart.error(
        place,
        message,
        "a program that the system can start",
        "check that the program exists and may be run, then repeat",
    )
}

fn not_running(number: u32, message: &str, expected: &str, fix: &str) -> ApiError {
    ErrorCode::ProcessesNotRunning.error(format!("process {number}"), message, expected, fix)
}

fn ended(number: u32) -> ApiError {
    ErrorCode::ProcessesEnded.error(
        format!("process {number}"),
        "everything the process wrote was read",
        "no reading after `exited`",
        "stop reading when the process has exited",
    )
}
