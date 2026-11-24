use std::{
    future::{pending, ready},
    sync::Mutex,
    thread,
};

use futures_lite::future::block_on;

use super::*;
use crate::{
    api::{Plugin, values::ValueKind},
    point::TrustLevel,
    registry::PluginStats,
    testing::{ManualRuntime, ThreadRuntime, command, handlers, plugin, setting, tool_window},
};

/// Enough for a handler that answers, on a busy machine too.
const LONG: Limits = Limits {
    event: Duration::from_secs(10),
    command: Duration::from_secs(10),
};

type Log = Arc<Mutex<Vec<String>>>;

/// On threads. The plugin `a` with a command, a setting and a window per kind of content.
fn calls<F, R>(handle: F) -> Calls
where
    F: Fn(String) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), ApiError>> + Send + 'static,
{
    let contributions = vec![
        command("a.command").into(),
        setting("a.setting", 1).into(),
        tool_window("a.tree", ContentKind::Tree).into(),
        tool_window("a.list", ContentKind::List).into(),
        tool_window("a.text", ContentKind::Text).into(),
    ];
    let plugin = Plugin {
        handlers: handlers(handle),
        ..plugin("a", contributions)
    };
    let registry = Registry::new();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    Calls::with_limits(registry, Arc::new(ThreadRuntime), LONG)
}

/// Remembers the calls.
fn logging_calls() -> (Calls, Log) {
    let log = Log::default();
    let calls = calls({
        let log = log.clone();
        move |call| {
            log.lock().unwrap().push(call);
            ready(Ok(()))
        }
    });
    (calls, log)
}

fn run(calls: &Calls) -> Result<(), ApiError> {
    block_on(calls.run_command("a.command", Vec::new()).unwrap())
}

fn select(calls: &Calls, id: &str) -> Call<()> {
    let event = ToolWindowEvent::Selected(id.into());
    calls.tool_window_event("a.tree", event).unwrap()
}

fn stats(calls: &Calls) -> PluginStats {
    calls.registry().stats("a").unwrap()
}

fn failure() -> ApiError {
    ApiError {
        code: "a.broken".into(),
        place: "somewhere".into(),
        message: "it broke".into(),
        expected: "it works".into(),
        fix: "repair it".into(),
    }
}

