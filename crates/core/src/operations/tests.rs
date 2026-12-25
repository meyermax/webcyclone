use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use super::*;
use crate::{
    Calls, StatusItems,
    api::{
        Plugin,
        status_bar::{ProgressReport, StatusBar as _},
        texts::{Label, Message},
    },
    background::BackgroundTasks,
    registry::Registry,
    testing::{ManualRuntime, background_task, command, handlers, plugin},
};

const MS: Duration = Duration::from_millis(1);

fn store() -> (Arc<ManualRuntime>, Operations) {
    let runtime = ManualRuntime::new();
    let operations = Operations::new(runtime.clone());
    (runtime, operations)
}

fn titled(text: &str) -> OperationText {
    OperationText::Core(CoreText::Data(text.into()))
}

fn titles(operations: &Operations, project: Option<&Path>) -> Vec<String> {
    let shown = operations.shown("en", project);
    shown
        .into_iter()
        .map(|shown| match shown.title {
            ShownText::Core(CoreText::Data(text)) | ShownText::Text(text) => text,
            ShownText::Core(other) => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn ui10_an_operation_shorter_than_the_threshold_is_never_shown() {
    let (runtime, operations) = store();
    let mut updates = operations.subscribe();
    let operation = operations.begin(titled("short"));
    runtime.advance(SHOWN_AFTER - MS);
    assert_eq!(titles(&operations, None), Vec::<String>::new());
    drop(operation);
    runtime.advance(SHOWN_AT_LEAST * 2);
    assert_eq!(
        titles(&operations, None),
        Vec::<String>::new(),
        "an operation that ended before {SHOWN_AFTER:?} blinks"
    );
    assert_eq!(operations.told(), 0, "nobody is woken for it");
    assert!(updates.try_next().is_empty());
    assert_eq!(operations.running(), 0);
}

#[test]
fn ui10_a_longer_one_is_shown_and_stays_until_it_can_be_read() {
    let (runtime, operations) = store();
    let operation = operations.begin(titled("long"));
    runtime.advance(SHOWN_AFTER);
    assert_eq!(titles(&operations, None), ["long"]);
    runtime.advance(100 * MS);
    drop(operation);
    let shown = operations.shown("en", None);
    assert_eq!(
        shown.len(),
        1,
        "it ended 100 ms after it was shown: it stays"
    );
    assert!(shown[0].ended);
    runtime.advance(SHOWN_AT_LEAST - 100 * MS - MS);
    assert_eq!(titles(&operations, None), ["long"]);
    runtime.advance(MS);
    assert_eq!(
        titles(&operations, None),
        Vec::<String>::new(),
        "it goes once it has been shown for {SHOWN_AT_LEAST:?}"
    );
    let operation = operations.begin(titled("longer"));
    runtime.advance(SHOWN_AFTER + SHOWN_AT_LEAST);
    drop(operation);
    assert_eq!(
        titles(&operations, None),
        Vec::<String>::new(),
        "one shown long enough goes with its end"
    );
}

#[test]
fn ui10_one_that_failed_goes_at_once() {
    let (runtime, operations) = store();
    let operation = operations.begin(titled("failing"));
    runtime.advance(SHOWN_AFTER);
    operation.fail();
    assert_eq!(
        titles(&operations, None),
        Vec::<String>::new(),
        "the notifications tell about the error, the indicator does not keep it"
    );
}

#[test]
fn ui10_a_stopped_one_goes_at_once_and_its_work_is_stopped() {
    let (runtime, operations) = store();
    let stopped = Arc::new(AtomicUsize::new(0));
    let operation = operations.begin(titled("stoppable"));
    let counting = stopped.clone();
    operation.set_stop(Some(Arc::new(move || {
        counting.fetch_add(1, Ordering::SeqCst);
    })));
    let other = operations.begin(titled("not stoppable"));
    runtime.advance(SHOWN_AFTER);
    let shown = operations.shown("en", None);
    assert_eq!(
        shown.iter().map(|shown| shown.can_stop).collect::<Vec<_>>(),
        [true, false]
    );
    assert!(!operations.stop(shown[1].id), "it has no button");
    assert!(operations.stop(shown[0].id));
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
    assert_eq!(titles(&operations, None), ["not stoppable"]);
    assert!(!operations.stop(shown[0].id), "it is gone");
    drop(operation);
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
    drop(other);
}

#[test]
fn ui10_the_subscribers_hear_ten_times_a_second_at_most() {
    let (runtime, operations) = store();
    let mut updates = operations.subscribe();
    let operation = operations.begin(titled("busy"));
    runtime.advance(SHOWN_AFTER);
    assert_eq!(operations.told(), 1);
    assert!(!updates.try_next().is_empty());
    // A plugin that reports as fast as it can, a second long.
    for millisecond in 0..1000 {
        for report in 0..10 {
            let detail = titled(&format!("{millisecond}.{report}"));
            operation.report(Some(detail), Some(millisecond as f32 / 1000.0));
        }
        runtime.advance(MS);
    }
    runtime.advance(TOLD_EVERY);
    let told = operations.told() - 1;
    assert!(
        (10..=11).contains(&told),
        "10 000 reports in a second told the subscribers {told} times"
    );
    let shown = operations.shown("en", None);
    assert_eq!(
        shown[0].detail,
        Some(ShownText::Core(CoreText::Data("999.9".into()))),
        "the last report is what is shown"
    );
    drop(operation);
}

#[test]
fn ui10_a_fraction_outside_of_0_to_1_is_the_nearest_end() {
    let (runtime, operations) = store();
    let operation = operations.begin(titled("measured"));
    runtime.advance(SHOWN_AFTER);
    for (reported, shown) in [
        (1.5, Some(1.0)),
        (-0.5, Some(0.0)),
        (0.25, Some(0.25)),
        (f32::NAN, None),
        (f32::INFINITY, Some(1.0)),
    ] {
        operation.report(None, Some(reported));
        assert_eq!(
            operations.shown("en", None)[0].fraction,
            shown,
            "{reported}"
        );
    }
}

#[test]
fn ui10_a_window_sees_the_operations_of_its_project_and_of_the_process() {
    let (runtime, operations) = store();
    let (first, second) = (Path::new("/projects/first"), Path::new("/projects/second"));
    let _process = operations.begin(titled("process"));
    let _of_first = operations.of_project(first).begin(titled("first"));
    let _of_second = operations.of_project(second).begin(titled("second"));
    runtime.advance(SHOWN_AFTER);
    assert_eq!(titles(&operations, Some(first)), ["process", "first"]);
    assert_eq!(titles(&operations, Some(second)), ["process", "second"]);
    assert_eq!(titles(&operations, None), ["process"]);
}

#[test]
fn ui10_the_one_shown_longest_comes_first() {
    let (runtime, operations) = store();
    let _first = operations.begin(titled("first"));
    runtime.advance(100 * MS);
    let _second = operations.begin(titled("second"));
    runtime.advance(SHOWN_AFTER);
    let _third = operations.begin(titled("third"));
    runtime.advance(SHOWN_AFTER);
    assert_eq!(titles(&operations, None), ["first", "second", "third"]);
}

/// The class "begun and not ended": whatever holds an operation and goes — dropped, panicked, forgotten in a value
/// that is dropped — ends it; nothing is left that wakes the process.
#[test]
fn ui10_an_operation_ends_with_whatever_holds_it() {
    let (runtime, operations) = store();
    struct Holder(#[allow(dead_code)] Operation);
    let holder = Holder(operations.begin(titled("held")));
    let panicking = operations.clone();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _operation = panicking.begin(titled("panicked"));
        panic!("the work broke");
    }));
    assert!(panicked.is_err());
    runtime.advance(SHOWN_AFTER);
    assert_eq!(titles(&operations, None), ["held"]);
    drop(holder);
    runtime.advance(SHOWN_AT_LEAST);
    assert_eq!(operations.running(), 0);
    assert_eq!(titles(&operations, None), Vec::<String>::new());
    let told = operations.told();
    runtime.advance(Duration::from_secs(60));
    assert_eq!(
        operations.told(),
        told,
        "nothing goes on without operations"
    );
}

// The operations of calls of plugins.

/// A gate a handler waits at.
fn gate() -> (async_channel::Sender<()>, async_channel::Receiver<()>) {
    async_channel::bounded(1)
}

fn report(detail: &str, fraction: Option<f64>, stoppable: bool) -> ProgressReport {
    ProgressReport {
        title: None,
        detail: Some(Label::Data(detail.into())),
        fraction,
        stoppable,
    }
}

struct Project {
    runtime: Arc<ManualRuntime>,
    operations: Operations,
    calls: Calls,
    status: StatusItems,
}

/// The plugin `a` with a command and a background task; `handle` gets the name of the call and the status bar.
fn project<F, R>(handle: F) -> Project
where
    F: Fn(String, StatusItems) -> R + Send + Sync + 'static,
    R: Future<Output = Result<(), crate::api::errors::ApiError>> + Send + 'static,
{
    let (runtime, operations) = store();
    let registry = Registry::new();
    registry.set_operations(operations.of_project(Path::new("/project")));
    let status = StatusItems::new(registry.clone());
    let reporting = status.clone();
    let contributions = vec![
        command("a.command").into(),
        background_task("a.task", false).into(),
    ];
    let mut plugin = Plugin {
        handlers: handlers(move |call| handle(call, reporting.clone())),
        ..plugin("a", contributions)
    };
    plugin.manifest.strings[0].toml = "title = \"Title\"\nindexing = \"Indexing %{what}\"".into();
    registry
        .register(plugin, crate::point::TrustLevel::BuiltIn)
        .unwrap();
    let calls = Calls::new(registry, runtime.clone());
    Project {
        runtime,
        operations,
        calls,
        status,
    }
}

impl Project {
    fn titles(&self) -> Vec<String> {
        titles(&self.operations, Some(Path::new("/project")))
    }
}

#[test]
fn ui10_a_command_longer_than_the_threshold_is_shown_under_its_title_until_it_ends() {
    let (open, opened) = gate();
    let project = project(move |_, _| {
        let opened = opened.clone();
        async move {
            let _ = opened.recv().await;
            Ok(())
        }
    });
    let mut call = project.calls.run_command("a.command", Vec::new()).unwrap();
    project.runtime.advance(SHOWN_AFTER);
    assert_eq!(project.titles(), ["Title"], "the title of the command");
    let shown = &project.operations.shown("en", Some(Path::new("/project")))[0];
    assert!(!shown.can_stop, "a command has no button");
    assert_eq!(shown.from, None, "a built-in plugin");
    drop(open);
    assert_eq!(project.runtime.result(&mut call), Some(Ok(())));
    project.runtime.advance(SHOWN_AT_LEAST);
    assert_eq!(project.titles(), Vec::<String>::new());
    assert_eq!(project.operations.running(), 0);
}

#[test]
fn ui10_a_command_that_ends_with_an_error_goes_at_once() {
    let (open, opened) = gate();
    let project = project(move |_, _| {
        let opened = opened.clone();
        async move {
            let _ = opened.recv().await;
            Err(crate::ErrorCode::CallPanic.error("here", "broken", "whole", "mend it"))
        }
    });
    let mut call = project.calls.run_command("a.command", Vec::new()).unwrap();
    project.runtime.advance(SHOWN_AFTER);
    assert_eq!(project.titles(), ["Title"]);
    drop(open);
    assert!(matches!(project.runtime.result(&mut call), Some(Err(_))));
    assert_eq!(project.titles(), Vec::<String>::new());
}

#[test]
fn ui10_what_a_command_reports_is_shown_with_it_and_ends_with_it() {
    let (open, opened) = gate();
    let project = project(move |_, status| {
        let opened = opened.clone();
        async move {
            let indexing = Message::new("indexing").with("what", "src");
            let mut reported = report("ignored", Some(0.5), true);
            reported.detail = Some(Label::Message(indexing));
            status.progress(Some(reported))?;
            let _ = opened.recv().await;
            Ok(())
        }
    });
    let mut call = project.calls.run_command("a.command", Vec::new()).unwrap();
    project.runtime.advance(SHOWN_AFTER);
    let shown = project.operations.shown("en", Some(Path::new("/project")));
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].title, ShownText::Text("Title".into()));
    assert_eq!(
        shown[0].detail,
        Some(ShownText::Text("Indexing src".into()))
    );
    assert_eq!(shown[0].fraction, Some(0.5));
    assert!(
        !shown[0].can_stop,
        "a command has no button whatever it says"
    );
    drop(open);
    assert_eq!(project.runtime.result(&mut call), Some(Ok(())));
    project.runtime.advance(SHOWN_AT_LEAST);
    assert_eq!(project.titles(), Vec::<String>::new());
}

