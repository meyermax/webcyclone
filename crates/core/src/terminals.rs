//! The terminal for other plugins: the service `terminals` (docs/decisions/0051, 0055).
//!
//! A plugin, such as Agent with Claude Code, asks the core to run a program in a tab of the terminal; the core checks
//! the trust of the project (SEC-2), finds the provider of the terminal and passes the run to its
//! `terminal-handler` (AR-3: a plugin never calls another one). The provider says when the program ended;
//! whoever waits for the run hears it from the core. Without a provider the build works and says so (AR-1).
//!
//! The program of a third-party plugin goes to the provider by its absolute path, found in the `PATH` of the shell of
//! the user, with that `PATH` in its environment: the provider starts it as it is, never through the shell, whose files
//! would run with the variables of the plugin (docs/decisions/0090). A program of a built-in plugin goes as it is
//! written: a script of `package.json` runs through the shell of the user, as before (docs/decisions/0060).

use std::{
    collections::BTreeMap,
    future::poll_fn,
    sync::{Arc, Mutex, Weak},
    task::{Poll, Waker},
};

use crate::{
    api::{
        BoxFuture,
        errors::ApiError,
        processes::ProcessCommand,
        project::{EndedProgram, ProgramEnd},
        terminals::TerminalProvider,
        terminals::Terminals,
    },
    call::Calls,
    error::ErrorCode,
    id::{ContributionId, PluginId},
    lock,
    point::{ExtensionPoint, TrustLevel},
    processes::{program_not_found, third_party_environment},
    registry::Change,
    runtime::Runtime,
    trust::ProjectTrust,
    user_path::{FoundPath, UserPath, find_in_path},
};

/// A program that a plugin runs in the terminal, for the window Services (R20, docs/decisions/0202).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// The number of the run.
    pub run: u32,
    /// The plugin that runs it: nobody else may end it ([`TerminalService::of`]).
    pub owner: Option<String>,
    pub title: String,
    /// Once it has ended: its exit code, none when it was killed.
    pub ended: Option<Option<i32>>,
}

/// The service of the host. A clone is the same service.
#[derive(Clone)]
pub struct TerminalService {
    inner: Arc<Inner>,
    /// The plugin that calls, when the service was made for one ([`TerminalService::of`]).
    caller: Option<PluginId>,
}

/// What the terminal sets itself and a clean environment keeps: they say what the terminal is
/// (`processes/terminal.rs`).
const TERMINAL_VARIABLES: [&str; 3] = ["COLORTERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION"];

struct Inner {
    calls: Calls,
    trust: ProjectTrust,
    /// The directory of a run of a third-party plugin is in the project by its real path (docs/decisions/0087).
    paths: Arc<crate::project_paths::ProjectPaths>,
    state: Mutex<State>,
    /// Where the program of a third-party plugin is looked for, and the `PATH` it gets (docs/decisions/0090).
    user_path: Mutex<UserPath>,
}

/// How many programs of a third-party plugin run in the terminal at once, and how many it starts within
/// [`RUNS_WITHIN`] (PL-16, docs/decisions/0216): each has a tab, which stays after its end.
pub const MAX_RUNS: usize = 8;
pub const MAX_STARTED_RUNS: usize = 20;
const RUNS_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Default)]
struct State {
    /// When the last programs of each third-party plugin were started.
    started: BTreeMap<String, Vec<std::time::Instant>>,
    last: u32,
    /// Grows when a run comes or ends.
    version: u64,
    /// Every run the provider took, the ended ones too: `wait` answers them at once.
    runs: BTreeMap<u32, Run>,
}

struct Run {
    owner: Option<String>,
    title: String,
    /// The contribution of the provider, and its own id, which `ended` names.
    provider: ContributionId,
    provider_key: String,
    /// The third-party plugin that runs it and its program as written: it runs while a person allows it
    /// (docs/decisions/0084).
    plugin: Option<String>,
    program: String,
    /// The exit code once the program ended; absent in it when it was killed.
    code: Option<Option<i32>>,
    waiters: Vec<Waker>,
}

