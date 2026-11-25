//! Calls of the handlers of plugins.
//!
//! The core calls a plugin only through [`Calls`]. A call runs on the [`Runtime`], never on the thread
//! that asks for it (AR-4). It ends with the result of the handler, with the error `call.panic`, or
//! with the error `call.timeout` when the limit is over: the handler is then dropped at its next
//! `await`. Every call is counted (PL-18).
//!
//! The thread of a handler that blocks cannot be taken away from it, the CPU time of third-party plugins
//! will be limited by the WASM runtime (PL-16). What the core does about it (docs/decisions/0015):
//!
//! - the limits are watched by a thread of the core, so a call ends without a free thread too;
//! - the handlers of one plugin take at most [`Limits::threads`] threads;
//! - the next event of the plugin starts when nothing is left of the handler of the last one;
//! - a call that cannot start within [`Limits::start`] ends with an error.

use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    thread,
    time::Duration,
};

use async_channel::Receiver;
use futures_lite::future;

use crate::{
    api::{
        BoxFuture,
        commands::{Argument, Command, Commands, Parameter},
        errors::ApiError,
        settings::Setting,
        tool_windows::{ContentKind, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
        values::Value,
    },
    error::ErrorCode,
    id::ContributionId,
    registry::{Found, PluginRecord, Registry},
    runtime::Runtime,
};

mod events;
mod running;
mod threads;

pub(crate) use events::Events;
pub(crate) use threads::Threads;

use running::{Handle, Running, WaitingEvent};

/// How much a handler may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The time of an event: a setting changed, the user did something in a tool window.
    pub event: Duration,
    /// The time of a command or of a request for the content of a tool window.
    pub command: Duration,
    /// How long a call may wait until its handler starts, whatever it is. The time an event waits for
    /// the events before it does not count unless one of them is over and its handler still runs.
    pub start: Duration,
    /// How many threads the handlers of one plugin may take at the same time. A handler takes one only
    /// while its code runs, not while it waits at an `await`. The calls of a [`Registry`] that are the
    /// first to reach a plugin decide.
    pub threads: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // One plugin leaves a thread to the core where the runtime has a thread per processor.
        let processors = thread::available_parallelism().map_or(1, |count| count.get());
        Self {
            event: Duration::from_millis(50),
            command: Duration::from_secs(5),
            start: Duration::from_secs(5),
            threads: processors.saturating_sub(1).clamp(1, 2),
        }
    }
}

/// A call that was started. The future completes when the call ends. The call does not need it: it
/// runs to its end or to its limit when the future is dropped too.
pub struct Call<T>(pub(crate) BoxFuture<'static, Result<T, ApiError>>);

impl<T: Send + 'static> Call<T> {
    /// Lets the call run without waiting for it. Its error is in the statistics of the plugin.
    pub fn detach(self) {}

    fn ready(result: Result<T, ApiError>) -> Self {
        Self(Box::pin(future::ready(result)))
    }
}

impl<T> Future for Call<T> {
    type Output = Result<T, ApiError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0.as_mut().poll(cx)
    }
}

/// Calls the handlers of the plugins in a [`Registry`]. A clone does the same.
///
/// The methods return at once. Their own error means that the call was not started; the error of
/// [`Call`] is how the call ended.
#[derive(Clone)]
pub struct Calls {
    registry: Registry,
    runtime: Arc<dyn Runtime>,
    limits: Limits,
}

impl Calls {
    pub fn new(registry: Registry, runtime: Arc<dyn Runtime>) -> Self {
        Self::with_limits(registry, runtime, Limits::default())
    }