#[test]
fn ui10_a_report_outside_of_a_call_is_nothing() {
    let project = project(|_, _| async { Ok(()) });
    project
        .status
        .progress(Some(report("outside", Some(0.5), true)))
        .unwrap();
    project.runtime.advance(SHOWN_AFTER * 4);
    assert_eq!(project.titles(), Vec::<String>::new());
    assert_eq!(project.operations.running(), 0);
}

#[test]
fn ui10_a_report_after_its_call_ended_is_nothing() {
    let kept = Arc::new(std::sync::Mutex::new(None));
    let keeping = kept.clone();
    let project = project(move |_, status| {
        *keeping.lock().unwrap() = crate::operations::call::reporting();
        let _ = status;
        async { Ok(()) }
    });
    let mut call = project.calls.run_command("a.command", Vec::new()).unwrap();
    assert_eq!(project.runtime.result(&mut call), Some(Ok(())));
    let operation = kept
        .lock()
        .unwrap()
        .take()
        .expect("the call was an operation");
    operation.report(Some(report("late", None, false))).unwrap();
    project.runtime.advance(SHOWN_AFTER * 4);
    assert_eq!(
        project.titles(),
        Vec::<String>::new(),
        "a plugin keeps the indicator after its call"
    );
}

#[test]
fn ui10_a_message_a_plugin_does_not_have_is_refused() {
    let (open, opened) = gate();
    let refused = Arc::new(std::sync::Mutex::new(None));
    let keeping = refused.clone();
    let project = project(move |_, status| {
        let opened = opened.clone();
        let keeping = keeping.clone();
        async move {
            let mut reported = report("x", None, false);
            reported.title = Some(Label::Message(Message::new("no.such.text")));
            *keeping.lock().unwrap() = Some(status.progress(Some(reported)));
            let _ = opened.recv().await;
            Ok(())
        }
    });
    let _call = project.calls.run_command("a.command", Vec::new()).unwrap();
    project.runtime.advance(SHOWN_AFTER);
    let refused = refused.lock().unwrap().take().unwrap();
    assert_eq!(
        refused.unwrap_err().code,
        "strings.missing-text",
        "QA-4: the text of a report is in the strings of the plugin"
    );
    drop(open);
}

