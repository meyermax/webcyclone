use std::sync::atomic::AtomicUsize;

use super::*;
use crate::{
    api::BoxFuture,
    testing::{Gate, Pool},
};

/// The limits of a plugin that is going to block: the time of a handler is over soon.
const SHORT: Limits = Limits {
    event: Duration::from_millis(20),
    command: Duration::from_millis(20),
    ..LONG
};

/// Nothing starts later than this either.
const IMPATIENT: Limits = Limits {
    start: Duration::from_millis(60),
    ..SHORT
};

/// For a test that does not wait for any limit.
const UNLIMITED: Limits = Limits {
    start: Duration::from_secs(3600),
    waiting_events: usize::MAX,
    ..LONG
};

/// How many handlers run now, how many ran at most at the same time and how many began.
#[derive(Clone, Default)]
struct Counter(Arc<[AtomicUsize; 3]>);

struct Counted(Counter);

impl Counter {
    fn enter(&self) -> Counted {
        let [now, most, all] = &*self.0;
        most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        all.fetch_add(1, Ordering::SeqCst);
        Counted(self.clone())
    }

    fn now(&self) -> usize {
        self.0[0].load(Ordering::SeqCst)
    }

    fn most(&self) -> usize {
        self.0[1].load(Ordering::SeqCst)
    }

    fn all(&self) -> usize {
        self.0[2].load(Ordering::SeqCst)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.0[0].fetch_sub(1, Ordering::SeqCst);
    }
}

/// The plugin `a` whose handlers block until the gate is open, and the plugin `good`.
struct Blocked {
    registry: Registry,
    pool: Arc<Pool>,
    gate: Gate,
    counter: Counter,
}

impl Blocked {
    fn new(threads: usize) -> Self {
        let (gate, counter) = (Gate::new(), Counter::default());
        let calls = calls({
            let (gate, counter) = (gate.clone(), counter.clone());
            move |call| {
                let _counted = counter.enter();
                if !call.contains("free") {
                    gate.block();
                }
                ready(Ok(()))
            }
        });
        let registry = calls.registry().clone();
        add(&registry, "good");
        Self {
            registry,
            pool: Pool::new(threads),
            gate,
            counter,
        }
    }

    fn calls(&self, limits: Limits) -> Calls {
        Calls::with_limits(self.registry.clone(), self.pool.clone(), limits)
    }

    /// As many handlers as this run now.
    fn wait_for_handlers(&self, count: usize) {
        eventually(|| self.counter.now() == count);
    }
}

/// A plugin with a command that answers at once.
fn add(registry: &Registry, id: &str) {
    let answers = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin(id, vec![command(&format!("{id}.command")).into()])
    };
    registry.register(answers, TrustLevel::BuiltIn).unwrap();
}

fn error(call: Call<()>) -> ApiError {
    wait(call).unwrap_err()
}

/// Many events of a plugin whose handler does not return: one thread, and the core goes on.
#[test]
fn rel1_the_events_of_a_plugin_take_one_thread_whatever_it_does() {
    let blocked = Blocked::new(4);
    let calls = blocked.calls(SHORT);
    let first = select(&calls, "0");
    let others: Vec<_> = (1..20).map(|n| select(&calls, &n.to_string())).collect();
    assert_eq!(error(first).code, "call.timeout");

    let patient = blocked.calls(LONG);
    let good = patient.run_command("good.command", Vec::new()).unwrap();
    assert_eq!(wait(good), Ok(()), "other plugins work");
    assert_eq!((blocked.counter.most(), blocked.counter.all()), (1, 1));

    // The plugin works again as soon as it returns.
    blocked.gate.open();
    for event in others {
        let _ = wait(event);
    }
    eventually(|| wait(select(&patient, "free")) == Ok(()));
    assert_eq!(blocked.counter.most(), 1, "one at a time");
}

