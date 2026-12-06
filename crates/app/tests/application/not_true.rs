//! AG-6, PL-18 (review B of stage 5, finding B3, docs/decisions/0104): the card that tells the person an error of a
//! version of a plugin goes when a later version loads without it, and keeps what is still true of another plugin;
//! `plugins.list` says the same as the card.

use std::path::Path;

use gpui_kit::TestAppContext;
use serde_json::{Value, json};

use crate::{
    control_actions::{call, settle_until, start, write},
    support::Running,
};

const WORKS: &str = "import type { Plugin } from \"webcyclone:plugin\";\n\
                     export default { commandHandler: { run() { console.log(\"went\"); } } } satisfies Plugin;\n";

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
        "name = \"Shaky\"\ngo = \"Shaky: Go\"\n",
    );
    write(&folder.join("src/main.ts"), WORKS);
}

/// A source that does not convert, its error on the line after `lines` empty ones.
fn broken(lines: usize) -> String {
    format!(
        "{}export default {{\n  commandHandler: {{ run(: void {{}} }},\n}};\n",
        "\n".repeat(lines)
    )
}

/// The plugin as `plugins.list` gives it.
fn listed(running: &Running, id: &str) -> Value {
    let listed = call(running, "plugins.list", json!({})).unwrap();
    let plugins = listed["plugins"].as_array().unwrap().iter();
    plugins
        .into_iter()
        .find(|plugin| plugin["id"] == id)
        .unwrap()
        .clone()
}

/// Saves the source of the plugin and reloads it, as an agent does, until `plugins.list` says what the new files
/// are; its problems and its error then. (The answer of `plugins.reload` of a plugin that failed before may come
/// before the new files are read: a known race the recipes go around.)
fn save(running: &Running, config: &Path, id: &str, text: &str) -> Value {
    let before = listed(running, id);
    write(&config.join("plugins").join(id).join("src/main.ts"), text);
    call(running, "plugins.reload", json!({"plugin": id})).unwrap();
    let works = text == WORKS;
    settle_until(running, "the new version", |running| {
        let now = listed(running, id);
        match works {
            true => now["state"] == "running" && now["problems"] == json!([]),
            false => now["error"] != before["error"] && now["state"] == "failed",
        }
    });
    let now = listed(running, id);
    json!({"problems": now["problems"], "error": now["error"]})
}

/// What the card says, once a card that goes has faded.
fn card(running: &Running) -> String {
    running.settle();
    running
        .cx
        .borrow()
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    running.update(|window, cx| window.draw(cx).clear(cx));
    running.settle();
    running.messages().join("\n")
}

/// AG-6, PL-18, B3: broken, broken another way, fixed — the card says only what is true now; the other plugin, still
/// broken, stays on it; when that one is fixed too the card goes.
#[gpui_kit::test]
fn ag6_pl18_the_card_of_an_error_of_a_version_goes_when_the_next_version_loads(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, |config| {
        plugin(config, "acme.shaky");
        plugin(config, "acme.other");
    });
    let config = crate::control_actions::config_of(&profile);
    settle_until(&running, "registered", |running| {
        ["acme.shaky", "acme.other"]
            .iter()
            .all(|id| running.app.registry.plugin(id).is_some())
    });
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    for id in ["acme.shaky", "acme.other"] {
        call(
            &running,
            "commands.execute",
            json!({"command": format!("{id}.go")}),
        )
        .unwrap();
    }
    assert_eq!(card(&running), "", "nothing wrong yet");

    let first = save(&running, &config, "acme.shaky", &broken(0));
    save(&running, &config, "acme.other", &broken(0));
    assert_eq!(
        first["problems"].as_array().map(Vec::len),
        Some(1),
        "{first}"
    );
    let shown = card(&running);
    assert!(
        shown.contains("acme.shaky") && shown.contains("acme.other"),
        "{shown}"
    );

    let second = save(&running, &config, "acme.shaky", &broken(3));
    assert_ne!(first, second);
    let shown = card(&running);
    assert!(
        shown.contains("src/main.ts:5") && !shown.contains("acme.shaky, src/main.ts:2"),
        "the error of the version before is gone, the new one is there: {shown}"
    );

    let fixed = save(&running, &config, "acme.shaky", WORKS);
    assert_eq!(fixed["problems"], json!([]), "{fixed}");
    let shown = card(&running);
    assert!(
        !shown.contains("acme.shaky") && shown.contains("acme.other"),
        "only what is true is left: {shown}"
    );
    save(&running, &config, "acme.other", WORKS);
    assert_eq!(card(&running), "", "nothing is wrong: the card goes");
}
