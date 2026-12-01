//! The scripts that run: the run of the terminal of each one, and the task that hears their ends (RUN-2).
//!
//! A script runs in a tab of the terminal through the service `terminals` of the core: the plugin never calls
//! the plugin of the terminal (AR-3), and a build without it says so (`terminals.no-provider`, AR-1). Its node
//! is busy from the start of the run to its end, which the task hears with `terminals.wait`.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

use webcyclone_plugin_api::{Host, errors::ApiError};

use crate::tasks::{Boxed, First, Signal, first, first_of, lock};

#[derive(Default)]
pub struct Runs {
    state: Mutex<State>,
    /// Notified when a run starts: the task waits for it too.
    signal: Signal,
}

#[derive(Default)]
struct State {
    /// The run of each script that runs, by the id of its node.
    running: BTreeMap<String, u32>,
    /// Scripts whose run was asked of the terminal and has no number yet: a second Enter meanwhile does not
    /// start a second run (finding 6 of the review B).
    starting: BTreeSet<String>,
    /// The task waits for the ends.
    working: bool,
}

type Wait<'a> = Boxed<'a, Result<Option<i32>, ApiError>>;

impl Runs {
    /// The ids of the scripts that run.
    pub fn running(&self) -> BTreeSet<String> {
        lock(&self.state).running.keys().cloned().collect()
    }

    pub fn run_of(&self, script: &str) -> Option<u32> {
        lock(&self.state).running.get(script).copied()
    }

    /// Marks the script as starting, with the run it replaces: `None` when a start of it is under way already,
    /// so the caller does nothing. Checked and marked under one lock, before any wait.
    pub fn begin(&self, script: &str) -> Option<Option<u32>> {
        let mut state = lock(&self.state);
        if !state.starting.insert(script.to_owned()) {
            return None;
        }
        Some(state.running.get(script).copied())
    }

    /// The start of the script is over, with a run or without one.
    pub fn done(&self, script: &str) {
        lock(&self.state).starting.remove(script);
    }

    /// The runs of the scripts whose ids start with `prefix`: the ones of a package.
    pub fn runs_below(&self, prefix: &str) -> Vec<u32> {
        let state = lock(&self.state);
        let below = state
            .running
            .iter()
            .filter(|(id, _)| id.starts_with(prefix));
        below.map(|(_, run)| *run).collect()
    }

    /// The script runs now: `true` when the task has to be started.
    pub fn started(&self, script: String, run: u32) -> bool {
        let mut state = lock(&self.state);
        state.running.insert(script, run);
        self.signal.notify();
        !std::mem::replace(&mut state.working, true)
    }

    /// The script is not the one of `run` any more: it was run again.
    pub fn forget(&self, script: &str) {
        lock(&self.state).running.remove(script);
    }

    /// Waits for the ends of the runs until none is left; `ended` is told of each. The task of the plugin.
    pub async fn work(&self, host: &Host, ended: impl Fn()) -> Result<(), ApiError> {
        loop {
            let (runs, generation) = {
                let mut state = lock(&self.state);
                if state.running.is_empty() {
                    // Under the lock of the look: a run that starts after this starts the task again.
                    state.working = false;
                    return Ok(());
                }
                let runs: BTreeSet<u32> = state.running.values().copied().collect();
                (runs, self.signal.generation())
            };
            let waits: Vec<(u32, Wait<'_>)> = runs
                .into_iter()
                .map(|run| (run, host.terminals.wait(run)))
                .collect();
            let changed = self.signal.changed(generation);
            match first(first_of(waits), changed).await {
                // An error says that the service does not know the run any more: it has ended too.
                First::Left(Some((run, _))) => {
                    lock(&self.state)
                        .running
                        .retain(|_, running| *running != run);
                    ended();
                }
                First::Left(None) | First::Right(()) => {}
            }
        }
    }
}
