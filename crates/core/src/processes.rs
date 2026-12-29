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
        project::{EndedProgram, ProgramEnd},
    },
    error::ErrorCode,
    id::ContributionId,
    lock,
    point::{ExtensionPoint, TrustLevel},
    project_paths::ProjectPaths,
    registry::{Change, Registry},
    runtime::Runtime,
    trust::ProjectTrust,
    user_path::{FoundPath, UserPath},
};

pub(crate) use crate::user_path::find_in_path;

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

/// The environment of a program of a third-party plugin: clean ([`clean_environment`]), with `PATH` the one of the
/// shell of the user (`path`, docs/decisions/0090) before the changes of the command, which may remove it.
pub(crate) fn third_party_environment(
    changes: Vec<EnvironmentVariable>,
    also_kept: &[&str],
    path: &str,
) -> Vec<EnvironmentVariable> {
    let mut environment = clean_environment(Vec::new(), also_kept);
    environment.push(EnvironmentVariable::set("PATH", path));
    environment.extend(changes);
    environment
}

/// `processes.cannot-start` of a program that is not in the directories of `PATH`; `found` is the `PATH` of a program
/// of a third-party plugin and where it comes from (docs/decisions/0090).
pub(crate) fn program_not_found(place: &str, name: &str, found: Option<&FoundPath>) -> ApiError {
    let Some(found) = found else {
        return ErrorCode::ProcessesCannotStart.error(
            place,
            format!("there is no program `{name}` in the directories of PATH"),
            "a program that is installed",
            "install the program or pass its path",
        );
    };
    let why = match &found.why_not_the_shell {
        Some(why) => format!(" — not the one of the shell of the user: {why}"),
        None => String::new(),
    };
    ErrorCode::ProcessesCannotStart.error(
        place,
        format!("there is no program `{name}` in the directories of {}{why}", found.source),
        "a program that the shell of the user finds",
        "install the program, or name it by its path; a directory that the files of the shell add to PATH counts \
         after WebCyclone starts again",
    )
}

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

/// How many programs a third-party plugin runs at once with `processes.start` (PL-16, docs/decisions/0216): one that
/// waits for its turn waits in the plugin, not in the computer of the person. A program counts until it is gone.
pub const MAX_PROCESSES: usize = 16;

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
    /// Where a program of a third-party plugin is looked for, and the `PATH` it gets (docs/decisions/0090).
    user_path: Mutex<UserPath>,
}

#[derive(Default)]
struct State {
    last_number: u32,
    /// Until their `exited` is read. A number up to `last_number` that is not here has ended.
    children: BTreeMap<u32, Arc<Child>>,
    /// By the third-party plugin: the turn of each of its programs, also of one that starts, holds a copy.
    turns: BTreeMap<String, Arc<()>>,
    is_quitting: bool,
}

/// One of the [`MAX_PROCESSES`] of a third-party plugin as long as somebody has it: what starts the program and the
/// process share it, so it counts once.
struct Turn {
    _counted: Arc<()>,
}

/// What `start` checked before a thread looks at the disk.
struct Plan {
    place: String,
    contribution: ContributionId,
    /// The program as the command writes it: what a permission names.
    written: String,
    /// The third-party plugin that starts it: its program runs while a person allows it, in the project.
    third_party: Option<String>,
    /// Its turn to run a program, until the program is gone: whether the plugin read all it said does not matter.
    _turn: Option<Turn>,
    program: Program,
    arguments: Vec<String>,
    directory: PathBuf,
    /// Set or, without a value, removed, in this order.
    environment: Vec<(String, Option<String>)>,
    /// A program of a third-party plugin: where in `environment` the `PATH` of the shell of the user goes, before the
    /// changes of the command (docs/decisions/0090); and that `PATH`, once it is there.
    user_path_at: Option<usize>,
    found_path: Option<Arc<FoundPath>>,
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
        let mut trusts = trust.subscribe();
        let inner = Arc::new(Inner {
            registry: registry.clone(),
            paths,
            trust,
            state: Mutex::default(),
            timing: Mutex::new(child::Timing::PRODUCT),
            user_path: Mutex::new(UserPath::of_the_user()),
        });
        // A person took back what a third-party plugin had: what it runs without it ends (docs/decisions/0084).
        let narrowed = registry.subscribe_narrowed();
        let watching: Weak<Inner> = Arc::downgrade(&inner);
        runtime.spawn(Box::pin(async move {
            while narrowed.recv().await.is_ok() {
                let Some(inner) = watching.upgrade() else {
                    return;
                };
                inner.end_refused();
            }
        }));
        // The same when they take back the trust of the project: a third-party plugin runs no program in one that is not
        // trusted, also none that began before (SEC-2, docs/decisions/0216).
        let watching: Weak<Inner> = Arc::downgrade(&inner);
        runtime.spawn(Box::pin(async move {
            while trusts.next().await.is_some() {
                let Some(inner) = watching.upgrade() else {
                    return;
                };
                inner.end_refused();
            }
        }));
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

