//! A call from its start to its end.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use futures_lite::future;

use super::{
    Limits, closed,
    events::{Event, Refusal, Turn},
    threads::{OnThread, Threads},
};
use crate::{
    api::{BoxFuture, Handlers, errors::ApiError},
    error::ErrorCode,
    guard::Guarded,
    lock,
    registry::PluginRecord,
    runtime::{self, Runtime},
};

/// Calls a handler, `None` if the plugin has no such handler. It is foreign code from here on: calling
/// the method of the trait is a part of it. Dropping it without calling it is not.
pub(super) type Handle<T> = Box<
    dyn for<'a> FnOnce(&'a Handlers) -> Option<BoxFuture<'a, Result<T, ApiError>>> + Send + 'static,
>;

/// A call that has not ended. It ends once, with whatever happens first.
pub(super) struct Running<T> {
    record: Arc<PluginRecord>,
    place: String,
    /// How long the handler may run.
    limit: Duration,
    /// How long the call may wait until the handler starts.
    start_limit: Duration,
    /// How many threads the plugin may take.
    threads: usize,
    runtime: Arc<dyn Runtime>,
    phase: Mutex<Phase>,
    result: Sender<Result<T, ApiError>>,
    /// Closed when the call ends.
    end: Sender<()>,
    ended: Receiver<()>,
}

enum Phase {
    Waiting,
    Running(Instant),
    Over { had_begun: bool },
}

