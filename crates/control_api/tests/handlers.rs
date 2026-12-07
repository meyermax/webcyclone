//! AG-1, AR-4: how a handler is connected and what a call gives it: the typed input, who calls and through which
//! face, the project, the deadline and the cancellation; a long method answers later without holding a thread.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use futures_lite::future::block_on;
use serde_json::json;
use webcyclone_control_api::{
    Agent, Call, Face, Handlers, Pending, Run, Snapshot, app, plugins, project, table,
};
use webcyclone_core::ErrorCode;

/// What the main thread owns in these tests.
#[derive(Default)]
struct Main {
    asked: Vec<String>,
}

fn call(project: Option<&str>) -> (Call, webcyclone_control_api::Cancel) {
    let agent = Agent::new("claude-code").expect("a name");
    let deadline = Instant::now() + Duration::from_secs(2);
    Call::new(agent, Face::Mcp, project.map(PathBuf::from), deadline)
}

fn log_handlers() -> Handlers<Main> {
    let mut handlers = Handlers::new();
    handlers.main::<plugins::PluginsLog>(|main: &mut Main, call, input| {
        main.asked.push(format!(
            "{} via {:?} in {:?}: {} {:?}",
            call.agent(),
            call.face(),
            call.project(),
            input.plugin,
            input.count
        ));
        Ok(plugins::PluginsLogAnswer {
            plugin: input.plugin,
            lines: vec![plugins::LogLine {
                level: plugins::Level::Info,
                text: "hello".to_owned(),
            }],
        })
    });
    handlers
}

#[test]
fn ag1_a_handler_gets_its_typed_input_and_the_answer_is_written_where_it_is_sent() {
    let handlers = log_handlers();
    let handler = handlers.get("plugins.log").expect("a handler");
    let input = (handler.read)(json!({"plugin": "acme.hello", "count": 3})).expect("it reads");
    let Run::Main(run) = &handler.run else {
        panic!("plugins.log runs on the main thread")
    };
    let mut main = Main::default();
    let (call, _cancel) = call(Some("/p"));
    let answer = run(&mut main, &call, input).expect("it answers");
    assert_eq!(
        main.asked,
        ["claude-code via Mcp in Some(\"/p\"): acme.hello Some(3)"]
    );
    assert_eq!(
        answer.into_value().expect("it serializes"),
        json!({"plugin": "acme.hello", "lines": [{"level": "info", "text": "hello"}]})
    );
    let error = (handler.read)(json!({"plugin": "acme.hello", "lines": 3}))
        .err()
        .expect("an unknown field is refused");
    assert_eq!(error.code, "control.invalid-params");
    assert!(handlers.get("plugins.list").is_none());
    let answering: Vec<&str> = handlers.methods().map(|method| method.name).collect();
    assert_eq!(answering, ["plugins.log"]);
}

#[test]
#[should_panic(expected = "the handler of plugins.log runs as Long, the table says Main")]
fn ag1_a_handler_that_runs_elsewhere_than_its_row_says_is_refused() {
    let mut handlers: Handlers<Main> = Handlers::new();
    handlers.long::<plugins::PluginsLog>(|_, _, _| {
        Pending::ready(Err(ErrorCode::CallBusy.error("", "", "", "")))
    });
}

#[test]
#[should_panic(expected = "plugins.log has two handlers")]
fn ag1_a_method_has_one_handler() {
    let mut handlers = log_handlers();
    handlers.main::<plugins::PluginsLog>(|_, _, _| Err(ErrorCode::CallBusy.error("", "", "", "")));
}

/// A long method starts on the main thread, returns at once, and its task answers later; the task sees the
/// cancellation of its call and starts nothing after it.
#[test]
fn ar4_a_long_method_answers_later_and_sees_its_cancellation() {
    let mut handlers: Handlers<Main> = Handlers::new();
    let (sender, receiver) =
        std::sync::mpsc::channel::<(Call, webcyclone_control_api::Reply<plugins::PluginAnswer>)>();
    let sender = std::sync::Mutex::new(sender);
    handlers.long::<plugins::PluginsReload>(move |main: &mut Main, call, input| {
        main.asked.push(input.plugin);
        let (reply, pending) = Pending::reply();
        sender
            .lock()
            .expect("the sender")
            .send((call, reply))
            .expect("the task");
        pending
    });
    let handler = handlers.get("plugins.reload").expect("a handler");
    let Run::Long(run) = &handler.run else {
        panic!("plugins.reload is long")
    };
    let mut main = Main::default();
    let (given, cancel) = call(Some("/p"));
    let input = (handler.read)(json!({"plugin": "acme.hello"})).expect("it reads");
    let pending = run(&mut main, given, input);
    assert_eq!(main.asked, ["acme.hello"]);

    let (task_call, reply) = receiver.recv().expect("the task got the call");
    assert!(task_call.may_start());
    cancel.cancel();
    assert!(task_call.is_cancelled());
    assert!(
        !task_call.may_start(),
        "nothing starts after a cancellation"
    );
    block_on(task_call.cancelled());
    reply.send(Err(ErrorCode::ControlCancelled.error(
        "method plugins.reload",
        "cancelled",
        "-",
        "-",
    )));
    let error = block_on(pending).err().expect("the answer of the task");
    assert_eq!(error.code, "control.cancelled");

    // A task that drops its reply without an answer is a mistake that says so, not a call that never ends.
    let (given, _cancel) = call(Some("/p"));
    let input = (handler.read)(json!({"plugin": "acme.hello"})).expect("it reads");
    let pending = run(&mut main, given, input);
    drop(receiver.recv().expect("the task got the call"));
    let error = block_on(pending).err().expect("no answer");
    assert_eq!(error.code, "control.internal");
}

