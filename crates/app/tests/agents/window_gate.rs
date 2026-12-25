//! The gate of the first frame (PL-3) as an agent meets it (review B of stage 5, finding A1, docs/decisions/0104): no
//! code of a third-party plugin runs before the first frame of the window of its project; `plugins.list` says that a
//! plugin waits for the window. That a call refused meanwhile names the window and not the limit of a handler is the
//! subject of `crates/plugin_host/tests/lifecycle/window.rs`: the window on Rune opens the gate sooner than such a call
//! gives up.

use std::{cell::Cell, path::Path, time::Instant};

use serde_json::{Value, json};
use webcyclone_ui::window::UNSEEN_AFTER;

use crate::agents::{
    control_actions::{call, write},
    support::{Profile, Running},
};

/// A global plugin with one command that logs.
fn plugin(config: &Path, id: &str) {
    let folder = config.join("plugins").join(id);
    write(
        &folder.join("plugin.toml"),
        &format!(
            "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\nimplementation = \
             \"ts\"\nmain = \"src/main.ts\"\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
        ),
    );
    write(
        &folder.join("strings/en.toml"),
        "name = \"Gate\"\ngo = \"Gate: Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run() { console.log(\"went\"); } } } satisfies Plugin;\n",
    );
}

fn state_of(running: &Running, id: &str) -> Value {
    let listed = call(running, "plugins.list", json!({})).unwrap();
    let plugins = listed["plugins"].as_array().unwrap().iter();
    let found = plugins
        .into_iter()
        .find(|plugin| plugin["id"] == id)
        .unwrap_or_else(|| panic!("{id} in {listed}"));
    found["state"].clone()
}

/// PL-3, AG-6 (review B of stage 5, A1(б), docs/decisions/0104): a window the screen does not show — covered, on
/// another Space, the display asleep — gets no frame at all, and its plugins run a second after it is hidden, not
/// before: the command of a plugin that the agent runs runs though no frame was drawn.
#[test]
fn pl3_ag6_a_window_the_screen_does_not_show_lets_its_plugins_run_a_second_after() {
    let profile = Profile::new();
    plugin(&profile.config(), "acme.unseen");
    let running = profile.start_and_look(profile.startup());
    let hidden = Instant::now();
    running.show(false);
    running.until("acme.unseen registered", |running| {
        running.app.registry.plugin("acme.unseen").is_some()
    });
    let waited = Cell::new(false);
    running.until("its plugins may run", |running| {
        let state = state_of(running, "acme.unseen");
        let waits = state == json!("waits-for-window");
        assert!(
            waits || hidden.elapsed() >= UNSEEN_AFTER,
            "{state} before the second is over"
        );
        waited.set(waited.get() || waits);
        !waits
    });
    assert!(waited.get(), "it waited for the window first");
    assert_eq!(state_of(&running, "acme.unseen"), json!("sleeping"));
    call(
        &running,
        "commands.execute",
        json!({"command": "acme.unseen.go"}),
    )
    .expect("its code runs without a frame");
    let log = call(&running, "plugins.log", json!({"plugin": "acme.unseen"})).unwrap();
    assert_eq!(log["lines"][0]["text"], json!("went"), "{log}");
}
