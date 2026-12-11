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

/// REL-1 (review C of stage 3, finding 1): a running task that says it changes the files is listed with what it
/// does until it takes it back or ends — the future of `finishing` completes then; a task that does not run is
/// never listed, and an unknown one is an error.
#[test]
fn rel1_a_task_that_changes_the_files_is_waited_for_until_it_says_so_or_ends() {
    use crate::api::texts::Message;

    let tasks = Tasks::new();
    tasks.register("a", vec![background_task("a.task", false).into()]);
    let doing = Message::new("progress.commit");
    Background::finish_before_leaving(&tasks.tasks, "a.task".into(), Some(doing.clone())).unwrap();
    assert!(
        tasks.tasks.finishing().0.is_empty(),
        "a task that does not run"
    );
    tasks.start();
    let _ = tasks.take();
    Background::finish_before_leaving(&tasks.tasks, "a.task".into(), Some(doing.clone())).unwrap();
    let (finishing, ended) = tasks.tasks.finishing();
    assert_eq!(
        finishing,
        [crate::processes::Finishing {
            plugin: "a".into(),
            doing: doing.clone(),
        }]
    );
    let mut ended = Box::pin(ended);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    assert!(ended.as_mut().poll(&mut cx).is_pending(), "it runs");
    // Another text of the same work: still the same wait.
    let more = Message::new("progress.writing");
    Background::finish_before_leaving(&tasks.tasks, "a.task".into(), Some(more.clone())).unwrap();
    assert!(ended.as_mut().poll(&mut cx).is_pending(), "the same work");
    assert_eq!(tasks.tasks.finishing().0[0].doing, more);
    Background::finish_before_leaving(&tasks.tasks, "a.task".into(), None).unwrap();
    assert!(ended.as_mut().poll(&mut cx).is_ready(), "taken back");
    assert!(tasks.tasks.finishing().0.is_empty());
    // The end of the task ends the wait too.
    Background::finish_before_leaving(&tasks.tasks, "a.task".into(), Some(doing)).unwrap();
    let mut ended = Box::pin(tasks.tasks.finishing().1);
    assert!(ended.as_mut().poll(&mut cx).is_pending());
    tasks.end_one();
    let _ = tasks.take();
    assert!(ended.as_mut().poll(&mut cx).is_ready(), "the task ended");
    let error =
        Background::finish_before_leaving(&tasks.tasks, "a.other".into(), None).unwrap_err();
    assert_eq!(error.code, "background.unknown");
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

/// What docs/decisions/0051 says of the work of a built-in plugin that blocks its thread, such as a call
/// of `gix`: 20 ms to 1.5 s, with threads of its own.
mod blocking {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::{
        api::{
            BoxFuture, Handlers, background_handler::BackgroundHandler,
            command_handler::CommandHandler, commands::Argument, errors::ApiError,
        },
        call::Limits,
        testing::{Pool, eventually, wait},
    };

    /// The work that blocks: it ends when it is opened or when it is told to stop, looking at the flag now
    /// and then, as `gix` looks at its `should_interrupt`.
    struct Work {
        open: Arc<AtomicBool>,
        running: Arc<AtomicUsize>,
    }

    impl Work {
        fn run(&self, stop: &AtomicBool) -> Result<&'static str, &'static str> {
            self.running.fetch_add(1, Ordering::SeqCst);
            let result = loop {
                if self.open.load(Ordering::SeqCst) {
                    break Ok("status");
                }
                if stop.load(Ordering::SeqCst) {
                    break Err("stopped");
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            self.running.fetch_sub(1, Ordering::SeqCst);
            result
        }
    }

    /// The plugin: the task `a.inline` does the work in its handler, `a.own` on a thread of its own and
    /// waits at an `await`; the command answers at once.
    struct Git {
        work: Arc<Work>,
        results: Log,
    }

    /// Dropping the future of the handler tells the thread to stop.
    struct StopOnDrop(Arc<AtomicBool>);

    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    impl BackgroundHandler for Git {
        fn run(&self, task: String) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(async move {
                let result = match task.as_str() {
                    // What a plugin must not do: the thread of the handler waits.
                    "a.inline" => self.work.run(&AtomicBool::new(false)),
                    _ => {
                        let stop = Arc::new(AtomicBool::new(false));
                        let _stop_on_drop = StopOnDrop(stop.clone());
                        let (sender, receiver) = async_channel::bounded(1);
                        let work = self.work.clone();
                        std::thread::Builder::new()
                            .name("a.work".into())
                            .spawn(move || {
                                let _ = sender.try_send(work.run(&stop));
                            })
                            .unwrap();
                        receiver.recv().await.unwrap_or(Err("the thread panicked"))
                    }
                };
                self.results
                    .lock()
                    .unwrap()
                    .push(format!("{task}: {result:?}"));
                Ok(())
            })
        }
    }

    impl CommandHandler for Git {
        fn run(
            &self,
            _command: String,
            _args: Vec<Argument>,
        ) -> BoxFuture<'_, Result<(), ApiError>> {
            Box::pin(ready(Ok(())))
        }
    }

    fn work() -> Arc<Work> {
        Arc::new(Work {
            open: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicUsize::new(0)),
        })
    }

    impl Work {
        fn open(&self) {
            self.open.store(true, Ordering::SeqCst);
        }
    }

    /// AR-4, GIT-1: blocking work in the handler of a task holds a thread of the plugin for as long as it
    /// runs, so the commands and the events of the plugin cannot start; on a thread of its own, waited for at
    /// an `await`, it leaves them free, and dropping the task stops it.
    #[test]
    fn ar4_blocking_work_of_a_plugin_runs_on_a_thread_of_its_own() {
        let pool = Pool::new(4);
        let registry = Registry::new();
        let limits = Limits {
            threads: 1,
            start: Duration::from_millis(300),
            ..Limits::default()
        };
        let calls = Calls::with_limits(registry.clone(), pool.clone(), limits);
        let tasks = BackgroundTasks::new(calls.clone(), pool);
        let work = work();
        let results = Log::default();
        let git = Arc::new(Git {
            work: work.clone(),
            results: results.clone(),
        });
        let contributions = vec![
            background_task("a.inline", false).into(),
            background_task("a.own", false).into(),
            command("a.command").into(),
        ];
        let plugin = Plugin {
            handlers: Handlers {
                command_handler: Some(git.clone()),
                background_handler: Some(git),
                ..Handlers::default()
            },
            ..plugin("a", contributions)
        };
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        let command = || wait(calls.run_command("a.command", Vec::new()).unwrap());

        // In the handler: the command waits for the thread of the plugin and is not started.
        Background::start(&tasks, "a.inline".into()).unwrap();
        eventually(|| work.running.load(Ordering::SeqCst) == 1);
        let refused = command().expect_err(
            "while the task blocks the thread of the plugin, its command does not start",
        );
        assert_eq!(refused.code, "call.busy", "{refused}");
        work.open();
        eventually(|| results.lock().unwrap().len() == 1);
        assert_eq!(results.lock().unwrap()[0], "a.inline: Ok(\"status\")");

        // On a thread of its own: the command runs while the work blocks.
        let work = work_again(&registry, &results);
        Background::start(&tasks, "a.own".into()).unwrap();
        eventually(|| work.running.load(Ordering::SeqCst) == 1);
        assert_eq!(
            command(),
            Ok(()),
            "the plugin answers while the work blocks"
        );
        work.open();
        eventually(|| results.lock().unwrap().len() == 2);
        assert_eq!(results.lock().unwrap()[1], "a.own: Ok(\"status\")");

        // The task is dropped with its contribution: the work is told to stop, and stops.
        let work = work_again(&registry, &results);
        Background::start(&tasks, "a.own".into()).unwrap();
        eventually(|| work.running.load(Ordering::SeqCst) == 1);
        let own = registry.find::<BackgroundTask>("a.own").unwrap().id;
        registry.withdraw(own).unwrap();
        eventually(|| work.running.load(Ordering::SeqCst) == 0);
        assert!(
            !work.open.load(Ordering::SeqCst),
            "it stopped before its end"
        );
        assert_eq!(
            results.lock().unwrap().len(),
            2,
            "nobody waited for the result"
        );
    }

    /// The plugin `a` again, with new work.
    fn work_again(registry: &Registry, results: &Log) -> Arc<Work> {
        registry.unregister("a").unwrap();
        let work = work();
        let git = Arc::new(Git {
            work: work.clone(),
            results: results.clone(),
        });
        let contributions = vec![
            background_task("a.own", false).into(),
            command("a.command").into(),
        ];
        let plugin = Plugin {
            handlers: Handlers {
                command_handler: Some(git.clone()),
                background_handler: Some(git),
                ..Handlers::default()
            },
            ..plugin("a", contributions)
        };
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        work
    }
}