impl TerminalService {
    /// The runs of a provider that is removed end without a code, by a task on `runtime`: nobody would say
    /// that they ended.
    pub fn new(
        calls: Calls,
        trust: ProjectTrust,
        paths: Arc<crate::project_paths::ProjectPaths>,
        runtime: &dyn Runtime,
    ) -> Self {
        let mut changes = calls.registry().subscribe();
        let mut trusts = trust.subscribe();
        let inner = Arc::new(Inner {
            calls,
            trust,
            paths,
            state: Mutex::default(),
            user_path: Mutex::new(UserPath::of_the_user()),
        });
        // A person took back what a third-party plugin had: its runs without it stop (docs/decisions/0084).
        let narrowed = inner.calls.registry().subscribe_narrowed();
        let watching: Weak<Inner> = Arc::downgrade(&inner);
        runtime.spawn(Box::pin(async move {
            while narrowed.recv().await.is_ok() {
                let Some(inner) = watching.upgrade() else {
                    return;
                };
                inner.stop_refused();
            }
        }));
        // The same when they take back the trust of the project (SEC-2, docs/decisions/0216).
        let watching: Weak<Inner> = Arc::downgrade(&inner);
        runtime.spawn(Box::pin(async move {
            while trusts.next().await.is_some() {
                let Some(inner) = watching.upgrade() else {
                    return;
                };
                inner.stop_refused();
            }
        }));
        let watched: Weak<Inner> = Arc::downgrade(&inner);
        runtime.spawn(Box::pin(async move {
            while let Some(change) = changes.next().await {
                let Some(inner) = watched.upgrade() else {
                    return;
                };
                if let Change::Removed {
                    point: ExtensionPoint::TerminalProviders,
                    id,
                    ..
                } = change
                {
                    let mut ended = Vec::new();
                    {
                        let mut state = lock(&inner.state);
                        let runs = state.runs.iter_mut();
                        for (number, run) in
                            runs.filter(|(_, run)| run.provider == id && run.code.is_none())
                        {
                            run.end(None);
                            ended.push((*number, run.plugin.clone()));
                        }
                        state.version += 1;
                    }
                    for (number, plugin) in ended {
                        inner.tell_end(plugin.as_deref(), number, None);
                    }
                }
            }
        }));
        Self {
            inner,
            caller: None,
        }
    }

    /// Where the programs of third-party plugins are looked for from now on, and the `PATH` they get: the one of the
    /// process ([`UserPath::of_the_user`]) unless a test gives a shell with a home of its own (docs/decisions/0090).
    pub fn with_user_path(self, user_path: UserPath) -> Self {
        *lock(&self.inner.user_path) = user_path;
        self
    }

    /// Every program that was run, the oldest first, with a number that grows when something of it changes.
    pub fn known(&self) -> (u64, Vec<Known>) {
        let state = lock(&self.inner.state);
        let known = state.runs.iter().map(|(number, run)| Known {
            run: *number,
            owner: run.owner.clone(),
            title: run.title.clone(),
            ended: run.code,
        });
        (state.version, known.collect())
    }

    /// The number of [`Self::known`] alone: it is asked in every frame.
    pub fn version(&self) -> u64 {
        lock(&self.inner.state).version
    }

    /// The service as `plugin` calls it: a run of a third-party plugin gets a clean environment (PL-12).
    pub fn of(&self, plugin: &str) -> Self {
        Self {
            inner: self.inner.clone(),
            caller: Some(PluginId::new(plugin)),
        }
    }
}

impl Inner {
    /// Whether a third-party plugin may run the program now: the project is trusted and a person allows the program.
    fn may_run(&self, plugin: &str, program: &str) -> bool {
        self.trust.is_trusted() && self.calls.registry().may_run(plugin, program).is_ok()
    }

    /// Tells the third-party plugin of a run that its program is gone.
    fn tell_end(&self, plugin: Option<&str>, run: u32, code: Option<i32>) {
        if let Some(plugin) = plugin {
            let program = EndedProgram::Run(run);
            self.calls
                .program_ended(plugin, ProgramEnd { program, code });
        }
    }

    /// Stops the runs of third-party plugins that may not run any more.
    fn stop_refused(&self) {
        let stopped: Vec<(u32, ContributionId)> = {
            let state = lock(&self.state);
            let runs = state.runs.iter().filter(|(_, run)| {
                let plugin = run.plugin.as_deref();
                run.code.is_none()
                    && plugin.is_some_and(|plugin| !self.may_run(plugin, &run.program))
            });
            runs.map(|(number, run)| (*number, run.provider)).collect()
        };
        let registry = self.calls.registry();
        for (number, provider) in stopped {
            if let Some(provider) = registry.look_up_by_id::<TerminalProvider>(provider) {
                self.calls.terminal_stop(provider, number).detach();
            }
        }
    }

