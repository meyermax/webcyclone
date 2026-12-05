use super::*;

/// The plugin `a` with a command, a setting and a window; its handlers hang when asked to.
fn instance(name: &'static str, log: &Log) -> Plugin {
    let log = log.clone();
    let contributions = vec![
        command("a.command").into(),
        setting("a.setting", 1).into(),
        tool_window("a.tree", ContentKind::Tree).into(),
    ];
    Plugin {
        handlers: handlers(move |call| {
            log.lock().unwrap().push(format!("{name}: {call}"));
            async move {
                match call.as_str() {
                    "selected hangs" => pending().await,
                    _ => Ok(()),
                }
            }
        }),
        ..plugin("a", contributions)
    }
}

fn replace(registry: &Registry, log: &Log) {
    registry.unregister("a").unwrap();
    let plugin = instance("new", log);
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
}

/// The plugin `old`, on a runtime that runs nothing until the test says so.
fn old_plugin() -> (Calls, Arc<ManualRuntime>, Log) {
    let log = Log::default();
    let registry = Registry::new();
    let plugin = instance("old", &log);
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let runtime = ManualRuntime::new();
    (Calls::new(registry, runtime.clone()), runtime, log)
}

#[test]
fn ar3_the_events_of_a_removed_plugin_that_have_not_begun_end_with_an_error() {
    let (calls, runtime, log) = old_plugin();
    let mut running = select(&calls, "hangs");
    let mut waiting: Vec<_> = (0..3).map(|n| select(&calls, &n.to_string())).collect();
    runtime.run();
    calls.registry().unregister("a").unwrap();
    for call in &mut waiting {
        // Without running a task.
        let error = block_on(future::poll_once(call)).unwrap().unwrap_err();
        assert_eq!(error.code, "call.cancelled");
        assert_eq!(error.place, "plugin a, tool window a.tree");
        assert_eq!(
            error.message,
            "the plugin was removed before the handler was started"
        );
    }
    // The one that runs ends on its own.
    assert_eq!(runtime.result(&mut running), None);
    runtime.advance(Duration::from_millis(50));
    let error = runtime.result(&mut running).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    runtime.advance(Duration::from_secs(60));
    assert_eq!(*log.lock().unwrap(), ["old: selected hangs"]);
}

/// Commands, requests and events whose tasks the runtime has not run yet.
#[test]
fn ar3_a_call_of_a_removed_plugin_does_not_begin() {
    let (calls, runtime, log) = old_plugin();
    let mut command = calls.run_command("a.command", Vec::new()).unwrap();
    let mut children = calls.tree_children("a.tree", None).unwrap();
    let mut events = [
        select(&calls, "x"),
        calls.setting_changed("a.setting", 2.into()).unwrap(),
    ];
    calls.registry().unregister("a").unwrap();
    runtime.advance(Duration::from_secs(60));
    let error = runtime.result(&mut children).unwrap().unwrap_err();
    assert_eq!(error.code, "call.cancelled");
    for call in [&mut command].into_iter().chain(&mut events) {
        let error = runtime.result(call).unwrap().unwrap_err();
        assert_eq!(error.code, "call.cancelled");
    }
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn ar3_the_events_of_the_old_plugin_do_not_begin_when_there_is_a_new_one() {
    let (calls, runtime, log) = old_plugin();
    select(&calls, "hangs").detach();
    select(&calls, "1").detach();
    runtime.run();
    replace(calls.registry(), &log);
    let mut new = select(&calls, "2");
    assert_eq!(
        runtime.result(&mut new),
        Some(Ok(())),
        "the new plugin does not wait for the old one"
    );
    runtime.advance(Duration::from_secs(60));
    assert_eq!(
        *log.lock().unwrap(),
        ["old: selected hangs", "new: selected 2"]
    );
}

/// What was found for one plugin does not reach the next one with the same id.
#[test]
fn ar3_a_call_belongs_to_the_plugin_whose_contribution_was_found() {
    let (calls, runtime, log) = old_plugin();
    let registry = calls.registry().clone();
    let command = calls.command("a.command").unwrap();
    let setting = registry.look_up::<Setting>("a.setting").unwrap();
    let id = setting.entry.id;
    let (record, place) = calls.tool_window("a.tree", None).unwrap();
    let mut current = calls.contributed_setting_changed(id, 2.into()).unwrap();
    assert_eq!(runtime.result(&mut current), Some(Ok(())));
    replace(&registry, &log);

    let mut calls_of_the_old_one = [
        calls
            .run(command, Vec::new(), super::Starter::Plugin)
            .unwrap(),
        calls.setting_event(setting, 3.into()),
        calls.start_event(record, place, Box::new(|_| panic!("it is removed"))),
    ];
    for call in &mut calls_of_the_old_one {
        let error = runtime.result(call).unwrap().unwrap_err();
        assert_eq!(error.code, "call.cancelled");
    }
    assert!(calls.contributed_setting_changed(id, 4.into()).is_none());
    runtime.advance(Duration::from_secs(60));
    assert_eq!(*log.lock().unwrap(), ["old: changed a.setting Integer(2)"]);
}

/// Commands, windows and settings are looked up the same way.
#[test]
fn ar3_a_contribution_is_found_together_with_its_own_plugin() {
    let registry = Registry::new();
    let register = |version: &str| {
        let mut plugin = plugin("a", vec![setting(&format!("a.v{version}"), 1).into()]);
        plugin.manifest.version = format!("{version}.0.0");
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    };
    register("1");
    let is_over = AtomicBool::new(false);
    let registry = &registry;
    thread::scope(|scope| {
        let check = |found: Option<Found<Setting>>| {
            if let Some(found) = found {
                assert_eq!(found.record.info.version.major, 1);
                assert_eq!(found.entry.value.key, "a.v1");
            }
        };
        let is_over = &is_over;
        for _ in 0..2 {
            scope.spawn(move || {
                while !is_over.load(Ordering::Relaxed) {
                    check(registry.look_up::<Setting>("a.v1"));
                }
            });
            scope.spawn(move || {
                while !is_over.load(Ordering::Relaxed) {
                    if let Some(entry) = registry.find::<Setting>("a.v1") {
                        for _ in 0..20 {
                            check(registry.look_up_by_id::<Setting>(entry.id));
                        }
                    }
                }
            });
        }
        for _ in 0..5_000 {
            registry.unregister("a").unwrap();
            register("2");
            registry.unregister("a").unwrap();
            register("1");
        }
        is_over.store(true, Ordering::Relaxed);
    });
}

/// The last one that holds the handlers is a call that never began: their `drop` is foreign code.
#[test]
fn ar3_dropping_the_last_call_of_a_removed_plugin_does_not_run_its_code() {
    struct NotesThread(Arc<Mutex<Option<thread::ThreadId>>>);

    impl Drop for NotesThread {
        fn drop(&mut self) {
            *self.0.lock().unwrap() = Some(thread::current().id());
        }
    }

    let dropped_on = Arc::new(Mutex::new(None));
    let value = NotesThread(dropped_on.clone());
    let calls = calls(move |_| {
        let _captured = &value;
        ready(Ok(()))
    });
    let registry = calls.registry().clone();
    let runtime = ManualRuntime::new();
    let calls = Calls::new(registry.clone(), runtime.clone());
    let call = calls.run_command("a.command", Vec::new()).unwrap();
    registry.unregister("a").unwrap();
    runtime.run();
    drop(call);
    eventually(|| dropped_on.lock().unwrap().is_some());
    let thread = dropped_on.lock().unwrap().take();
    assert_ne!(thread, Some(thread::current().id()));
}
