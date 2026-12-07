//! The runtime of the application on an executor of GPUI that has few threads, as on Linux: its tasks and
//! its timers need one of them (AR-4, REL-1).

use std::{
    future::{Future, ready},
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    task::{Context, Poll, Wake, Waker},
    thread,
    time::{Duration, Instant},
};

// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use gpui_kit::{BackgroundExecutor, PlatformDispatcher, Priority, RunnableVariant, TestAppContext};
use webcyclone_core::{
    Calls, Limits, Registry, Runtime, SettingsFiles, SettingsLayer, SettingsStore, TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command},
        errors::ApiError,
        manifest::{Contribution, Manifest, StringResource},
        settings::Setting,
        tool_window_handler::ToolWindowHandler,
        tool_windows::{ContentKind, Dock, ListItem, ToolWindow, ToolWindowEvent, TreeNode},
        values::ValueKind,
    },
};
use webcyclone_ui::GpuiRuntime;

/// Enough on a busy machine.
const LONG: Duration = Duration::from_secs(20);

struct FewThreads(mpsc::Sender<RunnableVariant>);

impl FewThreads {
    fn executor(threads: usize) -> BackgroundExecutor {
        let (sender, runnables) = mpsc::channel::<RunnableVariant>();
        let runnables = Arc::new(Mutex::new(runnables));
        for _ in 0..threads {
            let runnables = runnables.clone();
            thread::spawn(move || {
                loop {
                    let next = runnables.lock().unwrap().recv();
                    let Ok(runnable) = next else {
                        return;
                    };
                    runnable.run();
                }
            });
        }
        BackgroundExecutor::new(Arc::new(Self(sender)))
    }
}

impl PlatformDispatcher for FewThreads {
    fn is_main_thread(&self) -> bool {
        false
    }

    fn dispatch(&self, runnable: RunnableVariant, _: Priority) {
        self.0.send(runnable).unwrap();
    }

    fn dispatch_on_main_thread(&self, _: RunnableVariant, _: Priority) {
        unreachable!("the core has nothing to do there");
    }

    fn dispatch_after(&self, duration: Duration, runnable: RunnableVariant) {
        thread::spawn(move || {
            thread::sleep(duration);
            runnable.run();
        });
    }

    fn spawn_realtime(&self, task: Box<dyn FnOnce() + Send>) {
        thread::spawn(task);
    }
}

/// Blocks in its commands and events until it is told to go on.
struct Blocks {
    began: AtomicUsize,
    go_on: Mutex<mpsc::Receiver<()>>,
}

impl Blocks {
    fn block(&self) {
        self.began.fetch_add(1, Ordering::SeqCst);
        let _ = self.go_on.lock().unwrap().recv();
    }
}

impl CommandHandler for Blocks {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        self.block();
        Box::pin(ready(Ok(())))
    }
}