/// The turns of starts (`background.take-turn`, docs/decisions/0119): projects of one process whose task takes the turn,
/// says so and holds it until the test ends the run.
mod turns {
    use super::*;
    use crate::turns::{ProjectTurns, Turns};

    struct Project {
        registry: Registry,
        tasks: BackgroundTasks,
        turns: ProjectTurns,
    }

    struct Process {
        runtime: Arc<ManualRuntime>,
        turns: Turns,
        log: Log,
        end: async_channel::Sender<()>,
        ends: async_channel::Receiver<()>,
    }

    impl Process {
        fn new() -> Self {
            let runtime = ManualRuntime::new();
            let (end, ends) = async_channel::unbounded();
            Self {
                turns: Turns::with_limit(runtime.clone(), Duration::from_secs(30)),
                runtime,
                log: Log::default(),
                end,
                ends,
            }
        }

        /// A project whose plugin `name` has the task `<name>.task`.
        fn project(&self, name: &str, shown: bool) -> Project {
            let registry = Registry::new();
            let calls = Calls::new(registry.clone(), self.runtime.clone());
            let tasks = BackgroundTasks::new(calls, self.runtime.clone());
            let turns = self.turns.of_project(shown);
            tasks.connect_turns(turns.clone());
            let service = Arc::downgrade(&tasks.0);
            let (log, ends, owner) = (self.log.clone(), self.ends.clone(), name.to_owned());
            let handlers = handlers(move |_| {
                let (log, ends, plugin) = (log.clone(), ends.clone(), owner.clone());
                let service = service.upgrade().map(BackgroundTasks);
                async move {
                    let service = service.expect("the service runs");
                    let task = format!("{plugin}.task");
                    log.lock().unwrap().push(format!("{plugin} waits"));
                    service.take_turn(task).await?;
                    log.lock().unwrap().push(format!("{plugin} holds"));
                    let _ = ends.recv().await;
                    Ok(())
                }
            });
            let task = background_task(&format!("{name}.task"), false);
            let plugin = Plugin {
                handlers,
                ..plugin(name, vec![task.into()])
            };
            registry.register(plugin, TrustLevel::BuiltIn).unwrap();
            Project {
                registry,
                tasks,
                turns,
            }
        }