#[test]
fn ar4_a_call_past_its_deadline_starts_nothing() {
    let agent = Agent::new("claude-code").expect("a name");
    let (late, _cancel) = Call::new(agent, Face::Ctl, None, Instant::now());
    assert!(!late.may_start());
    assert_eq!(late.remaining(), Duration::ZERO);
    // Dropping what cancels is cancelling: a server that forgets a call does not leave its work running.
    let (call, cancel) = call(None);
    drop(cancel);
    assert!(call.is_cancelled());
}

#[test]
fn ag1_a_snapshot_method_answers_from_what_the_main_thread_said() {
    let mut handlers: Handlers<Main> = Handlers::new();
    handlers.snapshot::<app::AppInfo>(|snapshot: &Snapshot, _, _| {
        Ok(app::AppInfoAnswer {
            pid: 1,
            version: "0.1.0".to_owned(),
            api_version: webcyclone_control_api::API_VERSION.to_owned(),
            contract_version: "0.4.0".to_owned(),
            safe_mode: snapshot.safe_mode,
            projects: snapshot
                .projects
                .iter()
                .map(|root| root.display().to_string())
                .collect(),
            trusted: Vec::new(),
        })
    });
    let handler = handlers.get("app.info").expect("a handler");
    let Run::Snapshot(run) = &handler.run else {
        panic!("app.info runs from a snapshot")
    };
    let snapshot = Snapshot {
        projects: vec![PathBuf::from("/p")],
        trusted: Vec::new(),
        safe_mode: true,
    };
    let (given, _cancel) = call(None);
    let input = (handler.read)(json!({})).expect("it reads");
    let answer = run(&snapshot, &given, input)
        .expect("it answers")
        .into_value()
        .expect("JSON");
    assert_eq!(answer["projects"], json!(["/p"]));
    assert_eq!(answer["safe_mode"], true);
    assert_eq!(
        table::find("app.info").map(|method| method.runs),
        Some(webcyclone_control_api::Runs::Snapshot)
    );
}

/// The name of the agent is shown to the person: one line of printable characters (`core::shown`).
#[test]
fn ag1_an_agent_is_named_by_one_printable_line() {
    assert_eq!(
        Agent::new("claude-code").map(|agent| agent.to_string()),
        Ok("claude-code".to_owned())
    );
    assert!(Agent::new("Claude Code 2.1").is_ok());
    for (name, said) in [
        ("", "it is empty"),
        ("two\nlines", "U+000A"),
        ("hidden\u{200B}", "U+200B"),
        ("\u{301}mark", "a mark"),
    ] {
        let error = Agent::new(name).expect_err(name);
        assert_eq!(error.code, "control.invalid-agent");
        assert!(error.message.contains(said), "{name:?}: {}", error.message);
    }
    let long = "a".repeat(65);
    assert!(
        Agent::new(&long)
            .unwrap_err()
            .message
            .contains("longer than 64")
    );
    assert!(Agent::new(&"a".repeat(64)).is_ok());
}

#[test]
fn ag1_a_call_of_a_project_finds_its_project() {
    let open = [PathBuf::from("/a/shop"), PathBuf::from("/b/blog")];
    assert_eq!(
        project::resolve(Some("/b/blog"), &open),
        Ok(PathBuf::from("/b/blog"))
    );
    assert_eq!(
        project::resolve(Some("/b/blog/"), &open),
        Ok(PathBuf::from("/b/blog"))
    );
    let error = project::resolve(Some("/c"), &open).unwrap_err();
    assert_eq!(error.code, "project.not-open");
    assert!(
        error.message.contains("/a/shop, /b/blog"),
        "{}",
        error.message
    );
    let error = match project::resolve(None, &open) {
        Ok(root) => panic!("two projects are open, none is named, and {root:?} was taken"),
        Err(error) => error,
    };
    assert_eq!(error.code, "project.ambiguous");
    assert_eq!(
        project::resolve(None, &open[..1]),
        Ok(PathBuf::from("/a/shop"))
    );
    let error = project::resolve(None, &[]).unwrap_err();
    assert_eq!(error.code, "project.not-open");
    assert!(
        error.message.contains("no project is open"),
        "{}",
        error.message
    );
}