fn tasks(project: &Project) -> BackgroundTasks {
    BackgroundTasks::new(project.calls.clone(), project.runtime.clone())
}

#[test]
fn ui10_a_background_task_is_shown_while_it_reports_and_stopped_by_its_button() {
    let (report_now, reports) = async_channel::unbounded::<Option<ProgressReport>>();
    let dropped = Arc::new(AtomicUsize::new(0));
    let counting = dropped.clone();
    let project = project(move |_, status| {
        let reports = reports.clone();
        let counting = counting.clone();
        async move {
            struct Dropped(Arc<AtomicUsize>);
            impl Drop for Dropped {
                fn drop(&mut self) {
                    self.0.fetch_add(1, Ordering::SeqCst);
                }
            }
            let _dropped = Dropped(counting);
            while let Ok(report) = reports.recv().await {
                status.progress(report)?;
            }
            Ok(())
        }
    });
    let tasks = tasks(&project);
    crate::api::background::Background::start(&tasks, "a.task".into()).unwrap();
    project.runtime.advance(SHOWN_AFTER * 2);
    assert_eq!(
        project.titles(),
        Vec::<String>::new(),
        "a task that waits for events is not an operation"
    );
    report_now
        .try_send(Some(report("12 of 40", Some(0.3), false)))
        .unwrap();
    project.runtime.advance(SHOWN_AFTER);
    let shown = project.operations.shown("en", Some(Path::new("/project")));
    assert_eq!(shown.len(), 1);
    assert_eq!(
        shown[0].title,
        ShownText::Text("Title".into()),
        "without a title: the name of the plugin"
    );
    assert_eq!(shown[0].detail, Some(ShownText::Text("12 of 40".into())));
    assert!(!shown[0].can_stop);
    report_now.try_send(None).unwrap();
    project.runtime.advance(SHOWN_AT_LEAST);
    assert_eq!(project.titles(), Vec::<String>::new(), "`none` ends it");
    report_now
        .try_send(Some(report("again", None, true)))
        .unwrap();
    project.runtime.advance(SHOWN_AFTER);
    let shown = project.operations.shown("en", Some(Path::new("/project")));
    assert!(shown[0].can_stop, "the plugin said it may be stopped");
    assert!(project.operations.stop(shown[0].id));
    project.runtime.advance(MS);
    assert_eq!(dropped.load(Ordering::SeqCst), 1, "the future is dropped");
    assert_eq!(project.titles(), Vec::<String>::new());
    assert_eq!(project.operations.running(), 0);
}