        fn take(&self) -> Vec<String> {
            self.runtime.run();
            std::mem::take(&mut self.log.lock().unwrap())
        }
    }

    impl Project {
        fn start(&self, plugin: &str) {
            Background::start(&self.tasks, format!("{plugin}.task")).unwrap();
        }
    }

    /// NAV-1, REL-1: the running task holds its turn until it gives it back or ends; the task of another project waits
    /// meanwhile.
    #[test]
    fn nav1_rel1_a_running_task_holds_the_turn_until_it_gives_it_back_or_ends() {
        let process = Process::new();
        let first = process.project("a", true);
        let second = process.project("b", true);
        first.start("a");
        assert_eq!(process.take(), ["a waits", "a holds"]);
        second.start("b");
        assert_eq!(process.take(), ["b waits"]);
        Background::end_turn(&first.tasks, "a.task".into()).unwrap();
        assert_eq!(process.take(), ["b holds"]);
        // The second one ends its run without giving the turn back: the end gives it back.
        assert!(process.turns.is_held());
        process.end.try_send(()).unwrap();
        process.end.try_send(()).unwrap();
        let _ = process.take();
        assert!(!process.turns.is_held(), "the end of the run gives it back");
        assert!(!second.turns.is_starting());
    }

    /// REL-1: a plugin removed while its task waits leaves the queue; one removed while its task holds the turn gives
    /// it back.
    #[test]
    fn rel1_a_plugin_removed_with_its_task_leaves_the_queue() {
        let process = Process::new();
        let first = process.project("a", true);
        let second = process.project("b", true);
        first.start("a");
        second.start("b");
        assert_eq!(process.take(), ["a waits", "a holds", "b waits"]);
        second.registry.unregister("b").unwrap();
        let _ = process.take();
        assert!(!second.turns.is_starting(), "nothing of it waits");
        first.registry.unregister("a").unwrap();
        let _ = process.take();
        assert!(
            !process.turns.is_held(),
            "the removed plugin gave its turn back"
        );
    }