    /// Where the programs of third-party plugins are looked for from now on, and the `PATH` they get: the one of the
    /// process ([`UserPath::of_the_user`]) unless a test gives a shell with a home of its own (docs/decisions/0090).
    pub fn with_user_path(self, user_path: UserPath) -> Self {
        *lock(&self.inner.user_path) = user_path;
        self
    }

    /// The `PATH` of the shell of the user, for a program of a built-in plugin that the person installed there and that
    /// is looked for by its name: the plugin gives it to its command (N29).
    pub fn user_path(&self) -> UserPath {
        lock(&self.inner.user_path).clone()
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
        let written = program.clone();
        let entry = self.registry.find::<Process>(process).ok_or_else(|| {
            ErrorCode::ProcessesUnknown.error(
                place.clone(),
                "there is no such process contribution",
                "the id of a registered process",
                "correct the id or enable the plugin that has it",
            )
        })?;
        let plugin = self.registry.plugin(entry.plugin.as_str());
        let third_party = plugin
            .filter(|plugin| plugin.trust == TrustLevel::ThirdParty)
            .map(|plugin| plugin.id.as_str().to_owned());
        if third_party.is_some() {
            third_party_rules(&place, &self.trust, &environment, directory.as_deref())?;
        }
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
        // PL-12: a program of a third-party plugin gets a clean environment, and the PATH of the shell of the user
        // before its own changes, once it is read (docs/decisions/0090).
        let changes = environment.len();
        let (environment, user_path_at) = match third_party.is_some() {
            true => {
                let clean = clean_environment(environment, &[]);
                let at = clean.len() - changes;
                (clean, Some(at))
            }
            false => (environment, None),
        };
        let environment = environment
            .into_iter()
            .map(|variable| (variable.name, variable.value));
        if lock(&self.state).is_quitting {
            return Err(cannot_start(&place, "the application is quitting".into()));
        }
        let turn = third_party
            .as_deref()
            .map(|plugin| self.turn(&place, plugin));
        let turn = turn.transpose()?;
        Ok(Plan {
            place,
            contribution: entry.id,
            written,
            third_party,
            _turn: turn,
            program,
            arguments,
            directory,
            environment: environment.collect(),
            user_path_at,
            found_path: None,
            argv0,
            terminal,
        })
    }

    /// A program of a third-party plugin gets the `PATH` of the shell of the user, before the changes of its command,
    /// and is looked for there (docs/decisions/0090). The first one waits for the read: for the thread of the process.
    fn give_user_path(&self, plan: &mut Plan) {
        let Some(at) = plan.user_path_at else {
            return;
        };
        let user_path = lock(&self.user_path).clone();
        let found = user_path.get_blocking();
        let path = ("PATH".to_owned(), Some(found.path.clone()));
        plan.environment.insert(at, path);
        plan.found_path = Some(found);
    }

    /// SEC-2: nothing of a project that is not trusted runs. `name` is the name `ProjectPaths` gives.
    fn check_trust(&self, place: &str, name: &str) -> Result<(), ApiError> {
        let is_inside = !Path::new(name).is_absolute();
        if is_inside && !self.trust.allows() {
            return Err(ErrorCode::ProcessesUntrusted.error(
                place,
                "the program is in a project that is not trusted",
                "a trusted project",
                UNTRUSTED_FIX,
            ));
        }
        Ok(())
    }

    /// The turn of a third-party plugin to run one more program.
    fn turn(&self, place: &str, plugin: &str) -> Result<Turn, ApiError> {
        let mut state = lock(&self.state);
        let counted = state.turns.entry(plugin.to_owned()).or_default();
        // The one in the table is nobody's.
        let running = Arc::strong_count(counted) - 1;
        if running < MAX_PROCESSES {
            return Ok(Turn {
                _counted: counted.clone(),
            });
        }
        Err(ErrorCode::ProcessesTooMany.error(
            place,
            format!("{running} programs of the plugin run already"),
            format!("at most {MAX_PROCESSES} at once"),
            "wait for the end of one: read each to `exited`, or end it with `processes.kill`",
        ))
    }

