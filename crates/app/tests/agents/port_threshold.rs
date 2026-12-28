//! AG-17 (stage 6, step 8, docs/decisions/0128): the application suggests a port to Rust for a third-party plugin whose
//! own code was busy — its busiest ten seconds reached the threshold of the setting `plugins.port-threshold` — and the
//! window Plugins and `plugins.list` say the same. Real folders of plugins with TypeScript and the service `plugins` of
//! the application; the person and an agent change the setting while the plugins run.

use std::{collections::BTreeMap, path::Path, rc::Rc};

use serde_json::json;
use webcyclone_builtin_plugins::{Action, PORT_THRESHOLD, TOGGLE};
use webcyclone_core::{SettingsLayer, api::commands::Argument};
use webcyclone_plugin_host::lifecycle::PluginState;

use crate::agents::{
    control_actions::{settle_until, wait},
    faces::Faces,
    support::{Profile, Running},
};

/// What the window says in the status of a suggested plugin.
const SUGGESTED: &str = "a port to Rust would make it faster";

/// A command whose code runs for 300 ms.
const SPINNING: &str = "import type { Plugin } from \"webcyclone:plugin\";\n\
                        export default { commandHandler: { run(): void {\n  \
                        const until = Date.now() + 300;\n  while (Date.now() < until) {}\n\
                        } } } satisfies Plugin;\n";

/// A command that waits 700 ms for a service: its own code runs a moment.
const WAITING: &str = "import { background, type Plugin } from \"webcyclone:plugin\";\n\
                       export default { commandHandler: { async run(): Promise<void> {\n  \
                       await background.sleep(700);\n} } } satisfies Plugin;\n";

/// A command whose code runs for `ms` milliseconds and that then waits for a service longer than any test.
fn endless(ms: u32) -> String {
    format!(
        "import {{ background, type Plugin }} from \"webcyclone:plugin\";\n\
         export default {{ commandHandler: {{ async run(): Promise<void> {{\n  \
         const until = Date.now() + {ms};\n  while (Date.now() < until) {{}}\n  \
         await background.sleep(3_600_000);\n}} }} }} satisfies Plugin;\n"
    )
}

/// A command that writes a line with `console`.
const WRITING: &str = "import type { Plugin } from \"webcyclone:plugin\";\nlet count = 0;\n\
                       export default { commandHandler: { run(): void {\n  count += 1;\n  \
                       console.log(`call ${count}`);\n} } } satisfies Plugin;\n";

/// `<folder>/<id>` with the command `<id>.go` and `main` as `src/main.ts`.
fn write_plugin(folder: &Path, id: &str, main: &str) {
    let plugin = folder.join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.2.0\"\napi-version = \"0.4.0\"\nimplementation = \"ts\"\n\
         \n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
    );
    std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    let name = id.trim_start_matches("acme.");
    let strings = format!("name = \"Acme {name}\"\ngo = \"Go {name}\"\n");
    std::fs::write(plugin.join("strings/en.toml"), strings).unwrap();
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// The program with the plugins `write` puts into the folder of the global plugins.
fn start(write: impl FnOnce(&Path)) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    write(&profile.plugins());
    let running = profile.start();
    (profile, running)
}

fn state(running: &Running, id: &str) -> Option<PluginState> {
    let statuses = running.app.plugins.statuses().into_iter();
    statuses
        .filter(|status| status.id == id)
        .map(|status| status.state)
        .next_back()
}

fn plugin(id: &str) -> Vec<Argument> {
    vec![Argument::new("plugin", id)]
}

/// The calls of a plugin that ended.
fn calls(running: &Running, id: &str) -> u64 {
    let statuses = running.app.plugins.statuses().into_iter();
    statuses
        .filter(|status| status.id == id)
        .map(|status| status.account.calls)
        .sum()
}

/// The threshold as the person sets it: the window Settings writes with the service of the settings.
fn set_by_person(running: &Running, milliseconds: i64) {
    let set = running
        .app
        .settings
        .set(SettingsLayer::User, PORT_THRESHOLD, milliseconds)
        .unwrap();
    wait(running, set).unwrap();
}

