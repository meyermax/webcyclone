//! When the limit of a call starts (review B of stage 5, findings A1 and B10, docs/decisions/0104; the debts of the
//! acceptance of stage 5, docs/decisions/0109): the limit of a handler is the time of its code. A handler that first
//! waits for the code that answers — the host of third-party plugins waits for the first frame of the window of the
//! project (PL-3), makes the version of the plugin (the engine compiled, the TypeScript converted, the top level run)
//! and waits for its instance, which runs the code of one call at a time — takes the clock of its call while it is
//! made ([`handler_clock`]) and the code that answers says when it starts ([`HandlerClock::code_starts`]); the limit
//! counts from then. A handler whose code runs and then waits for the code of another plugin — a command of the window
//! Plugins that freezes or reloads a third-party plugin — holds its limit while it waits ([`HandlerClock::waits`]).
//! What it waited for has limits of its own, which end the call with what it waited for; [`PREPARING_LIMIT`] is the
//! net under them.

use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

use crate::lock;

/// How long a handler that took the clock of its call may wait before its code starts, and how long a handler may
/// wait for what is not its code: a net under the limits of the host, which end the call earlier with what it waited
/// for.
pub const PREPARING_LIMIT: Duration = Duration::from_secs(30);

/// The clock of one call, told by the handler whose code starts later than the call or waits for other code. A clone
/// is the same.
#[derive(Clone)]
pub struct HandlerClock(Arc<ClockState>);

/// Arms the net under a wait: the action runs past [`PREPARING_LIMIT`] if the wait is still on.
type Net = Box<dyn Fn(Box<dyn Fn() -> bool + Send + Sync>) + Send + Sync>;

struct ClockState {
    phase: Mutex<Phase>,
    /// The operation of the call, if it is one (UI-10): what the code of the handler reports reaches it.
    operation: Option<Arc<crate::operations::CallOperation>>,
    /// Starts the limit of the call from now.
    start: Box<dyn Fn() + Send + Sync>,
    /// Holds the limit that runs: its alarm does nothing.
    hold: Box<dyn Fn() + Send + Sync>,
    net: Net,
}

struct Phase {
    code: Code,
    /// How many waits for what is not the code of the handler are on ([`HandlerClock::waits`]).
    waits: u32,
    /// Grows each time the first wait begins and the last one ends: the net of an earlier wait does nothing.
    round: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Code {
    /// The handler is being made and has not taken the clock: its limit starts with the call.
    Making,
    /// The handler took the clock; its code has not started.
    Taken,
    Started,
    /// The handler gave up its code before it started: it never starts.
    GivenUp,
}

impl HandlerClock {
    pub(super) fn new(
        start: impl Fn() + Send + Sync + 'static,
        hold: impl Fn() + Send + Sync + 'static,
        net: impl Fn(Box<dyn Fn() -> bool + Send + Sync>) + Send + Sync + 'static,
        operation: Option<Arc<crate::operations::CallOperation>>,
    ) -> Self {
        Self(Arc::new(ClockState {
            phase: Mutex::new(Phase {
                code: Code::Making,
                waits: 0,
                round: 0,
            }),
            operation,
            start: Box::new(start),
            hold: Box::new(hold),
            net: Box::new(net),
        }))
    }

    /// The code of the handler starts now: the limit of the call counts from here — once no wait is on. Once; later
    /// calls do nothing. `false`: the handler gave its code up before ([`Self::give_up`]), and it must not run.
    pub fn code_starts(&self) -> bool {
        let mut phase = lock(&self.0.phase);
        match phase.code {
            Code::Started => return true,
            Code::GivenUp => return false,
            Code::Making | Code::Taken => {}
        }
        phase.code = Code::Started;
        let waits = phase.waits;
        drop(phase);
        if waits == 0 {
            (self.0.start)();
        }
        true
    }

    /// The handler gives up its code that has not started: from now on [`Self::code_starts`] says it must not run.
    /// `false` when the code has started already: it runs on, within its limit.
    pub fn give_up(&self) -> bool {
        let mut phase = lock(&self.0.phase);
        match phase.code {
            Code::Started => false,
            Code::GivenUp => true,
            Code::Making | Code::Taken => {
                phase.code = Code::GivenUp;
                true
            }
        }
    }

    /// Whether the code of the handler has started.
    pub fn has_started(&self) -> bool {
        lock(&self.0.phase).code == Code::Started
    }

