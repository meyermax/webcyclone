//! The recording of the calls of a plugin in the application (AG-9, AG-1, UI-1, docs/decisions/0095): a person
//! records a plugin from Find Action and the window Plugins and sees it; an agent records it with the methods of the
//! control API, run as the server runs them. Real folders of third-party plugins with TypeScript; their code runs on
//! the threads of the host, so these tests let the executor wait for them and look again until it is done.

use std::{future::Future as _, path::PathBuf, time::Duration};

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_control_api::{Agent, Call, Face, handler::Run};
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::{lifecycle::PluginState, recording};

use crate::support::{Profile, Running};

/// The engine and the converter compiled once for the tests of a run.
pub(crate) fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

pub(crate) const COUNTING: &str = "import { notifications, type Plugin } from \"webcyclone:plugin\";\nlet count = 0;\n\
    export default { commandHandler: { run(): void {\n  count += 1;\n  \
    notifications.show(\"acme.counter.counted\", [{ name: \"count\", value: String(count) }]);\n} } } \
    satisfies Plugin;\n";

pub(crate) fn start(cx: &mut TestAppContext) -> (std::rc::Rc<Profile>, Running) {
    let profile = Profile::new();
    let plugin = profile.plugins().join("acme.counter");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = "id = \"acme.counter\"\nname-key = \"name\"\nversion = \"0.2.0\"\napi-version = \"0.4.0\"\n\
                    implementation = \"ts\"\n\n[[command]]\nid = \"acme.counter.go\"\ntitle-key = \"go\"\n\n\
                    [[notification]]\nid = \"acme.counter.counted\"\nseverity = \"information\"\n\
                    text-key = \"counted\"\n";
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Acme Counter\"\ngo = \"Count\"\ncounted = \"Counted %{count}\"\n",
    )
    .unwrap();
    std::fs::write(plugin.join("src/main.ts"), COUNTING).unwrap();
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    settle_until(&running, "the plugin is registered", |running| {
        let statuses = running.app.plugins.statuses();
        statuses
            .iter()
            .any(|status| status.id == "acme.counter" && status.state == PluginState::Registered)
    });
    (profile, running)
}

pub(crate) fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..2000 {
        if done(running) {
            return;
        }
        running
            .cx
            .borrow()
            .executor()
            .advance_clock(Duration::from_millis(100));
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not done in time: {what}; statuses {:?}",
        running.app.plugins.statuses()
    );
}

