//! A session over real connections of this computer, with an inspector that the test plays.

use std::fs;

use futures_lite::future::block_on;

use super::{
    super::testing::{Inspector, wait_for},
    *,
};

/// A session with a folder of its own, and what the program says.
fn started(
    wanted: Wanted,
) -> (
    tempfile::TempDir,
    PathBuf,
    Session,
    async_channel::Receiver<Said>,
) {
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("a session");
    let (said, heard) = async_channel::unbounded();
    let session = Session::start(folder.clone(), wanted, said, || {}).unwrap();
    (place, folder, session, heard)
}

/// R7: what a run gets: Node.js loads the connector from a path with a space, after the options that the run has.
#[test]
fn r7_the_environment_of_a_run() {
    let (_place, folder, session, _heard) = started(wanted([]));
    let connector = folder.join("connector.cjs");
    let environment = session.environment("--enable-source-maps ");
    let of = |name: &str| {
        let mut variables = environment.iter();
        &variables.find(|(it, _)| it == name).unwrap().1
    };
    let options = format!(
        "--enable-source-maps --require \"{}\" --inspect-publish-uid=http",
        connector.display()
    );
    assert_eq!(*of("NODE_OPTIONS"), options);
    assert_eq!(*of("WEBCYCLONE_DEBUGGER"), folder.display().to_string());
    assert_eq!(
        *of("WEBCYCLONE_DEBUGGER_PID"),
        std::process::id().to_string()
    );
    assert!(session.environment("")[0].1.starts_with("--require \""));
    assert!(
        fs::read_to_string(connector)
            .unwrap()
            .contains("waitForDebugger")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "nobody else says where to connect to");
    }
}

/// R7: a process tells of itself, is connected to, stops, is asked, goes on and ends; what it writes is heard.
#[test]
fn r7_a_session_with_a_process() {
    let (_place, folder, session, heard) = started(wanted([]));
    let mut inspector = Inspector::announced(&folder, 77, "/work/src/main.js");
    inspector.up_to("Runtime.runIfWaitingForDebugger");
    let threads = session.threads();
    assert_eq!(
        (threads.len(), threads[0].name.as_str(), threads[0].pid),
        (1, "main.js", 77)
    );
    assert_eq!(threads[0].stop, None);
    let before = session.version();

    let script = json!({"scriptId": "1", "url": "file:///work/a.js"});
    inspector.event("Debugger.scriptParsed", script);
    let stop = json!({"reason": "other", "hitBreakpoints": [], "callFrames": frames(&[("main", "1", 2, 0)])});
    inspector.event("Debugger.paused", stop);
    let thread = wait_for("the stop", || {
        let threads = session.threads();
        threads.into_iter().find(|thread| thread.stop.is_some())
    });
    assert_eq!(
        thread.stop.unwrap().frames[0].place,
        Place::File("/work/a.js".into(), Spot::new(2, 0))
    );
    assert!(session.version() > before);

    let answer = session.ask(
        &thread.key,
        "Runtime.getProperties",
        json!({"objectId": "7"}),
    );
    let asked = inspector.up_to("Runtime.getProperties");
    assert_eq!(asked["params"]["objectId"], "7");
    inspector.say(&json!({"id": asked["id"], "result": {"result": [1]}}));
    assert_eq!(block_on(answer), Ok(json!({"result": [1]})));

    session.go(&thread.key, Go::Resume);
    inspector.up_to("Debugger.resume");
    inspector.event("Debugger.resumed", json!({}));
    wait_for("the run", || {
        session.threads()[0].stop.is_none().then_some(())
    });
    inspector.event("Runtime.consoleAPICalled", json!({"type": "log"}));
    let said = block_on(heard.recv()).unwrap();
    assert_eq!(said.thread, thread.key);
    let nothing = console::What::Says(console::Level::Log, Vec::new());
    assert_eq!((said.message.what, said.message.place), (nothing, None));

    let unanswered = session.ask(&thread.key, "Runtime.evaluate", json!({}));
    inspector.event("NodeRuntime.waitingForDisconnect", json!({}));
    while inspector.hear().is_some() {}
    drop(inspector);
    wait_for("the end", || session.threads().is_empty().then_some(()));
    assert_eq!(block_on(unanswered), Err("the program has ended".into()));
    let later = session.ask(&thread.key, "Runtime.evaluate", json!({}));
    assert_eq!(block_on(later), Err("the program has ended".into()));
}

