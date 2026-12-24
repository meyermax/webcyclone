//! A call from its start to its end.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use futures_lite::future;

use super::{
    Calls, Limits,
    clock::{self, HandlerClock, PREPARING_LIMIT},
    closed,
    events::{Event, Refusal, Turn},
    notices::Notice,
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
    /// How deep in a chain of commands that a plugin starts from its calls, and whether an agent started it
    /// (docs/decisions/0084, 0097).
    origin: super::CallOrigin,
    /// An agent's method caused it after it was made: an event joined with one an agent caused (docs/decisions/0102).
    for_agent: std::sync::atomic::AtomicBool,
    record: Arc<PluginRecord>,
    place: String,
    /// How long the handler may run, if there is a limit.
    limit: Option<Duration>,
    /// How long the call may wait until the handler starts.
    start_limit: Duration,
    /// How many threads the plugin may take.
    threads: usize,
    runtime: Arc<dyn Runtime>,
    phase: Mutex<Phase>,
    /// Grows each time the limit of the handler starts or is held: an alarm of an earlier one does nothing.
    limit_generation: AtomicU64,
    result: Sender<Result<T, ApiError>>,
    /// Closed when the call ends.
    end: Sender<()>,
    ended: Receiver<()>,
    /// What the person sees of the call, if it is an operation: a command, a search, a background task (UI-10). It
    /// ends with the call.
    operation: Mutex<Option<Arc<crate::operations::CallOperation>>>,
}

/// Until when a call has its turn among the events.
enum Held {
    Nothing,
    ToTheEnd(Turn),
    ToTheFirstAwait(Turn),
}

impl Held {
    fn number(&self) -> Option<u64> {
        match self {
            Self::Nothing => None,
            Self::ToTheEnd(turn) | Self::ToTheFirstAwait(turn) => Some(turn.number()),
        }
    }
}