    /// NAV-1, AG-2: `want-turn` right after the start marks the turn the task takes next: a project off the screen gets
    /// it; the mark goes with that turn.
    #[test]
    fn nav1_a_task_that_is_wanted_takes_its_turn_off_the_screen() {
        let process = Process::new();
        let behind = process.project("a", false);
        behind.start("a");
        assert_eq!(process.take(), ["a waits"]);
        Background::want_turn(&behind.tasks, "a.task".into()).unwrap();
        assert_eq!(process.take(), ["a holds"], "marked while it waits");
        Background::end_turn(&behind.tasks, "a.task".into()).unwrap();
        process.end.try_send(()).unwrap();
        let _ = process.take();
        behind.start("a");
        assert_eq!(process.take(), ["a waits"], "the mark went with the turn");
        Background::want_turn(&behind.tasks, "a.task".into()).unwrap();
        assert_eq!(process.take(), ["a holds"]);
        Background::end_turn(&behind.tasks, "a.task".into()).unwrap();
        process.end.try_send(()).unwrap();
        let _ = process.take();
        // Marked right after the start, before the task asks: the turn it takes is the wanted one.
        behind.start("a");
        Background::want_turn(&behind.tasks, "a.task".into()).unwrap();
        assert_eq!(
            process.take(),
            ["a waits", "a holds"],
            "marked before it waited"
        );
        let error = Background::want_turn(&behind.tasks, "a.other".into()).unwrap_err();
        assert_eq!(error.code, "background.unknown");
    }

    /// The turn is the one of a running task: asked for another one, the call says so.
    #[test]
    fn rel1_only_a_running_task_takes_a_turn() {
        let process = Process::new();
        let project = process.project("a", true);
        let mut taking = project.tasks.take_turn("a.task".into());
        let error = process.runtime.result(&mut taking).unwrap().unwrap_err();
        assert_eq!(error.code, "background.unknown");
        assert!(error.message.contains("does not run"), "{error}");
        drop(taking);
        assert!(!process.turns.is_held());
        // Without the queue of the process every task gets its turn at once, as in a project alone.
        let alone = Tasks::new();
        alone.register("c", vec![background_task("c.task", false).into()]);
        Background::start(&alone.tasks, "c.task".into()).unwrap();
        let _ = alone.take();
        let mut taking = alone.tasks.take_turn("c.task".into());
        assert_eq!(alone.runtime.result(&mut taking), Some(Ok(())));
    }
}