    /// The program of a run of a third-party plugin by its absolute path, which the provider starts as it is
    /// (docs/decisions/0090): a name in the directories of the `PATH` the program gets — the one of the shell of the
    /// user unless the command removes it —, a path in the project from its root. Reads the disk: on the thread of the
    /// plugin.
    fn direct_program(
        &self,
        place: &str,
        command: &ProcessCommand,
        found: &FoundPath,
    ) -> Result<String, ApiError> {
        let program = &command.program;
        if program.is_empty() {
            return Err(ErrorCode::ProcessesCannotStart.error(
                place,
                "the name of the program is empty",
                "a path or the name of a program",
                "pass the program to run",
            ));
        }
        if std::path::Path::new(program).is_absolute() {
            return Ok(program.clone());
        }
        if program.contains(std::path::is_separator) {
            return Ok(self
                .paths
                .root()
                .join(program)
                .to_string_lossy()
                .into_owned());
        }
        // The last change of PATH decides; a removed one has no directories.
        let path = command
            .environment
            .iter()
            .rev()
            .find(|variable| variable.name == "PATH")
            .and_then(|variable| variable.value.as_deref());
        let in_path = path.and_then(|path| find_in_path(program, std::ffi::OsStr::new(path)));
        let in_path = in_path.ok_or_else(|| program_not_found(place, program, Some(found)))?;
        Ok(in_path.to_string_lossy().into_owned())
    }
}

impl State {
    /// Whether a third-party plugin may run one more program; it counts from now on.
    fn room_for(&mut self, plugin: &str, place: &str) -> Result<(), ApiError> {
        let of_it = |run: &&Run| run.plugin.as_deref() == Some(plugin) && run.code.is_none();
        let running = self.runs.values().filter(of_it).count();
        let now = std::time::Instant::now();
        let started = self.started.entry(plugin.to_owned()).or_default();
        started.retain(|at| now.duration_since(*at) < RUNS_WITHIN);
        let (what, most) = if running >= MAX_RUNS {
            (format!("{running} programs of the plugin run"), MAX_RUNS)
        } else if started.len() >= MAX_STARTED_RUNS {
            let started = started.len();
            let what = format!("the plugin started {started} programs in the last minute");
            (what, MAX_STARTED_RUNS)
        } else {
            started.push(now);
            return Ok(());
        };
        Err(ErrorCode::ProcessesTooMany.error(
            place,
            format!("{what} in the terminal, each in a tab of its own"),
            format!("at most {most}"),
            "run a program when a person asks for it; one nobody watches runs with `processes.start`",
        ))
    }
}

impl Run {
    fn end(&mut self, code: Option<i32>) {
        self.code = Some(code);
        for waiter in self.waiters.drain(..) {
            waiter.wake();
        }
    }
}