/// `condition` becomes true soon.
fn eventually(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "the condition did not become true"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn ar4_the_limits_are_the_ones_of_the_specification() {
    let limits = Limits::default();
    assert_eq!(limits.event, Duration::from_millis(50));
    assert_eq!(limits.command, Duration::from_secs(5));
}

#[test]
fn ar3_every_handler_is_called_and_its_result_comes_back() {
    let (calls, log) = logging_calls();
    run(&calls).unwrap();
    let children = calls.tree_children("a.tree", Some("src")).unwrap();
    assert_eq!(block_on(children).unwrap()[0].id, "node");
    let roots = calls.tree_children("a.tree", None).unwrap();
    assert_eq!(block_on(roots).unwrap().len(), 1);
    let items = calls.list_items("a.list").unwrap();
    assert_eq!(block_on(items).unwrap()[0].id, "item");
    assert_eq!(block_on(calls.text("a.text").unwrap()).unwrap(), "Text");
    for event in [
        ToolWindowEvent::Expanded("x".into()),
        ToolWindowEvent::Selected("x".into()),
        ToolWindowEvent::Activated("x".into()),
    ] {
        block_on(calls.tool_window_event("a.tree", event).unwrap()).unwrap();
    }
    let changed = calls.setting_changed("a.setting", Value::Integer(2));
    block_on(changed.unwrap()).unwrap();

    assert_eq!(
        *log.lock().unwrap(),
        [
            "run a.command",
            "children a.tree Some(\"src\")",
            "children a.tree None",
            "items a.list",
            "text a.text",
            "expanded x",
            "selected x",
            "activated x",
            "changed a.setting Integer(2)",
        ]
    );
    assert_eq!(stats(&calls).calls, 9);
    assert_eq!(stats(&calls).errors, 0);
}

#[test]
fn ag6_a_call_of_something_that_does_not_exist_is_not_started() {
    let (calls, log) = logging_calls();
    let event = || ToolWindowEvent::Selected("x".into());
    let errors = [
        (
            calls.run_command("a.x", Vec::new()).err(),
            "commands.unknown",
            "command a.x",
        ),
        (
            calls.tree_children("a.x", None).err(),
            "tool-windows.unknown",
            "tool window a.x",
        ),
        (
            calls.tool_window_event("a.x", event()).err(),
            "tool-windows.unknown",
            "tool window a.x",
        ),
        (
            calls.setting_changed("a.x", 1.into()).err(),
            "settings.unknown",
            "setting a.x",
        ),
        (
            calls.tree_children("a.list", None).err(),
            "tool-windows.wrong-content",
            "plugin a, tool window a.list",
        ),
        (
            calls.list_items("a.text").err(),
            "tool-windows.wrong-content",
            "plugin a, tool window a.text",
        ),
        (
            calls.text("a.tree").err(),
            "tool-windows.wrong-content",
            "plugin a, tool window a.tree",
        ),
    ];
    for (error, code, place) in errors {
        let error = error.expect("the call is not started");
        assert_eq!((error.code.as_str(), error.place.as_str()), (code, place));
        for text in [&error.message, &error.expected, &error.fix] {
            assert!(!text.is_empty(), "{error:?}");
        }
    }
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(stats(&calls), PluginStats::default());
}

#[test]
fn ag6_arguments_are_checked_before_the_handler_is_called() {
    let (calls, log) = logging_calls();
    let parameter = |name: &str, kind, required| Parameter {
        name: name.into(),
        kind,
        required,
    };
    let open = Command {
        parameters: vec![
            parameter("path", ValueKind::Text, true),
            parameter("line", ValueKind::Integer, false),
        ],
        ..command("a.open")
    };
    calls.registry().contribute("a", open).unwrap();

    let path = || Argument::new("path", "x");
    let line = || Argument::new("line", 1);
    for args in [vec![path()], vec![line(), path()]] {
        block_on(calls.run_command("a.open", args).unwrap()).unwrap();
    }
    assert_eq!(
        *log.lock().unwrap(),
        ["run a.open path", "run a.open line path"]
    );

    for (args, message) in [
        (vec![], "there is no argument `path`"),
        (vec![line()], "there is no argument `path`"),
        (vec![path(), path()], "the argument `path` is given twice"),
        (
            vec![Argument::new("path", 1)],
            "the argument `path` is of the kind integer",
        ),
        (
            vec![path(), Argument::new("column", 1)],
            "the command has no parameter `column`",
        ),
    ] {
        let error = calls.run_command("a.open", args).err().unwrap();
        assert_eq!(error.code, "commands.invalid-arguments");
        assert_eq!(error.place, "command a.open");
        assert_eq!(error.message, message);
        assert_eq!(
            error.expected,
            "arguments: path: text, line: integer (optional)"
        );
    }
    let error = calls.run_command("a.command", vec![path()]).err().unwrap();
    assert_eq!(error.expected, "no arguments");
    assert_eq!(log.lock().unwrap().len(), 2);
}

#[test]
fn ar4_a_handler_does_not_run_on_the_thread_that_calls_it() {
    let caller = thread::current().id();
    let calls = calls(move |_| {
        assert_ne!(thread::current().id(), caller);
        async move {
            assert_ne!(thread::current().id(), caller);
            Ok(())
        }
    });
    run(&calls).unwrap();
}

#[test]
fn ar4_a_handler_that_does_not_answer_is_cancelled_at_the_limit() {
    struct SetsOnDrop(Arc<AtomicBool>);

    impl Drop for SetsOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    let dropped = Arc::new(AtomicBool::new(false));
    let calls = calls({
        let dropped = dropped.clone();
        move |_| {
            let guard = SetsOnDrop(dropped.clone());
            async move {
                let _guard = guard;
                pending().await
            }
        }
    });
    let runtime = ManualRuntime::new();
    let calls = Calls::new(calls.registry().clone(), runtime.clone());

    let mut command = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(Duration::from_millis(4_999));
    assert_eq!(runtime.result(&mut command), None);
    assert!(!dropped.load(Ordering::Acquire));
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut command).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.place, "plugin a, command a.command");
    assert_eq!(error.message, "the handler did not answer within 5000 ms");
    assert!(dropped.load(Ordering::Acquire));

    let mut children = calls.tree_children("a.tree", None).unwrap();
    runtime.advance(Duration::from_millis(4_999));
    assert_eq!(runtime.result(&mut children), None);
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut children).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");

    let mut event = select(&calls, "x");
    runtime.advance(Duration::from_millis(49));
    assert_eq!(runtime.result(&mut event), None);
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut event).unwrap().unwrap_err();
    assert_eq!(error.place, "plugin a, tool window a.tree");
    assert_eq!(error.message, "the handler did not answer within 50 ms");

    let expected = PluginStats {
        calls: 3,
        errors: 3,
        total_time: Duration::from_millis(5_000 + 5_000 + 50),
        last_error: Some(error),
    };
    assert_eq!(stats(&calls), expected);
}

