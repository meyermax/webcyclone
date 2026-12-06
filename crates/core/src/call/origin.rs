//! Who started a call (docs/decisions/0084, 0087, 0097): a person, with a key, a menu, Find Action, a button, a click
//! in a window — then the plugin that has what they pressed may ask them something for a short while, which the
//! interface says with the functions `…_by_person` of [`Calls`](crate::Calls); an agent of the control API — then
//! the plugin asks nobody anything, moves no focus, reaches neither the clipboard nor the secrets, and what it starts
//! is the agent's too; or a plugin, from inside one of its own calls — then the new call is one deeper, and a chain of
//! calls that start each other ends at [`MAX_CALL_DEPTH`]. The [`CallOrigin`] is told by the thread that starts the
//! call, the thread of the plugin.

use std::{cell::Cell, time::Duration};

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
    let before = ORIGIN.with(|current| current.replace(origin));
    let result = work();
    ORIGIN.with(|current| current.set(before));
    result
}

/// The next call that this thread starts has `origin`: the host of plugins says so just before a plugin starts a
/// command from one of its calls.
pub fn set_next_call_origin(origin: CallOrigin) {
    NEXT_ORIGIN.with(|next| next.set(Some(origin)));
}

pub(crate) fn take_next_call_origin() -> CallOrigin {
    NEXT_ORIGIN.with(Cell::take).unwrap_or_default()
}
