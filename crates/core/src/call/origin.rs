//! Who started a call (docs/decisions/0084, 0087): a person, with a key, a menu, Find Action, a button, a click in a
//! window — then the plugin that has what they pressed may ask them something for a short while, which the
//! interface says with the functions `…_by_person` of [`Calls`](crate::Calls); or a plugin, from inside one of its
//! own calls — then the new call is one deeper, and a chain of calls that start each other ends at
//! [`MAX_CALL_DEPTH`]. The depth is told by the thread that starts the call, the thread of the plugin.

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

thread_local! {
    /// The depth of the call whose handler is being made or whose code runs on this thread.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    /// The depth that the next call started on this thread gets: told by the host of plugins just before a
    /// plugin starts a command.
    static NEXT_DEPTH: Cell<Option<u32>> = const { Cell::new(None) };
}

/// The depth of the call whose handler is made on this thread now: the host of plugins keeps it with the call
/// (docs/decisions/0084).
pub fn call_depth() -> u32 {
    DEPTH.with(Cell::get)
}

/// Runs `work` with the depth of a call: the handler it makes reads it with [`call_depth`].
pub fn with_call_depth<R>(depth: u32, work: impl FnOnce() -> R) -> R {
    let before = DEPTH.with(|current| current.replace(depth));
    let result = work();
    DEPTH.with(|current| current.set(before));
    result
}

/// The next call that this thread starts is `depth` deep: the host of plugins says so just before a plugin starts
/// a command from one of its calls.
pub fn set_next_call_depth(depth: u32) {
    NEXT_DEPTH.with(|next| next.set(Some(depth)));
}

pub(crate) fn take_next_call_depth() -> u32 {
    NEXT_DEPTH.with(Cell::take).unwrap_or(0)
}