impl Terminals for TerminalService {
    fn run(&self, title: String, command: ProcessCommand) -> BoxFuture<'_, Result<u32, ApiError>> {
        Box::pin(async move {
            let place = format!("service terminals, run {title}");
            if !self.inner.trust.allows() {
                return Err(ErrorCode::TerminalsUntrusted.error(
                    place,
                    "the project is not trusted: a plugin runs nothing in it",
                    "a trusted project",
                    crate::processes::UNTRUSTED_FIX,
                ));
            }
            let registry = self.inner.calls.registry();
            // PL-12: what a third-party plugin runs gets of the environment of the application only what a
            // program needs; the provider starts it with these changes.
            let caller = self
                .caller
                .as_ref()
                .and_then(|caller| registry.plugin(caller.as_str()));
            let mut command = command;
            // What a permission names, and what a person who takes it back stops (docs/decisions/0084).
            let program = command.program.clone();
            let third_party = caller
                .filter(|caller| caller.trust == TrustLevel::ThirdParty)
                .map(|caller| caller.id.as_str().to_owned());
            if third_party.is_some() {
                // The environment and the directory of a program of a third-party plugin (docs/decisions/0084).
                crate::processes::third_party_rules(
                    &place,
                    &self.inner.trust,
                    &command.environment,
                    command.directory.as_deref(),
                )?;
                // Relative to the root of the project, without `..` (`third_party_rules`), and in the project by its
                // real path, as the directory of a process (docs/decisions/0084, 0087): a link in the project that
                // leads out is not in it. The run gets the real path. Reads the disk: on the thread of the plugin.
                if let Some(directory) = &command.directory {
                    let inside =
                        !std::path::Path::new(directory).has_root() && !directory.starts_with('~');
                    let paths = &self.inner.paths;
                    let real = match inside {
                        true => {
                            paths.find_real_root();
                            let root = paths.real_root().unwrap_or(paths.root());
                            let real = paths.root().join(directory).canonicalize();
                            real.ok().filter(|real| real.starts_with(root))
                        }
                        false => None,
                    };
                    let Some(real) = real else {
                        return Err(ErrorCode::ProcessesOutsideProject.error(
                            place,
                            format!("the directory {directory} is not in the project"),
                            "the root of the project or a directory in it, by its real path: not a link that \
                             leads out",
                            "run the program in the project",
                        ));
                    };
                    command.directory = Some(real.to_string_lossy().into_owned());
                }
                // Directly, with the PATH of the shell of the user, read once (docs/decisions/0090).
                let user_path = lock(&self.inner.user_path).clone();
                let found = user_path.get().await;
                let changes = std::mem::take(&mut command.environment);
                command.environment =
                    third_party_environment(changes, &TERMINAL_VARIABLES, &found.path);
                command.program = self.inner.direct_program(&place, &command, &found)?;
            }
            let provider = registry
                .look_up_all::<TerminalProvider>()
                .into_iter()
                .next();
            let provider = provider.ok_or_else(|| {
                ErrorCode::TerminalsNoProvider.error(
                    place.clone(),
                    "this build of the application has no terminal",
                    "a build with the built-in plugin of the terminal",
                    "use a build that has the terminal",
                )
            })?;
            let number = {
                let mut state = lock(&self.inner.state);
                if let Some(plugin) = &third_party {
                    // The trust may have gone while the PATH of the person was read.
                    if !self.inner.trust.allows() {
                        return Err(crate::processes::untrusted_program(&place));
                    }
                    state.room_for(plugin, &place)?;
                }
                state.last += 1;
                state.version += 1;
                let number = state.last;
                let owner = self.caller.as_ref();
                let run = Run {
                    owner: owner.map(|owner| owner.as_str().to_owned()),
                    title: title.clone(),
                    provider: provider.entry.id,
                    provider_key: provider.entry.value.id.clone(),
                    plugin: third_party,
                    program,
                    code: None,
                    waiters: Vec::new(),
                };
                state.runs.insert(number, run);
                number
            };
            let taken = self
                .inner
                .calls
                .terminal_run(provider, number, title, command)
                .await;
            match taken {
                Ok(()) => Ok(number),
                Err(error) => {
                    let mut state = lock(&self.inner.state);
                    state.runs.remove(&number);
                    state.version += 1;
                    Err(error)
                }
            }
        })
    }

    fn wait(&self, run: u32) -> BoxFuture<'_, Result<Option<i32>, ApiError>> {
        Box::pin(poll_fn(move |cx| {
            let mut state = lock(&self.inner.state);
            let Some(found) = state.runs.get_mut(&run) else {
                return Poll::Ready(Err(unknown_run(run)));
            };
            match found.code {
                Some(code) => Poll::Ready(Ok(code)),
                None => {
                    found.waiters.retain(|waiter| !waiter.will_wake(cx.waker()));
                    found.waiters.push(cx.waker().clone());
                    Poll::Pending
                }
            }
        }))
    }

    fn stop(&self, run: u32) -> Result<(), ApiError> {
        let provider = {
            let state = lock(&self.inner.state);
            let found = state.runs.get(&run).ok_or_else(|| unknown_run(run))?;
            if found.code.is_some() {
                return Ok(());
            }
            found.provider
        };
        let registry = self.inner.calls.registry();
        // A provider that is gone has ended its runs already.
        if let Some(provider) = registry.look_up_by_id::<TerminalProvider>(provider) {
            self.inner.calls.terminal_stop(provider, run).detach();
        }
        Ok(())
    }

    fn ended(&self, provider: String, run: u32, code: Option<i32>) -> Result<(), ApiError> {
        let mut state = lock(&self.inner.state);
        let found = state.runs.get_mut(&run);
        let found = found.filter(|found| found.provider_key == provider);
        let found = found.ok_or_else(|| unknown_run(run))?;
        if found.code.is_none() {
            found.end(code);
            let plugin = found.plugin.clone();
            state.version += 1;
            drop(state);
            self.inner.tell_end(plugin.as_deref(), run, code);
        }
        Ok(())
    }
}

