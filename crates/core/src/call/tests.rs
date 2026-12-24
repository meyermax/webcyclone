use std::{
    future::{pending, ready},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use futures_lite::future::block_on;

use super::*;
use crate::{
    api::{Plugin, tool_windows::ContentKind, values::ValueKind},
    point::TrustLevel,
    registry::PluginStats,
    testing::{
        ManualRuntime, ThreadRuntime, command, eventually, handlers, plugin, setting, tool_window,
        wait,
    },
};

/// What a handler that blocks its thread can and cannot do.
mod blocking;
mod languages;
mod notices;
/// What happens to the calls of a plugin that is removed or replaced.
mod removed;
mod sandbox;
mod tables;

/// Enough for a handler that answers, on a busy machine too.
const LONG: Limits = Limits {
    event: Duration::from_secs(10),
    command: Duration::from_secs(10),
    suggestion: Duration::from_secs(10),
    answer: Duration::from_secs(10),
    search: Duration::from_secs(10),
    start: Duration::from_secs(10),
    threads: 2,
    waiting_events: 1000,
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
    wait(calls.run_command("a.command", Vec::new()).unwrap())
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
        source: None,
    }
}

#[test]
fn ar4_the_limits_are_the_ones_of_the_specification() {
    let limits = Limits::default();
    assert_eq!(limits.event, Duration::from_millis(50));
    assert_eq!(limits.command, Duration::from_secs(5));
    assert_eq!(limits.suggestion, Duration::from_secs(5));
    assert_eq!(limits.answer, Duration::from_secs(30));
    assert_eq!(limits.search, Duration::from_secs(60));
    assert_eq!(limits.start, Duration::from_secs(5));
    assert_eq!(limits.waiting_events, 1000);
    assert!((1..=2).contains(&limits.threads));
}

/// A line of a file may have megabytes: what is drawn has an end.
#[test]
fn ar4_the_labels_of_a_tree_are_bounded() {
    let (calls, _) = logging_calls();
    let children = calls.tree_children("a.tree", Some("long")).unwrap();
    let node = wait(children).unwrap().remove(0);
    let crate::api::texts::Label::Data(label) = &node.label else {
        panic!("{:?}", node.label);
    };
    assert!(label.chars().count() < 600, "{label}");
    let [matched] = node.matches.as_slice() else {
        panic!("{:?}", node.matches);
    };
    let matched = matched.start as usize..matched.end as usize;
    let units: Vec<_> = label.encode_utf16().collect();
    assert_eq!(String::from_utf16(&units[matched]).unwrap(), "Node");
    let detail = node.detail.unwrap();
    assert!(detail.starts_with("---") && detail.chars().count() < 600);
}

