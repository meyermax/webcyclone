//! Who started a call (docs/decisions/0084, 0087, 0097): a person, with a key, a menu, Find Action, a button, a click
//! in a window — then the plugin that has what they pressed may ask them something for a short while, which the
//! interface says with the functions `…_by_person` of [`Calls`](crate::Calls); an agent of the control API — then
//! the plugin asks nobody anything, moves no focus, reaches neither the clipboard nor the secrets, and what it starts
//! is the agent's too; or a plugin, from inside one of its own calls — then the new call is one deeper, and a chain of
//! calls that start each other ends at [`MAX_CALL_DEPTH`]. The [`CallOrigin`] is told by the thread that starts the
//! call, the thread of the plugin.

use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// How many commands of one third-party plugin may be in flight at once — their code has begun and has not ended,
/// each waiting at an `await` —: one more ends with `call.too-many` when it would begin, the host of plugins says so.
/// The commands that wait for their turn — for the events before them, for the calls the instance of the plugin has —
/// are not in flight; all that are started and have not ended are at most
/// [`Limits::waiting_events`](crate::Limits::waiting_events), more are refused when they are started
/// (docs/decisions/0084, 0087).
pub const MAX_COMMANDS_IN_FLIGHT: usize = 64;

/// How deep the commands that a third-party plugin starts from its own calls may go: the command of a person is
/// 0, a command it starts 1, and so on. A command that starts itself ends here, not in a storm of calls.
pub const MAX_CALL_DEPTH: u32 = 8;

/// How long after a person started a command of a third-party plugin, or did something in its window, the plugin
/// may show a dialog: a list of choices, a question, a field of text. Then it asks with a notification: what a
/// person types never goes into a dialog they did not open. The limit of a command.
pub const ASKED_BY_PERSON_WITHIN: Duration = Duration::from_secs(5);

/// Where a call is in a chain of calls: how deep a third-party plugin started it from its own calls, and whether an
/// agent of the control API started the chain (docs/decisions/0084, 0097). The host of plugins keeps it with the call
/// and checks what the code of the call asks for by it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallOrigin {
    pub depth: u32,
    /// An agent started the chain: `Calls::run_command_by_agent`, and what the plugin starts from that call.
    pub by_agent: bool,
}

impl CallOrigin {
    /// A call `depth` deep that no agent started.
    pub fn at(depth: u32) -> Self {
        Self {
            depth,
            by_agent: false,
        }
    }

    /// The call this one starts: one deeper, of the same agent.
    pub fn next(self) -> Self {
        Self {
            depth: self.depth.saturating_add(1),
            ..self
        }
    }
}

thread_local! {
    /// What runs on this thread now is a part of what a method of an agent does ([`for_agent`]).
    static FOR_AGENT: Cell<bool> = const { Cell::new(false) };
    /// The origin of the call whose handler is being made or whose code runs on this thread.
    static ORIGIN: Cell<CallOrigin> = const { Cell::new(CallOrigin { depth: 0, by_agent: false }) };
    /// The origin that the next call started on this thread gets: told by the host of plugins just before a
    /// plugin starts a command.
    static NEXT_ORIGIN: Cell<Option<CallOrigin>> = const { Cell::new(None) };
}

/// The origin of the call whose handler is made on this thread now: the host of plugins keeps it with the call
/// (docs/decisions/0084).
pub fn call_origin() -> CallOrigin {
    ORIGIN.with(Cell::get)
}

/// Runs `work` with the origin of a call: the handler it makes reads it with [`call_origin`].
pub fn with_call_origin<R>(origin: CallOrigin, work: impl FnOnce() -> R) -> R {
    /// Puts back what was there, also when `work` panics: a panic of the code of a plugin is caught further up, and
    /// the thread runs other calls after it.
    struct Back(CallOrigin);
    impl Drop for Back {
        fn drop(&mut self) {
            ORIGIN.with(|current| current.set(self.0));
        }
    }
    let _back = Back(ORIGIN.with(|current| current.replace(origin)));
    work()
}

/// The next call that this thread starts has `origin`: the host of plugins says so just before a plugin starts a
/// command from one of its calls.
pub fn set_next_call_origin(origin: CallOrigin) {
    NEXT_ORIGIN.with(|next| next.set(Some(origin)));
}