#[test]
fn ar4_a_handler_that_answers_before_the_limit_is_not_cancelled() {
    let runtime = ManualRuntime::new();
    let calls = calls({
        let runtime = runtime.clone();
        move |_| {
            let work = runtime.timer(Duration::from_millis(4_900));
            async move {
                work.await;
                Ok(())
            }
        }
    });
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let mut command = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(Duration::from_millis(4_900));
    assert_eq!(runtime.result(&mut command), Some(Ok(())));

    // The limit passes after the call.
    runtime.advance(Duration::from_secs(10));
    let stats = stats(&calls);
    assert_eq!((stats.calls, stats.errors), (1, 0));
    assert_eq!(stats.total_time, Duration::from_millis(4_900));
}

/// The thread of the handler cannot be taken away, but the call ends.
#[test]
fn ar4_a_call_of_a_handler_that_blocks_its_thread_ends_at_the_limit() {
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    let calls = calls(move |_| {
        let _ = released.lock().unwrap().recv();
        ready(Ok(()))
    });
    let limits = Limits {
        command: Duration::from_millis(30),
        ..Limits::default()
    };
    let calls = Calls::with_limits(calls.registry().clone(), Arc::new(ThreadRuntime), limits);
    assert_eq!(run(&calls).unwrap_err().code, "call.timeout");
    assert_eq!((stats(&calls).calls, stats(&calls).errors), (1, 1));

    // The late answer changes nothing.
    drop(release);
    thread::sleep(Duration::from_millis(30));
    assert_eq!((stats(&calls).calls, stats(&calls).errors), (1, 1));
}

#[test]
fn rel1_a_panic_of_a_handler_ends_the_call_with_an_error() {
    let at_once = calls(|_| -> std::future::Ready<_> { panic!("at once") });
    let later = calls(|_| async {
        futures_lite::future::yield_now().await;
        panic!("later")
    });
    for (calls, message) in [
        (at_once, "the handler panicked: at once"),
        (later, "the handler panicked: later"),
    ] {
        let error = run(&calls).unwrap_err();
        assert_eq!(error.code, "call.panic");
        assert_eq!(error.place, "plugin a, command a.command");
        assert_eq!(error.message, message);

        // The plugin and the core go on.
        assert_eq!(run(&calls).unwrap_err().code, "call.panic");
        assert_eq!((stats(&calls).calls, stats(&calls).errors), (2, 2));
        assert_eq!(stats(&calls).last_error, Some(error));
    }
}

#[test]
fn rel1_a_panic_of_a_cancelled_handler_does_not_reach_the_runtime() {
    /// Fails the test if a task panics.
    struct Watching(Arc<AtomicBool>);

    impl Runtime for Watching {
        fn spawn(&self, task: BoxFuture<'static, ()>) {
            let panicked = self.0.clone();
            thread::spawn(move || {
                let task = std::panic::AssertUnwindSafe(|| block_on(task));
                if std::panic::catch_unwind(task).is_err() {
                    panicked.store(true, Ordering::Release);
                }
            });
        }

        fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
            ThreadRuntime.timer(duration)
        }
    }

    struct PanicsOnDrop(Arc<AtomicBool>);

    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
            panic!("dropped");
        }
    }

    let dropped = Arc::new(AtomicBool::new(false));
    let panicked = Arc::new(AtomicBool::new(false));
    let calls = calls({
        let dropped = dropped.clone();
        move |_| {
            let value = PanicsOnDrop(dropped.clone());
            async move {
                let _value = value;
                pending().await
            }
        }
    });
    let runtime = Arc::new(Watching(panicked.clone()));
    let limits = Limits {
        command: Duration::from_millis(30),
        ..Limits::default()
    };
    let calls = Calls::with_limits(calls.registry().clone(), runtime, limits);

    assert_eq!(run(&calls).unwrap_err().code, "call.timeout");
    eventually(|| dropped.load(Ordering::Acquire));
    thread::sleep(Duration::from_millis(20));
    assert!(!panicked.load(Ordering::Acquire));
}

#[test]
fn pl18_calls_errors_and_time_are_counted_per_plugin() {
    let calls = calls(|call| async move {
        thread::sleep(Duration::from_millis(5));
        match call.as_str() {
            "run a.command" => Err(failure()),
            _ => Ok(()),
        }
    });
    calls
        .registry()
        .register(plugin("b", Vec::new()), TrustLevel::BuiltIn)
        .unwrap();

    assert_eq!(run(&calls), Err(failure()));
    block_on(select(&calls, "x")).unwrap();
    block_on(calls.text("a.text").unwrap()).unwrap();

    let stats = stats(&calls);
    assert_eq!((stats.calls, stats.errors), (3, 1));
    assert!(stats.total_time >= Duration::from_millis(15));
    assert_eq!(stats.last_error, Some(failure()));
    let other = calls.registry().stats("b");
    assert_eq!(other, Some(PluginStats::default()));
}