#[test]
fn ar3_every_handler_is_called_and_its_result_comes_back() {
    let (calls, log) = logging_calls();
    run(&calls).unwrap();
    let children = calls.tree_children("a.tree", Some("src")).unwrap();
    assert_eq!(wait(children).unwrap()[0].id, "node");
    let roots = calls.tree_children("a.tree", None).unwrap();
    assert_eq!(wait(roots).unwrap().len(), 1);
    let items = calls.list_items("a.list").unwrap();
    assert_eq!(wait(items).unwrap()[0].id, "item");
    assert_eq!(wait(calls.text("a.text").unwrap()).unwrap(), "Text");
    for event in [
        ToolWindowEvent::Expanded("x".into()),
        ToolWindowEvent::Selected("x".into()),
        ToolWindowEvent::Activated("x".into()),
    ] {
        wait(calls.tool_window_event("a.tree", event).unwrap()).unwrap();
    }
    let changed = calls.setting_changed("a.setting", Value::Integer(2));
    wait(changed.unwrap()).unwrap();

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
        wait(calls.run_command("a.open", args).unwrap()).unwrap();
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
        worst_time: Duration::from_millis(5_000),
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

/// REL-1, UI-8 (docs/decisions/0171): the net under the wait of a handler for its code is an alarm on the thread of the
/// process. When the call is over the alarm keeps nothing of it: the registry of a project that was closed, with the
/// handlers of its plugins, goes at once and not when the time of the net is over.
#[test]
fn sa_rel1_ui8_a_call_that_is_over_keeps_nothing_of_its_project() {
    let of_the_project = Arc::new(());
    let kept = Arc::downgrade(&of_the_project);
    let calls = calls(move |_| {
        let _of_the_project = &of_the_project;
        let clock = crate::handler_clock().expect("made in a call");
        async move {
            clock.code_starts();
            Ok(())
        }
    });
    let operations = crate::operations::Operations::new(Arc::new(ThreadRuntime));
    calls.registry().set_operations(operations);
    run(&calls).unwrap();
    drop(calls);
    let closed = std::time::Instant::now();
    while kept.strong_count() > 0 {
        let waited = closed.elapsed();
        assert!(waited < PREPARING_LIMIT / 3, "kept for {waited:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// AR-4, AG-6 (review B of stage 5, findings A1 and B10, docs/decisions/0104): a handler that waits for its code
/// first — the host of third-party plugins waits for the first frame of the window and loads the plugin — takes the
/// clock of its call: the time it waits is not in the limit of the handler, which counts from the start of its
/// code. A handler that never starts its code ends at the net of the core, with a text that does not blame its
/// code; one that does not take the clock has its limit from the start of the call, as before.
#[test]
fn ar4_ag6_the_limit_of_a_handler_counts_from_the_start_of_its_code() {
    let runtime = ManualRuntime::new();
    let (loaded, loading) = async_channel::unbounded::<()>();
    let calls = calls({
        let runtime = runtime.clone();
        move |call| {
            let clock =
                (call == "run a.command").then(|| crate::handler_clock().expect("made in a call"));
            let (loading, work) = (loading.clone(), runtime.timer(Duration::from_millis(4_900)));
            async move {
                let Some(clock) = clock else {
                    return futures_lite::future::pending().await;
                };
                // Its code is loaded.
                loading.recv().await.unwrap();
                clock.code_starts();
                work.await;
                futures_lite::future::pending().await
            }
        }
    });
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let mut command = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(Duration::from_secs(20));
    assert_eq!(
        runtime.result(&mut command),
        None,
        "the time the handler waits for its code is past the limit of a command and is not in it"
    );
    loaded.try_send(()).unwrap();
    runtime.advance(Duration::from_millis(4_999));
    assert_eq!(
        runtime.result(&mut command),
        None,
        "its code runs within the limit"
    );
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut command).unwrap().unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("call.timeout", "the handler did not answer within 5000 ms"),
        "the limit counts from the start of its code"
    );

    let mut never = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(PREPARING_LIMIT - Duration::from_millis(1));
    assert_eq!(runtime.result(&mut never), None);
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut never).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert!(
        error.message.contains("did not start") && !error.fix.contains("less work"),
        "{error}"
    );

    // A handler without the clock: the limit from the start of the call.
    let mut tree = calls.tree_children("a.tree", None).unwrap();
    runtime.advance(Duration::from_millis(4_999));
    assert_eq!(runtime.result(&mut tree), None);
    runtime.advance(Duration::from_millis(1));
    assert_eq!(
        runtime.result(&mut tree).unwrap().unwrap_err().code,
        "call.timeout"
    );
}

/// AR-4, AG-6, PL-3 (the debts of the acceptance of stage 5, finding 2, docs/decisions/0109): the clock of a call is
/// the one of the thread at every step of its handler, not only while it is made; a handler whose code runs and then
/// waits for what is not its code — a command of the window Plugins that waits for the loading of a third-party
/// plugin — holds its limit while it waits, and its limit counts anew when the wait ends. A wait that does not end
/// ends at the net of the core, with a text that does not blame the code of the handler. Before 0109 the clock was
/// known only while the handler was made, and the wait was in the limit of the command.
#[test]
fn ar4_ag6_pl3_a_handler_holds_its_limit_while_it_waits_for_what_is_not_its_code() {
    let runtime = ManualRuntime::new();
    let (loaded, loading) = async_channel::unbounded::<()>();
    let calls = calls({
        let runtime = runtime.clone();
        move |_| {
            let (loading, own, after) = (
                loading.clone(),
                runtime.timer(Duration::from_secs(1)),
                runtime.timer(Duration::from_secs(60)),
            );
            async move {
                // Its own code first, a step later.
                own.await;
                let clock = crate::handler_clock().expect("the clock at a step of the handler");
                let waiting = clock.waits();
                if loading.recv().await.is_err() {
                    return futures_lite::future::pending().await;
                }
                drop(waiting);
                after.await;
                Ok(())
            }
        }
    });
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let mut command = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(Duration::from_secs(25));
    assert_eq!(
        runtime.result(&mut command),
        None,
        "the time it waits for the other code is past the limit of a command and is not in it"
    );
    loaded.try_send(()).unwrap();
    runtime.advance(Duration::from_millis(4_999));
    assert_eq!(runtime.result(&mut command), None, "the limit counts anew");
    runtime.advance(Duration::from_millis(1));
    let error = runtime
        .result(&mut command)
        .expect("its own code has its limit, counted anew when the wait ended")
        .unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.message.as_str()),
        ("call.timeout", "the handler did not answer within 5000 ms"),
        "its own code has its limit after the wait"
    );

    // What it waits for never comes.
    drop(loaded);
    let mut never = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(Duration::from_secs(1));
    runtime.advance(PREPARING_LIMIT - Duration::from_millis(1));
    assert_eq!(runtime.result(&mut never), None);
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut never).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert!(
        error.message.contains("waited longer than") && !error.fix.contains("less work"),
        "{error}"
    );
}

