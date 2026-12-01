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
    id::ContributionId,
    lock,
    point::ExtensionPoint,
    registry::Change,
    runtime::Runtime,
    trust::ProjectTrust,
};

/// The service of the host. A clone is the same service.
#[derive(Clone)]
pub struct TerminalService {
    inner: Arc<Inner>,
}

struct Inner {
    calls: Calls,
    trust: ProjectTrust,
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
    /// The exit code once the program ended; absent in it when it was killed.
    code: Option<Option<i32>>,
    waiters: Vec<Waker>,
}

impl TerminalService {
    /// The runs of a provider that is removed end without a code, by a task on `runtime`: nobody would say
    /// that they ended.
    pub fn new(calls: Calls, trust: ProjectTrust, runtime: &dyn Runtime) -> Self {
        let mut changes = calls.registry().subscribe();
        let inner = Arc::new(Inner {
            calls,
            trust,
            state: Mutex::default(),
        });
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
        Self { inner }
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

    /// A provider that writes down what it is asked.
    #[derive(Default)]
    struct Provider(StdMutex<Vec<String>>);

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
            let service = TerminalService::new(calls, trust.clone(), &*shared);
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
            let command = ProcessCommand::new("npm", ["test"]);
            let mut running = self.service.run("test".into(), command);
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