    pub fn with_limits(registry: Registry, runtime: Arc<dyn Runtime>, limits: Limits) -> Self {
        registry.set_runtime(&runtime);
        Self {
            registry,
            runtime,
            limits,
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Runs a command. Does not look at [`Command::condition`]: whether a command is available
    /// depends on what is focused.
    pub fn run_command(&self, command: &str, args: Vec<Argument>) -> Result<Call<()>, ApiError> {
        self.run(self.command(command)?, args)
    }

    pub(crate) fn command(&self, command: &str) -> Result<Found<Command>, ApiError> {
        let found = self.registry.look_up(command);
        found.ok_or_else(|| unknown_command(command))
    }

    pub(crate) fn run(
        &self,
        command: Found<Command>,
        args: Vec<Argument>,
    ) -> Result<Call<()>, ApiError> {
        let Found { entry, record } = command;
        check_arguments(&entry.value, &args)?;
        let id = entry.value.id.clone();
        let place = format!("plugin {}, command {id}", entry.plugin);
        Ok(self.start(
            record,
            place,
            Box::new(move |handlers| Some(handlers.command_handler.as_ref()?.run(id, args))),
        ))
    }

    /// Asks for the children of a tree node, without `parent` for the top level.
    pub fn tree_children(
        &self,
        window: &str,
        parent: Option<&str>,
    ) -> Result<Call<Vec<TreeNode>>, ApiError> {
        let (record, place) = self.tool_window(window, Some(ContentKind::Tree))?;
        let window = window.to_owned();
        let parent = parent.map(str::to_owned);
        Ok(self.start(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.tool_window_handler.as_ref()?;
                Some(handler.tree_children(window, parent))
            }),
        ))
    }

    /// Asks for the items of a list.
    pub fn list_items(&self, window: &str) -> Result<Call<Vec<ListItem>>, ApiError> {
        let (record, place) = self.tool_window(window, Some(ContentKind::List))?;
        let window = window.to_owned();
        Ok(self.start(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.tool_window_handler.as_ref()?;
                Some(handler.list_items(window))
            }),
        ))
    }

    /// Asks for the text of a window.
    pub fn text(&self, window: &str) -> Result<Call<String>, ApiError> {
        let (record, place) = self.tool_window(window, Some(ContentKind::Text))?;
        let window = window.to_owned();
        Ok(self.start(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.tool_window_handler.as_ref()?;
                Some(handler.text(window))
            }),
        ))
    }

    /// Tells a plugin what the user did in its tool window.
    pub fn tool_window_event(
        &self,
        window: &str,
        event: ToolWindowEvent,
    ) -> Result<Call<()>, ApiError> {
        let (record, place) = self.tool_window(window, None)?;
        let window = window.to_owned();
        Ok(self.start_event(
            record,
            place,
            Box::new(move |handlers| {
                let handler = handlers.tool_window_handler.as_ref()?;
                Some(handler.event(window, event))
            }),
        ))
    }

    /// Tells the plugin that has the setting about its new value. A plugin without a handler for that
    /// is not called.
    pub fn setting_changed(&self, key: &str, value: Value) -> Result<Call<()>, ApiError> {
        let setting = self.registry.look_up::<Setting>(key).ok_or_else(|| {
            ErrorCode::SettingsUnknown.error(
                format!("setting {key}"),
                "there is no such setting",
                "the key of a registered setting",
                "correct the key or enable the plugin that has the setting",
            )
        })?;
        Ok(self.setting_event(setting, value))
    }

    /// The same for one contribution: whoever contributes the setting later is not told.
    pub(crate) fn contributed_setting_changed(
        &self,
        setting: ContributionId,
        value: Value,
    ) -> Option<Call<()>> {
        let setting = self.registry.look_up_by_id::<Setting>(setting)?;
        Some(self.setting_event(setting, value))
    }

    fn setting_event(&self, setting: Found<Setting>, value: Value) -> Call<()> {
        let Found { entry, record } = setting;
        if record.handlers.settings_handler.is_none() {
            return Call::ready(Ok(()));
        }
        let key = entry.value.key.clone();
        let place = format!("plugin {}, setting {key}", entry.plugin);
        self.start_event(
            record,
            place,
            Box::new(move |handlers| Some(handlers.settings_handler.as_ref()?.changed(key, value))),
        )
    }

    /// The plugin that has the window, and the place for errors.
    fn tool_window(
        &self,
        window: &str,
        content: Option<ContentKind>,
    ) -> Result<(Arc<PluginRecord>, String), ApiError> {
        let found = self.registry.look_up::<ToolWindow>(window);
        let Found { entry, record } = found.ok_or_else(|| {
            ErrorCode::ToolWindowsUnknown.error(
                format!("tool window {window}"),
                "there is no such tool window",
                "the id of a registered tool window",
                "correct the id or enable the plugin that has the tool window",
            )
        })?;
        let place = format!("plugin {}, tool window {window}", entry.plugin);
        if let Some(content) = content
            && content != entry.value.content
        {
            return Err(ErrorCode::ToolWindowsWrongContent.error(
                place,
                format!("the content of the window is {:?}", entry.value.content),
                format!("a window whose content is {content:?}"),
                "ask for the content the window has",
            ));
        }
        Ok((record, place))
    }

    /// A command or a request for content: it does not wait for other calls.
    fn start<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        handle: Handle<T>,
    ) -> Call<T> {
        let (call, result) = self.call(record, place, self.limits.command);
        call.start(handle, None);
        result
    }

    /// An event waits for the ones before it.
    fn start_event(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        handle: Handle<()>,
    ) -> Call<()> {
        let (call, result) = self.call(record.clone(), place, self.limits.event);
        Events::add(&record, Box::new(WaitingEvent { call, handle }));
        result
    }

    fn call<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        limit: Duration,
    ) -> (Arc<Running<T>>, Call<T>) {
        let runtime = self.runtime.clone();
        let (call, receiver) = Running::new(record, place.clone(), limit, &self.limits, runtime);
        let result = Call(Box::pin(async move {
            receiver.recv().await.unwrap_or_else(|_| {
                Err(ErrorCode::CallCancelled.error(
                    place,
                    "the call was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat the call; nothing to do if the application is quitting",
                ))
            })
        }));
        (call, result)
    }
}

