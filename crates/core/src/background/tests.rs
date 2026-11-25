use std::{
    future::ready,
    sync::{Arc, Mutex},
    time::Duration,
};

use super::*;
use crate::{
    api::{Plugin, manifest::Contribution},
    point::TrustLevel,
    registry::Registry,
    testing::{ManualRuntime, background_task, command, handlers, plugin},
};

type Log = Arc<Mutex<Vec<String>>>;

struct Tasks {
    runtime: Arc<ManualRuntime>,
    registry: Registry,
    tasks: BackgroundTasks,
    log: Log,
    /// Ends one run of a task.
    end: async_channel::Sender<()>,
    ends: async_channel::Receiver<()>,
}

impl Tasks {
    fn new() -> Self {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let calls = Calls::new(registry.clone(), runtime.clone());
        let (end, ends) = async_channel::unbounded();
        Self {
            tasks: BackgroundTasks::new(calls, runtime.clone()),
            runtime,
            registry,
            log: Log::default(),
            end,
            ends,
        }
    }

    /// Its tasks are written down when they start and when they are dropped or end.
    fn register(&self, id: &str, contributions: Vec<Contribution>) {
        struct Written(Log, String);

        impl Drop for Written {
            fn drop(&mut self) {
                let line = format!("{} is over", self.1);
                self.0.lock().unwrap().push(line);
            }
        }

        let (log, ends) = (self.log.clone(), self.ends.clone());
        let plugin = Plugin {
            handlers: handlers(move |call| {
                log.lock().unwrap().push(call.clone());
                let written = Written(log.clone(), call);
                let ends = ends.clone();
                async move {
                    let _written = written;
                    let _ = ends.recv().await;
                    Ok(())
                }
            }),
            ..plugin(id, contributions)
        };
        self.registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }

    fn take(&self) -> Vec<String> {
        self.runtime.run();
        std::mem::take(&mut self.log.lock().unwrap())
    }

    fn start(&self) {
        Background::start(&self.tasks, "a.task".into()).unwrap();
    }

    fn end_one(&self) {
        self.end.try_send(()).unwrap();
    }
}

#[test]
fn ar4_a_task_has_no_limit_of_time() {
    let tasks = Tasks::new();
    tasks.register("a", vec![background_task("a.task", false).into()]);
    assert_eq!(tasks.take(), Vec::<String>::new());
    tasks.start();
    assert_eq!(tasks.take(), ["background a.task"]);
    tasks.runtime.advance(Duration::from_secs(24 * 3600));
    assert_eq!(tasks.take(), Vec::<String>::new());
    tasks.end_one();
    assert_eq!(tasks.take(), ["background a.task is over"]);
    let stats = tasks.registry.stats("a").unwrap();
    assert_eq!((stats.calls, stats.errors), (1, 0));
}

#[test]
fn ar4_a_task_that_is_started_while_it_runs_runs_once_more() {
    let tasks = Tasks::new();
    tasks.register("a", vec![background_task("a.task", false).into()]);
    for _ in 0..5 {
        tasks.start();
    }
    assert_eq!(tasks.take(), ["background a.task"]);
    tasks.start();
    tasks.end_one();
    let again = ["background a.task is over", "background a.task"];
    assert_eq!(tasks.take(), again);
    tasks.end_one();
    assert_eq!(tasks.take(), ["background a.task is over"]);
    tasks.start();
    assert_eq!(tasks.take(), ["background a.task"]);
}

#[test]
fn nav7_a_task_at_start_runs_without_being_asked() {
    let tasks = Tasks::new();
    let contributions = vec![
        background_task("a.at-start", true).into(),
        background_task("a.later", false).into(),
        command("a.command").into(),
    ];
    tasks.register("a", contributions);
    assert_eq!(tasks.take(), ["background a.at-start"]);
}

#[test]
fn rel1_a_task_ends_with_its_contribution() {
    let tasks = Tasks::new();
    tasks.register("a", vec![background_task("a.task", true).into()]);
    tasks.register("b", vec![background_task("b.task", true).into()]);
    assert_eq!(tasks.take().len(), 2);
    tasks.registry.unregister("a").unwrap();
    assert_eq!(tasks.take(), ["background a.task is over"]);
    tasks.registry.withdraw_all("b").unwrap();
    assert_eq!(tasks.take(), ["background b.task is over"]);
    let error = Background::start(&tasks.tasks, "b.task".into()).unwrap_err();
    assert_eq!(error.code, "background.unknown");
    // Its plugin is there again: a new task.
    tasks.register("a", vec![background_task("a.task", true).into()]);
    assert_eq!(tasks.take(), ["background a.task"]);
}

/// The contribution was found, removed, and the core has heard of that: nobody would end the task.
#[test]
fn rel1_a_task_that_is_removed_while_it_is_started_does_not_run() {
    let tasks = Tasks::new();
    tasks.register("a", vec![background_task("a.task", false).into()]);
    let found = tasks.registry.look_up::<BackgroundTask>("a.task").unwrap();
    tasks.registry.withdraw_all("a").unwrap();
    tasks.runtime.run();
    tasks.tasks.0.start(found);
    assert_eq!(tasks.take(), Vec::<String>::new());
    assert!(lock(&tasks.tasks.0.running).is_empty());
}

#[test]
fn rel1_a_task_that_panics_is_over_and_can_be_started_again() {
    let runtime = ManualRuntime::new();
    let registry = Registry::new();
    let calls = Calls::new(registry.clone(), runtime.clone());
    let tasks = BackgroundTasks::new(calls, runtime.clone());
    let plugin = Plugin {
        handlers: handlers(|_| async { panic!("broken on purpose") }),
        ..plugin("a", vec![background_task("a.task", false).into()])
    };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    for runs in 1..=2 {
        Background::start(&tasks, "a.task".into()).unwrap();
        runtime.run();
        let stats = registry.stats("a").unwrap();
        assert_eq!((stats.calls, stats.errors), (runs, runs));
        let error = stats.last_error.unwrap();
        assert_eq!(error.code, "call.panic");
        assert_eq!(error.place, "plugin a, background task a.task");
    }
}

#[test]
fn ar4_sleeping_takes_the_time_it_says_and_no_thread() {
    let tasks = Tasks::new();
    let mut sleep = tasks.tasks.sleep(250);
    tasks.runtime.advance(Duration::from_millis(249));
    assert_eq!(tasks.runtime.result(&mut sleep), None);
    tasks.runtime.advance(Duration::from_millis(1));
    assert_eq!(tasks.runtime.result(&mut sleep), Some(()));
    // A sleep nobody waits for is nothing.
    drop(tasks.tasks.sleep(u32::MAX));
}

/// The service does not keep the core alive.
#[test]
fn rel1_the_service_ends_with_its_owner() {
    let tasks = Tasks::new();
    let inner = Arc::downgrade(&tasks.tasks.0);
    let Tasks {
        runtime,
        registry,
        tasks,
        ..
    } = tasks;
    drop(tasks);
    runtime.run();
    assert!(inner.upgrade().is_none());
    let late = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin("a", vec![background_task("a.task", true).into()])
    };
    registry.register(late, TrustLevel::BuiltIn).unwrap();
    runtime.run();
    assert_eq!(registry.stats("a").unwrap().calls, 0);
}