pub(crate) fn notifications(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.shown("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

/// What the notifications said, also the ones that hid by themselves since, the latest first.
pub(crate) fn said(running: &Running) -> Vec<String> {
    let said = running.app.services.notifications.history("en").into_iter();
    said.map(|shown| shown.text).collect()
}

pub(crate) fn recording_of(running: &Running) -> Option<String> {
    let statuses = running.app.plugins.statuses().into_iter();
    statuses
        .filter(|status| status.id == "acme.counter")
        .find_map(|status| status.recording)
}

/// AG-9, UI-1: Record Plugin Calls of Find Action records the plugin; while it is recorded the window says so with
/// a notification that names the plugin and the project and says that an agent reads what it keeps; Stop of the
/// notification stops it, and a notification names its file.
#[gpui_kit::test]
fn ag9_ui1_a_person_records_a_plugin_and_sees_it(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.execute(
        "plugins.record",
        vec![Argument::new("plugin", "acme.counter")],
    );
    settle_until(&running, "recorded", |running| {
        recording_of(running).is_some()
    });
    let project = profile
        .project()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let told = format!(
        "Recording Acme Counter: what it reads from {project} is kept in its folder, where an agent can read it"
    );
    settle_until(&running, "told", |running| {
        notifications(running).contains(&told)
    });
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted", |running| {
        notifications(running).contains(&"Counted 1".to_owned())
    });
    // The button of the notification runs Stop Recording Plugin Calls without a plugin: the one recorded.
    running.execute("plugins.stop-recording", Vec::new());
    let folder = profile.plugins().join("acme.counter");
    // The mark of the window goes when the recording ends; its file is written on a thread of its own a moment later.
    settle_until(&running, "kept", |running| {
        recording_of(running).is_none() && !recording::list(&folder).is_empty()
    });
    let kept = recording::list(&folder);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let file = recording::recording_file(&folder, &kept[0].name);
    let said = format!(
        "Acme Counter: the recording {} is kept in {}",
        kept[0].name,
        file.display()
    );
    settle_until(&running, "the file is named", |running| {
        notifications(running).contains(&said)
    });
    assert!(
        !notifications(&running).contains(&told),
        "{:?}",
        notifications(&running)
    );
    let recorded: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let calls: Vec<&str> = recorded["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["call"].as_str().unwrap())
        .collect();
    assert_eq!(calls, ["activate", "command-handler.run"]);
}

/// The answer of the method `name` with these parameters, run as the server of the control API runs it.
pub(crate) fn call_method(
    running: &Running,
    name: &str,
    params: Value,
) -> Result<Value, webcyclone_core::api::errors::ApiError> {
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers
        .get(name)
        .unwrap_or_else(|| panic!("{name} answers"));
    let input = (handler.read)(params)?;
    let agent = Agent::new("a test").unwrap();
    let project = (name != "recording.list").then(|| running.project().to_owned());
    let (call, _cancel) = Call::new(
        agent,
        Face::Ctl,
        project,
        std::time::Instant::now() + Duration::from_secs(60),
    );
    let Run::Long(run) = &handler.run else {
        panic!("{name} runs long");
    };
    let mut pending = running.cx.borrow_mut().update(|cx| run(cx, call, input));
    for _ in 0..2000 {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        if let std::task::Poll::Ready(answer) = std::pin::Pin::new(&mut pending).poll(&mut context)
        {
            return answer.and_then(|answer| answer.into_value());
        }
        running
            .cx
            .borrow()
            .executor()
            .advance_clock(Duration::from_millis(100));
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{name} did not answer");
}

/// AG-9, AG-1: an agent records a global plugin with `recording.start`, sees the recording being made with
/// `recording.list`, keeps it with `recording.stop`; a built-in plugin, an unknown one, a name that is not one of a
/// file and a second start are refused with what to do.
#[gpui_kit::test]
fn ag9_ag1_an_agent_records_a_plugin_with_the_methods(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let started = call_method(
        &running,
        "recording.start",
        json!({ "plugin": "acme.counter", "name": "by-agent" }),
    );
    assert_eq!(
        started.unwrap(),
        json!({ "plugin": "acme.counter", "recording": "by-agent" })
    );
    let again = call_method(
        &running,
        "recording.start",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap_err();
    assert_eq!(again.code, "recording.already-on");
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted", |running| {
        notifications(running).contains(&"Counted 1".to_owned())
    });
    let listed = call_method(
        &running,
        "recording.list",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap();
    assert_eq!(listed["recordings"][0]["name"], "by-agent");
    assert!(listed["recordings"][0].get("ended").is_none(), "{listed}");
    let stopped = call_method(
        &running,
        "recording.stop",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap();
    assert_eq!(stopped["recording"]["name"], "by-agent");
    assert_eq!(stopped["recording"]["calls"], 2);
    let file = recording::recording_file(&profile.plugins().join("acme.counter"), "by-agent");
    assert_eq!(
        stopped["recording"]["bytes"],
        std::fs::metadata(&file).unwrap().len()
    );
    let listed = call_method(
        &running,
        "recording.list",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap();
    assert!(listed["recordings"][0]["ended"].is_string(), "{listed}");
    let error = call_method(
        &running,
        "recording.stop",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap_err();
    assert_eq!(error.code, "recording.not-on");
    for (params, code) in [
        (json!({ "plugin": "plugins" }), "plugin.built-in"),
        (json!({ "plugin": "acme.unknown" }), "plugin.not-found"),
        (
            json!({ "plugin": "acme.counter", "name": "../outside" }),
            "recording.invalid-name",
        ),
        (
            json!({ "plugin": "acme.counter", "name": "by-agent" }),
            "recording.exists",
        ),
    ] {
        let error = call_method(&running, "recording.start", params.clone()).unwrap_err();
        assert_eq!(error.code, code, "{params}: {error}");
    }
}