/// How a call that ends gets into the statistics of the plugin.
enum Counted {
    AsItIs,
    /// The error is not the plugin's.
    AsASuccess,
    /// Nothing of the plugin ran.
    Not,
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
        limit: Option<Duration>,
        limits: &Limits,
        runtime: Arc<dyn Runtime>,
        origin: super::CallOrigin,
    ) -> (Arc<Self>, Receiver<Result<T, ApiError>>) {
        let (result, receiver) = async_channel::bounded(1);
        let (end, ended) = async_channel::bounded(1);
        let call = Arc::new(Self {
            origin,
            for_agent: std::sync::atomic::AtomicBool::new(false),
            record,
            place,
            limit,
            start_limit: limits.start,
            threads: limits.threads,
            runtime,
            phase: Mutex::new(Phase::Waiting),
            limit_generation: AtomicU64::new(0),
            result,
            end,
            ended,
            operation: Mutex::new(None),
        });
        (call, receiver)
    }

    /// The call is an operation a person may see (UI-10): it ends with the call.
    pub(super) fn set_operation(&self, operation: Arc<crate::operations::CallOperation>) {
        *lock(&self.operation) = Some(operation);
    }

    /// Where it is in a chain of calls, and whether an agent caused it.
    pub(super) fn origin(&self) -> super::CallOrigin {
        let for_agent = self.for_agent.load(std::sync::atomic::Ordering::SeqCst);
        super::CallOrigin {
            by_agent: self.origin.by_agent || for_agent,
            ..self.origin
        }
    }

    /// From now on it is a call of an agent: it says now also what an event an agent caused says.
    pub(super) fn also_for_agent(&self) {
        self.for_agent
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Calls the handler in a task of its own, as soon as there is a thread for it.
    pub(super) fn start(self: Arc<Self>, handle: Handle<T>) {
        self.start_with(handle, Held::Nothing, None);
    }

    /// The same for an event, which has its turn to the end. `loss` is the event for a plugin whose handler
    /// does not end by itself.
    pub(super) fn start_event(
        self: Arc<Self>,
        handle: Handle<T>,
        turn: Turn,
        loss: Option<Box<dyn Event>>,
    ) {
        self.start_with(handle, Held::ToTheEnd(turn), loss);
    }

    /// The same for a request or a command that has its turn until the handler reaches its first `await`:
    /// what the handler does before that is done before the next event.
    pub(super) fn start_request(self: Arc<Self>, handle: Handle<T>, turn: Turn) {
        self.start_with(handle, Held::ToTheFirstAwait(turn), None);
    }

    fn start_with(self: Arc<Self>, handle: Handle<T>, held: Held, loss: Option<Box<dyn Event>>) {
        let number = held.number();
        self.alarm(self.start_limit, move |call| {
            if call.end_if_waiting(|| call.not_started_error()) {
                call.give_up(number);
            }
        });
        let runtime = self.runtime.clone();
        runtime.spawn(Box::pin(self.run(handle, held, loss)));
    }

    /// For a request that waits for events: it does not wait longer than a call may.
    pub(super) fn do_not_wait_long(self: &Arc<Self>) {
        self.alarm(self.start_limit, |call| {
            call.end_if_waiting(|| call.busy_error("the events before it are not handled yet"));
        });
    }

    /// The turn of an event is dropped last, when nothing is left of the handler.
    async fn run(self: Arc<Self>, handle: Handle<T>, held: Held, loss: Option<Box<dyn Event>>) {
        let number = held.number();
        let (turn, first_turn) = match held {
            Held::Nothing => (None, None),
            Held::ToTheEnd(turn) => (Some(turn), None),
            Held::ToTheFirstAwait(turn) => (None, Some(turn)),
        };
        let threads = self
            .record
            .threads
            .get_or_init(|| Threads::new(self.threads));
        let call = self.clone();
        // The origin of the call is the one of the thread at every step of its handler, not only while it is made: a
        // wrapper of the host that calls the code of the plugin after an `await` — the check of the files a plugin
        // may read, the wake of a sleeping one — calls it with the origin of this call (review A of stage 5,
        // docs/decisions/0102).
        let origin = self.origin();
        // A handler that waits for its code first takes the clock: its limit counts from the start of its code
        // (docs/decisions/0104). The clock is the one of the thread at every step of the handler too: what the handler
        // calls on its way finds it — the bridge to the instance of a third-party plugin, which runs the code of one
        // call at a time, a service that waits for the code of another plugin (docs/decisions/0109).
        let clock = self.clock(number);
        let (stepping, counting) = (clock.clone(), clock.clone());
        let handler = Guarded::new(Box::pin(super::origin::WithOrigin::new(
            origin,
            clock::WithClock::new(stepping, async move {
                if !call.begin(number, first_turn.is_some()) {
                    return None;
                }
                // The handler of a third-party plugin keeps the origin with its call (docs/decisions/0084, 0097).
                let made = clock::with_handler_clock(&clock, || {
                    super::origin::with_call_origin(call.origin(), || handle(&call.record.handlers))
                });
                if clock.made() {
                    let is_preparing = clock.is_preparing();
                    call.alarm(PREPARING_LIMIT, move |call| {
                        if is_preparing() {
                            call.end(Err(call.not_prepared_error()));
                        }
                    });
                }
                let Some(mut handler) = made else {
                    return Some(Err(call.missing_handler_error()));
                };
                let at_once = match first_turn {
                    Some(turn) => {
                        let at_once = future::poll_once(&mut handler).await;
                        drop(turn);
                        at_once
                    }
                    None => None,
                };
                Some(match at_once {
                    Some(outcome) => outcome,
                    None => handler.await,
                })
            }),
        )));
        let mut handler = OnThread::new(handler, threads);
        let outcome = future::or(async { Some((&mut handler).await) }, async {
            closed(self.ended.clone()).await;
            None
        });
        match outcome.await {
            // A handler that gave up its code before it started ran nothing of the plugin: no call of it is counted
            // (docs/decisions/0109).
            Some(Ok(Some(outcome))) if counting.was_given_up() => {
                self.end_if(|_| true, || outcome, Counted::Not);
            }
            Some(Ok(Some(outcome))) => {
                self.end(outcome);
            }
            Some(Err(panic)) => {
                self.end(Err(self.panic_error(&panic)));
                self.record.events.lose(loss);
            }
            // The time is up or the call is cancelled. What has begun is dropped with a thread too: it
            // is foreign code.
            None if self.had_begun() => {
                handler.discard().await;
                self.record.events.lose(loss);
            }
            Some(Ok(None)) | None => self.record.events.lose(loss),
        }
        drop(turn);
    }

    /// Nobody needs the result. What has begun is dropped at its next `await`, what has not is not
    /// started. Returns at once: the code of the plugin runs on its own threads.
    pub(super) fn cancel(&self) {
        let error = || Err(self.cancelled_error());
        self.end_if(|_| true, error, Counted::AsASuccess);
    }

    pub(super) fn is_over(&self) -> bool {
        matches!(*lock(&self.phase), Phase::Over { .. })
    }

    /// Whether the handler may be called now.
    /// `is_request`: whether the turn ends with the first `await`.
    fn begin(self: &Arc<Self>, number: Option<u64>, is_request: bool) -> bool {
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
        if is_request {
            // The limit of a request is long, and the events after it do not wait for a handler that blocks
            // its thread before it waits for anything.
            self.alarm(self.start_limit, move |call| call.give_up(number));
        }
        self.start_limit(number);
        true
    }

    /// The limit of the handler counts from now; an alarm of an earlier start does nothing.
    fn start_limit(self: &Arc<Self>, number: Option<u64>) {
        let Some(limit) = self.limit else {
            return;
        };
        let generation = self.limit_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.alarm(limit, move |call| {
            if call.limit_generation.load(Ordering::SeqCst) != generation {
                return;
            }
            if call.end(Err(call.timeout_error(limit))) {
                // Without the thread of the handler nothing more happens to it.
                call.alarm(call.start_limit, move |call| call.give_up(number));
            }
        });
    }

    /// The clock of the call for its handler: it starts the limit again when the code starts or a wait for what is
    /// not its code ends, holds the one that runs while the handler waits, and ends the call at the net of a wait.
    fn clock(self: &Arc<Self>, number: Option<u64>) -> HandlerClock {
        let (starting, holding, netting) = (
            Arc::downgrade(self),
            Arc::downgrade(self),
            Arc::downgrade(self),
        );
        let operation = lock(&self.operation).clone();
        HandlerClock::new(
            move || {
                if let Some(call) = starting.upgrade() {
                    call.start_limit(number);
                }
            },
            move || {
                if let Some(call) = holding.upgrade() {
                    call.limit_generation.fetch_add(1, Ordering::SeqCst);
                }
            },
            move |still: Box<dyn Fn() -> bool + Send + Sync>| {
                if let Some(call) = netting.upgrade() {
                    call.alarm(PREPARING_LIMIT, move |call| {
                        if still() {
                            call.end(Err(call.not_waited_error()));
                        }
                    });
                }
            },
            operation,
        )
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

    pub(super) fn refuse(&self, why: Refusal) {
        self.end_if_waiting(|| match why {
            Refusal::Removed => self.removed_error(),
            Refusal::Stuck => self.stuck_error(),
            Refusal::TooMany => self.busy_error("too many events wait for the plugin"),
        });
    }

    fn end(&self, outcome: Result<T, ApiError>) -> bool {
        self.end_if(|_| true, || outcome, Counted::AsItIs)
    }

    fn end_if_waiting(&self, error: impl FnOnce() -> ApiError) -> bool {
        let is_waiting = |phase: &Phase| matches!(phase, Phase::Waiting);
        self.end_if(is_waiting, || Err(error()), Counted::AsItIs)
    }

    /// Whether the call ends with this.
    fn end_if(
        &self,
        condition: impl FnOnce(&Phase) -> bool,
        outcome: impl FnOnce() -> Result<T, ApiError>,
        counted: Counted,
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
        // What the person saw of it goes with it; at once when it ended with an error or was cancelled (UI-10).
        if let Some(operation) = lock(&self.operation).take() {
            operation.end(outcome.is_err());
        }
        let error = match counted {
            Counted::AsItIs => outcome.as_ref().err(),
            Counted::AsASuccess | Counted::Not => None,
        };
        // A call that was cancelled before it began is none.
        let counts = !matches!(counted, Counted::Not);
        if counts && (had_begun || error.is_some()) {
            self.record.count_call(time, error);
        }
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

    fn timeout_error(&self, limit: Duration) -> ApiError {
        ErrorCode::CallTimeout.error(
            self.place.clone(),
            format!("the handler did not answer within {} ms", limit.as_millis()),
            "an answer within the limit",
            "do less work in the handler; start a command for what takes longer than an event may",
        )
    }

    fn not_prepared_error(&self) -> ApiError {
        ErrorCode::CallTimeout.error(
            self.place.clone(),
            format!(
                "the code of the handler did not start within {} ms: what it waited for did not come",
                PREPARING_LIMIT.as_millis()
            ),
            "a handler whose code starts within the limit",
            "repeat the call; if it ends so again, report it as a defect of WebCyclone",
        )
    }

    fn not_waited_error(&self) -> ApiError {
        ErrorCode::CallTimeout.error(
            self.place.clone(),
            format!(
                "the handler waited longer than {} ms for what is not its code — the code of a plugin, its loading, the \
                 window of its project —, and it did not come",
                PREPARING_LIMIT.as_millis()
            ),
            "what a handler waits for within the limit",
            "repeat the call; if it ends so again, report it as a defect of WebCyclone",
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

    fn cancelled_error(&self) -> ApiError {
        ErrorCode::CallCancelled.error(
            self.place.clone(),
            "the call was cancelled: the answer is not needed any more",
            "a caller that waits for the answer",
            "nothing to do",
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
        self.call.start_event(self.handle, turn, None);
    }

    fn refuse(self: Box<Self>, why: Refusal) {
        self.call.refuse(why);
    }
}

/// An event about a document or the project. Nobody waits for the end of it.
pub(super) struct WaitingNotice {
    calls: Calls,
    record: Arc<PluginRecord>,
    call: Arc<Running<()>>,
    notice: Notice,
}

impl WaitingNotice {
    pub(super) fn new(calls: Calls, record: Arc<PluginRecord>, notice: Notice) -> Self {
        let place = format!("plugin {}, {}", record.info.id, notice.describe());
        let limit = Some(calls.limits.event);
        // Queued now, made later on another thread: whether an agent's method caused it is known now.
        let origin = super::CallOrigin {
            by_agent: super::origin::is_for_agent(),
            ..super::CallOrigin::default()
        };
        let (call, _) = Running::new(
            record.clone(),
            place,
            limit,
            &calls.limits,
            calls.runtime.clone(),
            origin,
        );
        Self {
            calls,
            record,
            call,
            notice,
        }
    }
}

impl Event for WaitingNotice {
    fn start(self: Box<Self>, turn: Turn) {
        let loss = self.loss();
        let handle: Handle<()> = match self.notice {
            Notice::Document(event) => {
                Box::new(move |handlers| Some(handlers.document_handler.as_ref()?.event(event)))
            }
            Notice::Project(event) => {
                Box::new(move |handlers| Some(handlers.project_handler.as_ref()?.event(event)))
            }
            Notice::Vcs(provider, event) => Box::new(move |handlers| {
                Some(handlers.vcs_handler.as_ref()?.event(provider, event))
            }),
        };
        self.call.start_event(handle, turn, loss);
    }

    fn refuse(self: Box<Self>, why: Refusal) {
        self.call.refuse(why);
    }

    fn notice(&mut self) -> Option<&mut Notice> {
        Some(&mut self.notice)
    }

    fn is_for_agent(&self) -> bool {
        self.call.origin().by_agent
    }

    fn also_for_agent(&self) {
        self.call.also_for_agent();
    }

    fn loss(&self) -> Option<Box<dyn Event>> {
        let loss = self.notice.loss()?;
        let loss = Self::new(self.calls.clone(), self.record.clone(), loss);
        if self.is_for_agent() {
            loss.call.also_for_agent();
        }
        Some(Box::new(loss))
    }
}

/// A request or a command that starts when the plugin has handled the events before it. The events after it
/// wait until its handler reaches its first `await`.
pub(super) struct WaitingRequest<T> {
    pub(super) call: Arc<Running<T>>,
    pub(super) handle: Handle<T>,
}

impl<T: Send + 'static> Event for WaitingRequest<T> {
    fn start(self: Box<Self>, turn: Turn) {
        self.call.start_request(self.handle, turn);
    }

    fn refuse(self: Box<Self>, why: Refusal) {
        self.call.refuse(why);
    }

    fn is_over(&self) -> bool {
        self.call.is_over()
    }
}