/// REL-1, PL-18 (docs/decisions/0109): a handler that took the clock of its call and gives up its code before it
/// started — an event of a third-party plugin whose instance runs other code past `Limits::busy` — runs nothing of the
/// plugin: its code may not start after that, and the call is not counted to the plugin, neither as a call nor as an
/// error.
#[test]
fn rel1_pl18_a_handler_that_gives_up_its_code_before_it_starts_is_not_counted() {
    let runtime = ManualRuntime::new();
    let calls = calls(move |_| {
        let clock = crate::handler_clock().expect("made in a call");
        async move {
            assert!(clock.give_up(), "its code had not started");
            assert!(!clock.code_starts(), "and never starts");
            Ok(())
        }
    });
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let mut command = calls.run_command("a.command", Vec::new()).unwrap();
    runtime.advance(Duration::from_millis(10));
    assert_eq!(runtime.result(&mut command), Some(Ok(())));
    let stats = stats(&calls);
    assert_eq!((stats.calls, stats.errors), (0, 0));
}

/// PL-18: the account keeps the longest call, and the registry says when a call ends: the window Plugins shows
/// both without asking every moment.
#[test]
fn pl18_the_account_has_the_longest_call_and_the_registry_says_when_one_ends() {
    let runtime = ManualRuntime::new();
    let lengths = Arc::new(Mutex::new(vec![300, 1_200, 40]));
    let calls = calls({
        let (runtime, lengths) = (runtime.clone(), lengths.clone());
        move |_| {
            let length = lengths.lock().unwrap().remove(0);
            let work = runtime.timer(Duration::from_millis(length));
            async move {
                work.await;
                Ok(())
            }
        }
    });
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let ended = calls.registry().calls_ended();
    assert!(ended.try_recv().is_err(), "no call yet");
    for length in [300, 1_200, 40] {
        let mut command = calls.run_command("a.command", Vec::new()).unwrap();
        runtime.advance(Duration::from_millis(length));
        assert_eq!(runtime.result(&mut command), Some(Ok(())));
    }
    let stats = stats(&calls);
    assert_eq!(stats.calls, 3);
    assert_eq!(stats.worst_time, Duration::from_millis(1_200), "{stats:?}");
    assert_eq!(stats.total_time, Duration::from_millis(1_540));
    assert!(ended.try_recv().is_ok(), "a signal for the calls");
    assert!(
        ended.try_recv().is_err(),
        "one signal stands for every call that ended meanwhile"
    );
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
    wait(select(&calls, "x")).unwrap();
    wait(calls.text("a.text").unwrap()).unwrap();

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
        wait(event).unwrap();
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

/// An event that was cancelled long ago says nothing about the ones that run now.
#[test]
fn rel1_an_event_that_was_cancelled_and_dropped_does_not_make_a_plugin_busy() {
    let calls = calls(|call| async move {
        match call.as_str() {
            "selected hangs" => pending().await,
            _ => Ok(()),
        }
    });
    let runtime = ManualRuntime::new();
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    for _ in 0..3 {
        let mut first = select(&calls, "hangs");
        runtime.advance(Duration::from_millis(50));
        assert!(runtime.result(&mut first).unwrap().is_err());
        // The time after which the events behind the first one would be refused.
        runtime.advance(Duration::from_millis(4_980));
        let mut second = select(&calls, "hangs");
        let mut third = select(&calls, "x");
        runtime.advance(Duration::from_millis(30));
        assert_eq!(runtime.result(&mut second), None);
        runtime.advance(Duration::from_millis(20));
        let error = runtime.result(&mut second).unwrap().unwrap_err();
        assert_eq!(error.code, "call.timeout");
        assert_eq!(runtime.result(&mut third), Some(Ok(())));
    }
}

/// A setting that changed is an event, a request for items is not.
#[test]
fn ar4_a_changed_setting_has_the_limit_and_the_order_of_an_event_and_items_the_limit_of_a_command()
{
    let log = Log::default();
    let calls = calls({
        let log = log.clone();
        move |call| {
            log.lock().unwrap().push(call);
            pending()
        }
    });
    let runtime = ManualRuntime::new();
    let calls = Calls::new(calls.registry().clone(), runtime.clone());
    let mut first = calls.setting_changed("a.setting", 2.into()).unwrap();
    let mut second = calls.setting_changed("a.setting", 3.into()).unwrap();
    let mut items = calls.list_items("a.list").unwrap();
    runtime.advance(Duration::from_millis(49));
    assert_eq!(runtime.result(&mut first), None);
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut first).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.place, "plugin a, setting a.setting");
    assert_eq!(runtime.result(&mut second), None, "its turn has just come");
    let mut log = log.lock().unwrap().clone();
    log.sort();
    let expected = [
        "changed a.setting Integer(2)",
        "changed a.setting Integer(3)",
        "items a.list",
    ];
    assert_eq!(log, expected);
    runtime.advance(Duration::from_millis(50));
    assert!(runtime.result(&mut second).unwrap().is_err());

    runtime.advance(Duration::from_millis(4_899));
    assert_eq!(runtime.result(&mut items), None);
    runtime.advance(Duration::from_millis(1));
    let error = runtime.result(&mut items).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.place, "plugin a, tool window a.list");
}

