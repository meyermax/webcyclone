//! The terminal for other plugins: the service `terminals` (docs/decisions/0051, 0055).
//!
//! A plugin, such as the one of npm, asks the core to run a program in a tab of the terminal; the core checks
//! the trust of the project (SEC-2), finds the provider of the terminal and passes the run to its
//! `terminal-handler` (AR-3: a plugin never calls another one). The provider says when the program ended;
//! whoever waits for the run hears it from the core. Without a provider the build works and says so (AR-1).

use std::{
    collections::BTreeMap,
    future::poll_fn,
    sync::{Arc, Mutex, Weak},
    task::{Poll, Waker},
};

use crate::{
    api::{
        BoxFuture, errors::ApiError, processes::ProcessCommand, terminals::TerminalProvider,
        terminals::Terminals,
    },
    call::Calls,
    error::ErrorCode,
    id::{ContributionId, PluginId},
    lock,
    point::{ExtensionPoint, TrustLevel},
    processes::clean_environment,
    registry::Change,
    runtime::Runtime,
    trust::ProjectTrust,
};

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
}

#[derive(Default)]
struct State {
    last: u32,
    /// Every run the provider took, the ended ones too: `wait` answers them at once.
    runs: BTreeMap<u32, Run>,
}

struct Run {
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
        let inner = Arc::new(Inner {
            calls,
            trust,
            paths,
            state: Mutex::default(),
        });
        // A person took back what a third-party plugin had: its runs without it stop (docs/decisions/0084).
        let narrowed = inner.calls.registry().subscribe_narrowed();
        let watching: Weak<Inner> = Arc::downgrade(&inner);
        runtime.spawn(Box::pin(async move {
            while let Ok(plugin) = narrowed.recv().await {
                let Some(inner) = watching.upgrade() else {
                    return;
                };
                let registry = inner.calls.registry().clone();
                let stopped: Vec<(u32, ContributionId)> = {
                    let state = lock(&inner.state);
                    let runs = state.runs.iter().filter(|(_, run)| {
                        run.code.is_none()
                            && run.plugin.as_deref() == Some(plugin.as_str())
                            && registry.may_run(plugin.as_str(), &run.program).is_err()
                    });
                    runs.map(|(number, run)| (*number, run.provider)).collect()
                };
                for (number, provider) in stopped {
                    if let Some(provider) = registry.look_up_by_id::<TerminalProvider>(provider) {
                        inner.calls.terminal_stop(provider, number).detach();
                    }
                }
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
                    let mut state = lock(&inner.state);
                    let runs = state.runs.values_mut();
                    for run in runs.filter(|run| run.provider == id && run.code.is_none()) {
                        run.end(None);
                    }
                }
            }
        }));
        Self {
            inner,
            caller: None,
        }
    }

    /// The service as `plugin` calls it: a run of a third-party plugin gets a clean environment (PL-12).
    pub fn of(&self, plugin: &str) -> Self {
        Self {
            inner: self.inner.clone(),
            caller: Some(PluginId::new(plugin)),
        }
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
            if !self.inner.trust.is_trusted() {
                return Err(ErrorCode::TerminalsUntrusted.error(
                    place,
                    "the project is not trusted: a plugin runs nothing in it",
                    "a trusted project",
                    "run the command `app.trust-project`",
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
                let changes = std::mem::take(&mut command.environment);
                command.environment = clean_environment(changes, &TERMINAL_VARIABLES);
            }
            let program = command.program.clone();
            let provider = registry
                .look_up_all::<TerminalProvider>()
                .into_iter()
                .next();
            let provider = provider.ok_or_else(|| {
                ErrorCode::TerminalsNoProvider.error(
                    place,
                    "this build of the application has no terminal",
                    "a build with the built-in plugin of the terminal",
                    "use a build that has the terminal",
                )
            })?;
            let number = {
                let mut state = lock(&self.inner.state);
                state.last += 1;
                let number = state.last;
                let run = Run {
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
                    lock(&self.inner.state).runs.remove(&number);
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

    /// SEC-2, AR-1: nothing runs in a project that is not trusted, and a build without a terminal says so.
    #[test]
    fn sec2_ar1_a_run_needs_a_trusted_project_and_a_provider() {
        let f = Fixture::new();
        f.add_provider();
        assert_eq!(f.run().unwrap_err().code, "terminals.untrusted");
        assert!(f.asked().is_empty(), "the provider was not asked");

        let without = Fixture::new();
        without.trust.set(true);
        let error = without.run().unwrap_err();
        assert_eq!(error.code, "terminals.no-provider");
        assert_eq!(error.place, "service terminals, run test");
    }

    /// RUN-2: the provider gets the run with its number; whoever waits hears its end from the core, at once
    /// after it; `stop` goes to the provider while the program runs and does nothing after.
    #[test]
    fn run2_a_run_is_waited_for_and_stopped() {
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