#[test]
fn rel1_the_handlers_of_a_plugin_take_no_more_threads_than_it_may() {
    let blocked = Blocked::new(6);
    let command = |limits| {
        let calls = blocked.calls(limits);
        calls.run_command("a.command", Vec::new()).unwrap()
    };
    let running = [command(SHORT), command(SHORT)];
    blocked.wait_for_handlers(2);
    let refused: Vec<_> = (0..6).map(|_| command(IMPATIENT)).collect();
    for call in running {
        assert_eq!(error(call).code, "call.timeout");
    }
    for call in refused {
        assert_eq!(error(call).code, "call.busy");
    }
    assert_eq!((blocked.counter.most(), blocked.counter.all()), (2, 2));

    let calls = blocked.calls(IMPATIENT);
    let error = error(calls.run_command("a.command", Vec::new()).unwrap());
    assert_eq!(error.code, "call.busy");
    assert_eq!(error.place, "plugin a, command a.command");
    assert_eq!(
        error.message,
        "the handler was not started: other handlers of the plugin do not give their threads back"
    );
    assert!(!error.expected.is_empty() && !error.fix.is_empty());
    // An event needs one of the same threads.
    assert_eq!(wait(select(&calls, "x")).unwrap_err().code, "call.busy");
    assert_eq!(blocked.counter.all(), 2, "they were never started");
    assert_eq!((stats(&calls).calls, stats(&calls).errors), (10, 10));

    blocked.gate.open();
    blocked.wait_for_handlers(0);
    let patient = blocked.calls(LONG);
    assert_eq!(run(&patient), Ok(()));
    assert_eq!(wait(select(&patient, "free")), Ok(()));
}

/// A handler that waits for something holds no thread: any number of them may wait.
#[test]
fn rel1_a_handler_that_waits_does_not_hold_a_thread() {
    let (release, released) = async_channel::bounded::<()>(1);
    let counter = Counter::default();
    let calls = calls({
        let counter = counter.clone();
        move |call| {
            let (released, counted) = (released.clone(), counter.enter());
            async move {
                let _counted = counted;
                if call != "text a.text" {
                    closed(released).await;
                }
                Ok(())
            }
        }
    });
    let calls = Calls::with_limits(
        calls.registry().clone(),
        Pool::new(2),
        Limits { threads: 1, ..LONG },
    );
    let waiting: Vec<_> = (0..20)
        .map(|_| calls.run_command("a.command", Vec::new()).unwrap())
        .collect();
    eventually(|| counter.now() == 20);
    assert_eq!(wait(calls.text("a.text").unwrap()).unwrap(), "Text");
    release.close();
    for call in waiting {
        assert_eq!(wait(call), Ok(()));
    }
}

/// Two plugins have all the threads of the pool. The time of a call is up nevertheless: of the ones that
/// run and of the ones that cannot start.
#[test]
fn ar4_the_time_of_a_call_is_up_when_no_thread_is_free() {
    let blocked = Blocked::new(2);
    let calls = blocked.calls(SHORT);
    let running = [
        calls.run_command("a.command", Vec::new()).unwrap(),
        select(&calls, "x"),
    ];
    blocked.wait_for_handlers(2);
    let calls = blocked.calls(IMPATIENT);
    let patient = blocked.calls(LONG);
    let late = patient.run_command("good.command", Vec::new()).unwrap();
    let error_of_good = error(calls.run_command("good.command", Vec::new()).unwrap());
    assert_eq!(error_of_good.code, "call.timeout");
    assert_eq!(error_of_good.place, "plugin good, command good.command");
    assert_eq!(
        error_of_good.message,
        "the handler was not started within 60 ms: the application has no free thread"
    );
    assert!(!error_of_good.expected.is_empty() && !error_of_good.fix.is_empty());
    for call in running {
        let error = error(call);
        assert_eq!(error.code, "call.timeout");
        assert_eq!(error.message, "the handler did not answer within 20 ms");
    }
    let stats = calls.registry().stats("good").unwrap();
    assert_eq!((stats.calls, stats.errors), (1, 1));
    assert_eq!(stats.total_time, Duration::ZERO, "it did not run");

    blocked.gate.open();
    assert_eq!(wait(late), Ok(()));
    let stats = calls.registry().stats("good").unwrap();
    assert_eq!((stats.calls, stats.errors), (2, 1), "nothing runs late");
}

/// The next event does not overtake the one before it, also when its time is over.
#[test]
fn ar4_an_event_waits_until_the_handler_before_it_returns() {
    let log = Log::default();
    let (gate, began) = (Gate::new(), Gate::new());
    let calls = calls({
        let (log, gate, began) = (log.clone(), gate.clone(), began.clone());
        move |call| {
            log.lock().unwrap().push(format!("{call} begins"));
            if call == "changed a.setting Integer(1)" {
                began.open();
                gate.block();
            }
            log.lock().unwrap().push(format!("{call} ends"));
            ready(Ok(()))
        }
    });
    let registry = calls.registry().clone();
    let calls = Calls::with_limits(registry.clone(), Pool::new(4), SHORT);
    let patient = Calls::with_limits(registry, Pool::new(4), LONG);
    let first = calls.setting_changed("a.setting", 1.into()).unwrap();
    let second = patient.setting_changed("a.setting", 2.into()).unwrap();
    let third = patient.tool_window_event("a.tree", ToolWindowEvent::Selected("3".into()));
    began.block();
    assert_eq!(error(first).code, "call.timeout");
    thread::sleep(Duration::from_millis(50));
    assert_eq!(
        *log.lock().unwrap(),
        ["changed a.setting Integer(1) begins"]
    );

    gate.open();
    assert_eq!(wait(second), Ok(()));
    assert_eq!(wait(third.unwrap()), Ok(()));
    let expected = [
        "changed a.setting Integer(1)",
        "changed a.setting Integer(2)",
        "selected 3",
    ]
    .map(|call| [format!("{call} begins"), format!("{call} ends")]);
    assert_eq!(*log.lock().unwrap(), expected.concat());
}

