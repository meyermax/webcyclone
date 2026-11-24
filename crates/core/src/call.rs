//! Calls of the handlers of plugins.
//!
//! The core calls a plugin only through [`Calls`]. A call runs on the [`Runtime`], never on the thread
//! that asks for it (AR-4). It ends with the result of the handler, with the error `call.panic`, or
//! with the error `call.timeout` when the limit is over: the handler is then dropped at its next
//! `await`. A built-in handler that blocks its thread keeps the thread, only the call ends; the CPU
//! time of third-party plugins will be limited by the WASM runtime (PL-16). Every call is counted
//! (PL-18).

use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use futures_lite::future;

use crate::{
    api::{
        BoxFuture,
        commands::{Argument, Command, Commands, Parameter},
        errors::ApiError,
        settings::Setting,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{ContentKind, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
        values::Value,
    },
    error::ErrorCode,
    guard::Guarded,
    lock,
    registry::{PluginRecord, Registry},
    runtime::Runtime,
};

/// How long a handler may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Events: a setting changed, the user did something in a tool window.
    pub event: Duration,
    /// Commands and requests for the content of a tool window.
    pub command: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            event: Duration::from_millis(50),
            command: Duration::from_secs(5),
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
        let entry = self.registry.find::<Command>(command);
        let entry = entry.ok_or_else(|| unknown_command(command))?;
        check_arguments(&entry.value, &args)?;

        let record = self.registry.record(entry.plugin.as_str())?;
        let place = format!("plugin {}, command {command}", entry.plugin);
        let handler = record.handlers.command_handler.clone();
        let handler = handler.ok_or_else(|| missing_handler(&place, "command-handler"))?;
        let command = command.to_owned();
        Ok(self.start(record, place, Kind::Command, async move {
            handler.run(command, args).await
        }))
    }

    /// Asks for the children of a tree node, without `parent` for the top level.
    pub fn tree_children(
        &self,
        window: &str,
        parent: Option<&str>,
    ) -> Result<Call<Vec<TreeNode>>, ApiError> {
        let Target {
            record,
            place,
            handler,
        } = self.tool_window(window, Some(ContentKind::Tree))?;
        let window = window.to_owned();
        let parent = parent.map(str::to_owned);
        Ok(self.start(record, place, Kind::Command, async move {
            handler.tree_children(window, parent).await
        }))
    }

    /// Asks for the items of a list.
    pub fn list_items(&self, window: &str) -> Result<Call<Vec<ListItem>>, ApiError> {
        let Target {
            record,
            place,
            handler,
        } = self.tool_window(window, Some(ContentKind::List))?;
        let window = window.to_owned();
        Ok(self.start(record, place, Kind::Command, async move {
            handler.list_items(window).await
        }))
    }

    /// Asks for the text of a window.
    pub fn text(&self, window: &str) -> Result<Call<String>, ApiError> {
        let Target {
            record,
            place,
            handler,
        } = self.tool_window(window, Some(ContentKind::Text))?;
        let window = window.to_owned();
        Ok(self.start(record, place, Kind::Command, async move {
            handler.text(window).await
        }))
    }

    /// Tells a plugin what the user did in its tool window.
    pub fn tool_window_event(
        &self,
        window: &str,
        event: ToolWindowEvent,
    ) -> Result<Call<()>, ApiError> {
        let Target {
            record,
            place,
            handler,
        } = self.tool_window(window, None)?;
        let window = window.to_owned();
        Ok(self.start(record, place, Kind::Event, async move {
            handler.event(window, event).await
        }))
    }

    /// Tells the plugin that has the setting about its new value. A plugin without a handler for that
    /// is not called.
    pub fn setting_changed(&self, key: &str, value: Value) -> Result<Call<()>, ApiError> {
        let entry = self.registry.find::<Setting>(key).ok_or_else(|| {
            ErrorCode::SettingsUnknown.error(
                format!("setting {key}"),
                "there is no such setting",
                "the key of a registered setting",
                "correct the key or enable the plugin that has the setting",
            )
        })?;
        let record = self.registry.record(entry.plugin.as_str())?;
        let Some(handler) = record.handlers.settings_handler.clone() else {
            return Ok(Call::ready(Ok(())));
        };
        let place = format!("plugin {}, setting {key}", entry.plugin);
        let key = key.to_owned();
        Ok(self.start(record, place, Kind::Event, async move {
            handler.changed(key, value).await
        }))
    }

    fn tool_window(&self, window: &str, content: Option<ContentKind>) -> Result<Target, ApiError> {
        let entry = self.registry.find::<ToolWindow>(window).ok_or_else(|| {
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
        let record = self.registry.record(entry.plugin.as_str())?;
        let handler = record.handlers.tool_window_handler.clone();
        let handler = handler.ok_or_else(|| missing_handler(&place, "tool-window-handler"))?;
        Ok(Target {
            record,
            place,
            handler,
        })
    }

    /// `handler` is foreign code from its first poll on: calling the trait method is a part of it.
    fn start<T: Send + 'static>(
        &self,
        record: Arc<PluginRecord>,
        place: String,
        kind: Kind,
        handler: impl Future<Output = Result<T, ApiError>> + Send + 'static,
    ) -> Call<T> {
        let limit = match kind {
            Kind::Event => self.limits.event,
            Kind::Command => self.limits.command,
        };
        let (result, receiver) = async_channel::bounded(1);
        let (end, ended) = async_channel::bounded::<()>(1);
        let previous = match kind {
            // Events reach a plugin in order, one at a time.
            Kind::Event => lock(&record.last_event).replace(ended.clone()),
            Kind::Command => None,
        };

        let call = Arc::new(Running {
            record,
            place: place.clone(),
            limit,
            runtime: self.runtime.clone(),
            is_over: AtomicBool::new(false),
            result,
            end,
            ended,
        });
        self.runtime.spawn(Box::pin(
            call.run(previous, Guarded::new(Box::pin(handler))),
        ));

        Call(Box::pin(async move {
            receiver.recv().await.unwrap_or_else(|_| {
                Err(ErrorCode::CallCancelled.error(
                    place,
                    "the call was cancelled before it ended",
                    "a runtime that runs its tasks to the end",
                    "repeat the call; nothing to do if the application is quitting",
                ))
            })
        }))
    }
}