#[test]
fn ui10_a_task_that_changes_the_files_is_shown_and_has_no_button() {
    let (open, opened) = gate();
    let project = project(move |_, status| {
        let opened = opened.clone();
        async move {
            status.progress(Some(report("index", None, true)))?;
            let _ = opened.recv().await;
            Ok(())
        }
    });
    let tasks = tasks(&project);
    let background: &dyn crate::api::background::Background = &tasks;
    background.start("a.task".into()).unwrap();
    project.runtime.advance(MS);
    let doing = Message::new("indexing").with("what", "the index");
    background
        .finish_before_leaving("a.task".into(), Some(doing))
        .unwrap();
    project.runtime.advance(SHOWN_AFTER);
    let shown = project.operations.shown("en", Some(Path::new("/project")));
    assert_eq!(shown.len(), 1);
    assert!(
        !shown[0].can_stop,
        "the core never cuts what changes the files: it waits for it before leaving"
    );
    assert!(!project.operations.stop(shown[0].id));
    background
        .finish_before_leaving("a.task".into(), None)
        .unwrap();
    project.runtime.advance(TOLD_EVERY);
    let shown = project.operations.shown("en", Some(Path::new("/project")));
    assert!(shown[0].can_stop, "the mark is taken back");
    drop(open);
    project.runtime.advance(SHOWN_AT_LEAST);
    assert_eq!(project.titles(), Vec::<String>::new());
}

