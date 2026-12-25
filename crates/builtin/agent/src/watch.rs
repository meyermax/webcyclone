//! How the runs of Claude Code end: one that ends at once says why in its tab, and a card says what to do — a program
//! that is not there (the shell says 127, a path that does not start has no code), or an old Claude Code that does not
//! know `--plugin-dir` (any other code but 0). A run that ends later ended as the person or the agent wanted.
//!
//! The task waits for the ends with `terminals.wait`: nothing polls and nothing wakes the process while the runs go
//! on. The plugin depends on the plugin API alone (AR-3), so the first of several futures is written here.

use std::{
    collections::BTreeMap,
    future::{Future, poll_fn},
    pin::Pin,
    sync::{Mutex, MutexGuard, PoisonError},
    task::{Poll, Waker},
    time::{Duration, Instant},
};

use webcyclone_plugin_api::{Host, errors::ApiError};

/// A run that ends within this ended at once.
pub const AT_ONCE: Duration = Duration::from_secs(10);

/// A run without a code within this did not start; later, it was ended (its tab closed).
pub const NOT_STARTED: Duration = Duration::from_secs(2);

/// The code of the shell for a program it does not find.
const NOT_FOUND: i32 = 127;

/// How a run ended, when it is worth a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The program is not there or did not start: its name or path.
    NotFound(String),
    /// It ended at once with this code.
    AtOnce(i32),
}

/// What a run that ended after `lived` with `code` says to the person.
pub fn ended(program: &str, lived: Duration, code: Option<i32>) -> Option<Ended> {
    match code {
        Some(NOT_FOUND) if lived < AT_ONCE => Some(Ended::NotFound(program.to_owned())),
        None if lived < NOT_STARTED => Some(Ended::NotFound(program.to_owned())),
        Some(code) if code != 0 && lived < AT_ONCE => Some(Ended::AtOnce(code)),
        _ => None,
    }
}

#[derive(Default)]
pub struct Watch {
    state: Mutex<State>,
    /// Notified when a run starts: the task waits for it too.
    signal: Signal,
}

#[derive(Default)]
struct State {
    /// The runs, with when they started and their program.
    runs: BTreeMap<u32, (Instant, String)>,
    /// The task waits for the ends.
    working: bool,
}

type Wait<'a> = Pin<Box<dyn Future<Output = Result<Option<i32>, ApiError>> + Send + 'a>>;

impl Watch {
    /// A run started now: `true` when the task has to be started.
    pub fn started(&self, run: u32, program: String) -> bool {
        let mut state = lock(&self.state);
        state.runs.insert(run, (Instant::now(), program));
        self.signal.notify();
        !std::mem::replace(&mut state.working, true)
    }

    /// The run that started last and goes on.
    pub fn last(&self) -> Option<u32> {
        let state = lock(&self.state);
        let last = state.runs.iter().max_by_key(|(_, (began, _))| *began);
        last.map(|(run, _)| *run)
    }

    /// Waits for the ends of the runs until none is left; `over` gets each of them, `told` the ones worth a card. The task of
    /// the plugin.
    pub async fn work(
        &self,
        host: &Host,
        over: impl Fn(u32),
        told: impl Fn(Ended),
    ) -> Result<(), ApiError> {
        loop {
            let (runs, generation) = {
                let mut state = lock(&self.state);
                if state.runs.is_empty() {
                    // Under the lock of the look: a run that starts after this starts the task again.
                    state.working = false;
                    return Ok(());
                }
                let runs: Vec<u32> = state.runs.keys().copied().collect();
                (runs, self.signal.generation())
            };
            let waits: Vec<(u32, Wait<'_>)> = runs
                .into_iter()
                .map(|run| (run, host.terminals.wait(run)))
                .collect();
            let changed = self.signal.changed(generation);
            let Some((run, code)) = first_or(waits, changed).await else {
                continue;
            };
            let Some((began, program)) = lock(&self.state).runs.remove(&run) else {
                continue;
            };
            over(run);
            // An error says that the service does not know the run any more: it has ended too, unheard.
            if let Ok(code) = code
                && let Some(ended) = ended(&program, began.elapsed(), code)
            {
                told(ended);
            }
        }
    }
}

/// The run and the end of the first of the waits that completes, or `None` when `changed` completes first.
async fn first_or(
    mut waits: Vec<(u32, Wait<'_>)>,
    changed: impl Future<Output = ()>,
) -> Option<(u32, Result<Option<i32>, ApiError>)> {
    let mut changed = std::pin::pin!(changed);
    poll_fn(|cx| {
        for (run, wait) in &mut waits {
            if let Poll::Ready(value) = wait.as_mut().poll(cx) {
                return Poll::Ready(Some((*run, value)));
            }
        }
        match changed.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// The lock of a state that a panic of another handler does not take away (REL-1).
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A count of changes the task waits on.
#[derive(Default)]
struct Signal(Mutex<(u64, Vec<Waker>)>);

impl Signal {
    fn generation(&self) -> u64 {
        lock(&self.0).0
    }

    fn notify(&self) {
        let wakers = {
            let mut state = lock(&self.0);
            state.0 += 1;
            std::mem::take(&mut state.1)
        };
        wakers.into_iter().for_each(Waker::wake);
    }

    /// Completes when something changed after the generation.
    async fn changed(&self, generation: u64) {
        poll_fn(|cx| {
            let mut state = lock(&self.0);
            if state.0 != generation {
                return Poll::Ready(());
            }
            if !state.1.iter().any(|waker| waker.will_wake(cx.waker())) {
                state.1.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-18: the shell's 127 and a path that did not start are a program that is not there; another code at once is
    /// worth a card (an old Claude Code without `--plugin-dir`); 0, and any end later, are not.
    #[test]
    fn ag18_an_end_at_once_says_what_to_do() {
        let soon = Duration::from_millis(300);
        let later = AT_ONCE + Duration::from_secs(1);
        assert_eq!(
            ended("claude", soon, Some(127)),
            Some(Ended::NotFound("claude".into()))
        );
        assert_eq!(
            ended("/opt/claude", soon, None),
            Some(Ended::NotFound("/opt/claude".into()))
        );
        assert_eq!(ended("claude", soon, Some(1)), Some(Ended::AtOnce(1)));
        assert_eq!(ended("claude", soon, Some(0)), None);
        assert_eq!(ended("claude", later, Some(1)), None);
        assert_eq!(ended("claude", later, Some(127)), None);
        // A tab closed by the person after the start: no card.
        assert_eq!(ended("claude", NOT_STARTED, None), None);
    }
}