impl<T: Send + 'static> Running<T> {
    /// The call and the end of it.
    pub(super) fn new(
        record: Arc<PluginRecord>,
        place: String,
        limit: Duration,
        limits: &Limits,
        runtime: Arc<dyn Runtime>,
    ) -> (Arc<Self>, Receiver<Result<T, ApiError>>) {
        let (result, receiver) = async_channel::bounded(1);
        let (end, ended) = async_channel::bounded(1);
        let call = Arc::new(Self {
            record,
            place,
            limit,
            start_limit: limits.start,
            threads: limits.threads,
            runtime,
            phase: Mutex::new(Phase::Waiting),
            result,
            end,
            ended,
        });
        (call, receiver)
    }

    /// Calls the handler in a task of its own, as soon as there is a thread for it.
    pub(super) fn start(self: Arc<Self>, handle: Handle<T>, turn: Option<Turn>) {
        let number = turn.as_ref().map(Turn::number);
        self.alarm(self.start_limit, move |call| {
            if call.end_if_waiting(|| call.not_started_error()) {
                call.give_up(number);
            }
        });
        let runtime = self.runtime.clone();
        runtime.spawn(Box::pin(self.run(handle, turn)));
    }

    /// `turn` is dropped last, when nothing is left of the handler.
    async fn run(self: Arc<Self>, handle: Handle<T>, turn: Option<Turn>) {
        let number = turn.as_ref().map(Turn::number);
        let threads = self
            .record
            .threads
            .get_or_init(|| Threads::new(self.threads));
        let call = self.clone();
        let handler = Guarded::new(Box::pin(async move {
            if !call.begin(number) {
                return None;
            }
            Some(match handle(&call.record.handlers) {
                Some(handler) => handler.await,
                None => Err(call.missing_handler_error()),
            })
        }));
        let mut handler = OnThread::new(handler, threads);
        let outcome = future::or(async { Some((&mut handler).await) }, async {
            closed(self.ended.clone()).await;
            None
        });
        match outcome.await {
            Some(Ok(Some(outcome))) => {
                self.end(outcome);
            }
            Some(Err(panic)) => {
                self.end(Err(self.panic_error(&panic)));
            }
            Some(Ok(None)) => {}
            // The time is up. What has begun is dropped with a thread too: it is foreign code.
            None if self.had_begun() => handler.discard().await,
            None => {}
        }
        drop(turn);
    }

    /// Whether the handler may be called now.
    fn begin(self: &Arc<Self>, number: Option<u64>) -> bool {
        if self.record.events.is_closed() {
            self.refuse(Refusal::Removed);
            return false;
        }
        {
            let mut phase = lock(&self.phase);
            if !matches!(*phase, Phase::Waiting) {
                return false;
            }
            *phase = Phase::Running(self.runtime.now());
        }
        self.alarm(self.limit, move |call| {
            if call.end(Err(call.timeout_error())) {
                // Without the thread of the handler nothing more happens to it.
                call.alarm(call.start_limit, move |call| call.give_up(number));
            }
        });
        true
    }

    /// `action` is not run if by then there is nothing left of the call.
    fn alarm(
        self: &Arc<Self>,
        duration: Duration,
        action: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) {
        let call = Arc::downgrade(self);
        runtime::alarm(&*self.runtime, duration, move || {
            if let Some(call) = call.upgrade() {
                action(&call);
            }
        });
    }

    /// The events after this call are not going to wait for it any longer.
    fn give_up(&self, number: Option<u64>) {
        if let Some(number) = number {
            self.record.events.give_up(number);
        }
    }

    fn refuse(&self, why: Refusal) {
        self.end_if_waiting(|| match why {
            Refusal::Removed => self.removed_error(),
            Refusal::Stuck => self.stuck_error(),
        });
    }

    fn end(&self, outcome: Result<T, ApiError>) -> bool {
        self.end_if(|_| true, || outcome)
    }

    fn end_if_waiting(&self, error: impl FnOnce() -> ApiError) -> bool {
        let is_waiting = |phase: &Phase| matches!(phase, Phase::Waiting);
        self.end_if(is_waiting, || Err(error()))
    }

    /// Whether the call ends with this.
    fn end_if(
        &self,
        condition: impl FnOnce(&Phase) -> bool,
        outcome: impl FnOnce() -> Result<T, ApiError>,
    ) -> bool {
        let mut phase = lock(&self.phase);
        if !condition(&phase) {
            return false;
        }
        let started = match *phase {
            Phase::Waiting => None,
            Phase::Running(started) => Some(started),
            Phase::Over { .. } => return false,
        };
        let had_begun = started.is_some();
        *phase = Phase::Over { had_begun };
        drop(phase);

        let now = self.runtime.now();
        let time = started.map_or(Duration::ZERO, |started| {
            now.saturating_duration_since(started)
        });
        let outcome = outcome();
        self.record.count_call(time, outcome.as_ref().err());
        // The caller may have dropped the other side.
        let _ = self.result.try_send(outcome);
        self.end.close();
        true
    }

    fn had_begun(&self) -> bool {
        match *lock(&self.phase) {
            Phase::Waiting => false,
            Phase::Running(_) => true,
            Phase::Over { had_begun } => had_begun,
        }
    }

    fn panic_error(&self, panic: &str) -> ApiError {
        ErrorCode::CallPanic.error(
            self.place.clone(),
            format!("the handler panicked: {panic}"),
            "a handler that returns a result or an error",
            "correct the plugin; a panic is always a defect of it",
        )
    }

    fn timeout_error(&self) -> ApiError {
        ErrorCode::CallTimeout.error(
            self.place.clone(),
            format!(
                "the handler did not answer within {} ms",
                self.limit.as_millis()
            ),
            "an answer within the limit",
            "do less work in the handler; start a command for what takes longer than an event may",
        )
    }

    fn not_started_error(&self) -> ApiError {
        let threads = self.record.threads.get();
        if threads.is_some_and(Threads::are_taken) {
            return self.busy_error("other handlers of the plugin do not give their threads back");
        }
        ErrorCode::CallTimeout.error(
            self.place.clone(),
            format!(
                "the handler was not started within {} ms: the application has no free thread",
                self.start_limit.as_millis()
            ),
            "a free thread within the limit",
            "repeat the call; find the plugins whose handlers block their threads",
        )
    }

    fn stuck_error(&self) -> ApiError {
        self.busy_error("the handler of an earlier event has not returned")
    }

    fn busy_error(&self, reason: &str) -> ApiError {
        ErrorCode::CallBusy.error(
            self.place.clone(),
            format!("the handler was not started: {reason}"),
            "a plugin whose handlers do not block their threads",
            "correct the plugin; until its handlers return, only restarting the application helps",
        )
    }

    fn removed_error(&self) -> ApiError {
        ErrorCode::CallCancelled.error(
            self.place.clone(),
            "the plugin was removed before the handler was started",
            "a plugin that is registered until the call ends",
            "enable the plugin and repeat the call",
        )
    }

    fn missing_handler_error(&self) -> ApiError {
        ErrorCode::PluginMissingHandler.error(
            self.place.clone(),
            "the plugin has no handler for the call",
            "a plugin that implements the handler",
            "add the handler to the plugin",
        )
    }
}

/// An event that waits for its turn.
pub(super) struct WaitingEvent {
    pub(super) call: Arc<Running<()>>,
    pub(super) handle: Handle<()>,
}

impl Event for WaitingEvent {
    fn start(self: Box<Self>, turn: Turn) {
        self.call.start(self.handle, Some(turn));
    }

    fn refuse(self: Box<Self>, why: Refusal) {
        self.call.refuse(why);
    }
}