pub(crate) fn take_next_call_origin() -> CallOrigin {
    NEXT_ORIGIN.with(Cell::take).unwrap_or_default()
}

/// Runs `work` as a part of what a method of an agent of the control API does (AG-5, review A of stage 5,
/// docs/decisions/0102): every call of a plugin that starts on this thread meanwhile — a command, a request, an event
/// it queues, the load of a plugin it asks for — is a call of the agent, whatever started it in the core. A call of
/// the agent reaches neither the clipboard nor the secrets, asks nobody anything and moves no focus. Nested runs stay
/// the agent's.
pub fn for_agent<R>(work: impl FnOnce() -> R) -> R {
    /// Puts back what was there, also when `work` panics.
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            FOR_AGENT.with(|now| now.set(self.0));
        }
    }
    let _back = Back(FOR_AGENT.with(|now| now.replace(true)));
    work()
}

/// Whether what runs on this thread now is a part of what a method of an agent does: inside [`for_agent`] or
/// [`ForAgent`], or while the handler of a call an agent started is made.
pub fn is_for_agent() -> bool {
    FOR_AGENT.with(Cell::get) || ORIGIN.with(Cell::get).by_agent
}

/// The order of the last command that was started.
static LAST_ORDER: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The order of the command whose handler runs on this thread, or whose request the window does now.
    static ORDER: Cell<Option<u64>> = const { Cell::new(None) };
}

/// The order of a command that starts now: after all that were started before it.
pub(crate) fn next_command_order() -> u64 {
    LAST_ORDER.fetch_add(1, Ordering::SeqCst) + 1
}

/// The place of the command that this thread does among all commands, by the moment they were started. Commands run on
/// the threads of the core, each in a task of its own, so a later one may come first: whoever shows only what was asked
/// last compares the orders (docs/decisions/0184). What a thread does by itself comes after all commands started so far.
pub fn command_order() -> u64 {
    ORDER.with(Cell::get).unwrap_or_else(next_command_order)
}

/// Runs `work` as a part of the command of this order: the mark of the thread does not come through a channel by itself.
pub fn with_command_order<R>(order: u64, work: impl FnOnce() -> R) -> R {
    /// Puts back what was there, also when `work` panics.
    struct Back(Option<u64>);
    impl Drop for Back {
        fn drop(&mut self) {
            ORDER.with(|now| now.set(self.0));
        }
    }
    let _back = Back(ORDER.with(|now| now.replace(Some(order))));
    work()
}

/// A future whose every step is a part of the command of an order ([`with_command_order`]).
pub(crate) struct WithOrder<F> {
    order: u64,
    future: std::pin::Pin<Box<F>>,
}

impl<F: std::future::Future> WithOrder<F> {
    pub(crate) fn new(order: u64, future: F) -> Self {
        Self {
            order,
            future: Box::pin(future),
        }
    }
}

impl<F: std::future::Future> std::future::Future for WithOrder<F> {
    type Output = F::Output;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let order = self.order;
        let future = self.future.as_mut();
        with_command_order(order, || future.poll(cx))
    }
}

/// A future whose every step runs with the origin of a call ([`with_call_origin`]).
pub(crate) struct WithOrigin<F> {
    origin: CallOrigin,
    future: std::pin::Pin<Box<F>>,
}

impl<F: std::future::Future> WithOrigin<F> {
    pub(crate) fn new(origin: CallOrigin, future: F) -> Self {
        Self {
            origin,
            future: Box::pin(future),
        }
    }
}

impl<F: std::future::Future> std::future::Future for WithOrigin<F> {
    type Output = F::Output;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let origin = self.origin;
        let future = self.future.as_mut();
        with_call_origin(origin, || future.poll(cx))
    }
}

/// A future whose every step is a part of what a method of an agent does ([`for_agent`]): the work an agent's method
/// leaves to a task of the main thread or of an executor.
pub struct ForAgent<F>(std::pin::Pin<Box<F>>);

impl<F: std::future::Future> ForAgent<F> {
    pub fn new(future: F) -> Self {
        Self(Box::pin(future))
    }
}

impl<F: std::future::Future> std::future::Future for ForAgent<F> {
    type Output = F::Output;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let future = self.0.as_mut();
        for_agent(|| future.poll(cx))
    }
}