/// The service `commands` of the host.
impl Commands for Calls {
    fn execute(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        self.run_command(&command, args).map(Call::detach)
    }
}

/// Nothing is ever sent to these channels.
async fn closed(channel: Receiver<()>) {
    while channel.recv().await.is_ok() {}
}

pub(crate) fn unknown_command(command: &str) -> ApiError {
    ErrorCode::CommandsUnknown.error(
        format!("command {command}"),
        "there is no such command",
        "the id of a registered command",
        "correct the id or enable the plugin that has the command",
    )
}

fn check_arguments(command: &Command, args: &[Argument]) -> Result<(), ApiError> {
    let invalid = |message: String, fix: &str| {
        let parameters = command.parameters.iter().map(describe);
        let parameters = parameters.collect::<Vec<_>>().join(", ");
        let expected = match parameters.as_str() {
            "" => "no arguments".to_owned(),
            parameters => format!("arguments: {parameters}"),
        };
        let place = format!("command {}", command.id);
        Err(ErrorCode::CommandsInvalidArguments.error(place, message, expected, fix))
    };
    for (index, arg) in args.iter().enumerate() {
        let name = &arg.name;
        if args[..index].iter().any(|earlier| earlier.name == *name) {
            return invalid(
                format!("the argument `{name}` is given twice"),
                "remove one of them",
            );
        }
        let parameters = &mut command.parameters.iter();
        let Some(parameter) = parameters.find(|parameter| parameter.name == *name) else {
            return invalid(
                format!("the command has no parameter `{name}`"),
                "remove the argument or correct its name",
            );
        };
        let kind = arg.value.kind();
        if kind != parameter.kind {
            return invalid(
                format!("the argument `{name}` is of the kind {kind}"),
                "pass a value of the right kind",
            );
        }
    }
    let missing = command
        .parameters
        .iter()
        .find(|parameter| parameter.required && args.iter().all(|arg| arg.name != parameter.name));
    match missing {
        Some(parameter) => invalid(
            format!("there is no argument `{}`", parameter.name),
            "pass the argument",
        ),
        None => Ok(()),
    }
}

/// `path: text`, `line: integer (optional)`
fn describe(parameter: &Parameter) -> String {
    let optional = if parameter.required {
        ""
    } else {
        " (optional)"
    };
    format!("{}: {}{optional}", parameter.name, parameter.kind)
}

#[cfg(test)]
mod tests;