/// Without any blocking: a cancelled handler is dropped before the next event begins, and the drop is
/// its code too.
#[test]
fn ar4_an_event_waits_until_the_cancelled_handler_before_it_is_dropped() {
    struct SlowlyDropped(#[expect(dead_code, reason = "dropped last")] Counted);

    impl Drop for SlowlyDropped {
        fn drop(&mut self) {
            thread::sleep(Duration::from_millis(5));
        }
    }

    let counter = Counter::default();
    let calls = calls({
        let counter = counter.clone();
        move |_| {
            let counted = SlowlyDropped(counter.enter());
            async move {
                let _counted = counted;
                pending().await
            }
        }
    });
    let calls = Calls::with_limits(calls.registry().clone(), Pool::new(4), SHORT);
    let events: Vec<_> = (0..10).map(|n| select(&calls, &n.to_string())).collect();
    for event in events {
        assert_eq!(error(event).code, "call.timeout");
    }
    eventually(|| counter.now() == 0);
    assert_eq!((counter.most(), counter.all()), (1, 10));
}

/// The events behind a handler that does not return do not wait for ever.
#[test]
fn rel1_the_events_behind_a_handler_that_does_not_return_are_refused() {
    let blocked = Blocked::new(4);
    let limits = Limits {
        start: Duration::from_secs(1),
        ..SHORT
    };
    let calls = blocked.calls(limits);
    let first = select(&calls, "0");
    let waiting: Vec<_> = (1..5).map(|n| select(&calls, &n.to_string())).collect();
    assert_eq!(error(first).code, "call.timeout");
    for event in waiting {
        let error = error(event);
        assert_eq!(error.code, "call.busy");
        assert_eq!(error.place, "plugin a, tool window a.tree");
        assert_eq!(
            error.message,
            "the handler was not started: the handler of an earlier event has not returned"
        );
    }
    // From now on at once.
    let mut refused = select(&blocked.calls(LONG), "5");
    let refused = block_on(future::poll_once(&mut refused));
    assert_eq!(refused.unwrap().unwrap_err().code, "call.busy");
    assert_eq!(blocked.counter.all(), 1);
    assert_eq!((stats(&calls).calls, stats(&calls).errors), (6, 6));

    blocked.gate.open();
    let patient = blocked.calls(LONG);
    eventually(|| wait(select(&patient, "free")) == Ok(()));
}

/// No thread for the first one, no thread for the ones behind it.
#[test]
fn rel1_the_events_behind_one_that_gets_no_thread_are_refused() {
    let blocked = Blocked::new(1);
    let running = blocked.calls(SHORT).run_command("a.command", Vec::new());
    blocked.wait_for_handlers(1);
    let other = Plugin {
        handlers: handlers(|_| ready(Ok(()))),
        ..plugin("b", vec![setting("b.setting", 1).into()])
    };
    blocked
        .registry
        .register(other, TrustLevel::BuiltIn)
        .unwrap();
    let event = |limits, value: i64| {
        let calls = blocked.calls(limits);
        calls.setting_changed("b.setting", value.into()).unwrap()
    };
    let events = [event(IMPATIENT, 1), event(LONG, 2), event(LONG, 3)];
    let codes = events.map(|event| error(event).code);
    assert_eq!(codes, ["call.timeout", "call.busy", "call.busy"]);

    blocked.gate.open();
    assert_eq!(error(running.unwrap()).code, "call.timeout");
    eventually(|| wait(event(LONG, 4)) == Ok(()));
}

/// A handler that takes long but has not used up its time is not stuck.
#[test]
fn rel1_events_wait_for_a_handler_that_still_has_time() {
    let blocked = Blocked::new(4);
    let limits = Limits {
        start: Duration::from_millis(500),
        ..LONG
    };
    let calls = blocked.calls(limits);
    let first = select(&calls, "0");
    blocked.wait_for_handlers(1);
    let second = select(&blocked.calls(LONG), "free");
    thread::sleep(Duration::from_millis(700));
    blocked.gate.open();
    assert_eq!(wait(first), Ok(()));
    assert_eq!(wait(second), Ok(()));
}

/// The code that drops a handler takes a thread of the plugin too.
#[test]
fn rel1_a_cancelled_handler_is_dropped_on_a_thread_of_the_plugin() {
    struct BlocksOnDrop(Gate, Arc<AtomicBool>);

    impl Drop for BlocksOnDrop {
        fn drop(&mut self) {
            self.1.store(true, Ordering::SeqCst);
            self.0.block();
        }
    }

    let (gate, is_dropped) = (Gate::new(), Arc::new(AtomicBool::new(false)));
    let calls = calls({
        let (gate, is_dropped) = (gate.clone(), is_dropped.clone());
        move |call| -> BoxFuture<'static, Result<(), ApiError>> {
            if call == "text a.text" {
                return Box::pin(ready(Ok(())));
            }
            let value = BlocksOnDrop(gate.clone(), is_dropped.clone());
            Box::pin(async move {
                let _value = value;
                pending().await
            })
        }
    });
    let registry = calls.registry().clone();
    let pool = Pool::new(4);
    let with = |limits| Calls::with_limits(registry.clone(), pool.clone(), limits);
    let one = Limits {
        threads: 1,
        ..SHORT
    };
    assert_eq!(run(&with(one)).unwrap_err().code, "call.timeout");
    eventually(|| is_dropped.load(Ordering::SeqCst));
    let calls = with(IMPATIENT);
    let error = wait(calls.text("a.text").unwrap()).unwrap_err();
    assert_eq!(error.code, "call.busy");

    gate.open();
    let patient = with(LONG);
    assert_eq!(wait(patient.text("a.text").unwrap()).unwrap(), "Text");
}