#[test]
fn rel1_a_plugin_that_hangs_does_not_delay_the_events_of_another_one() {
    let calls = calls(|_| pending());
    let other = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin("b", vec![setting("b.setting", 1).into()])
    };
    let registry = calls.registry().clone();
    registry.register(other, TrustLevel::BuiltIn).unwrap();
    let runtime = ManualRuntime::new();
    let calls = Calls::new(registry, runtime.clone());
    let mut hangs = select(&calls, "x");
    let mut other = calls.setting_changed("b.setting", 2.into()).unwrap();
    assert_eq!(runtime.result(&mut other), Some(Ok(())));
    assert_eq!(runtime.result(&mut hangs), None);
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
    wait(calls.text("a.text").unwrap()).unwrap();
    wait(command).unwrap();
    wait(event).unwrap();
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
    assert_eq!(wait(changed), Ok(()));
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

/// N0: commands run each in a task of its own, so a later one may come first. A handler knows the place of its command
/// among all by the moment it was started, before and after an `await`; what a thread does by itself comes after them.
#[test]
fn n0_a_command_knows_when_it_was_started() {
    /// Keeps the tasks for the test.
    #[derive(Default)]
    struct Held(Mutex<Vec<crate::api::BoxFuture<'static, ()>>>);
    impl Runtime for Held {
        fn spawn(&self, task: crate::api::BoxFuture<'static, ()>) {
            self.0.lock().unwrap().push(task);
        }

        fn timer(&self, duration: Duration) -> crate::api::BoxFuture<'static, ()> {
            ThreadRuntime.timer(duration)
        }
    }

    let log: Arc<Mutex<Vec<(String, u64, u64)>>> = Arc::default();
    let seen = log.clone();
    let plugin = Plugin {
        handlers: handlers(move |command| {
            let (seen, made) = (seen.clone(), crate::command_order());
            async move {
                futures_lite::future::yield_now().await;
                let after = crate::command_order();
                seen.lock().unwrap().push((command, made, after));
                Ok(())
            }
        }),
        ..plugin("a", vec![command("a.one").into(), command("a.two").into()])
    };
    let registry = Registry::new();
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let held = Arc::new(Held::default());
    let calls = Calls::with_limits(registry, held.clone(), LONG);
    let _one = calls.run_command("a.one", Vec::new()).unwrap();
    let _two = calls.run_command("a.two", Vec::new()).unwrap();
    let tasks = std::mem::take(&mut *held.0.lock().unwrap());
    for task in tasks.into_iter().rev() {
        block_on(task);
    }

    let log = log.lock().unwrap();
    let [(first, made_two, after_two), (last, made_one, after_one)] = &log[..] else {
        panic!("{log:?}");
    };
    assert_eq!((&first[..], &last[..]), ("run a.two", "run a.one"));
    assert!(made_one < made_two, "{log:?}");
    assert_eq!((made_one, made_two), (after_one, after_two));
    let own = crate::command_order();
    assert!(own > *made_two, "{own} after {log:?}");
    assert_eq!(
        crate::with_command_order(*made_one, crate::command_order),
        *made_one
    );
    assert!(crate::command_order() > own, "the mark is gone");
}