#[test]
fn ui10_the_operation_of_a_plugin_ends_when_the_plugin_goes() {
    let (_open, opened) = gate();
    let project = project(move |_, status| {
        let opened = opened.clone();
        async move {
            status.progress(Some(report("long", None, false)))?;
            let _ = opened.recv().await;
            Ok(())
        }
    });
    let tasks = tasks(&project);
    crate::api::background::Background::start(&tasks, "a.task".into()).unwrap();
    let _command = project.calls.run_command("a.command", Vec::new()).unwrap();
    project.runtime.advance(SHOWN_AFTER);
    assert_eq!(project.titles().len(), 2);
    project.calls.registry().unregister("a").unwrap();
    project
        .runtime
        .advance(SHOWN_AT_LEAST + crate::Limits::default().command);
    assert_eq!(project.titles(), Vec::<String>::new());
    assert_eq!(project.operations.running(), 0);
}

/// U40: who hears of the ends is told once of each operation, with how long it went on from its beginning and whether it
/// failed; not of one a person stopped, and not after it is gone.
#[test]
fn u40_the_end_of_an_operation_is_heard_with_how_long_it_lasted() {
    let (runtime, operations) = store();
    let heard: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let into = heard.clone();
    let hears: Arc<HearsEnds> = Arc::new(move |ended: &EndedOperation| {
        let ShownText::Core(CoreText::Data(title)) = ended.shown("en").title else {
            panic!("a title of the test");
        };
        let place = ended.project.as_deref().map(Path::display);
        let place = place.map(|place| place.to_string()).unwrap_or_default();
        let lasted = ended.lasted.as_millis();
        let line = format!("{title} {place} {lasted} {}", ended.has_failed);
        crate::lock(&into).push(line);
    });
    operations.hear_ends(&hears);
    let taken = || std::mem::take(&mut *crate::lock(&heard));

    let of_project = operations.of_project(Path::new("/p"));
    let (short, long) = (
        operations.begin(titled("short")),
        of_project.begin(titled("long")),
    );
    runtime.advance(100 * MS);
    drop(short);
    assert_eq!(
        taken(),
        ["short  100 false"],
        "one that was never shown too"
    );
    runtime.advance(700 * MS);
    drop(long);
    assert_eq!(taken(), ["long /p 800 false"]);
    runtime.advance(SHOWN_AT_LEAST * 2);
    assert!(taken().is_empty(), "once");

    let failing = operations.begin(titled("failing"));
    runtime.advance(200 * MS);
    failing.fail();
    assert_eq!(taken(), ["failing  200 true"]);

    let stopped = operations.begin(titled("stopped"));
    stopped.set_stop(Some(Arc::new(|| {})));
    assert!(operations.stop(stopped.id()));
    drop(stopped);
    assert!(taken().is_empty(), "the person knows of it");

    drop(hears);
    drop(operations.begin(titled("later")));
    assert!(taken().is_empty());
}
