//! When the limit of a call starts (review B of stage 5, findings A1 and B10, docs/decisions/0104): the limit of a
//! handler is the time of its code. A handler that first waits for the code that answers — the host of third-party
//! plugins waits for the first frame of the window of the project (PL-3) and makes the version of the plugin: the
//! engine compiled, the TypeScript converted, the top level run — takes the clock of its call while it is made
//! ([`handler_clock`]) and says when its code starts ([`HandlerClock::code_starts`]); the limit counts from then.
//! What it waited for has limits of its own, which end the call with what it waited for; [`PREPARING_LIMIT`] is the
//! net under them.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::lock;

/// How long a handler that took the clock of its call may wait before its code starts: a net under the limits of
/// the host, which end the call earlier with what it waited for.
pub const PREPARING_LIMIT: Duration = Duration::from_secs(30);

/// The clock of one call, told by the handler whose code starts later than the call. A clone is the same.
#[derive(Clone)]
pub struct HandlerClock(Arc<ClockState>);

struct ClockState {
    phase: Mutex<ClockPhase>,
    /// Starts the limit of the call from now.
    start: Box<dyn Fn() + Send + Sync>,
    /// Holds the limit that started with the call: the handler took the clock.
    hold: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClockPhase {
    /// The handler is being made and has not taken the clock: its limit started with the call.
    Making,
    /// The handler took the clock; its code has not started.
    Taken,
    Started,
}

impl HandlerClock {
    pub(super) fn new(
        start: impl Fn() + Send + Sync + 'static,
        hold: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(ClockState {
            phase: Mutex::new(ClockPhase::Making),
            start: Box::new(start),
            hold: Box::new(hold),
        }))
    }

    /// The code of the handler starts now: the limit of the call counts from here. Once; later calls do nothing.
    pub fn code_starts(&self) {
        let mut phase = lock(&self.0.phase);
        if *phase == ClockPhase::Started {
            return;
        }
        *phase = ClockPhase::Started;
        (self.0.start)();
    }

    /// The handler is made: whether it took the clock and its code has not started. Then the limit that started
    /// with the call is held until it does.
    pub(super) fn made(&self) -> bool {
        let phase = lock(&self.0.phase);
        if *phase != ClockPhase::Taken {
            return false;
        }
        (self.0.hold)();
        true
    }

    pub(super) fn has_started(&self) -> bool {
        *lock(&self.0.phase) == ClockPhase::Started
    }

    fn take(&self) {
        let mut phase = lock(&self.0.phase);
        if *phase == ClockPhase::Making {
            *phase = ClockPhase::Taken;
        }
    }
}

thread_local! {
    /// The clock of the call whose handler is being made on this thread.
    static CLOCK: RefCell<Option<HandlerClock>> = const { RefCell::new(None) };
}

/// The clock of the call whose handler is being made on this thread, taken: the limit of the call counts from
/// [`HandlerClock::code_starts`], not from the start of the handler. `None` outside the making of a handler.
pub fn handler_clock() -> Option<HandlerClock> {
    let clock = CLOCK.with(|clock| clock.borrow().clone())?;
    clock.take();
    Some(clock)
}

/// Runs `work` — the making of a handler — with the clock of its call.
pub(super) fn with_handler_clock<R>(clock: &HandlerClock, work: impl FnOnce() -> R) -> R {
    let before = CLOCK.with(|current| current.replace(Some(clock.clone())));
    let result = work();
    CLOCK.with(|current| *current.borrow_mut() = before);
    result
}