    /// Whether the third-party plugin that started the process may still run its program: a person may have
    /// taken back the permission (docs/decisions/0084) or the trust of the project. A process of a built-in plugin may.
    fn still_allowed(&self, child: &Child) -> bool {
        child.plugin.as_deref().is_none_or(|plugin| {
            self.trust.is_trusted() && self.registry.may_run(plugin, &child.program).is_ok()
        })
    }

    /// Tells the third-party plugin of a process that it is gone.
    fn tell_end(&self, child: &Child) {
        if let Some(plugin) = &child.plugin {
            let program = EndedProgram::Process(child.number);
            let code = child.exit_code();
            self.trust
                .calls()
                .program_ended(plugin, ProgramEnd { program, code });
        }
    }

    /// Ends the processes of third-party plugins that may not run any more.
    fn end_refused(&self) {
        for child in self.running() {
            if !self.still_allowed(&child) {
                child.kill();
            }
        }
    }

    /// A process whose program its third-party plugin may not run any more is ended, and the plugin is told so.
    fn allowed(&self, child: Arc<Child>) -> Result<Arc<Child>, ApiError> {
        if self.still_allowed(&child) {
            return Ok(child);
        }
        child.kill();
        let plugin = child.plugin.clone().unwrap_or_default();
        if !self.trust.is_trusted() {
            return Err(untrusted_program(&format!(
                "plugin {plugin}, process {}",
                child.number
            )));
        }
        Err(self
            .registry
            .may_run(&plugin, &child.program)
            .err()
            .unwrap_or_else(|| cannot_start(&child.program, "it may not run any more".into())))
    }

    /// The directory of a process of a third-party plugin is in the project, by its real path
    /// (`processes.outside-project`, docs/decisions/0084). Reads the disk: for the thread of the process.
    fn check_directory(&self, plan: &Plan) -> Result<(), ApiError> {
        if plan.third_party.is_none() {
            return Ok(());
        }
        self.paths.find_real_root();
        let root = self.paths.real_root().unwrap_or(self.paths.root());
        let real = plan.directory.canonicalize();
        match real {
            Ok(real) if real.starts_with(root) => Ok(()),
            _ => Err(ErrorCode::ProcessesOutsideProject.error(
                plan.place.clone(),
                format!(
                    "the directory {} is not in the project",
                    plan.directory.display()
                ),
                "the root of the project or a directory in it",
                "start the program in the project",
            )),
        }
    }

    /// The program to run: a name is looked for in the directories of `PATH`, the one the process gets.
    /// Reads the disk: for the thread of the process.
    fn find(&self, plan: &Plan) -> Result<PathBuf, ApiError> {
        self.check_directory(plan)?;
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
        let found = found
            .ok_or_else(|| program_not_found(&plan.place, name, plan.found_path.as_deref()))?;
        // Through any symbolic link: the program is where it really is. It runs by the name it was found
        // by, which some programs look at.
        let real = found.canonicalize().unwrap_or_else(|_| found.clone());
        self.check_trust(&plan.place, &self.paths.name(&real.to_string_lossy())?)?;
        Ok(found)
    }

