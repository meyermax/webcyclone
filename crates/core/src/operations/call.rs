//! The operation of a call of a plugin (UI-10, docs/decisions/0115): what the core shows of the call by itself — a
//! command under its title for as long as it runs —, what the plugin reports of it with `status-bar.progress`, and
//! what a background task marks with `finish-before-leaving`. It ends with the call: whatever the plugin reported is
//! gone when the call is over, and a report outside a call of the core is nothing — a plugin cannot keep the indicator
//! while its code does not run.
//!
//! Who reports is found on the thread: the host of third-party plugins names the call whose code runs in the instance
//! ([`report_for`]), else it is the call whose handler runs a step on this thread — a built-in plugin's.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
};

use super::{Operation, OperationText, Operations, Reported, Stop};
use crate::{
    api::{
        errors::ApiError,
        status_bar::ProgressReport,
        texts::{Label, Message},
    },
    lock,
    registry::Registry,
};

/// The operation of one call. The call holds it and ends it; the handler of the call finds it on its thread.
pub struct CallOperation {
    operations: Operations,
    registry: Registry,
    plugin: String,
    /// Shown for the whole call, from its start: the title of a command.
    standing: Option<OperationText>,
    /// Whether a person may stop the call, and how.
    stopping: Stopping,
    state: Mutex<State>,
}

/// Whether a person may stop a call (UI-10).
pub(crate) enum Stopping {
    /// A command, an event: never.
    Never,
    /// A background task: when the plugin says that its work may be stopped (`progress-report.stoppable`) and it has
    /// not marked what it does that changes the files.
    WhenReported(Stop),
    /// A search: always.
    Always(Stop),
}

#[derive(Default)]
struct State {
    /// The call is over: nothing more is shown of it.
    over: bool,
    reported: Option<Reported>,
    /// What a background task said it does that changes the files.
    finishing: Option<OperationText>,
    operation: Option<Operation>,
}

impl CallOperation {
    /// The operation of a call of `plugin` in the store of its project. A `standing` title is shown from now until the
    /// call ends; without one nothing is shown until the plugin reports.
    pub(crate) fn new(
        operations: Operations,
        registry: &Registry,
        plugin: &str,
        standing: Option<OperationText>,
        stopping: Stopping,
    ) -> Arc<Self> {
        let this = Arc::new(Self {
            operations,
            registry: registry.clone(),
            plugin: plugin.to_owned(),
            standing,
            stopping,
            state: Mutex::default(),
        });
        this.refresh(&mut lock(&this.state));
        this
    }

    /// What the plugin reports of the call: `None`, that what it reported is over. Its messages must be in its
    /// strings (QA-4).
    pub(crate) fn report(&self, progress: Option<ProgressReport>) -> Result<(), ApiError> {
        let place = format!("plugin {}, status-bar.progress", self.plugin);
        for label in progress.iter().flat_map(|progress| {
            let title = progress.title.iter();
            title.chain(progress.detail.iter())
        }) {
            if let Label::Message(message) = label {
                self.registry.check_message(&self.plugin, message, &place)?;
            }
        }
        let reported =
            progress.map(|progress| Reported::of(&self.registry, &self.plugin, progress));
        let mut state = lock(&self.state);
        state.reported = reported;
        self.refresh(&mut state);
        Ok(())
    }

    /// What a background task does that changes the files, or that it does not any more.
    pub(crate) fn finishing(&self, doing: Option<Message>) {
        let mut state = lock(&self.state);
        state.finishing =
            doing.map(|doing| OperationText::message(&self.registry, &self.plugin, doing));
        self.refresh(&mut state);
    }

    /// The call is over; `failed`: with an error or cancelled — what was shown goes at once.
    pub(crate) fn end(&self, failed: bool) {
        let operation = {
            let mut state = lock(&self.state);
            state.over = true;
            state.reported = None;
            state.finishing = None;
            state.operation.take()
        };
        match (operation, failed) {
            (Some(operation), true) => operation.fail(),
            (operation, _) => drop(operation),
        }
    }

    fn refresh(&self, state: &mut State) {
        let wanted =
            self.standing.is_some() || state.reported.is_some() || state.finishing.is_some();
        if state.over || !wanted {
            state.operation = None;
            return;
        }
        let reported = state.reported.as_ref();
        let title = reported
            .and_then(|reported| reported.title.clone())
            .or_else(|| state.finishing.clone())
            .or_else(|| self.standing.clone())
            .unwrap_or_else(|| self.plugin_name());
        let detail = reported.and_then(|reported| reported.detail.clone());
        let fraction = reported.and_then(|reported| reported.fraction);
        let stop = match &self.stopping {
            Stopping::Never => None,
            Stopping::Always(stop) => Some(stop.clone()),
            Stopping::WhenReported(stop) => {
                let reported = reported.is_some_and(|reported| reported.stoppable);
                (reported && state.finishing.is_none()).then(|| stop.clone())
            }
        };
        match &state.operation {
            Some(operation) => operation.update(title, detail, fraction, stop),
            None => {
                let operation = self.operations.begin(title.clone());
                operation.update(title, detail, fraction, stop);
                state.operation = Some(operation);
            }
        }
    }

    /// The name of the plugin in the language of the interface: what a task without words is called.
    fn plugin_name(&self) -> OperationText {
        let name_key = self.registry.plugin(&self.plugin).map(|info| info.name_key);
        match name_key {
            Some(key) => OperationText::message(&self.registry, &self.plugin, Message::new(key)),
            None => OperationText::of_plugin(
                &self.registry,
                &self.plugin,
                Label::Data(self.plugin.clone()),
            ),
        }
    }
}

impl Drop for CallOperation {
    fn drop(&mut self) {
        // The operation ends with it, whoever forgot to end the call.
        lock(&self.state).operation.take();
    }
}

thread_local! {
    /// The call the next report on this thread is for, as the host of third-party plugins says: `Some(None)` — none.
    static NEXT: RefCell<Option<Option<Arc<CallOperation>>>> = const { RefCell::new(None) };
}

/// The host of third-party plugins says that the next `status-bar.progress` on this thread is for the call whose code
/// runs in the instance, `None`: for no call. It says it just before the service runs, as with the origin of a command
/// ([`crate::set_next_call_origin`]).
pub fn report_for(operation: Option<Arc<CallOperation>>) {
    NEXT.with(|next| *next.borrow_mut() = Some(operation));
}

/// The operation of the call whose handler is made, or runs a step, on this thread: the host of third-party plugins
/// keeps it with the call, so that what the code of the call reports reaches it.
pub fn call_operation() -> Option<Arc<CallOperation>> {
    crate::call::current_operation()
}

/// The call a report on this thread is for: the one the host named, else the one whose handler runs a step here.
pub(crate) fn reporting() -> Option<Arc<CallOperation>> {
    match NEXT.with(|next| next.borrow_mut().take()) {
        Some(named) => named,
        None => call_operation(),
    }
}
