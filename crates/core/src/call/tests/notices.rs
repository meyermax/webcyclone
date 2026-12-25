//! Events about documents and the project, and the requests that wait for them, on a clock the test moves.

use super::*;
use crate::{
    api::{
        documents::{ActiveEditor, Document, DocumentChange, Indentation},
        languages::CompletionList,
        listeners::{DocumentListener, ProjectListener},
        project::{ChangeKind, FileChange},
        text::{Position, Range, TextEdit},
    },
    call::{Answer, Request},
    testing::{Gate, Pool, language_provider},
};

const EVENT: Duration = Duration::from_millis(50);

/// The plugin `a` with the language provider `a.language` and both listeners.
struct Plugged {
    runtime: Arc<ManualRuntime>,
    calls: Calls,
    log: Log,
}

impl Plugged {
    /// `handle` is what the handlers do after they are written down.
    fn new<R>(handle: impl Fn(&str) -> R + Send + Sync + 'static) -> Self
    where
        R: Future<Output = Result<(), ApiError>> + Send + 'static,
    {
        Self::with_limits(Limits::default(), handle)
    }

    fn with_limits<R>(limits: Limits, handle: impl Fn(&str) -> R + Send + Sync + 'static) -> Self
    where
        R: Future<Output = Result<(), ApiError>> + Send + 'static,
    {
        let runtime = ManualRuntime::new();
        let registry = Registry::new();
        let log = Log::default();
        let written = log.clone();
        let contributions = vec![
            language_provider("a.language").into(),
            DocumentListener {
                languages: vec!["typescript".into()],
                selections: false,
            }
            .into(),
            ProjectListener { file_changes: true }.into(),
            setting("a.setting", 1).into(),
        ];
        let plugin = Plugin {
            handlers: handlers(move |call| {
                written.lock().unwrap().push(call.clone());
                handle(&call)
            }),
            ..plugin("a", contributions)
        };
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
        let calls = Calls::with_limits(registry, runtime.clone(), limits);
        Self {
            runtime,
            calls,
            log,
        }
    }

    fn take(&self) -> Vec<String> {
        self.runtime.run();
        std::mem::take(&mut self.log.lock().unwrap())
    }

    /// Text typed into `path`: the version follows the last one.
    fn changed(&self, path: &str, version: u32, text: &str) {
        self.calls
            .document_event("typescript", change(path, version, text));
    }

    fn files(&self, paths: &[&str]) {
        let changes = paths.iter().map(|path| FileChange {
            path: (*path).into(),
            kind: ChangeKind::Created,
        });
        let event = ProjectEvent::FilesChanged(changes.collect());
        self.calls.project_event(event);
    }

    fn complete(&self, version: u32) -> Request<Option<Answer<CompletionList>>> {
        let position = Position::new(0, 4);
        let request = self.calls.complete(&document(version), position, None);
        request.unwrap()
    }

    fn stats(&self) -> PluginStats {
        self.calls.registry().stats("a").unwrap()
    }
}

fn document(version: u32) -> Document {
    Document {
        path: "a.ts".into(),
        language: "typescript".into(),
        version,
        indentation: Indentation {
            size: 4,
            tabs: false,
        },
    }
}

fn change(path: &str, version: u32, text: &str) -> DocumentEvent {
    DocumentEvent::Changed(DocumentChange {
        path: path.into(),
        previous_version: version - 1,
        version,
        edits: Some(vec![TextEdit::new(
            Range::at(Position::new(0, version)),
            text,
        )]),
    })
}

/// Waits until the test lets it go.
#[derive(Clone)]
struct Wait(async_channel::Sender<()>, async_channel::Receiver<()>);

impl Wait {
    fn new() -> Self {
        let (sender, receiver) = async_channel::unbounded();
        Self(sender, receiver)
    }

    fn let_one_go(&self) {
        self.0.try_send(()).unwrap();
    }

    async fn wait(self) -> Result<(), ApiError> {
        let _ = self.1.recv().await;
        Ok(())
    }
}

#[test]
fn pl6_the_events_of_documents_reach_the_plugins_that_listen_to_the_language() {
    let plugged = Plugged::new(|_| ready(Ok(())));
    let everything = Plugin {
        handlers: handlers({
            let log = plugged.log.clone();
            move |call| {
                log.lock().unwrap().push(format!("b: {call}"));
                ready(Ok(()))
            }
        }),
        ..plugin(
            "b",
            vec![
                DocumentListener {
                    languages: Vec::new(),
                    selections: false,
                }
                .into(),
                // One event is told once.
                DocumentListener {
                    languages: vec!["typescript".into()],
                    selections: false,
                }
                .into(),
            ],
        )
    };
    let registry = plugged.calls.registry();
    registry.register(everything, TrustLevel::BuiltIn).unwrap();

    let opened = DocumentEvent::Opened(document(1));
    plugged.calls.document_event("typescript", opened);
    assert_eq!(plugged.take(), ["opened a.ts 1", "b: opened a.ts 1"]);
    for event in [
        change("a.ts", 2, "x"),
        DocumentEvent::Saved(document(2)),
        DocumentEvent::Closed("a.ts".into()),
    ] {
        plugged.calls.document_event("markdown", event);
        plugged.runtime.run();
    }
    assert_eq!(
        plugged.take(),
        ["b: changed a.ts 1-2 x", "b: saved a.ts 2", "b: closed a.ts"]
    );
    assert_eq!(plugged.stats().calls, 1);
}

#[test]
fn pl6_the_events_of_the_project_reach_the_plugins_that_listen() {
    let plugged = Plugged::new(|_| ready(Ok(())));
    let no_files = Plugin {
        handlers: handlers({
            let log = plugged.log.clone();
            move |call| {
                log.lock().unwrap().push(format!("b: {call}"));
                ready(Ok(()))
            }
        }),
        ..plugin(
            "b",
            vec![
                ProjectListener {
                    file_changes: false,
                }
                .into(),
            ],
        )
    };
    plugged
        .calls
        .registry()
        .register(no_files, TrustLevel::BuiltIn)
        .unwrap();

    plugged.files(&["a.ts", "b.ts"]);
    let rescan = ProjectEvent::Rescan(vec!["src".into()]);
    plugged.calls.project_event(rescan);
    plugged
        .calls
        .project_event(ProjectEvent::TrustChanged(true));
    assert_eq!(
        plugged.take(),
        [
            "files a.ts b.ts",
            "b: trusted true",
            "rescan src",
            "trusted true"
        ]
    );
}

/// PL-6: only a listener that asked hears where the user is, and moves that wait are joined: the last one
/// stays (`document-event.selection-changed`).
#[test]
fn pl6_a_listener_that_asked_hears_where_the_user_is() {
    let plugged = Plugged::new(|_| ready(Ok(())));
    let gate = Wait::new();
    let listener = Plugin {
        handlers: handlers({
            let log = plugged.log.clone();
            let gate = gate.clone();
            move |call| {
                log.lock().unwrap().push(format!("b: {call}"));
                gate.clone().wait()
            }
        }),
        ..plugin(
            "b",
            vec![
                DocumentListener {
                    languages: Vec::new(),
                    selections: true,
                }
                .into(),
            ],
        )
    };
    let registry = plugged.calls.registry();
    registry.register(listener, TrustLevel::BuiltIn).unwrap();
    let at = |line| {
        DocumentEvent::SelectionChanged(ActiveEditor {
            path: "a.ts".into(),
            version: 1,
            selection: Range::at(Position::new(line, 0)),
            caret: Position::new(line, 0),
        })
    };
    for line in 1..=3 {
        plugged.calls.document_event("typescript", at(line));
    }
    // `a` listens to TypeScript but did not ask; `b` hears the first move and is busy with it.
    assert_eq!(plugged.take(), ["b: selection a.ts 1:0"]);
    gate.let_one_go();
    assert_eq!(plugged.take(), ["b: selection a.ts 3:0"], "the last one");
    gate.let_one_go();
    assert_eq!(plugged.take(), [""; 0]);
    // The other events reach both, as before.
    plugged
        .calls
        .document_event("typescript", DocumentEvent::Saved(document(1)));
    let heard = plugged.take();
    assert_eq!(heard, ["saved a.ts 1", "b: saved a.ts 1"]);
}

/// AR-4: typing is faster than the plugin, and the plugin gets everything.
#[test]
fn ar4_changes_that_wait_are_joined() {
    let gate = Wait::new();
    let plugged = Plugged::new({
        let gate = gate.clone();
        move |_| gate.clone().wait()
    });
    for version in 2..=500 {
        plugged.changed("a.ts", version, "x");
    }
    plugged.changed("b.ts", 501, "y");
    plugged.changed("b.ts", 502, "z");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x"]);
    gate.let_one_go();
    let joined = format!("changed a.ts 2-500 {}", ["x"; 498].join("|"));
    assert_eq!(plugged.take(), [joined.as_str()]);
    gate.let_one_go();
    assert_eq!(plugged.take(), ["changed b.ts 500-502 y|z"]);
}

/// What is between keeps its place: the text is another one after the file was closed.
#[test]
fn ar4_changes_are_not_joined_across_other_events() {
    let gate = Wait::new();
    let plugged = Plugged::new({
        let gate = gate.clone();
        move |_| gate.clone().wait()
    });
    plugged.changed("a.ts", 2, "x");
    plugged.changed("a.ts", 3, "y");
    let saved = DocumentEvent::Saved(document(3));
    plugged.calls.document_event("typescript", saved);
    plugged.changed("a.ts", 4, "z");
    plugged.files(&["a.ts"]);
    plugged.files(&["b.ts"]);
    let mut all = plugged.take();
    for _ in 0..5 {
        gate.let_one_go();
        all.extend(plugged.take());
    }
    assert_eq!(
        all,
        [
            "changed a.ts 1-2 x",
            "changed a.ts 2-3 y",
            "saved a.ts 3",
            "changed a.ts 3-4 z",
            "files a.ts b.ts"
        ]
    );
}

#[test]
fn ar4_a_plugin_that_has_too_many_events_is_told_that_some_are_lost() {
    let gate = Wait::new();
    let limits = Limits {
        event: Duration::from_secs(3600),
        waiting_events: 2,
        ..Limits::default()
    };
    let plugged = Plugged::with_limits(limits, {
        let gate = gate.clone();
        move |_| gate.clone().wait()
    });
    for (index, path) in ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "d.ts"]
        .into_iter()
        .enumerate()
    {
        plugged.changed(path, index as u32 + 2, "x");
    }
    plugged.files(&["f.ts"]);
    plugged.files(&["g.ts"]);
    plugged.changed("h.ts", 20, "x");
    let refused = plugged
        .calls
        .setting_changed("a.setting", Value::Integer(2))
        .unwrap();
    let error = plugged.runtime.result(&mut Box::pin(refused)).unwrap();
    assert_eq!(error.unwrap_err().code, "call.busy");

    let mut all = plugged.take();
    for _ in 0..6 {
        gate.let_one_go();
        all.extend(plugged.take());
    }
    let expected = [
        "changed a.ts 1-2 x",
        "changed b.ts 2-3 x",
        "changed c.ts 3-4 x",
        "lost",
        "rescan",
    ];
    assert_eq!(all, expected);
    plugged.changed("a.ts", 30, "x");
    assert_eq!(plugged.take(), ["changed a.ts 29-30 x"]);
}

#[test]
fn rel1_an_event_whose_handler_does_not_end_in_time_is_lost() {
    let plugged = Plugged::new(|call| {
        let hangs = call.starts_with("changed a.ts") || call.starts_with("files");
        async move {
            match hangs {
                true => pending().await,
                false => Ok(()),
            }
        }
    });
    plugged.changed("a.ts", 2, "x");
    plugged.changed("b.ts", 3, "y");
    plugged.runtime.advance(EVENT);
    assert_eq!(
        plugged.take(),
        ["changed a.ts 1-2 x", "lost", "changed b.ts 2-3 y"]
    );
    plugged.files(&["a.ts"]);
    plugged.runtime.advance(EVENT);
    assert_eq!(plugged.take(), ["files a.ts", "rescan"]);
    let stats = plugged.stats();
    assert_eq!((stats.calls, stats.errors), (5, 2));
    let error = stats.last_error.unwrap();
    assert_eq!(error.code, "call.timeout");
    assert_eq!(error.place, "plugin a, project event, 1 files changed");
}

/// A plugin that cannot handle the mark either is not told again and again.
#[test]
fn rel1_a_handler_that_panics_loses_the_event_once() {
    let plugged = Plugged::new(|_| async { panic!("broken on purpose") });
    plugged.changed("a.ts", 2, "x");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x", "lost"]);
    plugged.runtime.advance(Duration::from_secs(60));
    assert_eq!(plugged.take(), Vec::<String>::new());
    assert_eq!(plugged.stats().errors, 2);
}

/// An error is what the handler says itself: it knows what it missed.
#[test]
fn rel1_a_handler_that_returns_an_error_has_heard_the_event() {
    let plugged = Plugged::new(|_| ready(Err(failure())));
    plugged.changed("a.ts", 2, "x");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x"]);
    assert_eq!(plugged.stats().last_error, Some(failure()));
}

/// The thread of a handler that blocks cannot be taken away: when it returns, the plugin hears that it
/// missed something, once.
#[test]
fn rel1_a_plugin_whose_handler_did_not_return_is_told_what_it_lost() {
    let gate = Gate::new();
    let log = Log::default();
    let registry = Registry::new();
    let plugin = Plugin {
        handlers: handlers({
            let (gate, log) = (gate.clone(), log.clone());
            move |call| {
                log.lock().unwrap().push(call.clone());
                if call.starts_with("opened") {
                    gate.block();
                }
                ready(Ok(()))
            }
        }),
        ..plugin(
            "a",
            vec![
                DocumentListener {
                    languages: Vec::new(),
                    selections: false,
                }
                .into(),
            ],
        )
    };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let limits = Limits {
        event: Duration::from_millis(20),
        start: Duration::from_millis(60),
        ..LONG
    };
    let calls = Calls::with_limits(registry.clone(), Pool::new(4), limits);
    calls.document_event("typescript", DocumentEvent::Opened(document(1)));
    calls.document_event("typescript", change("a.ts", 2, "x"));
    // The event that waits is refused when the one before it takes too long.
    eventually(|| registry.stats("a").unwrap().calls == 2);
    calls.document_event("typescript", change("a.ts", 3, "y"));
    calls.document_event("typescript", change("b.ts", 4, "z"));
    eventually(|| registry.stats("a").unwrap().calls == 4);
    assert_eq!(*log.lock().unwrap(), ["opened a.ts 1"]);

    gate.open();
    eventually(|| log.lock().unwrap().len() == 2);
    calls.document_event("typescript", change("a.ts", 5, "w"));
    eventually(|| log.lock().unwrap().len() == 3);
    assert_eq!(
        *log.lock().unwrap(),
        ["opened a.ts 1", "lost", "changed a.ts 4-5 w"]
    );
}

#[test]
fn rel1_a_removed_plugin_hears_nothing() {
    let gate = Wait::new();
    let plugged = Plugged::new({
        let gate = gate.clone();
        move |_| gate.clone().wait()
    });
    plugged.changed("a.ts", 2, "x");
    plugged.changed("b.ts", 3, "x");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x"]);
    plugged.calls.registry().unregister("a").unwrap();
    gate.let_one_go();
    gate.let_one_go();
    plugged.changed("a.ts", 4, "x");
    plugged.runtime.advance(Duration::from_secs(60));
    assert_eq!(plugged.take(), Vec::<String>::new());
}

/// The finding of stage 0: a request overtook the change it was made after.
#[test]
fn nav2_a_request_starts_when_the_events_before_it_are_handled() {
    let gate = Wait::new();
    let plugged = Plugged::new({
        let gate = gate.clone();
        move |call| {
            let waits = call.starts_with("changed");
            let gate = gate.clone();
            async move {
                match waits {
                    true => gate.wait().await,
                    false => Ok(()),
                }
            }
        }
    });
    plugged.changed("a.ts", 2, "x");
    plugged.changed("a.ts", 3, "y");
    let mut request = plugged.complete(3);
    plugged.changed("a.ts", 4, "z");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x"]);
    gate.let_one_go();
    assert_eq!(plugged.take(), ["changed a.ts 2-3 y"]);
    assert!(plugged.runtime.result(&mut request).is_none());
    gate.let_one_go();
    assert_eq!(
        plugged.take(),
        ["complete a.language a.ts 3 0:4", "changed a.ts 3-4 z"],
        "a change is not joined with one before the request"
    );
    let answer = plugged.runtime.result(&mut request).unwrap();
    let answer = answer.unwrap().unwrap();
    assert_eq!(answer.provider, "a.language");
    assert_eq!(answer.value.items[0].label, "a.language");
}

/// What a handler does before it waits, such as a question to a server, is done before the next event.
#[test]
fn nav4_an_event_does_not_overtake_the_beginning_of_a_request() {
    // Every handler runs until the test lets it go on, one thread each.
    let gates = [Gate::new(), Gate::new()];
    let log = Log::default();
    let registry = Registry::new();
    let plugin = Plugin {
        handlers: handlers({
            let (gates, log) = (gates.clone(), log.clone());
            move |call| {
                log.lock().unwrap().push(format!("{call} began"));
                let gates = gates.clone();
                let log = log.clone();
                async move {
                    if call.starts_with("complete") {
                        gates[0].block(); // on its thread: not waiting yet
                        log.lock().unwrap().push("asked".into());
                        future::yield_now().await;
                        gates[1].block();
                    }
                    Ok(())
                }
            }
        }),
        ..plugin(
            "a",
            vec![
                DocumentListener {
                    languages: Vec::new(),
                    selections: false,
                }
                .into(),
                language_provider("a.language").into(),
            ],
        )
    };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let calls = Calls::with_limits(registry, Pool::new(4), LONG);
    let began = |count| eventually(|| log.lock().unwrap().len() == count);

    let request = calls.complete(&document(1), Position::new(0, 4), None);
    let request = request.unwrap();
    began(1);
    calls.document_event("typescript", change("a.ts", 2, "x"));
    thread::sleep(Duration::from_millis(30));
    assert_eq!(
        *log.lock().unwrap(),
        ["complete a.language a.ts 1 0:4 began"],
        "the event waits for the first `await` of the request"
    );
    gates[0].open();
    // The request waits now, and takes its thread again; the event has another one.
    began(3);
    assert_eq!(
        *log.lock().unwrap(),
        [
            "complete a.language a.ts 1 0:4 began",
            "asked",
            "changed a.ts 1-2 x began"
        ]
    );
    gates[1].open();
    wait(request).unwrap();
}

/// A request that blocks its thread at once has a long limit; the events do not wait for it that long.
#[test]
fn rel1_a_request_that_does_not_return_does_not_hold_the_events() {
    let gate = Gate::new();
    let log = Log::default();
    let registry = Registry::new();
    let plugin = Plugin {
        handlers: handlers({
            let (gate, log) = (gate.clone(), log.clone());
            move |call| {
                log.lock().unwrap().push(call.clone());
                if call.starts_with("complete") {
                    gate.block();
                }
                ready(Ok(()))
            }
        }),
        ..plugin(
            "a",
            vec![
                DocumentListener {
                    languages: Vec::new(),
                    selections: false,
                }
                .into(),
                language_provider("a.language").into(),
            ],
        )
    };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let limits = Limits {
        start: Duration::from_millis(60),
        ..LONG
    };
    let calls = Calls::with_limits(registry.clone(), Pool::new(4), limits);
    let request = calls.complete(&document(1), Position::new(0, 4), None);
    eventually(|| log.lock().unwrap().len() == 1);
    calls.document_event("typescript", change("a.ts", 2, "x"));
    eventually(|| registry.stats("a").unwrap().errors == 1);
    let error = registry.stats("a").unwrap().last_error.unwrap();
    assert_eq!(error.code, "call.busy");
    gate.open();
    wait(request.unwrap()).unwrap();
    // When it returns, the plugin hears that it missed something.
    eventually(|| log.lock().unwrap().len() == 2);
    assert_eq!(log.lock().unwrap()[1], "lost");
}

/// The user typed and pressed the keys of a command: it looks at what was typed.
#[test]
fn nav3_a_command_of_a_plugin_that_listens_to_documents_comes_after_the_events() {
    let gate = Wait::new();
    let plugged = Plugged::new({
        let gate = gate.clone();
        move |call| {
            let waits = call.starts_with("changed");
            let gate = gate.clone();
            async move {
                match waits {
                    true => gate.wait().await,
                    false => Ok(()),
                }
            }
        }
    });
    let registry = plugged.calls.registry();
    registry.contribute("a", command("a.command")).unwrap();
    let no_documents = Plugin {
        handlers: handlers({
            let log = plugged.log.clone();
            move |call| {
                log.lock().unwrap().push(format!("b: {call}"));
                ready(Ok(()))
            }
        }),
        ..plugin("b", vec![command("b.command").into()])
    };
    registry
        .register(no_documents, TrustLevel::BuiltIn)
        .unwrap();

    plugged.changed("a.ts", 2, "x");
    let run = |id| plugged.calls.run_command(id, Vec::new()).unwrap();
    let mut call = run("a.command");
    run("b.command").detach();
    plugged.changed("a.ts", 3, "y");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x", "b: run b.command"]);
    gate.let_one_go();
    assert_eq!(plugged.take(), ["run a.command", "changed a.ts 2-3 y"]);
    assert_eq!(plugged.runtime.result(&mut call), Some(Ok(())));

    // Nobody waits for a command, and it runs.
    run("a.command").detach();
    gate.let_one_go();
    assert_eq!(plugged.take(), ["run a.command"]);
}

/// The answer is not needed any more: the provider learns it, and nothing comes back.
#[test]
fn nav2_a_request_that_is_dropped_is_cancelled() {
    struct Knows(Log);

    impl Drop for Knows {
        fn drop(&mut self) {
            self.0.lock().unwrap().push("cancelled".into());
        }
    }

    let log = Log::default();
    let plugged = Plugged::new({
        let log = log.clone();
        move |_| {
            let knows = Knows(log.clone());
            async move {
                let _knows = knows;
                pending().await
            }
        }
    });
    let mut request = plugged.complete(1);
    assert!(plugged.runtime.result(&mut request).is_none());
    assert_eq!(plugged.take(), ["complete a.language a.ts 1 0:4"]);
    drop(request);
    assert!(log.lock().unwrap().is_empty(), "not on this thread");
    plugged.runtime.run();
    assert_eq!(*log.lock().unwrap(), ["cancelled"]);
    // It is no mistake of the plugin.
    let stats = plugged.stats();
    assert_eq!((stats.calls, stats.errors), (1, 0));
}

#[test]
fn nav2_a_request_that_is_dropped_before_it_began_is_not_started() {
    let gate = Wait::new();
    let plugged = Plugged::new({
        let gate = gate.clone();
        move |_| gate.clone().wait()
    });
    plugged.changed("a.ts", 2, "x");
    assert_eq!(plugged.take(), ["changed a.ts 1-2 x"]);
    // Every key asks for completions and takes the last question back.
    for version in 3..=1000 {
        plugged.changed("a.ts", version, "y");
        drop(plugged.complete(version));
    }
    let record = plugged.calls.registry().look_up::<Setting>("a.setting");
    assert_eq!(
        record.unwrap().record.events.waiting(),
        2,
        "what is cancelled does not keep changes apart"
    );
    let mut last = plugged.complete(1000);
    gate.let_one_go();
    let log = plugged.take();
    assert!(log[0].starts_with("changed a.ts 2-1000 y|y"), "{log:?}");
    gate.let_one_go();
    assert_eq!(plugged.take(), ["complete a.language a.ts 1000 0:4"]);
    gate.let_one_go();
    assert!(plugged.runtime.result(&mut last).unwrap().is_ok());
    assert_eq!(plugged.stats().calls, 3);
}

/// Nothing waits for a plugin for good.
#[test]
fn ar4_a_request_behind_an_event_that_does_not_end_is_refused() {
    let limits = Limits {
        event: Duration::from_secs(3600),
        ..Limits::default()
    };
    let plugged = Plugged::with_limits(limits, |_| pending());
    plugged.changed("a.ts", 2, "x");
    let mut request = plugged.complete(2);
    plugged.runtime.advance(Duration::from_millis(4_999));
    assert!(plugged.runtime.result(&mut request).is_none());
    plugged.runtime.advance(Duration::from_millis(1));
    let error = plugged.runtime.result(&mut request).unwrap().unwrap_err();
    assert_eq!(error.code, "call.busy");
    assert_eq!(error.place, "plugin a, language provider a.language");
}

#[test]
fn ar4_requests_have_the_limits_of_their_kind() {
    let plugged = Plugged::new(|_| pending());
    let at = Position::new(0, 0);
    let mut hover = plugged.calls.hover(&document(1), at).unwrap();
    let mut rename = plugged
        .calls
        .rename("a.language", &document(1), at, "b")
        .unwrap();
    plugged.runtime.advance(Duration::from_secs(5));
    let error = plugged.runtime.result(&mut hover).unwrap().unwrap_err();
    assert_eq!(error.code, "call.timeout");
    assert!(error.message.contains("5000 ms"), "{error}");
    assert!(plugged.runtime.result(&mut rename).is_none());
    plugged.runtime.advance(Duration::from_secs(25));
    let error = plugged.runtime.result(&mut rename).unwrap().unwrap_err();
    assert!(error.message.contains("30000 ms"), "{error}");
}

/// U23: the plugins hear nothing of a file that is opened on its own, also when it is closed and opened again.
#[test]
fn u23_the_plugins_hear_nothing_of_a_file_opened_on_its_own() {
    let plugged = Plugged::new(|_| ready(Ok(())));
    let alone = || Document {
        path: "/elsewhere/a.ts".into(),
        ..document(1)
    };
    plugged.calls.keep_alone("/elsewhere/a.ts");
    let tell = |event| plugged.calls.document_event("typescript", event);
    for _ in 0..2 {
        tell(DocumentEvent::Opened(alone()));
        plugged.changed("/elsewhere/a.ts", 2, "x");
        tell(DocumentEvent::Saved(alone()));
        tell(DocumentEvent::IndentationChanged(alone()));
        tell(DocumentEvent::Closed(alone().path));
    }
    assert!(plugged.take().is_empty());
    plugged.changed("a.ts", 2, "x");
    assert_eq!(plugged.take().len(), 1, "a file of the project");
    tell(DocumentEvent::Lost);
    assert_eq!(plugged.take().len(), 1, "what is about no file");
}