/// The service `commands` of the host.
impl Commands for Calls {
    fn execute(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        self.run_command(&command, args).map(Call::detach)
    }
}

/// The handler of a tool window.
struct Target {
    record: Arc<PluginRecord>,
    place: String,
    handler: Arc<dyn ToolWindowHandler>,
}

#[derive(Clone, Copy)]
enum Kind {
    Event,
    Command,
}

/// A call that has not ended. It ends once, with whatever happens first.
struct Running<T> {
    record: Arc<PluginRecord>,
    place: String,
    limit: Duration,
    runtime: Arc<dyn Runtime>,
    is_over: AtomicBool,
    result: Sender<Result<T, ApiError>>,
    /// Closed when the call ends.
    end: Sender<()>,
    ended: Receiver<()>,
}

impl<T: Send + 'static> Running<T> {
    /// Calls the handler. A separate task watches the time: the handler may block its own one.
    async fn run(
        self: Arc<Self>,
        previous: Option<Receiver<()>>,
        handler: Guarded<Result<T, ApiError>>,
    ) {
        if let Some(previous) = previous {
            closed(previous).await;
        }
        let started = self.runtime.now();
        self.runtime
            .spawn(Box::pin(self.clone().watch_time(started)));

        let outcome = future::or(async { Some(handler.await) }, async {
            closed(self.ended.clone()).await;
            None
        });
        if let Some(outcome) = outcome.await {
            let outcome = outcome.unwrap_or_else(|panic| Err(self.panic_error(&panic)));
            self.end(started, outcome);
        }
    }

    async fn watch_time(self: Arc<Self>, started: Instant) {
        let time_is_up = future::or(
            async {
                self.runtime.timer(self.limit).await;
                true
            },
            async {
                closed(self.ended.clone()).await;
                false
            },
        );
        if time_is_up.await {
            self.end(started, Err(self.timeout_error()));
        }
    }

    fn end(&self, started: Instant, outcome: Result<T, ApiError>) {
        if self.is_over.swap(true, Ordering::AcqRel) {
            return;
        }
        let time = self.runtime.now().saturating_duration_since(started);
        self.record.count_call(time, outcome.as_ref().err());
        // The caller may have dropped the other side.
        let _ = self.result.try_send(outcome);
        self.end.close();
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

fn missing_handler(place: &str, handler: &str) -> ApiError {
    ErrorCode::PluginMissingHandler.error(
        place,
        format!("the plugin has no {handler}"),
        format!("a plugin that implements {handler}"),
        "add the handler to the plugin",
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