/// Wherever a task ends up, the next event gets its turn.
#[test]
fn rel1_the_next_event_starts_when_the_task_of_the_last_one_is_dropped() {
    struct DropsTasks(AtomicUsize, Arc<ManualRuntime>);

    impl Runtime for DropsTasks {
        fn spawn(&self, task: BoxFuture<'static, ()>) {
            let left = self
                .0
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                });
            match left {
                Ok(_) => drop(task),
                Err(_) => self.1.spawn(task),
            }
        }

        fn timer(&self, duration: Duration) -> BoxFuture<'static, ()> {
            self.1.timer(duration)
        }
    }

    let (calls, log) = logging_calls();
    let runtime = ManualRuntime::new();
    let drops = Arc::new(DropsTasks(AtomicUsize::new(0), runtime.clone()));
    let calls = Calls::with_limits(calls.registry().clone(), drops.clone(), UNLIMITED);
    drops.0.store(2, Ordering::SeqCst);
    let mut dropped = [select(&calls, "0"), select(&calls, "1")];
    let mut third = select(&calls, "2");
    for event in &mut dropped {
        let error = runtime.result(event).unwrap().unwrap_err();
        assert_eq!(error.code, "call.cancelled");
    }
    assert_eq!(runtime.result(&mut third), Some(Ok(())));
    assert_eq!(*log.lock().unwrap(), ["selected 2"]);
}

/// An event that waits is in a queue, not in a stack of calls.
#[test]
fn rel1_many_waiting_events_end_when_the_runtime_drops_its_tasks() {
    struct Quits(AtomicBool, Arc<ManualRuntime>);

    impl Runtime for Quits {
        fn spawn(&self, task: BoxFuture<'static, ()>) {
            match self.0.load(Ordering::SeqCst) {
                true => drop(task),
                false => self.1.spawn(task),
            }
        }

        fn timer(&self, _: Duration) -> BoxFuture<'static, ()> {
            Box::pin(pending())
        }
    }

    let calls = calls(|call| async move {
        match call.as_str() {
            "selected first" => {
                future::yield_now().await;
                Ok(())
            }
            _ => pending().await,
        }
    });
    let runtime = ManualRuntime::new();
    let quits = Arc::new(Quits(AtomicBool::new(false), runtime.clone()));
    let calls = Calls::with_limits(calls.registry().clone(), quits.clone(), UNLIMITED);
    let mut first = select(&calls, "first");
    let mut others: Vec<_> = (0..100_000).map(|_| select(&calls, "x")).collect();
    quits.0.store(true, Ordering::SeqCst);
    assert_eq!(runtime.result(&mut first), Some(Ok(())));
    let error = runtime.result(&mut others.pop().unwrap()).unwrap();
    assert_eq!(error.unwrap_err().code, "call.cancelled");
}