impl ToolWindowHandler for Blocks {
    fn tree_children(
        &self,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<TreeNode>, ApiError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn list_items(&self, _: String) -> BoxFuture<'_, Result<Vec<ListItem>, ApiError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn text(&self, _: String) -> BoxFuture<'_, Result<String, ApiError>> {
        Box::pin(ready(Ok(String::new())))
    }

    fn table_rows(
        &self,
        window: String,
        _sort: Option<webcyclone_core::api::tool_windows::TableSort>,
        _first: u32,
        _count: u32,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::TablePage, ApiError>> {
        Box::pin(ready(Err(ApiError::new(
            "tool-windows.wrong-content",
            format!("tool window {window}"),
            "the window is not a table or a form",
            "a request of its kind of content",
            "ask for what the window has",
        ))))
    }

    fn form(
        &self,
        window: String,
    ) -> BoxFuture<'_, Result<webcyclone_core::api::tool_windows::FormContent, ApiError>> {
        Box::pin(ready(Err(ApiError::new(
            "tool-windows.wrong-content",
            format!("tool window {window}"),
            "the window is not a table or a form",
            "a request of its kind of content",
            "ask for what the window has",
        ))))
    }

    fn event(&self, _: String, _: ToolWindowEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        self.block();
        Box::pin(ready(Ok(())))
    }
}

struct Answers;

impl CommandHandler for Answers {
    fn run(&self, _: String, _: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(ready(Ok(())))
    }
}

fn register(registry: &Registry, id: &str, handlers: Handlers) {
    let title_key = || "title".to_owned();
    let mut contributions: Vec<Contribution> = vec![
        Command {
            id: format!("{id}.command"),
            title_key: title_key(),
            condition: None,
            parameters: Vec::new(),
        }
        .into(),
        Setting {
            key: format!("{id}.setting"),
            kind: ValueKind::Integer,
            default: 1.into(),
            description_key: title_key(),
            choices: Vec::new(),
            program: false,
        }
        .into(),
    ];
    if handlers.tool_window_handler.is_some() {
        let window = ToolWindow {
            id: format!("{id}.tree"),
            title_key: title_key(),
            location: Dock::Left,
            icon: None,
            toggle_command: format!("{id}.command"),
            content: ContentKind::Tree,
            open_at_start: true,
            actions: Vec::new(),
        };
        contributions.push(window.into());
    }
    let manifest = Manifest {
        id: id.into(),
        name_key: "title".into(),
        version: "1.0.0".into(),
        api_version: VERSION.into(),
        contributions,
        strings: vec![StringResource {
            locale: "en".into(),
            toml: "title = \"Title\"".into(),
        }],
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let plugin = Plugin { manifest, handlers };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
}

/// A plugin that blocks; dropping the sender lets it go on.
fn register_blocking(registry: &Registry, id: &str) -> (Arc<Blocks>, mpsc::Sender<()>) {
    let (sender, go_on) = mpsc::channel();
    let blocks = Arc::new(Blocks {
        began: AtomicUsize::new(0),
        go_on: Mutex::new(go_on),
    });
    let handlers = Handlers {
        command_handler: Some(blocks.clone()),
        tool_window_handler: Some(blocks.clone()),
        ..Handlers::default()
    };
    register(registry, id, handlers);
    (blocks, sender)
}

fn register_answering(registry: &Registry, id: &str) {
    let handlers = Handlers {
        command_handler: Some(Arc::new(Answers)),
        ..Handlers::default()
    };
    register(registry, id, handlers);
}

/// Waits on this thread.
fn wait<T>(future: impl Future<Output = T>) -> T {
    struct Unpark(thread::Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    let deadline = Instant::now() + LONG;
    loop {
        if let Poll::Ready(result) = future.as_mut().poll(&mut context) {
            return result;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "neither an answer nor a timeout");
        thread::park_timeout(left);
    }
}

fn eventually(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + LONG;
    while !condition() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
}

/// The user holds an arrow key in the tree of a plugin whose handler does not return.
#[test]
fn rel1_the_events_of_a_plugin_that_blocks_do_not_stop_the_core() {
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(FewThreads::executor(2)));
    let limits = Limits {
        event: Duration::from_millis(500),
        start: LONG,
        ..Limits::default()
    };
    let calls = Calls::with_limits(registry.clone(), runtime.clone(), limits);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    let files = SettingsFiles {
        user: Some(file.clone()),
        project: None,
    };
    let settings = SettingsStore::new(calls.clone(), runtime, files);
    let (blocks, go_on) = register_blocking(&registry, "bad");
    register_answering(&registry, "good");

    let event = || ToolWindowEvent::Selected("x".into());
    let events: Vec<_> = (0..80)
        .map(|_| calls.tool_window_event("bad.tree", event()).unwrap())
        .collect();
    let mut events = events.into_iter();
    let error = wait(events.next().unwrap()).unwrap_err();
    assert_eq!(error.code, "call.timeout");

    assert_eq!(
        wait(calls.run_command("good.command", Vec::new()).unwrap()),
        Ok(())
    );
    let set = settings.set(SettingsLayer::User, "good.setting", 5);
    assert_eq!(wait(set.unwrap()), Ok(()));
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text, "[good]\nsetting = 5\n");
    assert_eq!(blocks.began.load(Ordering::SeqCst), 1);

    drop(go_on);
    for event in events {
        assert_eq!(wait(event), Ok(()), "they are late, but none is lost");
    }
    assert_eq!(blocks.began.load(Ordering::SeqCst), 80);
}

#[test]
fn ar4_the_time_of_a_call_is_up_when_no_thread_of_the_executor_is_free() {
    let registry = Registry::new();
    let executor = FewThreads::executor(2);
    let runtime: Arc<dyn Runtime> = Arc::new(GpuiRuntime::new(executor));
    let (first, go_on_first) = register_blocking(&registry, "first");
    let (second, go_on_second) = register_blocking(&registry, "second");
    register_answering(&registry, "good");

    let limits = Limits {
        command: Duration::from_millis(20),
        start: LONG,
        ..Limits::default()
    };
    let calls = Calls::with_limits(registry.clone(), runtime.clone(), limits);
    let running =
        ["first.command", "second.command"].map(|id| calls.run_command(id, Vec::new()).unwrap());
    eventually(|| {
        let began = [&first, &second].map(|plugin| plugin.began.load(Ordering::SeqCst));
        began == [1, 1]
    });
    let limits = Limits {
        start: Duration::from_millis(20),
        ..limits
    };
    let calls = Calls::with_limits(registry, runtime, limits);
    let error = wait(calls.run_command("good.command", Vec::new()).unwrap()).unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.place, "plugin good, command good.command");
    for call in running {
        assert_eq!(wait(call).unwrap_err().code, "call.timeout");
    }
    drop((go_on_first, go_on_second));
}

/// In a test time is what the test says.
#[gpui_kit::test]
fn ar4_the_clock_of_a_test_is_not_the_real_one(cx: &mut TestAppContext) {
    assert!(!GpuiRuntime::new(cx.executor()).is_real_time());
    assert!(GpuiRuntime::new(FewThreads::executor(1)).is_real_time());
}
