//! What the tests of the core share.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

use crate::{
    api::{
        BoxFuture, Handlers, Plugin,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        settings::Setting,
        settings_handler::SettingsHandler,
        themes::{Appearance, Theme},
        tool_window_handler::ToolWindowHandler,
        tool_windows::{ContentKind, ListItem, Location, ToolWindow, ToolWindowEvent, TreeNode},
        values::Value,
    },
    runtime::Runtime,
};

/// A thread per task.
pub(crate) struct ThreadRuntime;

impl Runtime for ThreadRuntime {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        thread::spawn(move || futures_lite::future::block_on(task));
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (sender, receiver) = async_channel::bounded::<()>(1);
        thread::spawn(move || {
            thread::sleep(duration);
            sender.close();
        });
        Box::pin(async move {
            let _ = receiver.recv().await;
        })
    }
}

/// Tasks run on the thread of the test when it says so, and time moves when it says so.
pub(crate) struct ManualRuntime {
    tasks: TaskQueue,
    now: Mutex<Instant>,
    /// When a timer is over, and the channel that is closed then.
    timers: Mutex<Vec<(Instant, async_channel::Sender<()>)>>,
}

type TaskQueue = Arc<Mutex<VecDeque<Arc<ManualTask>>>>;

struct ManualTask {
    future: Mutex<Option<BoxFuture<'static, ()>>>,
    queue: TaskQueue,
}

impl ManualRuntime {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            tasks: TaskQueue::default(),
            now: Mutex::new(Instant::now()),
            timers: Mutex::default(),
        })
    }

    /// Runs the tasks until each one has ended or waits for something.
    pub(crate) fn run(&self) {
        loop {
            let Some(task) = self.tasks.lock().unwrap().pop_front() else {
                return;
            };
            let waker = Waker::from(task.clone());
            let mut future = task.future.lock().unwrap();
            if let Some(running) = future.as_mut()
                && running
                    .as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_ready()
            {
                *future = None;
            }
        }
    }

    /// Runs the tasks until nothing happens for this long.
    pub(crate) fn advance(&self, duration: Duration) {
        self.run();
        let end = *self.now.lock().unwrap() + duration;
        loop {
            let mut timers = self.timers.lock().unwrap();
            let due = timers.iter().enumerate();
            let due = due.filter(|(_, (time, _))| *time <= end);
            let Some((index, _)) = due.min_by_key(|(_, (time, _))| *time) else {
                break;
            };
            let (time, timer) = timers.remove(index);
            drop(timers);
            *self.now.lock().unwrap() = time;
            timer.close();
            self.run();
        }
        *self.now.lock().unwrap() = end;
    }

    /// The result of a future if it is there already.
    pub(crate) fn result<T>(&self, future: &mut (impl Future<Output = T> + Unpin)) -> Option<T> {
        self.run();
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::Pin::new(future).poll(&mut context) {
            Poll::Ready(result) => Some(result),
            Poll::Pending => None,
        }
    }
}

impl Runtime for ManualRuntime {
    fn spawn(&self, task: BoxFuture<'static, ()>) {
        let task = Arc::new(ManualTask {
            future: Mutex::new(Some(task)),
            queue: self.tasks.clone(),
        });
        task.wake();
    }

    fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (sender, receiver) = async_channel::bounded::<()>(1);
        let time = self.now() + duration;
        self.timers.lock().unwrap().push((time, sender));
        Box::pin(async move {
            let _ = receiver.recv().await;
        })
    }

    fn now(&self) -> Instant {
        *self.now.lock().unwrap()
    }
}

impl Wake for ManualTask {
    fn wake(self: Arc<Self>) {
        let queue = self.queue.clone();
        queue.lock().unwrap().push_back(self);
    }
}

/// A plugin with the text `title` and without handlers.
pub(crate) fn plugin(id: &str, contributions: Vec<Contribution>) -> Plugin {
    Plugin {
        manifest: Manifest {
            id: id.into(),
            version: "1.0.0".into(),
            api_version: crate::api::VERSION.into(),
            contributions,
            strings: vec![StringResource {
                locale: "en".into(),
                toml: "title = \"Title\"".into(),
            }],
        },
        handlers: Handlers::default(),
    }
}

pub(crate) fn command(id: &str) -> Command {
    Command {
        id: id.into(),
        title_key: "title".into(),
        condition: None,
        parameters: Vec::new(),
    }
}

pub(crate) fn setting(key: &str, default: impl Into<Value>) -> Setting {
    let default = default.into();
    Setting {
        key: key.into(),
        kind: default.kind(),
        default,
        description_key: "title".into(),
    }
}

pub(crate) fn tool_window(id: &str, content: ContentKind) -> ToolWindow {
    ToolWindow {
        id: id.into(),
        title_key: "title".into(),
        location: Location::Left,
        content,
    }
}

pub(crate) fn theme(id: &str) -> Theme {
    Theme {
        id: id.into(),
        name_key: "title".into(),
        appearance: Appearance::Dark,
        colors: Vec::new(),
    }
}

/// Handlers that do the same for every call.
pub(crate) struct Handler<F>(F);

/// `handle` gets a description of the call: `run a.greet`, `expanded x`.
pub(crate) fn handlers<F, R>(handle: F) -> Handlers
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    let handler = Arc::new(Handler(handle));
    Handlers {
        command_handler: Some(handler.clone()),
        settings_handler: Some(handler.clone()),
        tool_window_handler: Some(handler),
    }
}

impl<F, R> CommandHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn run(&self, command: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        let names = args.into_iter().map(|arg| format!(" {}", arg.name));
        let call = format!("run {command}{}", names.collect::<String>());
        Box::pin((self.0)(call))
    }
}

impl<F, R> SettingsHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn changed(&self, key: String, value: Value) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(format!("changed {key} {value:?}")))
    }
}

impl<F, R> ToolWindowHandler for Handler<F>
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        let handled = (self.0)(format!("children {window} {parent:?}"));
        Box::pin(async move {
            handled.await?;
            Ok(vec![TreeNode {
                id: "node".into(),
                label: "Node".into(),
                expandable: true,
            }])
        })
    }

    fn list_items(&self, window: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        let handled = (self.0)(format!("items {window}"));
        Box::pin(async move {
            handled.await?;
            Ok(vec![ListItem {
                id: "item".into(),
                label: "Item".into(),
            }])
        })
    }

    fn text(&self, window: String) -> BoxFuture<'_, Result<String, ApiError>> {
        let handled = (self.0)(format!("text {window}"));
        Box::pin(async move {
            handled.await?;
            Ok("Text".to_owned())
        })
    }

    fn event(
        &self,
        _window: String,
        event: ToolWindowEvent,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin((self.0)(match event {
            ToolWindowEvent::Expanded(id) => format!("expanded {id}"),
            ToolWindowEvent::Selected(id) => format!("selected {id}"),
            ToolWindowEvent::Activated(id) => format!("activated {id}"),
        }))
    }
}