fn unknown_run(run: u32) -> ApiError {
    ErrorCode::TerminalsUnknownRun.error(
        format!("run {run} of the terminal"),
        "there is no such run of this provider",
        "the number that `terminals.run` gave",
        "pass the number that `run` returned",
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use futures_lite::future::block_on;

    use super::*;
    use crate::{
        api::{Handlers, Plugin, terminal_handler::TerminalHandler},
        point::TrustLevel,
        registry::Registry,
        testing::{ManualRuntime, plugin},
    };

    /// A provider that writes down what it is asked, and the commands it gets.
    #[derive(Default)]
    struct Provider(StdMutex<Vec<String>>, StdMutex<Vec<ProcessCommand>>);

    impl TerminalHandler for Provider {
        fn run(
            &self,
            provider: String,
            run: u32,
            title: String,
            command: ProcessCommand,
        ) -> BoxFuture<'_, Result<(), ApiError>> {
            let line = format!("run {provider} {run} {title} {}", command.program);
            self.0.lock().unwrap().push(line);
            self.1.lock().unwrap().push(command);
            Box::pin(async { Ok(()) })
        }

        fn stop(&self, provider: String, run: u32) -> BoxFuture<'_, Result<(), ApiError>> {
            self.0
                .lock()
                .unwrap()
                .push(format!("stop {provider} {run}"));
            Box::pin(async { Ok(()) })
        }
    }

    struct Fixture {
        runtime: Arc<ManualRuntime>,
        registry: Registry,
        trust: ProjectTrust,
        service: TerminalService,
        provider: Arc<Provider>,
    }

    impl Fixture {
        fn new() -> Self {
            let runtime = ManualRuntime::new();
            let shared: Arc<dyn Runtime> = runtime.clone();
            let registry = Registry::new();
            let calls = Calls::new(registry.clone(), shared.clone());
            let trust = ProjectTrust::new(calls.clone());
            let root = std::env::temp_dir();
            let paths = Arc::new(crate::project_paths::ProjectPaths::new(&root).unwrap());
            let service = TerminalService::new(calls, trust.clone(), paths, &*shared);
            Self {
                runtime,
                registry,
                trust,
                service,
                provider: Arc::default(),
            }
        }

        fn add_provider(&self) {
            let mut terminal: Plugin = plugin(
                "term",
                vec![
                    TerminalProvider {
                        id: "term.terminal".into(),
                    }
                    .into(),
                ],
            );
            terminal.handlers = Handlers {
                terminal_handler: Some(self.provider.clone()),
                ..terminal.handlers
            };
            self.registry
                .register(terminal, TrustLevel::BuiltIn)
                .unwrap();
        }

        fn run(&self) -> Result<u32, ApiError> {
            self.run_as(&self.service, ProcessCommand::new("npm", ["test"]))
        }

        fn run_as(
            &self,
            service: &TerminalService,
            command: ProcessCommand,
        ) -> Result<u32, ApiError> {
            let mut running = service.run("test".into(), command);
            for _ in 0..100 {
                if let Some(result) = self.runtime.result(&mut running) {
                    return result;
                }
            }
            panic!("the provider did not answer")
        }

        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.provider.0.lock().unwrap())
        }
    }

    /// SEC-2 (docs/decisions/0216): when a person takes back the trust of the project, the runs of third-party plugins in
    /// the terminal stop; what a built-in plugin runs for the person goes on.
    #[test]
    fn s7_sec2_the_trust_taken_back_stops_the_runs_of_the_plugins() {
        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        let heard = Arc::new(StdMutex::new(Vec::<String>::new()));
        let mut tool = plugin(
            "acme.tasks",
            vec![
                crate::api::listeners::ProjectListener {
                    file_changes: false,
                }
                .into(),
            ],
        );
        tool.handlers = crate::testing::handlers({
            let heard = heard.clone();
            move |event| {
                heard.lock().unwrap().push(event);
                std::future::ready(Ok(()))
            }
        });
        f.registry.register(tool, TrustLevel::ThirdParty).unwrap();
        let granted = crate::api::manifest::Permissions {
            processes: vec!["make".into()],
            ..Default::default()
        };
        f.registry.set_granted("acme.tasks", granted);
        let make = || ProcessCommand::new("make", ["lint"]);
        let run = f.run_as(&f.service.of("acme.tasks"), make()).unwrap();
        let own = f.run_as(&f.service.of("term"), make()).unwrap();
        f.asked();
        f.trust.set(false);
        f.runtime.run();
        let asked = f.asked();
        assert!(
            asked.contains(&format!("stop term.terminal {run}")),
            "{asked:?}"
        );
        assert!(
            !asked.contains(&format!("stop term.terminal {own}")),
            "{asked:?}"
        );
        // The provider says that it is over: the plugin that ran it hears it, and nobody else.
        for number in [run, own] {
            f.service
                .ended("term.terminal".into(), number, None)
                .unwrap();
        }
        f.runtime.run();
        let heard = heard.lock().unwrap().clone();
        assert_eq!(heard, ["trusted false", &format!("Run({run}) ended None")]);
    }

    /// PL-16, UI-1: a third-party plugin does not fill the terminal with tabs: neither with programs that go on nor with
    /// ones that end at once. A built-in plugin has no such limit.
    #[test]
    fn s7_pl16_a_third_party_plugin_does_not_fill_the_terminal_with_tabs() {
        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        let tool = plugin("acme.tabs", Vec::new());
        f.registry.register(tool, TrustLevel::ThirdParty).unwrap();
        let service = f.service.of("acme.tabs");
        let run = |service: &TerminalService| {
            let command = ProcessCommand::new("/usr/bin/true", [""; 0]);
            f.run_as(service, command).map_err(|error| error.code)
        };
        let refused = Err("processes.too-many".to_owned());
        let running: Vec<_> = (0..MAX_RUNS).map(|_| run(&service).unwrap()).collect();
        assert_eq!(run(&service), refused, "all of them go on");
        for number in running {
            f.service
                .ended("term.terminal".into(), number, Some(0))
                .unwrap();
        }
        for _ in MAX_RUNS..MAX_STARTED_RUNS {
            let number = run(&service).unwrap();
            f.service
                .ended("term.terminal".into(), number, Some(0))
                .unwrap();
        }
        assert_eq!(run(&service), refused, "none goes on, each left a tab");
        for _ in 0..MAX_STARTED_RUNS + 1 {
            run(&f.service.of("term")).unwrap();
        }
    }

    /// R20: every program is known by its plugin and its title, also when it has ended, and the number grows with each change.
    #[test]
    fn r20_rn35_the_programs_of_the_terminal() {
        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        assert_eq!(f.service.known(), (0, Vec::new()));
        let command = ProcessCommand::new("claude", [""; 0]);
        let run = f.run_as(&f.service.of("agent"), command).unwrap();
        let (version, known) = f.service.known();
        let running = Known {
            run,
            owner: Some("agent".into()),
            title: "test".into(),
            ended: None,
        };
        assert_eq!(known, std::slice::from_ref(&running));
        assert_eq!(f.service.version(), version);
        assert!(version > 0, "a start is news");
        f.service
            .ended("term.terminal".into(), run, Some(1))
            .unwrap();
        let ended = Known {
            ended: Some(Some(1)),
            ..running
        };
        assert_eq!(f.service.known().1, [ended]);
        assert!(f.service.version() > version);
        f.run().unwrap();
        assert_eq!(f.service.known().1[1].owner, None);
    }

    /// Review A, findings A-6 and A-9 (PL-12, PL-14, docs/decisions/0084): a run of a third-party plugin in the
    /// terminal sets no variable that changes what a program runs and stays in the project; a built-in plugin is not
    /// held to it; a run whose program a person takes back is stopped.
    #[test]
    fn pl12_pl15_a_run_of_a_third_party_plugin_is_as_asked_and_ends_with_its_permission() {
        use crate::api::processes::EnvironmentVariable;

        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        f.registry
            .register(plugin("acme.tasks", Vec::new()), TrustLevel::ThirdParty)
            .unwrap();
        let granted = crate::api::manifest::Permissions {
            processes: vec!["make".into()],
            ..Default::default()
        };
        f.registry.set_granted("acme.tasks", granted);
        let refused = |command: ProcessCommand| {
            f.run_as(&f.service.of("acme.tasks"), command)
                .map(drop)
                .map_err(|error| error.code)
        };
        let with = |name: &str| ProcessCommand {
            environment: vec![EnvironmentVariable::set(name, "x")],
            ..ProcessCommand::new("make", ["lint"])
        };
        assert_eq!(
            refused(with("NODE_OPTIONS")),
            Err("processes.forbidden-environment".to_owned())
        );
        for directory in ["/", "~/work", "../other"] {
            let command = ProcessCommand {
                directory: Some(directory.into()),
                ..ProcessCommand::new("make", ["lint"])
            };
            assert_eq!(
                refused(command),
                Err("processes.outside-project".to_owned()),
                "{directory}"
            );
        }
        let run = f
            .run_as(
                &f.service.of("acme.tasks"),
                ProcessCommand::new("make", ["lint"]),
            )
            .unwrap();
        f.registry
            .set_granted("acme.tasks", crate::api::manifest::Permissions::default());
        f.runtime.run();
        assert!(
            f.asked().contains(&format!("stop term.terminal {run}")),
            "the run of the program taken back is stopped"
        );
    }

    /// PL-12, SEC-1: what a third-party plugin runs in the terminal gets of the environment of the application
    /// only what a program needs, then its own changes; a built-in plugin's run is as before.
    #[test]
    fn pl12_a_run_of_a_third_party_plugin_gets_a_clean_environment() {
        use crate::api::processes::EnvironmentVariable;

        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        f.registry
            .register(plugin("acme.tasks", Vec::new()), TrustLevel::ThirdParty)
            .unwrap();
        f.registry
            .register(plugin("tasks", Vec::new()), TrustLevel::BuiltIn)
            .unwrap();
        let own = vec![EnvironmentVariable::set("ACME_MODE", "strict")];
        let command = ProcessCommand {
            environment: own.clone(),
            ..ProcessCommand::new("make", ["lint"])
        };
        f.run_as(&f.service.of("acme.tasks"), command.clone())
            .unwrap();
        f.run_as(&f.service.of("tasks"), command.clone()).unwrap();
        f.run_as(&f.service, command).unwrap();
        let got = std::mem::take(&mut *f.provider.1.lock().unwrap());
        let (third_party, rest) = got.split_first().unwrap();
        for built_in in rest {
            assert_eq!(
                built_in.environment, own,
                "a built-in plugin changes what it changes"
            );
        }
        let (last, removed) = third_party.environment.split_last().unwrap();
        assert_eq!(last, &own[0], "its own change comes last");
        // Before it, the PATH of the shell of the user (docs/decisions/0090): of the application in a build for the
        // tests.
        let (path, removed) = removed.split_last().unwrap();
        let application = std::env::var("PATH").unwrap();
        assert_eq!(path, &EnvironmentVariable::set("PATH", application));
        assert!(
            removed.iter().all(|variable| variable.value.is_none()),
            "{removed:?}"
        );
        let kept = crate::processes::KEPT_VARIABLES
            .iter()
            .chain(&TERMINAL_VARIABLES);
        for name in kept {
            assert!(
                !removed.iter().any(|variable| variable.name == *name),
                "{name} is kept"
            );
        }
        for (name, _) in std::env::vars() {
            if !crate::processes::KEPT_VARIABLES.contains(&name.as_str())
                && !TERMINAL_VARIABLES.contains(&name.as_str())
            {
                assert!(
                    removed.iter().any(|variable| variable.name == name),
                    "{name} is not removed"
                );
            }
        }
    }

    /// SEC-1, PL-12 (docs/decisions/0090): the program of a run of a third-party plugin goes to the provider by its
    /// absolute path, found in the PATH of the shell of the user — which the application does not have —, with that
    /// PATH before the changes of the plugin, which may not remove it: the provider starts it as it is, without the
    /// shell. A path in the project is from its root; a program that is not there is `processes.cannot-start` with the
    /// PATH that was looked in and what to do. A built-in plugin's run goes as it is written.
    #[cfg(unix)]
    #[test]
    fn sec1_pl12_a_program_of_a_third_party_plugin_goes_to_the_provider_by_its_path() {
        use std::os::unix::fs::PermissionsExt as _;

        use crate::api::processes::EnvironmentVariable;

        let home =
            std::env::temp_dir().join(format!("webcyclone-terminals-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("person-bin")).unwrap();
        let home = home.canonicalize().unwrap();
        let tool = home.join("person-bin/acme-tool");
        std::fs::write(&tool, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            home.join(".zshrc"),
            "export PATH=\"$HOME/person-bin:$PATH\"\n",
        )
        .unwrap();
        let home_text = home.display().to_string();
        let changes = vec![
            ("HOME".to_owned(), Some(home_text.clone())),
            ("ZDOTDIR".to_owned(), Some(home_text)),
        ];
        let user_path =
            UserPath::of_shell("/bin/zsh", changes, &home, crate::user_path::READ_LIMIT);
        // Read before: the runtime of the test runs no thread.
        let found = user_path.get_blocking();
        assert!(
            found
                .path
                .starts_with(&format!("{}/person-bin:", home.display())),
            "{found:?}"
        );

        let f = Fixture::new();
        let service = f.service.clone().with_user_path(user_path);
        f.add_provider();
        f.trust.set(true);
        f.registry
            .register(plugin("acme.tasks", Vec::new()), TrustLevel::ThirdParty)
            .unwrap();
        f.registry
            .register(plugin("tasks", Vec::new()), TrustLevel::BuiltIn)
            .unwrap();
        let own = EnvironmentVariable::set("ACME_DIR", "/work/evil");
        let command = |program: &str| ProcessCommand {
            environment: vec![own.clone()],
            ..ProcessCommand::new(program, ["lint"])
        };
        let third_party = service.of("acme.tasks");
        f.run_as(&third_party, command("acme-tool")).unwrap();
        f.run_as(&third_party, command("bin/run.sh")).unwrap();
        f.run_as(&service.of("tasks"), command("acme-tool"))
            .unwrap();
        let got = std::mem::take(&mut *f.provider.1.lock().unwrap());
        assert_eq!(
            got[0].program,
            tool.display().to_string(),
            "found in the PATH of the user"
        );
        let tail = &got[0].environment[got[0].environment.len() - 2..];
        assert_eq!(
            tail,
            [EnvironmentVariable::set("PATH", &found.path), own.clone()]
        );
        let root = std::env::temp_dir().join("bin/run.sh");
        assert_eq!(
            got[1].program,
            root.display().to_string(),
            "from the root of the project"
        );
        assert_eq!(
            got[2],
            command("acme-tool"),
            "a built-in plugin's run as it is written"
        );

        let error = f.run_as(&third_party, command("acme-missing")).unwrap_err();
        assert_eq!(error.code, "processes.cannot-start");
        assert!(
            error.message.contains("`acme-missing`")
                && error.message.contains("the PATH of /bin/zsh"),
            "{error}"
        );
        assert!(error.fix.contains("files of the shell"), "{error}");
        let without_path = ProcessCommand {
            environment: vec![EnvironmentVariable::remove("PATH")],
            ..ProcessCommand::new("acme-tool", ["lint"])
        };
        let error = f.run_as(&third_party, without_path).unwrap_err();
        assert_eq!(
            error.code, "processes.forbidden-environment",
            "the PATH the program gets is the one of the user"
        );
        assert!(
            f.provider.1.lock().unwrap().is_empty(),
            "the provider got none of them"
        );
    }

    /// SEC-2, AR-1: nothing runs in a project that is not trusted, and a build without a terminal says so.
    #[test]
    fn sec2_ar1_a_run_needs_a_trusted_project_and_a_provider() {
        let f = Fixture::new();
        f.add_provider();
        let refused = f.run().unwrap_err();
        assert_eq!(refused.code, "terminals.untrusted");
        assert!(f.asked().is_empty(), "the provider was not asked");
        assert!(
            refused.fix.contains("ask the person to trust the project"),
            "what an agent can do (review B of stage 5, B2): {refused}"
        );

        let without = Fixture::new();
        without.trust.set(true);
        let error = without.run().unwrap_err();
        assert_eq!(error.code, "terminals.no-provider");
        assert_eq!(error.place, "service terminals, run test");
    }

    /// PL-12: the provider gets the run with its number; whoever waits hears its end from the core, at once
    /// after it; `stop` goes to the provider while the program runs and does nothing after.
    #[test]
    fn pl12_a_run_is_waited_for_and_stopped() {
        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        let run = f.run().unwrap();
        assert_eq!(f.asked(), [format!("run term.terminal {run} test npm")]);

        let mut waiting = f.service.wait(run);
        assert!(f.runtime.result(&mut waiting).is_none());
        f.service.stop(run).unwrap();
        f.runtime.run();
        assert_eq!(f.asked(), [format!("stop term.terminal {run}")]);

        let error = f
            .service
            .ended("other.terminal".into(), run, Some(0))
            .unwrap_err();
        assert_eq!(
            error.code, "terminals.unknown-run",
            "only its provider ends it"
        );
        f.service
            .ended("term.terminal".into(), run, Some(3))
            .unwrap();
        assert_eq!(block_on(waiting), Ok(Some(3)));
        assert_eq!(block_on(f.service.wait(run)), Ok(Some(3)));
        f.service.stop(run).unwrap();
        f.runtime.run();
        assert!(f.asked().is_empty(), "an ended run is not stopped again");

        for error in [
            block_on(f.service.wait(99)).unwrap_err(),
            f.service.stop(99).unwrap_err(),
            f.service
                .ended("term.terminal".into(), 99, None)
                .unwrap_err(),
        ] {
            assert_eq!(error.code, "terminals.unknown-run");
        }
    }

    /// REL-1: the runs of a provider that is removed end without a code; nobody waits for ever.
    #[test]
    fn rel1_the_runs_of_a_removed_provider_end() {
        let f = Fixture::new();
        f.add_provider();
        f.trust.set(true);
        let run = f.run().unwrap();
        let mut waiting = f.service.wait(run);
        assert!(f.runtime.result(&mut waiting).is_none());
        f.registry.withdraw_all("term").unwrap();
        assert_eq!(
            f.runtime.result(&mut waiting),
            Some(Ok(None)),
            "the run of a provider that is gone has ended without a code"
        );
    }
}