    /// Whether the call still waits for the code of the handler, for the alarm of the net. The alarm is on the thread of
    /// the process and outlives the call: it keeps nothing of it, or the registry of a project that was closed would
    /// stay for [`PREPARING_LIMIT`] (docs/decisions/0171).
    pub(super) fn is_preparing(&self) -> impl Fn() -> bool + Send + use<> {
        let state = Arc::downgrade(&self.0);
        move || {
            let state = state.upgrade();
            state.is_some_and(|state| lock(&state.phase).code != Code::Started)
        }
    }

    /// Whether the handler gave its code up before it started ([`Self::give_up`]): the call ran nothing of the plugin
    /// and is not counted to it.
    pub(super) fn was_given_up(&self) -> bool {
        lock(&self.0.phase).code == Code::GivenUp
    }

    /// The handler waits from now for what is not its code — the code of another plugin, its loading, the window of
    /// its project: its limit does not count while the returned guard lives, and counts anew from when it is dropped,
    /// if its code has started. [`PREPARING_LIMIT`] is the net under the wait.
    pub fn waits(&self) -> ClockWait {
        let mut phase = lock(&self.0.phase);
        phase.waits += 1;
        let first = phase.waits == 1;
        if first {
            phase.round += 1;
        }
        let round = phase.round;
        drop(phase);
        if first {
            (self.0.hold)();
            let state = Arc::downgrade(&self.0);
            (self.0.net)(Box::new(move || {
                state.upgrade().is_some_and(|state| {
                    let phase = lock(&state.phase);
                    phase.waits > 0 && phase.round == round
                })
            }));
        }
        ClockWait(self.clone())
    }

    /// The handler is made: whether it took the clock and its code has not started. Then the limit that started
    /// with the call is held until it does; else its code started with the call.
    pub(super) fn made(&self) -> bool {
        let mut phase = lock(&self.0.phase);
        match phase.code {
            Code::Taken => {
                drop(phase);
                (self.0.hold)();
                true
            }
            Code::Making => {
                phase.code = Code::Started;
                false
            }
            Code::Started | Code::GivenUp => false,
        }
    }

    fn take(&self) {
        let mut phase = lock(&self.0.phase);
        if phase.code == Code::Making {
            phase.code = Code::Taken;
        }
    }
}

/// A wait of a handler for what is not its code ([`HandlerClock::waits`]); dropped, the limit counts anew.
pub struct ClockWait(HandlerClock);

impl Drop for ClockWait {
    fn drop(&mut self) {
        let state = &(self.0).0;
        let mut phase = lock(&state.phase);
        phase.waits = phase.waits.saturating_sub(1);
        if phase.waits > 0 {
            return;
        }
        phase.round += 1;
        let started = phase.code == Code::Started;
        drop(phase);
        if started {
            (state.start)();
        }
    }
}

thread_local! {
    /// The clock of the call whose handler is being made or runs a step on this thread.
    static CLOCK: RefCell<Option<HandlerClock>> = const { RefCell::new(None) };
}

/// The clock of the call whose handler is being made, or runs a step, on this thread. Taken while the handler is
/// made, the limit of the call counts from [`HandlerClock::code_starts`], not from the start of the handler. `None`
/// outside the handler of a call.
pub fn handler_clock() -> Option<HandlerClock> {
    let clock = CLOCK.with(|clock| clock.borrow().clone())?;
    clock.take();
    Some(clock)
}

/// The operation of the call whose handler is being made, or runs a step, on this thread (UI-10). Unlike
/// [`handler_clock`] it does not take the clock.
pub(crate) fn current_operation() -> Option<Arc<crate::operations::CallOperation>> {
    CLOCK.with(|clock| clock.borrow().as_ref()?.0.operation.clone())
}

/// Runs `work` — the making of a handler — with the clock of its call.
pub(super) fn with_handler_clock<R>(clock: &HandlerClock, work: impl FnOnce() -> R) -> R {
    let before = CLOCK.with(|current| current.replace(Some(clock.clone())));
    let result = work();
    CLOCK.with(|current| *current.borrow_mut() = before);
    result
}

/// A handler whose every step has the clock of its call: what it calls on its way — a service that waits for the
/// code of another plugin, the bridge to the instance of a third-party plugin — finds it with [`handler_clock`].
pub(super) struct WithClock<F> {
    clock: HandlerClock,
    future: Pin<Box<F>>,
}

impl<F: Future> WithClock<F> {
    pub(super) fn new(clock: HandlerClock, future: F) -> Self {
        Self {
            clock,
            future: Box::pin(future),
        }
    }
}

impl<F: Future> Future for WithClock<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let clock = self.clock.clone();
        let future = self.future.as_mut();
        with_handler_clock(&clock, || future.poll(cx))
    }
}