/// R7, R12: a second process has what the person wants by then; the end of the session lets every process go and removes
/// its folder.
#[test]
fn r7_the_end_of_a_session() {
    let (_place, folder, session, _heard) = started(wanted([]));
    let mut first = Inspector::announced(&folder, 1, "/work/a.js");
    first.up_to("Runtime.runIfWaitingForDebugger");
    session.want(wanted([breakpoint(1, "/work/a.js", 3)]));
    let pattern = |message: Value| message["params"]["urlRegex"].as_str().unwrap().to_owned();
    let of_the_first = pattern(first.up_to("Debugger.setBreakpointByUrl"));
    let mut second = Inspector::announced(&folder, 2, "/work/b.js");
    let of_the_second = pattern(second.up_to("Debugger.setBreakpointByUrl"));
    assert_eq!(of_the_first, of_the_second);
    let names: Vec<String> = session.threads().into_iter().map(|it| it.name).collect();
    assert_eq!(names, ["a.js", "b.js"]);

    session.end();
    assert!(session.threads().is_empty());
    while first.hear().is_some() {}
    while second.hear().is_some() {}
    wait_for("the folder to go", || (!folder.exists()).then_some(()));
}

/// R7: a process that tells of itself while the session ends does not wait for it for ever.
#[test]
fn r7_a_process_that_came_too_late_runs() {
    let (_place, folder, session, _heard) = started(wanted([]));
    // Nothing listens there: the session goes on without it.
    let nobody = json!({"url": "ws://127.0.0.1:1/x", "pid": 3, "program": ""});
    fs::write(folder.join("3.json"), nobody.to_string()).unwrap();
    fs::write(folder.join("4.json"), "{").unwrap();
    wait_for("the look", || {
        (!folder.join("4.json").exists()).then_some(())
    });
    assert!(session.threads().is_empty());

    let gone = folder.with_extension("gone");
    session.end();
    drop(session);
    wait_for("the folder to go", || {
        (!folder.exists() && !gone.exists()).then_some(())
    });
}

/// R7: the person writes over a breakpoint while the program runs: the process keeps the line it has, the next one gets
/// the new line.
#[test]
fn r7_a_process_runs_the_text_of_its_start() {
    let (_place, folder, session, heard) = started(wanted([breakpoint(1, "/work/a.js", 3)]));
    let start = |pid: u32| {
        let mut inspector = Inspector::announced(&folder, pid, "/work/a.js");
        inspector.up_to("Runtime.runIfWaitingForDebugger");
        inspector.event(
            "Debugger.scriptParsed",
            json!({"scriptId": "1", "url": "file:///work/a.js"}),
        );
        // The debugger has taken the script when it answers what comes after it.
        inspector.event("Runtime.consoleAPICalled", json!({"type": "log"}));
        block_on(heard.recv()).unwrap();
        inspector
    };
    let line = |message: Value| {
        message["params"]["location"]["lineNumber"]
            .as_u64()
            .unwrap()
    };
    let mut first = start(1);
    let conditional = |line: u32| Breakpoint {
        condition: Some("x".into()),
        ..breakpoint(1, "/work/a.js", line)
    };
    session.want(wanted([conditional(5)]));
    assert_eq!(line(first.up_to("Debugger.setBreakpoint")), 3);
    let mut second = start(2);
    session.want(wanted([breakpoint(1, "/work/a.js", 6)]));
    assert_eq!(line(first.up_to("Debugger.setBreakpoint")), 3);
    assert_eq!(line(second.up_to("Debugger.setBreakpoint")), 5);
}