    /// Gives the process its number. During the quit it is ended at once.
    fn register(&self, child: impl FnOnce(u32) -> Arc<Child>) -> Arc<Child> {
        let child = {
            let mut state = lock(&self.state);
            state.last_number += 1;
            let child = child(state.last_number);
            state.children.insert(child.number, child.clone());
            if state.is_quitting {
                child.quit();
            }
            child
        };
        // A person took the program back while it was starting: the news of it came before the process was here
        // (docs/decisions/0084).
        if !self.still_allowed(&child) {
            child.kill();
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

/// The variables of the environment that change what a program runs or loads: a third-party plugin sets none of
/// them, or a program it may run would run anything (`processes.forbidden-environment`, docs/decisions/0084).
/// Names, and prefixes ending with `_`, compared without case.
pub const FORBIDDEN_VARIABLES: [&str; 22] = [
    "PATH",
    "NODE_OPTIONS",
    "NODE_PATH",
    "DYLD_",
    "LD_",
    "GIT_",
    "BASH_ENV",
    "ENV",
    "ZDOTDIR",
    "PYTHON",
    "PERL5",
    "PERLLIB",
    "RUBYOPT",
    "RUBYLIB",
    "SHELLOPTS",
    "BASHOPTS",
    "PS4",
    "PROMPT_COMMAND",
    "JAVA_TOOL_OPTIONS",
    "_JAVA_OPTIONS",
    "NPM_CONFIG_",
    "EDITOR",
];

/// The variables that the core gives a program of a third-party plugin itself — the ones it keeps of its own
/// environment, [`KEPT_VARIABLES`], and the ones of the terminal — and the families of the locale and of the places of
/// the user (`LC_*`, `XDG_*`): a third-party plugin sets none of them (docs/decisions/0087). `HOME` decides which
/// files of the user the shell of the terminal and the programs read (`$HOME/.zshenv`, `.gitconfig`, `.npmrc`):
/// with the folder of the plugin as `HOME`, its own files would run.
pub const CORE_VARIABLES: [&str; 15] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "LC_",
    "TERM",
    "COLORTERM",
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "XDG_",
    "PWD",
    "OLDPWD",
];

/// Whether a variable is one of [`CORE_VARIABLES`], as named or after a prefix that ends with `_`, without case: a
/// third-party plugin does not give it a value; it may remove it — the program then finds what it would find without it
/// (docs/decisions/0087).
pub fn is_core_variable(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    CORE_VARIABLES.iter().any(|kept| match *kept {
        prefix if prefix.ends_with('_') => name.starts_with(prefix),
        exact => name == exact,
    })
}

/// Whether a variable is one of [`FORBIDDEN_VARIABLES`]: as named, or after a prefix that ends with `_`, or a
/// prefix of a family (`PYTHON…`, `PERL5…`), without case. A third-party plugin does not set or remove it; any name
/// that is neither this nor one of [`CORE_VARIABLES`] it may set (docs/decisions/0084, 0087).
pub fn is_forbidden_variable(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    FORBIDDEN_VARIABLES
        .iter()
        .any(|forbidden| match *forbidden {
            "PYTHON" | "PERL5" => name.starts_with(forbidden),
            prefix if prefix.ends_with('_') && prefix != "_JAVA_OPTIONS" => {
                name.starts_with(prefix)
            }
            exact => name == exact,
        })
        || name.starts_with("VISUAL")
}

/// `processes.untrusted` of a program of a third-party plugin: in a project that is not trusted it runs none, its
/// language server neither (SEC-2, docs/decisions/0084).
pub fn untrusted_program(place: &str) -> ApiError {
    ErrorCode::ProcessesUntrusted.error(
        place,
        "a third-party plugin runs no program in a project that is not trusted: the program could run the code \
         of the project",
        "a trusted project",
        UNTRUSTED_FIX,
    )
}

/// What to do in a project that is not trusted, for a person and for an agent alike: the agent, whose control API
/// does not trust projects, asks the person (review B of stage 5, B2, docs/decisions/0104).
pub const UNTRUSTED_FIX: &str = "only a person trusts a project, with the command Trust Project (`app.trust-project`): ask the person to trust the project if they trust its code";

/// What a program of a third-party plugin needs besides its permission (SEC-2, PL-14, docs/decisions/0084): a
/// trusted project — in one that is not, a third-party plugin runs no program at all, since which program reads
/// the code of the project is not known —, an environment without variables that change what it runs, and a
/// directory in the project, which [`Inner::check_directory`] looks for on the disk.
pub(crate) fn third_party_rules(
    place: &str,
    trust: &ProjectTrust,
    environment: &[EnvironmentVariable],
    directory: Option<&str>,
) -> Result<(), ApiError> {
    if !trust.allows() {
        return Err(untrusted_program(place));
    }
    if let Some(variable) = environment.iter().find(|variable| {
        is_forbidden_variable(&variable.name)
            || (variable.value.is_some() && is_core_variable(&variable.name))
    }) {
        return Err(ErrorCode::ProcessesForbiddenEnvironment.error(
            place,
            format!(
                "the plugin sets `{}`, which the core gives the program itself or which changes what it runs or \
                 loads",
                variable.name
            ),
            format!(
                "an environment without {} and {}, and the variables that start with the ones with `_`",
                CORE_VARIABLES.join(", "),
                FORBIDDEN_VARIABLES.join(", ")
            ),
            "remove the variable; pass what the program needs in its arguments or in a variable of its own name",
        ));
    }
    if let Some(directory) = directory
        && std::path::Path::new(directory)
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(ErrorCode::ProcessesOutsideProject.error(
            place,
            format!("the directory {directory} has `..`"),
            "the root of the project or a directory in it, without `..`",
            "start the program in the project",
        ));
    }
    Ok(())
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
        self.inner.allowed(child)?.write(data)
    }

    fn close_input(&self, process: u32) -> Result<(), ApiError> {
        let child = self
            .inner
            .child(process)
            .map_err(|missing| missing.not_running(process))?;
        self.inner.allowed(child)?.close_input();
        Ok(())
    }

    fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
        Box::pin(async move {
            let child = match self.inner.child(process) {
                Ok(child) => self.inner.allowed(child)?,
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
        let child = self
            .inner
            .child(process)
            .map_err(|missing| missing.not_running(process))?;
        self.inner.allowed(child)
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
