//! The main thread of the window for the other threads of the program (docs/decisions/0165): a job is run by `poll` of the
//! window with its state and its transaction, in the order the jobs came. The control API runs its methods this way, and
//! what the program does for agents. A window at rest is rung ([`Bell`]), and a window that the screen does not draw —
//! covered, minimized — runs its jobs too: Rune polls it when it is rung, though it draws no frame.
//!
//! A window has the jobs that are about its project, the set of the windows has the ones of the whole program
//! (`crate::projects::Program`): whoever of the set polls first runs them, so they outlive every window.
//!
//! Nothing here waits on the main thread (AR-4): [`MainThread::update`] is awaited by a task of another thread.

use std::sync::Arc;

use rune::Tx;
use webcyclone_core::{for_agent, is_for_agent};

use crate::{bell::Bell, window::State};

/// A job for the main thread.
pub type Job = Box<dyn FnOnce(&mut State, &mut Tx) + Send>;

/// The window takes no more jobs: the program quits, or the window is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone;

/// Where any thread leaves jobs for the window. A clone leaves them for the same window.
#[derive(Clone)]
pub struct MainThread {
    jobs: async_channel::Sender<Job>,
    ring: Arc<dyn Fn() + Send + Sync>,
}

impl MainThread {
    /// Queues `job` and rings the window; does not wait. What a method of an agent leaves here is a part of what the
    /// method does (docs/decisions/0102): it runs as the agent's.
    pub fn post(&self, job: Job) -> Result<(), Gone> {
        let job: Job = match is_for_agent() {
            true => Box::new(move |s, tx| for_agent(|| job(s, tx))),
            false => job,
        };
        self.jobs.try_send(job).map_err(|_| Gone)?;
        (self.ring)();
        Ok(())
    }

    /// Runs `job` on the main thread and gives what it answered. [`Gone`] when the window went before it ran.
    /// The job is queued at once, not when the future is awaited.
    pub fn update<R, F>(
        &self,
        job: F,
    ) -> impl Future<Output = Result<R, Gone>> + Send + 'static + use<R, F>
    where
        R: Send + 'static,
        F: FnOnce(&mut State, &mut Tx) -> R + Send + 'static,
    {
        let (answer, answered) = async_channel::bounded(1);
        let posted = self.post(Box::new(move |state, tx| {
            let _ = answer.try_send(job(state, tx));
        }));
        async move {
            posted?;
            answered.recv().await.map_err(|_| Gone)
        }
    }

    /// How many jobs wait for the window.
    #[cfg(any(test, feature = "testing"))]
    pub fn waiting(&self) -> usize {
        self.jobs.len()
    }

    /// No job is taken from now on: the program quits. The ones that wait are dropped with the window.
    pub fn close(&self) {
        self.jobs.close();
    }
}

/// The jobs of one window, kept in its [`State`], or of the set of the windows.
pub(crate) struct Jobs {
    main: MainThread,
    taken: async_channel::Receiver<Job>,
}

impl Jobs {
    pub(crate) fn new(bell: Bell) -> Self {
        Self::ringing(move || bell.ring())
    }

    /// `ring` wakes who runs the jobs.
    pub(crate) fn ringing(ring: impl Fn() + Send + Sync + 'static) -> Self {
        let (jobs, taken) = async_channel::unbounded();
        Self {
            main: MainThread {
                jobs,
                ring: Arc::new(ring),
            },
            taken,
        }
    }

    pub(crate) fn main_thread(&self) -> MainThread {
        self.main.clone()
    }

    /// The jobs that wait now. A job that a job leaves is run in the next turn: a loop of them does not hold the frame.
    pub(crate) fn waiting(&self) -> Vec<Job> {
        std::iter::from_fn(|| self.taken.try_recv().ok()).collect()
    }
}

/// Runs the jobs that wait; whether there were any. The keys of the place with the focus are read before them: a job may
/// ask what a command needs to be available ([`State::place_keys`]).
pub(crate) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    run(s.jobs.waiting(), s, tx)
}

/// Runs these jobs in this window; whether there were any.
pub(crate) fn run(jobs: Vec<Job>, s: &mut State, tx: &mut Tx) -> bool {
    if jobs.is_empty() {
        return false;
    }
    s.place_keys = crate::palettes::place_keys(s, tx);
    for job in jobs {
        job(s, tx);
    }
    true
}

#[cfg(test)]
mod tests {
    use webcyclone_core::testing::wait;

    use super::*;
    use crate::testing::headless;

    /// RS-4: a job left by another thread runs in the next frame of the window, with its state, and its answer comes
    /// back; the jobs run in the order they came.
    #[test]
    fn rs4_a_job_of_another_thread_runs_in_the_window_and_answers() {
        let mut rt = headless(State::default(), false);
        let main = rt.state.main_thread();
        let asking = std::thread::spawn(move || {
            main.post(Box::new(|s: &mut State, _| s.material = false))
                .expect("the window takes it");
            wait(main.update(|s, _| s.material))
        });
        while !asking.is_finished() {
            rt.frame(1. / 60.);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(asking.join().expect("the thread ends"), Ok(false));
    }

    /// RS-4, AG-5: a job that a method of an agent left runs as the agent's, one of the person as the person's.
    #[test]
    fn rs4_ag5_a_job_of_an_agent_runs_as_the_agents() {
        let mut rt = headless(State::default(), false);
        let main = rt.state.main_thread();
        let asked = || main.update(|_, _| is_for_agent());
        let (of_agent, of_person) = (for_agent(asked), asked());
        rt.frame(1. / 60.);
        assert_eq!((wait(of_agent), wait(of_person)), (Ok(true), Ok(false)));
    }

    /// RS-4: a job is a ring of the window: a window at rest draws no frame by itself.
    #[test]
    fn rs4_a_job_rings_the_window() {
        let state = State::default();
        let rings = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = rings.clone();
        state.bell.connect(std::sync::Arc::new(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        state
            .main_thread()
            .post(Box::new(|_, _| {}))
            .expect("the window takes it");
        assert_eq!(rings.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// RS-4: a window that is gone, or a program that quits, says so instead of leaving the caller waiting.
    #[test]
    fn rs4_a_window_that_is_gone_takes_no_jobs() {
        let state = State::default();
        let main = state.main_thread();
        drop(state);
        assert_eq!(wait(main.update(|_, _| ())), Err(Gone));

        let state = State::default();
        let main = state.main_thread();
        main.close();
        assert_eq!(main.post(Box::new(|_, _| {})), Err(Gone));
    }
}
