//! The tests of a plugin in the application (AG-11, AG-3, AG-4, UI-1, docs/decisions/0098): an agent records a plugin
//! with the methods of the control API, the file of the recording is its change and rolls back, and `plugins.test`
//! replays it against the current code of the plugin — run as the server runs the methods; a person runs the same
//! tests from Find Action and reads a notification; a recording a person stops is theirs.

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::recording;

use crate::recording::{
    COUNTING, call_method, notifications, recording_of, said, settle_until, start,
};

/// AG-11, AG-3, AG-4: an agent records `acme.counter`; `recording.stop` answers the change of the file, which
/// `changes.rollback` takes away. `plugins.test` passes against the same code and changes nothing — not the
/// repository of the configuration, not the plugin that runs —; against code changed on the disk it gives the
/// difference at its place; after the rollback the plugin has no recording.
#[gpui_kit::test]
fn ag11_ag3_ag4_an_agent_records_tests_and_rolls_back(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    call_method(
        &running,
        "recording.start",
        json!({ "plugin": "acme.counter", "name": "count" }),
    )
    .unwrap();
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted", |running| {
        notifications(running).contains(&"Counted 1".to_owned())
    });
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted twice", |running| {
        notifications(running).contains(&"Counted 2".to_owned())
    });
    let stopped = call_method(
        &running,
        "recording.stop",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap();
    let change = stopped["change"]
        .as_str()
        .expect("the change of the agent")
        .to_owned();
    let folder = profile.plugins().join("acme.counter");
    let file = recording::recording_file(&folder, "count");
    let listed = call_method(&running, "changes.list", json!({})).unwrap();
    let agent = listed["changes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            entry["id"]
                .as_str()
                .is_some_and(|id| change.starts_with(id) || id.starts_with(&change))
        })
        .unwrap_or_else(|| panic!("{change} in {listed}"))
        .clone();
    assert_eq!(agent["kind"], "agent", "{agent}");
    assert_eq!(agent["method"], "recording.stop", "{agent}");
    assert_eq!(
        agent["paths"],
        json!(["plugins/acme.counter/recordings/count.json"]),
        "exactly the file of the recording: {agent}"
    );
    // The same code passes; nothing changes.
    let reloads = running.app.plugins.statuses()[0].account.reloads;
    let tested = call_method(
        &running,
        "plugins.test",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap();
    assert_eq!(tested["passed"], true, "{tested}");
    assert_eq!(tested["code"], "draft", "{tested}");
    assert_eq!(tested["recordings"][0]["name"], "count", "{tested}");
    assert_eq!(tested["recordings"][0]["calls"], 3, "{tested}");
    assert_eq!(tested["recordings"][0]["replayed"], 3, "{tested}");
    assert_eq!(
        tested["recordings"][0]["differences"],
        json!([]),
        "{tested}"
    );
    assert_eq!(
        call_method(&running, "changes.list", json!({})).unwrap(),
        listed,
        "the tests changed nothing of the configuration"
    );
    assert_eq!(
        running.app.plugins.statuses()[0].account.reloads,
        reloads,
        "the plugin that runs was not reloaded"
    );
    // The history, not what is shown: an information hides by itself after 10 s of the clock of the test, which
    // the steps above move under load (docs/backlog.md).
    let counted = said(&running)
        .into_iter()
        .find(|text| text.starts_with("Counted "));
    assert_eq!(
        counted.as_deref(),
        Some("Counted 2"),
        "the plugin that runs was not called: {:?}",
        said(&running)
    );
    // Changed code: the difference with its place in the file.
    std::fs::write(
        folder.join("src/main.ts"),
        COUNTING.replace("count += 1;", "count += 10;"),
    )
    .unwrap();
    let tested = call_method(
        &running,
        "plugins.test",
        json!({ "plugin": "acme.counter", "recordings": ["count"] }),
    )
    .unwrap();
    assert_eq!(tested["passed"], false, "{tested}");
    let differences = tested["recordings"][0]["differences"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(differences.len(), 2, "{tested}");
    let first = &differences[0];
    assert_eq!(first["kind"], "other-arguments", "{first}");
    assert_eq!(
        (first["call"].clone(), first["host"].clone()),
        (json!(1), json!(0)),
        "{first}"
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let line = first["line"].as_u64().unwrap() as usize;
    assert!(
        text.lines()
            .nth(line - 1)
            .unwrap()
            .contains("\"value\":\"1\""),
        "{first}"
    );
    assert!(
        first["place"].as_str().unwrap().starts_with(&format!(
            "recordings/count.json:{line}: calls[1] command-handler.run acme.counter.go, host[0] notifications.show"
        )),
        "{first}"
    );
    assert_eq!(first["found"]["arguments"][0]["value"], "10", "{first}");
    // The rollback of the change of the agent takes the recording away.
    call_method(&running, "changes.rollback", json!({ "change": change })).unwrap();
    assert!(!file.exists(), "the file of the recording is rolled back");
    let error = call_method(
        &running,
        "plugins.test",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap_err();
    assert_eq!(error.code, "recording.none", "{error}");
}

/// AG-11, AG-4 (review B of stage 6, finding 10): a recording of behaviour the plugin no longer has is taken away by an
/// agent with its own tools — the file `recordings/<name>.json` deleted — and `changes.commit` with the plugin: the
/// commit names the file, `recording.list` and `plugins.test` no longer have it, and the rollback of the commit brings
/// it back. No method deletes a recording, and none is needed.
#[gpui_kit::test]
fn ag11_ag4_an_agent_deletes_a_recording_and_commits_it(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    for name in ["old", "new"] {
        call_method(
            &running,
            "recording.start",
            json!({ "plugin": "acme.counter", "name": name }),
        )
        .unwrap();
        running.execute("acme.counter.go", Vec::new());
        settle_until(&running, "counted", |running| {
            notifications(running)
                .iter()
                .any(|text| text.starts_with("Counted "))
        });
        call_method(
            &running,
            "recording.stop",
            json!({ "plugin": "acme.counter" }),
        )
        .unwrap();
    }
    let folder = profile.plugins().join("acme.counter");
    let old = recording::recording_file(&folder, "old");
    let kept = std::fs::read(&old).unwrap();
    std::fs::remove_file(&old).unwrap();
    let committed = call_method(
        &running,
        "changes.commit",
        json!({ "plugin": "acme.counter", "message": "the old behaviour is gone" }),
    )
    .unwrap();
    assert_eq!(
        committed["paths"],
        json!(["plugins/acme.counter/recordings/old.json"]),
        "{committed}"
    );
    let names = |running: &crate::support::Running| -> Vec<String> {
        let listed = call_method(
            running,
            "recording.list",
            json!({ "plugin": "acme.counter" }),
        )
        .unwrap();
        listed["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|recording| recording["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&running), ["new"]);
    let tested = call_method(
        &running,
        "plugins.test",
        json!({ "plugin": "acme.counter" }),
    )
    .unwrap();
    let replayed: Vec<&str> = tested["recordings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|replayed| replayed["name"].as_str().unwrap())
        .collect();
    assert_eq!(replayed, ["new"], "{tested}");
    let change = committed["change"].as_str().unwrap();
    call_method(&running, "changes.rollback", json!({ "change": change })).unwrap();
    assert_eq!(
        std::fs::read(&old).unwrap(),
        kept,
        "the rollback brings it back"
    );
    assert_eq!(names(&running), ["new", "old"]);
}

/// AG-11, UI-1: Run Plugin Tests of Find Action replays the recordings of the plugins of the project and a notification
/// says how many passed — and, when one does not, the place of the first difference; without recordings it says that.
#[gpui_kit::test]
fn ag11_ui1_a_person_runs_the_tests_of_the_plugins(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    running.execute("app.run-plugin-tests", Vec::new());
    let project = profile
        .project()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let none = format!(
        "No plugin of {project} has recordings to replay: record one with Record Plugin Calls"
    );
    settle_until(&running, "no recordings", |running| {
        notifications(running).contains(&none)
    });
    running.execute(
        "plugins.record",
        vec![Argument::new("plugin", "acme.counter")],
    );
    settle_until(&running, "recorded", |running| {
        recording_of(running).is_some()
    });
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted", |running| {
        notifications(running).contains(&"Counted 1".to_owned())
    });
    running.execute("plugins.stop-recording", Vec::new());
    settle_until(&running, "kept", |running| {
        recording_of(running).is_none()
            && !recording::list(&profile.plugins().join("acme.counter")).is_empty()
    });
    running.execute(
        "app.run-plugin-tests",
        vec![Argument::new("plugin", "acme.counter")],
    );
    let passed = "Plugin tests passed: Acme Counter 1 of 1".to_owned();
    settle_until(&running, "passed", |running| {
        notifications(running).contains(&passed)
    });
    std::fs::write(
        profile.plugins().join("acme.counter/src/main.ts"),
        COUNTING.replace("count += 1;", "count += 2;"),
    )
    .unwrap();
    running.execute("app.run-plugin-tests", Vec::new());
    settle_until(&running, "failed", |running| {
        notifications(running).iter().any(|text| {
            text.starts_with("Plugin tests failed: Acme Counter 0 of 1. The first difference: Acme Counter, recordings/")
                && text.contains("calls[1] command-handler.run acme.counter.go, host[0] notifications.show")
                && text.ends_with("the plugin calls notifications.show with other arguments")
        })
    });
}

/// AG-4: a recording a person stops is theirs: the repository takes it apart from the changes of agents, and an
/// agent's rollback does not take it away.
#[gpui_kit::test]
fn ag4_a_recording_a_person_stops_is_theirs(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    // The repository is made when the control API starts, before the person records; a list waits behind it.
    let paths = webcyclone_core::Paths::new(profile.plugins().parent().unwrap().to_owned());
    running.cx.borrow().update(|cx| {
        webcyclone_app::agent_changes::start(&paths, true, cx);
    });
    call_method(&running, "changes.list", json!({})).unwrap();
    running.execute(
        "plugins.record",
        vec![Argument::new("plugin", "acme.counter")],
    );
    settle_until(&running, "recorded", |running| {
        recording_of(running).is_some()
    });
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted", |running| {
        notifications(running).contains(&"Counted 1".to_owned())
    });
    running.execute("plugins.stop-recording", Vec::new());
    let folder = profile.plugins().join("acme.counter");
    settle_until(&running, "kept", |running| {
        recording_of(running).is_none() && !recording::list(&folder).is_empty()
    });
    let name = recording::list(&folder)[0].name.clone();
    let file = recording::recording_file(&folder, &name);
    let person = format!("plugins/acme.counter/recordings/{name}.json");
    // The agent edits a file of the plugin and commits the folder of the plugin: the recording of the person is not in
    // its change, but found before it.
    std::fs::write(folder.join("src/extra.ts"), "export const extra = 1;\n").unwrap();
    let committed = call_method(
        &running,
        "changes.commit",
        json!({ "plugin": "acme.counter", "message": "an extra module" }),
    )
    .unwrap();
    assert_eq!(
        committed["paths"],
        json!(["plugins/acme.counter/src/extra.ts"]),
        "{committed}"
    );
    assert_eq!(committed["found"], json!([person]), "{committed}");
    let listed = call_method(&running, "changes.list", json!({})).unwrap();
    let changes: Vec<Value> = listed["changes"].as_array().unwrap().clone();
    let of_person = changes
        .iter()
        .find(|change| {
            change["paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|path| *path == json!(person))
        })
        .unwrap_or_else(|| panic!("{person} in {listed}"));
    assert_eq!(of_person["kind"], "found", "{of_person}");
    // The agent rolls back what it did: the recording of the person stays.
    let change = committed["change"].as_str().unwrap();
    call_method(&running, "changes.rollback", json!({ "change": change })).unwrap();
    assert!(file.exists(), "the recording of the person stays");
    assert!(!folder.join("src/extra.ts").exists());
}

/// AG-11, AG-1: a recording the running application made — started and stopped through the socket of the control
/// API — replays through each face alike: the socket, `webcyclone ctl` and the bridge of MCP give the same answer,
/// that it passes, and after a change of the code the same difference at the same place. A replay changes nothing, so
/// the method may run three times.
#[gpui_kit::test]
fn ag11_ag1_a_recording_of_the_application_replays_through_the_three_faces(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx);
    let api = crate::control_calls::api(&profile, &running).with_threads();
    api.call(
        "recording.start",
        json!({ "plugin": "acme.counter", "name": "faces" }),
    )
    .unwrap();
    running.execute("acme.counter.go", Vec::new());
    settle_until(&running, "counted", |running| {
        notifications(running).contains(&"Counted 1".to_owned())
    });
    let stopped = api
        .call("recording.stop", json!({ "plugin": "acme.counter" }))
        .unwrap();
    assert!(stopped["change"].is_string(), "{stopped}");
    let tested = api
        .faces("plugins.test", json!({ "plugin": "acme.counter" }))
        .unwrap();
    assert_eq!(tested["passed"], true, "{tested}");
    assert_eq!(tested["recordings"][0]["name"], "faces", "{tested}");
    std::fs::write(
        profile.plugins().join("acme.counter/src/main.ts"),
        COUNTING.replace("count += 1;", "count += 3;"),
    )
    .unwrap();
    let tested = api
        .faces(
            "plugins.test",
            json!({ "plugin": "acme.counter", "recordings": ["faces"] }),
        )
        .unwrap();
    assert_eq!(tested["passed"], false, "{tested}");
    let first = &tested["recordings"][0]["differences"][0];
    assert_eq!(first["kind"], "other-arguments", "{tested}");
    assert_eq!(first["found"]["arguments"][0]["value"], "3", "{tested}");
    let refused = api
        .faces(
            "plugins.test",
            json!({ "plugin": "acme.counter", "recordings": ["none-such"] }),
        )
        .unwrap_err();
    assert_eq!(refused.code, "recording.not-found", "{refused:?}");
}