#[test]
fn ar4_events_reach_a_plugin_in_order_and_one_at_a_time() {
    let log = Log::default();
    let calls = calls({
        let log = log.clone();
        move |call| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(format!("{call} begins"));
                // The earlier an event is, the longer it takes.
                let rest = 5 - call.trim_start_matches("selected ").parse::<u64>().unwrap();
                ThreadRuntime.timer(Duration::from_millis(rest * 3)).await;
                log.lock().unwrap().push(format!("{call} ends"));
                Ok(())
            }
        }
    });
    let events: Vec<_> = (0..5).map(|n| select(&calls, &n.to_string())).collect();
    for event in events {
        block_on(event).unwrap();
    }
    let expected: Vec<_> = (0..5)
        .flat_map(|n| [format!("selected {n} begins"), format!("selected {n} ends")])
        .collect();
    assert_eq!(*log.lock().unwrap(), expected);
}

#[test]
fn ar4_an_event_that_hangs_delays_the_next_ones_by_its_limit_and_waiting_is_not_counted() {
    let calls = calls(|call| async move {
        match call.as_str() {
            "selected hangs" => pending().await,
            _ => Ok(()),
        }
    });
    let runtime = ManualRuntime::new();
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let mut first = select(&calls, "hangs");
    let mut second = select(&calls, "hangs");
    let mut third = select(&calls, "x");

    runtime.advance(Duration::from_millis(50));
    let error = runtime.result(&mut first).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(runtime.result(&mut second), None);
    runtime.advance(Duration::from_millis(50));
    assert!(runtime.result(&mut second).unwrap().is_err());
    assert_eq!(runtime.result(&mut third), Some(Ok(())));
    assert_eq!(stats(&calls).total_time, Duration::from_millis(100));
}

#[test]
fn ar4_commands_do_not_wait_for_each_other_and_for_events() {
    let (release, released) = async_channel::bounded::<()>(1);
    let calls = calls(move |call| {
        let (release, released) = (release.clone(), released.clone());
        async move {
            match call.as_str() {
                // Ends only when the command that was started later runs.
                "run a.command" | "selected x" => closed(released).await,
                _ => {
                    release.close();
                }
            }
            Ok(())
        }
    });
    let command = calls.run_command("a.command", Vec::new()).unwrap();
    let event = select(&calls, "x");
    block_on(calls.text("a.text").unwrap()).unwrap();
    block_on(command).unwrap();
    block_on(event).unwrap();
}

#[test]
fn ar4_a_call_nobody_waits_for_runs_to_its_end() {
    let (calls, log) = logging_calls();
    calls.run_command("a.command", Vec::new()).unwrap().detach();
    drop(select(&calls, "x"));
    eventually(|| stats(&calls).calls == 2);
    assert_eq!(log.lock().unwrap().len(), 2);
}

#[test]
fn pl5_a_plugin_starts_a_command_by_its_id() {
    let (calls, log) = logging_calls();
    let commands: Arc<dyn Commands> = Arc::new(calls.clone());
    commands.execute("a.command".into(), Vec::new()).unwrap();
    eventually(|| stats(&calls).calls == 1);
    assert_eq!(*log.lock().unwrap(), ["run a.command"]);

    let error = commands.execute("a.x".into(), Vec::new()).unwrap_err();
    assert_eq!(error.code, "commands.unknown");
}

#[test]
fn pl13_a_plugin_without_a_settings_handler_is_not_told_about_changes() {
    let registry = Registry::new();
    let quiet = plugin("a", vec![setting("a.setting", 1).into()]);
    registry.register(quiet, TrustLevel::BuiltIn).unwrap();
    let calls = Calls::new(registry, Arc::new(ThreadRuntime));
    let changed = calls.setting_changed("a.setting", 2.into()).unwrap();
    assert_eq!(block_on(changed), Ok(()));
    assert_eq!(stats(&calls), PluginStats::default());
}

#[test]
fn rel1_a_call_ends_when_the_runtime_drops_its_tasks() {
    struct Quits;

    impl Runtime for Quits {
        fn spawn(&self, task: BoxFuture<'static, ()>) {
            drop(task);
        }

        fn timer(&self, _: Duration) -> BoxFuture<'static, ()> {
            Box::pin(pending())
        }
    }

    let (calls, _) = logging_calls();
    let calls = Calls::new(calls.registry().clone(), Arc::new(Quits));
    let error = run(&calls).unwrap_err();
    assert_eq!(error.code, "call.cancelled");
    assert_eq!(error.place, "plugin a, command a.command");
    assert_eq!(stats(&calls).calls, 0);
}