/// The state of the port of each plugin as `plugins.list` says it; every built-in one says `none`. By the socket: the
/// accounts change from one face to the next.
fn listed(faces: &Faces) -> BTreeMap<String, String> {
    let answer = faces.api.call("plugins.list", json!({})).unwrap();
    let plugins = answer["plugins"].as_array().unwrap();
    let mut ports = BTreeMap::new();
    for plugin in plugins {
        let port = plugin["port"]["state"].as_str().unwrap().to_owned();
        if plugin["origin"] == json!("built-in") {
            assert_eq!(port, "none", "{plugin}");
            continue;
        }
        ports.insert(plugin["id"].as_str().unwrap().to_owned(), port);
    }
    ports
}

/// What `plugins.list` says, after the window says the same: a row says the suggestion exactly when the list does.
fn said(running: &Running, faces: &Faces) -> BTreeMap<String, String> {
    let ports = listed(faces);
    for (id, port) in &ports {
        let row = running.plugin_row(id).unwrap_or_default();
        assert_eq!(
            row.contains(SUGGESTED),
            port == "suggested",
            "{id}: the window says {row:?}, the list {port}"
        );
    }
    ports
}

fn ports(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    let pairs = pairs
        .iter()
        .map(|(id, port)| ((*id).to_owned(), (*port).to_owned()));
    pairs.collect()
}

fn row_says(running: &Running, id: &str, what: &str) -> bool {
    running.plugin_row(id).is_some_and(|row| row.contains(what))
}

/// AG-17: a plugin whose own code ran 300 ms is not suggested at the default threshold of 500 ms; the person lowers it
/// and the running plugin is suggested at once, by the window and `plugins.list` alike — not the one whose time is a wait
/// for a service, not one with a port begun, no built-in one. An agent changes the setting too, and two more loops a
/// moment apart reach the default without a restart; frozen, the plugin stays suggested, and a port begun ends it.
#[test]
fn ag17_a_plugin_whose_own_code_is_busy_is_suggested_by_the_window_and_the_list_alike() {
    const IDS: [&str; 4] = ["acme.light", "acme.ported", "acme.spin", "acme.wait"];
    let (profile, running) = start(|folder| {
        write_plugin(folder, "acme.spin", SPINNING);
        write_plugin(folder, "acme.wait", WAITING);
        write_plugin(folder, "acme.light", WRITING);
        write_plugin(folder, "acme.ported", SPINNING);
        let sources = folder.join("acme.ported/rust/src");
        std::fs::create_dir_all(&sources).unwrap();
        std::fs::write(sources.join("lib.rs"), "// the port\n").unwrap();
    });
    let running = &running;
    settle_until(running, "registered", |running| {
        IDS.iter()
            .all(|id| state(running, id) == Some(PluginState::Registered))
    });
    running.execute(TOGGLE, Vec::new());
    for id in IDS {
        running.execute(&format!("{id}.go"), Vec::new());
    }
    settle_until(running, "the calls ended, the rows show them", |running| {
        IDS.iter()
            .all(|id| calls(running, id) == 1 && row_says(running, id, ", 1, 0,"))
    });
    let faces = Faces::start(&profile, running);
    let none = ports(&[
        ("acme.light", "none"),
        ("acme.ported", "project"),
        ("acme.spin", "none"),
        ("acme.wait", "none"),
    ]);
    assert_eq!(running.setting(PORT_THRESHOLD), 500.into(), "the default");
    assert_eq!(said(running, &faces), none, "300 ms are below 500 ms");

    // Half of what the loop took: of its 300 ms a busy machine gives it less than the whole of a processor.
    let statuses = running.app.plugins.statuses().into_iter();
    let mut spun = statuses.filter(|status| status.id == "acme.spin");
    let spun = spun.next().expect("the plugin").account.busiest_code_time;
    set_by_person(running, spun.as_millis() as i64 / 2);
    settle_until(running, "suggested by the person's threshold", |running| {
        row_says(running, "acme.spin", SUGGESTED)
    });
    assert_eq!(
        said(running, &faces),
        ports(&[
            ("acme.light", "none"),
            ("acme.ported", "project"),
            ("acme.spin", "suggested"),
            ("acme.wait", "none"),
        ]),
        "the call of acme.wait took 700 ms, its code a moment"
    );

    let changed = faces
        .api
        .call("settings.set", json!({"key": PORT_THRESHOLD, "value": 0}));
    assert!(changed.is_ok(), "an agent changes it: {changed:?}");
    settle_until(running, "none suggested", |running| {
        running
            .plugin_row("acme.spin")
            .is_some_and(|row| row.contains("Running") && !row.contains(SUGGESTED))
    });
    assert_eq!(said(running, &faces), none, "0 suggests none");
    let reset = faces
        .api
        .call("settings.reset", json!({"key": PORT_THRESHOLD}));
    assert!(reset.is_ok(), "{reset:?}");
    settle_until(running, "the default again", |running| {
        running.setting(PORT_THRESHOLD) == 500.into()
    });
    assert_eq!(said(running, &faces), none);

    // Two more loops a moment apart: 600 ms within ten seconds.
    running.execute("acme.spin.go", Vec::new());
    running.execute("acme.spin.go", Vec::new());
    settle_until(running, "suggested at the default", |running| {
        calls(running, "acme.spin") == 3 && row_says(running, "acme.spin", SUGGESTED)
    });
    assert_eq!(listed(&faces)["acme.spin"], "suggested");

    running.execute(Action::Freeze.command(), plugin("acme.spin"));
    settle_until(running, "frozen, still suggested", |running| {
        row_says(running, "acme.spin", "Frozen: runs from its snapshot")
            && row_says(running, "acme.spin", SUGGESTED)
    });
    assert_eq!(listed(&faces)["acme.spin"], "suggested");
    // The answer of an action says the plugin as the list does.
    let reload = json!({"plugin": "acme.spin"});
    let reloaded = faces.api.call("plugins.reload", reload.clone()).unwrap();
    assert_eq!(
        reloaded["plugin"]["port"],
        json!({"state": "suggested"}),
        "{reloaded}"
    );

    let sources = profile.plugins().join("acme.spin/rust/src");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::write(sources.join("lib.rs"), "// the port\n").unwrap();
    // The tests of the application do not watch the disk: Reload reads the folder again.
    let reloaded = faces.api.call("plugins.reload", reload).unwrap();
    assert_eq!(
        reloaded["plugin"]["port"],
        json!({"state": "project"}),
        "{reloaded}"
    );
    settle_until(running, "a port begun", |running| {
        row_says(running, "acme.spin", "its port to Rust is begun")
    });
    assert_eq!(said(running, &faces)["acme.spin"], "project");
}

/// AG-17: a plugin that reaches the threshold in a call that has not ended — a long command, a background task — is
/// marked in the window while the call goes on, at the default threshold and at the one the person set later. Which
/// signal raises the mark here is not told apart: the calls of the built-in plugins end while the clock of the test
/// goes on. The signal of the host is the subject of `lifecycle port::ag17_the_statuses_tell_…` of the host and of
/// `plugins_service::tests::ag17_a_change_of_the_threshold_…`.
#[test]
fn ag17_the_window_marks_a_plugin_that_reaches_the_threshold_in_a_call_that_has_not_ended() {
    let (profile, running) = start(|folder| {
        write_plugin(folder, "acme.endless", &endless(600));
        write_plugin(folder, "acme.later", &endless(300));
    });
    let running = &running;
    settle_until(running, "registered", |running| {
        ["acme.endless", "acme.later"]
            .iter()
            .all(|id| state(running, id) == Some(PluginState::Registered))
    });
    running.execute(TOGGLE, Vec::new());
    settle_until(running, "the rows", |running| {
        row_says(running, "acme.endless", "Sleeping") && row_says(running, "acme.later", "Sleeping")
    });
    running.execute("acme.endless.go", Vec::new());
    settle_until(running, "suggested at the default", |running| {
        row_says(running, "acme.endless", SUGGESTED)
    });
    assert_eq!(calls(running, "acme.endless"), 0, "the call has not ended");

    set_by_person(running, 250);
    running.execute("acme.later.go", Vec::new());
    settle_until(running, "suggested at the person's threshold", |running| {
        row_says(running, "acme.later", SUGGESTED)
    });
    assert_eq!(calls(running, "acme.later"), 0, "the call has not ended");
    let faces = Faces::start(&profile, running);
    let listed = listed(&faces);
    assert_eq!(
        (
            listed["acme.endless"].as_str(),
            listed["acme.later"].as_str()
        ),
        ("suggested", "suggested")
    );
}
