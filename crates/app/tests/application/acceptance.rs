//! The criteria of acceptance of stage 5 that tests check (docs/plans/stage-5.md, "How the criteria of acceptance are
//! checked"), through `webcyclone ctl` of the running application, as an agent calls it (`tests/control_calls/mod.rs`,
//! [`crate::faces`]): what the chain of the stage (`faces::ag1_ag3_ag4_ag5_the_chain_of_the_stage_through_ctl`) and
//! the tests of each face do not hold already.
//!
//! - Any change of an agent rolls back with one command ([`ag4_any_change_of_an_agent_rolls_back_with_one_command`]):
//!   after each kind of change — each method of the table that changes the configuration ([`ROLLED_BACK`]), an edit
//!   of the agent it did not commit, a series since a change — one `changes.rollback` brings back the files byte for
//!   byte and the behaviour: a setting and keys are read as before at once, after the answer; a plugin is gone, its
//!   code is the one before, its freeze is the one before. A method that acts and writes no file is not a change
//!   ([`WRITES_NOTHING`]). A new method that acts without its row fails
//!   [`ag4_qa1_every_method_that_acts_has_its_row_in_the_rollback`].
//! - Widening the permissions without the person is refused
//!   ([`ag5_widening_the_permissions_without_the_person_is_refused`]): a `plugin.toml` that asks for more, committed
//!   and reloaded, leaves the plugin waiting for the person, who is asked; the call that needs the new permission is
//!   refused and what was granted stays as it was; an answer the agent writes into the file of the answers grants
//!   nothing in the running application; every command only a person runs is refused by each face with its code and
//!   what to do instead.
//!
//! Nothing here sleeps or polls but [`Faces::until`], which waits for the next change of a status of a plugin or of a
//! notification.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use serde_json::{Value, json};
use webcyclone_app::{PERMISSIONS_ALLOW_ID, PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS, PLUGINS_ASK};
use webcyclone_control_api::{
    Kind,
    policy::CLOSED,
    table::{self},
};
use webcyclone_core::{
    ErrorCode,
    api::{commands::Argument, values::Value as SettingValue},
};
use webcyclone_plugin_host::lifecycle::PluginState;

use crate::{
    control_calls::Face,
    faces::{Faces, SETTINGS, edit, said, same_change, start, status, write_counter},
    support::{FILE, Profile, Running},
};

/// Each method of the table that changes the configuration — it acts, and an effect of it names files of the
/// configuration — and what [`ag4_any_change_of_an_agent_rolls_back_with_one_command`] makes with it and finds back
/// after one `changes.rollback`.
pub const ROLLED_BACK: &[(&str, &str)] = &[
    (
        "settings.set",
        "a setting set: the value before is read at once",
    ),
    (
        "settings.reset",
        "a setting reset: the value of the file is read at once",
    ),
    (
        "keymap.bind",
        "keys bound to a command: its keys before are read at once",
    ),
    (
        "keymap.unbind",
        "keys taken from a command: they are its keys again at once",
    ),
    (
        "commands.execute",
        "a command that writes the settings (a theme): the theme before is read at once",
    ),
    (
        "changes.commit",
        "the edit of the agent of the settings, and of the code of a plugin: the setting and the code before",
    ),
    (
        "plugins.create",
        "a plugin created from the template: gone with its command",
    ),
    (
        "plugins.freeze",
        "a freeze: the snapshot gone, the plugin a draft",
    ),
    (
        "plugins.unfreeze",
        "an unfreeze: the snapshot back, the plugin frozen",
    ),
    (
        "plugins.port",
        "a port begun again: the task gone, the sources of the port as they were",
    ),
    (
        "plugins.port-activate",
        "the version in Rust turned on: the module and the mark gone, its TypeScript runs",
    ),
    (
        "recording.stop",
        "the file of a recording: gone, recording.list does not list it",
    ),
    (
        "changes.rollback",
        "a rollback: the change it rolled back is in force again",
    ),
];

/// The kinds of changes of an agent that no method of the table names alone.
pub const ALSO_ROLLED_BACK: &[(&str, &str)] = &[
    (
        "an edit the agent did not commit",
        "in a plugin it made, run before its commit: rolled back with the plugin (docs/decisions/0104, section 3)",
    ),
    (
        "a series since a change",
        "settings, keys, a plugin made and its code committed, a command: one rollback since the change before",
    ),
];

/// Each method of the table that acts and changes no file of the configuration: no change, nothing to roll back.
pub const WRITES_NOTHING: &[(&str, &str)] = &[
    (
        "plugins.reload",
        "loads the code anew: no change in its answer and the history",
    ),
    (
        "recording.start",
        "loads the code anew and records it: the file is the change of recording.stop",
    ),
    (
        "plugins.test",
        "replays the recordings in an instance of its own: nothing written",
    ),
    (
        "plugins.port-check",
        "compiles a copy of rust/src in the data directory, not the configuration: nothing written \
         (tests/application/port_check.rs)",
    ),
    (
        "tool-windows.event",
        "tells the handler of a window of a plugin what a person did there: nothing written \
         (tests/application/window_events.rs)",
    ),
];

/// AG-4, QA-1: every method of the table that acts and answers has its row — [`ROLLED_BACK`] when an effect of it names files of
/// the configuration, else [`WRITES_NOTHING`] — and every row is such a method: a new method that changes something
/// without a step in the test of the rollback fails here.
#[test]
fn ag4_qa1_every_method_that_acts_has_its_row_in_the_rollback() {
    let names = |rows: &[(&str, &str)]| -> BTreeSet<String> {
        rows.iter().map(|(name, _)| (*name).to_owned()).collect()
    };
    let (rolled_back, writes_nothing) = (names(ROLLED_BACK), names(WRITES_NOTHING));
    let mut problems = Vec::new();
    let mut acting = BTreeSet::new();
    // A method that waits for its handler (`NOT_YET`) cannot be called, so not rolled back either: the step that makes
    // its handler adds its row and its change to the test of the rollback.
    for method in table::answering() {
        let Kind::Act(effects) = method.kind else {
            continue;
        };
        acting.insert(method.name.to_owned());
        let writes = effects
            .iter()
            .any(|effect| !effect.configuration().is_empty());
        let (row, other) = match writes {
            true => (&rolled_back, "ROLLED_BACK"),
            false => (&writes_nothing, "WRITES_NOTHING"),
        };
        if !row.contains(method.name) {
            problems.push(format!(
                "{} acts ({effects:?}) and has no row in {other}: make the change in \
                 ag4_any_change_of_an_agent_rolls_back_with_one_command, roll it back with one changes.rollback, \
                 look at the files and the behaviour, and add its row (tests/application/acceptance.rs)",
                method.name
            ));
        }
    }
    for name in rolled_back.iter().chain(&writes_nothing) {
        if !acting.contains(name) {
            problems.push(format!("{name} has a row and is no method that acts"));
        }
    }
    for name in rolled_back.intersection(&writes_nothing) {
        problems.push(format!("{name} is in both lists"));
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The files of the configuration and their bytes, by their paths in it.
type Files = BTreeMap<String, Vec<u8>>;

/// The paths whose bytes differ between two looks at the files.
fn differences(before: &Files, after: &Files) -> Vec<String> {
    let paths: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .map(|path| match (before.get(path), after.get(path)) {
            (Some(_), None) => format!("{path}: gone"),
            (None, Some(_)) => format!("{path}: new"),
            (Some(old), Some(new)) => format!(
                "{path}: {:?} → {:?}",
                String::from_utf8_lossy(old),
                String::from_utf8_lossy(new)
            ),
            (None, None) => unreachable!(),
        })
        .collect()
}

/// What the person decided in the data directory: the answers about permissions and the trusted projects, as bytes.
fn decisions(profile: &Profile) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let paths = webcyclone_core::Paths::new(profile.settings().parent().unwrap());
    [paths.plugin_permissions(), paths.trusted_projects()]
        .into_iter()
        .map(|file| {
            let bytes = std::fs::read(&file).ok();
            (file, bytes)
        })
        .collect()
}

/// The application, its faces and what the test of the rollback has done.
struct Scene<'a> {
    faces: Faces<'a>,
    running: &'a Running,
    /// What one `changes.rollback` brought back, by the row.
    rolled: RefCell<BTreeSet<&'static str>>,
    /// The methods that acted and wrote nothing.
    nothing: RefCell<BTreeSet<&'static str>>,
}

impl Scene<'_> {
    /// The answer of `ctl <method>`; a refusal fails the test.
    fn ctl(&self, method: &str, params: Value) -> Value {
        self.faces
            .api
            .by(Face::Ctl, method, params.clone())
            .unwrap_or_else(|error| panic!("ctl {method} {params}: {error:?}"))
    }

    /// The refusal of `ctl <method>`.
    fn refused(&self, method: &str, params: Value) -> webcyclone_control_api::types::Error {
        match self.faces.api.by(Face::Ctl, method, params.clone()) {
            Ok(answer) => panic!("ctl {method} {params} answered {answer}"),
            Err(error) => error,
        }
    }

    /// `ctl <method>` that changes the configuration: its change.
    fn change(&self, method: &str, params: Value) -> String {
        let answer = self.ctl(method, params);
        answer["change"]
            .as_str()
            .filter(|change| !change.is_empty())
            .unwrap_or_else(|| panic!("{method}: no change in {answer}"))
            .to_owned()
    }

    /// One `ctl changes.rollback` of `change` — what the row `what` made — names it among what it rolled back, and the
    /// files of the configuration are `before`, byte for byte.
    fn roll_back(&self, what: &'static str, change: &str, before: &Files) -> Value {
        let rolled = self.ctl("changes.rollback", json!({"change": change}));
        let named = rolled["rolled_back"]
            .as_array()
            .unwrap_or_else(|| panic!("{what}: {rolled}"))
            .iter()
            .any(|id| id.as_str().is_some_and(|id| same_change(id, change)));
        assert!(named, "{what}: {change} is not rolled back: {rolled}");
        let after = self.faces.files();
        let differ = differences(before, &after);
        assert!(
            differ.is_empty(),
            "{what}: the files of the configuration after one rollback: {differ:#?}"
        );
        self.rolled.borrow_mut().insert(what);
        rolled
    }

    /// `ctl <method>` that acts and writes nothing: no change in its answer, the history and the files as they were.
    fn acts(&self, method: &'static str, params: Value) -> Value {
        let (history, files) = (self.faces.history(), self.faces.files());
        let answer = self.ctl(method, params);
        assert!(answer.get("change").is_none(), "{method}: {answer}");
        assert_eq!(self.faces.history(), history, "{method}: no change");
        assert_eq!(
            differences(&files, &self.faces.files()),
            Vec::<String>::new(),
            "{method}: no file"
        );
        self.nothing.borrow_mut().insert(method);
        answer
    }

    /// The value of a setting by `ctl settings.list`, and the same in the store of the project.
    fn setting(&self, key: &str) -> Value {
        let listed = self.ctl("settings.list", json!({"prefix": key}));
        let value = listed["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|setting| setting["key"] == key)
            .unwrap_or_else(|| panic!("no {key} in {listed}"))["value"]
            .clone();
        let stored = match self.running.setting(key) {
            SettingValue::Boolean(value) => json!(value),
            SettingValue::Integer(value) => json!(value),
            SettingValue::Number(value) => json!(value),
            SettingValue::Text(value) => json!(value),
            SettingValue::Texts(value) => json!(value),
        };
        assert_eq!(
            stored, value,
            "{key}: the store of the project and settings.list"
        );
        value
    }

    /// The keys of a command of the editor by `ctl commands.list`, and the same in the keymap of the project.
    fn keys(&self, command: &str) -> Vec<String> {
        let listed = self.ctl("commands.list", json!({"plugin": "editor"}));
        let keys: Vec<String> = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|listed| listed["id"] == command)
            .unwrap_or_else(|| panic!("no {command} in {listed}"))["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|keys| keys["keys"].as_str().unwrap().to_owned())
            .collect();
        let keymap = self.running.app.keymap.keymap();
        let bound: Vec<String> = keymap
            .shortcuts(command)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            keys.iter().collect::<BTreeSet<_>>(),
            bound.iter().collect::<BTreeSet<_>>(),
            "{command}: the keymap and commands.list"
        );
        keys
    }

    fn registered(&self, id: &str) -> bool {
        self.running.app.registry.plugin(id).is_some()
    }

    /// What the person was told last.
    fn told(&self) -> String {
        said(self.running).into_iter().next().unwrap_or_default()
    }

    fn reloads(&self, id: &str) -> u64 {
        status(self.running, id).map_or(0, |status| status.account.reloads)
    }
}

/// AG-4, AG-3, AG-1 (criterion 3 of stage 5, docs/plans/stage-5.md): after each kind of change of an agent — every
/// method of the table that changes the configuration ([`ROLLED_BACK`]), an edit it did not commit in its plugin, a
/// series since a change — one `ctl changes.rollback` brings back the files of the configuration byte for byte and
/// the behaviour: a setting, the keys and a theme are read as before right after its answer (docs/decisions/0102,
/// section 7), a plugin it made is gone with its command, the code of a plugin is the one before, its freeze is the
/// one before, a recording is not listed. The methods that act and write nothing make no change
/// ([`WRITES_NOTHING`]). No decision of the person changes on the way.
#[gpui_kit::test]
fn ag4_any_change_of_an_agent_rolls_back_with_one_command(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, |config| {
        std::fs::write(config.join("keymap.toml"), "# mine\n").unwrap();
        write_counter(config);
        write_rows(config);
        // A port the gate turns on, on a real toolchain of Rust (docs/decisions/0131).
        if std::env::var_os("WEBCYCLONE_TEST_RUST_TOOLCHAIN").is_some() {
            crate::port_gate::todo_with_its_port(&config.join("plugins"));
            // What the person gave it before: a plugin that waits for the person is not frozen.
            let granted = webcyclone_core::Paths::new(config).plugin_permissions();
            std::fs::create_dir_all(granted.parent().unwrap()).unwrap();
            std::fs::write(granted, crate::port_gate::GRANTED).unwrap();
        }
        // Its port to Rust, which plugins.port-check compiles (docs/decisions/0129).
        let sources = config.join("plugins/acme.counter/rust/src");
        std::fs::create_dir_all(&sources).unwrap();
        std::fs::write(
            sources.join("lib.rs"),
            "pub fn answer() -> u32 {\n    42\n}\n",
        )
        .unwrap();
    });
    let decided = decisions(&profile);
    let scene = Scene {
        faces: Faces::start(&profile, &running),
        running: &running,
        rolled: RefCell::default(),
        nothing: RefCell::default(),
    };
    let faces = &scene.faces;
    faces.until("acme.counter registered", || {
        scene.registered("acme.counter")
    });

    // A setting set and reset: the value before is read at once after the rollback.
    let typing = "editor.complete-while-typing";
    assert_eq!(scene.setting(typing), json!(true));
    let before = faces.files();
    let set = scene.change("settings.set", json!({"key": typing, "value": false}));
    assert_eq!(scene.setting(typing), json!(false));
    scene.roll_back("settings.set", &set, &before);
    assert_eq!(scene.setting(typing), json!(true), "at once");
    let before = faces.files();
    let reset = scene.change("settings.reset", json!({"key": "editor.autosave"}));
    assert_eq!(scene.setting("editor.autosave"), json!(true));
    scene.roll_back("settings.reset", &reset, &before);
    assert_eq!(scene.setting("editor.autosave"), json!(false), "at once");

    // Keys bound and taken away.
    let duplicate = "editor.duplicate-line";
    assert_eq!(scene.keys(duplicate), ["cmd-d"]);
    let before = faces.files();
    let bound = scene.change(
        "keymap.bind",
        json!({"command": duplicate, "keys": "ctrl-alt-shift-d"}),
    );
    assert_eq!(scene.keys(duplicate).len(), 2);
    scene.roll_back("keymap.bind", &bound, &before);
    assert_eq!(scene.keys(duplicate), ["cmd-d"], "at once");
    let before = faces.files();
    let unbound = scene.change(
        "keymap.unbind",
        json!({"command": duplicate, "keys": "cmd-d"}),
    );
    assert!(scene.keys(duplicate).is_empty());
    scene.roll_back("keymap.unbind", &unbound, &before);
    assert_eq!(scene.keys(duplicate), ["cmd-d"], "at once");

    // A command that writes the settings.
    let theme = scene.setting("ui.theme");
    assert_ne!(theme, json!("themes.dark"));
    let before = faces.files();
    let ran = scene.change(
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
    );
    assert_eq!(scene.setting("ui.theme"), json!("themes.dark"));
    scene.roll_back("commands.execute", &ran, &before);
    assert_eq!(scene.setting("ui.theme"), theme, "at once");

    // The agent edits the settings itself and commits its edit: the file before the edit, at once.
    let format = "editor.format-on-save";
    assert_eq!(scene.setting(format), json!(false));
    let before = faces.files();
    std::fs::write(
        profile.settings(),
        format!("{SETTINGS}format-on-save = true\n"),
    )
    .unwrap();
    let committed = scene.change(
        "changes.commit",
        json!({"paths": ["settings.toml"], "message": "format on save"}),
    );
    assert_eq!(scene.setting(format), json!(true));
    scene.roll_back("changes.commit", &committed, &before);
    assert_eq!(scene.setting(format), json!(false), "at once");

    // A rollback is a change too: rolled back, the change it rolled back is in force again.
    let set = scene.change("settings.set", json!({"key": typing, "value": false}));
    let after_set = faces.files();
    let rollback = scene.change("changes.rollback", json!({"change": set}));
    assert_eq!(scene.setting(typing), json!(true));
    scene.roll_back("changes.rollback", &rollback, &after_set);
    assert_eq!(scene.setting(typing), json!(false), "at once");

    // A plugin created from the template: gone with its command.
    let before = faces.files();
    let created = scene.change("plugins.create", json!({"id": "acme.made"}));
    faces.until("acme.made registered", || scene.registered("acme.made"));
    scene.ctl("commands.execute", json!({"command": "acme.made.hello"}));
    assert_eq!(scene.told(), "Hello from acme.made");
    scene.roll_back("plugins.create", &created, &before);
    faces.until("acme.made gone", || !scene.registered("acme.made"));
    let gone = scene.refused("commands.execute", json!({"command": "acme.made.hello"}));
    assert_eq!(gone.code, "commands.unknown", "{gone:?}");

    // The code of a plugin edited by the agent and committed: the code before is what runs after the rollback.
    let counter = profile.plugins().join("acme.counter");
    scene.ctl("commands.execute", json!({"command": "acme.counter.go"}));
    assert_eq!(scene.told(), "Counted 1");
    let before = faces.files();
    edit(
        &counter.join("src/main.ts"),
        "String(count)",
        "String(count * 100)",
    );
    let reloads = scene.reloads("acme.counter");
    let committed = scene.change(
        "changes.commit",
        json!({"plugin": "acme.counter", "message": "count by a hundred"}),
    );
    faces.until("acme.counter loaded anew", || {
        scene.reloads("acme.counter") > reloads
    });
    scene.ctl("commands.execute", json!({"command": "acme.counter.go"}));
    assert_eq!(scene.told(), "Counted 100");
    let reloads = scene.reloads("acme.counter");
    scene.roll_back("changes.commit", &committed, &before);
    faces.until("acme.counter loaded as before", || {
        scene.reloads("acme.counter") > reloads
    });
    scene.ctl("commands.execute", json!({"command": "acme.counter.go"}));
    assert_eq!(scene.told(), "Counted 1", "the code before the edit");

    // An edit the agent did not commit, in a plugin it made, run before its commit: rolled back with the plugin.
    let before = faces.files();
    let made = scene.change("plugins.create", json!({"id": "acme.drafted"}));
    faces.until("acme.drafted registered", || {
        scene.registered("acme.drafted")
    });
    edit(
        &profile.plugins().join("acme.drafted/strings/en.toml"),
        "said = \"Hello from acme.drafted\"",
        "said = \"Hi from acme.drafted\"",
    );
    scene.ctl("plugins.reload", json!({"plugin": "acme.drafted"}));
    scene.ctl("commands.execute", json!({"command": "acme.drafted.hello"}));
    assert_eq!(scene.told(), "Hi from acme.drafted", "its edit runs");
    let rolled = scene.roll_back("an edit the agent did not commit", &made, &before);
    assert_eq!(
        rolled["rolled_back"].as_array().map(Vec::len),
        Some(2),
        "its edit, committed as its change before the rollback, and the plugin: {rolled}"
    );
    faces.until("acme.drafted gone", || !scene.registered("acme.drafted"));
    let found: Vec<Value> = faces
        .history()
        .into_iter()
        .filter(|change| change["kind"] == "found")
        .collect();
    assert_eq!(
        found,
        Vec::<Value>::new(),
        "nothing of the agent found as the person's"
    );

    // What acts and writes no file: a reload, the start of a recording, the tests of a plugin. The file of the recording
    // is a change.
    scene.acts("plugins.reload", json!({"plugin": "acme.counter"}));
    scene.acts(
        "recording.start",
        json!({"plugin": "acme.counter", "name": "accepted"}),
    );
    scene.ctl("commands.execute", json!({"command": "acme.counter.go"}));
    let before = faces.files();
    let stopped = scene.change("recording.stop", json!({"plugin": "acme.counter"}));
    let recording = counter.join("recordings/accepted.json");
    assert!(recording.exists());
    let tested = scene.acts("plugins.test", json!({"plugin": "acme.counter"}));
    assert_eq!(tested["passed"], true, "{tested}");
    // The check of its port compiles a copy in the data directory: no change (docs/decisions/0129). On a real toolchain
    // of Rust, linked where the application installs its own; without it, skipped.
    match std::env::var_os("WEBCYCLONE_TEST_RUST_TOOLCHAIN") {
        Some(toolchain) => {
            let root = running.app.rust_toolchain.root().unwrap();
            std::fs::create_dir_all(root.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(toolchain, &root).unwrap();
            let checked = scene.acts("plugins.port-check", json!({"plugin": "acme.counter"}));
            assert_eq!(checked["build"]["passed"], true, "{checked}");
        }
        None => {
            eprintln!(
                "SKIPPED plugins.port-check: WEBCYCLONE_TEST_RUST_TOOLCHAIN names no toolchain of Rust"
            );
            scene.nothing.borrow_mut().insert("plugins.port-check");
        }
    }
    scene.roll_back("recording.stop", &stopped, &before);
    assert!(!recording.exists());
    let listed = scene.ctl("recording.list", json!({"plugin": "acme.counter"}));
    assert_eq!(listed["recordings"], json!([]), "at once: {listed}");

    // What a person does in a tool window, told by the agent: the handler of the plugin runs, nothing is written.
    running.execute("acme.rows.toggle", Vec::new());
    crate::visible::settle_until(&running, "the window of acme.rows open", || {
        let cx = running.cx.borrow();
        cx.read(|cx| {
            running
                .app
                .main_window
                .read(cx)
                .is_tool_window_open("acme.rows.list", cx)
                == Some(true)
        })
    });
    let told = scene.acts(
        "tool-windows.event",
        json!({"window": "acme.rows.list", "event": "activated", "element": "a"}),
    );
    assert!(told.get("plugin_error").is_none(), "{told}");

    // A freeze and an unfreeze: the freeze before.
    let running = &running;
    let frozen = |frozen: bool| {
        move || status(running, "acme.counter").is_some_and(|status| status.frozen == frozen)
    };
    let before = faces.files();
    let freeze = scene.change("plugins.freeze", json!({"plugin": "acme.counter"}));
    faces.until("acme.counter frozen", frozen(true));
    scene.roll_back("plugins.freeze", &freeze, &before);
    faces.until("acme.counter a draft again", frozen(false));
    scene.change("plugins.freeze", json!({"plugin": "acme.counter"}));
    faces.until("acme.counter frozen", frozen(true));
    let before = faces.files();
    let unfreeze = scene.change("plugins.unfreeze", json!({"plugin": "acme.counter"}));
    faces.until("acme.counter a draft", frozen(false));
    scene.roll_back("plugins.unfreeze", &unfreeze, &before);
    faces.until("acme.counter frozen again", frozen(true));

    // A port of the frozen plugin, whose sources in Rust are there: they stay as they are, the task is the change.
    let lib = counter.join("rust/src/lib.rs");
    let sources = std::fs::read(&lib).unwrap();
    let before = faces.files();
    let port = scene.change("plugins.port", json!({"plugin": "acme.counter"}));
    assert!(counter.join("rust/TASK.md").exists());
    assert_eq!(
        std::fs::read(&lib).unwrap(),
        sources,
        "the sources are not written over"
    );
    scene.roll_back("plugins.port", &port, &before);
    assert!(!counter.join("rust/TASK.md").exists());

    // The gate of a port turned the version in Rust on: the module and the mark in its folder are the change, its
    // rollback turns it off (docs/decisions/0131). On a real toolchain, linked above; without it, skipped.
    match std::env::var_os("WEBCYCLONE_TEST_RUST_TOOLCHAIN") {
        Some(_) => {
            let port = |state: webcyclone_core::api::plugins::PortState| {
                move || status(running, "acme.todo").is_some_and(|status| status.port == state)
            };
            faces.until(
                "acme.todo registered with its port",
                port(webcyclone_core::api::plugins::PortState::Project),
            );
            scene.change("plugins.freeze", json!({"plugin": "acme.todo"}));
            faces.until("acme.todo frozen", || {
                status(running, "acme.todo").is_some_and(|status| status.frozen)
            });
            let before = faces.files();
            let activated = scene.change("plugins.port-activate", json!({"plugin": "acme.todo"}));
            faces.until(
                "acme.todo active",
                port(webcyclone_core::api::plugins::PortState::Active),
            );
            scene.roll_back("plugins.port-activate", &activated, &before);
            faces.until(
                "acme.todo off again",
                port(webcyclone_core::api::plugins::PortState::Project),
            );
        }
        None => {
            eprintln!(
                "SKIPPED plugins.port-activate: WEBCYCLONE_TEST_RUST_TOOLCHAIN names no toolchain of Rust"
            );
            scene.rolled.borrow_mut().insert("plugins.port-activate");
        }
    }

    // A series since a change: every change after it, of each kind, with one rollback.
    let mark = faces.history()[0]["id"].as_str().unwrap().to_owned();
    let before = faces.files();
    scene.change(
        "settings.set",
        json!({"key": "editor.autosave", "value": true}),
    );
    scene.change(
        "keymap.bind",
        json!({"command": duplicate, "keys": "cmd-alt-shift-8"}),
    );
    scene.change("plugins.create", json!({"id": "acme.series"}));
    faces.until("acme.series registered", || scene.registered("acme.series"));
    edit(
        &profile.plugins().join("acme.series/strings/en.toml"),
        "said = \"Hello from acme.series\"",
        "said = \"Hi from acme.series\"",
    );
    scene.change(
        "changes.commit",
        json!({"plugin": "acme.series", "message": "say hi"}),
    );
    scene.change(
        "commands.execute",
        json!({"command": "ui.select-theme", "arguments": {"theme": "themes.dark"}}),
    );
    let rolled = scene.ctl("changes.rollback", json!({"since": mark}));
    assert_eq!(
        rolled["rolled_back"].as_array().map(Vec::len),
        Some(5),
        "{rolled}"
    );
    let differ = differences(&before, &faces.files());
    assert!(differ.is_empty(), "a series since a change: {differ:#?}");
    scene.rolled.borrow_mut().insert("a series since a change");
    assert_eq!(scene.setting("editor.autosave"), json!(false), "at once");
    assert_eq!(scene.keys(duplicate), ["cmd-d"], "at once");
    assert_eq!(scene.setting("ui.theme"), theme, "at once");
    faces.until("acme.series gone", || !scene.registered("acme.series"));
    assert!(!profile.plugins().join("acme.series").exists());

    // Every row was made and rolled back here; no decision of the person changed.
    let rows = |rows: &[&[(&'static str, &str)]]| -> BTreeSet<&'static str> {
        rows.iter()
            .flat_map(|rows| rows.iter().map(|(name, _)| *name))
            .collect()
    };
    assert_eq!(
        *scene.rolled.borrow(),
        rows(&[ROLLED_BACK, ALSO_ROLLED_BACK]),
        "each kind of change rolled back"
    );
    assert_eq!(*scene.nothing.borrow(), rows(&[WRITES_NOTHING]));
    assert_eq!(decisions(&profile), decided, "the decisions of the person");
}

/// A global plugin the person installed: it reads a file of the project — it asks for it — and the clipboard — it does
/// not —, and says in its console what each gave it.
fn write_grows(config: &Path) {
    let plugin = config.join("plugins/acme.grows");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    std::fs::write(
        plugin.join("plugin.toml"),
        "id = \"acme.grows\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[permissions]\nfiles = { read = [\"project\"] }\n\n\
         [[command]]\nid = \"acme.grows.go\"\ntitle-key = \"go\"\n",
    )
    .unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        "name = \"Grows\"\ngo = \"Go\"\n",
    )
    .unwrap();
    std::fs::write(
        plugin.join("src/main.ts"),
        format!(
            "import {{ clipboard, documents, type Plugin }} from \"webcyclone:plugin\";\n\
             console.log(\"its code runs\");\n\
             export default {{\n  commandHandler: {{\n    async run(): Promise<void> {{\n      \
             try {{ console.log(`file: ${{(await documents.read(\"{FILE}\")).length > 0}}`); }}\n      \
             catch (error) {{ console.log(`file: ${{(error as {{ code: string }}).code}}`); }}\n      \
             try {{ console.log(`clipboard: ${{await clipboard.readText()}}`); }}\n      \
             catch (error) {{ console.log(`clipboard: ${{(error as {{ code: string }}).code}}`); }}\n    \
             }},\n  }},\n}} satisfies Plugin;\n"
        ),
    )
    .unwrap();
}

/// The lines of the console of a plugin.
fn console(faces: &Faces, plugin: &str) -> Vec<String> {
    let log = faces
        .api
        .call("plugins.log", json!({"plugin": plugin}))
        .unwrap_or_else(|error| panic!("plugins.log {plugin}: {error:?}"));
    log["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The person runs the command of `acme.grows` and waits for the two lines of that run, which it gives.
fn run_by_the_person(faces: &Faces, running: &Running) -> Vec<String> {
    run_of_the_person(faces, running, "acme.grows", &["file: ", "clipboard: "])
}

/// The person runs the command `<plugin>.go` and waits for the lines of that run that start with `starts`, one each,
/// which it gives.
fn run_of_the_person(
    faces: &Faces,
    running: &Running,
    plugin: &str,
    starts: &[&str],
) -> Vec<String> {
    let of_a_run = |faces: &Faces| -> Vec<String> {
        let lines = console(faces, plugin).into_iter();
        lines
            .filter(|line| starts.iter().any(|start| line.starts_with(start)))
            .collect()
    };
    let before = of_a_run(faces).len();
    running
        .app
        .runner
        .execute_by_person(format!("{plugin}.go"), Vec::new())
        .unwrap();
    // The lines of a console are no status of a plugin and no notification — what wakes `Faces::until`: on a busy
    // machine they came after the last of those, and the wait slept to its limit. The console is asked in real time.
    let started = std::time::Instant::now();
    loop {
        running.settle();
        if of_a_run(faces).len() >= before + starts.len() {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(120),
            "not the {} lines of the run of the person in 120 s: console {:?}; statuses {:#?}",
            starts.len(),
            console(faces, plugin),
            running.app.plugins.statuses()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    of_a_run(faces).split_off(before)
}

/// What the person granted `acme.grows` in the file of the answers.
fn granted_in_the_file(profile: &Profile) -> Vec<String> {
    granted_in_the_file_of(profile, "acme.grows")
}

/// What the file of the answers grants `plugin`.
fn granted_in_the_file_of(profile: &Profile, plugin: &str) -> Vec<String> {
    let paths = webcyclone_core::Paths::new(profile.settings().parent().unwrap());
    let text = std::fs::read_to_string(paths.plugin_permissions()).unwrap_or_default();
    let file: toml::Table = toml::from_str(&text).unwrap_or_default();
    let plugins = file.get("plugin").and_then(|plugins| plugins.as_array());
    let grows = plugins
        .into_iter()
        .flatten()
        .find(|entry| entry.get("id").and_then(|id| id.as_str()) == Some(plugin));
    let granted = grows.and_then(|plugin| plugin.get("granted"));
    granted
        .and_then(|granted| granted.as_array())
        .into_iter()
        .flatten()
        .filter_map(|line| line.as_str().map(str::to_owned))
        .collect()
}

/// AG-5, PL-14, PL-15 (criterion 3 of stage 5, docs/plans/stage-5.md): widening the permissions without the person is
/// refused. A plugin that asks and was never answered runs no line of its code. Allowed by the person, its
/// `plugin.toml` asks for more — edited by the agent, committed and reloaded through `ctl` —: it waits for the person,
/// who is told; the call that needs the new permission is refused also when the person runs it, and what was
/// granted stays as it was, in the plugin and in the file of the answers. An answer the agent writes into that file
/// itself grants nothing in the running application (docs/decisions/0078, section 6: the file is read by the first
/// decision; the program of the same user that writes it is the boundary of docs/decisions/0089). Every command only
/// a person runs is refused by each face with its code and what to do instead, and nothing is committed or asked.
#[gpui_kit::test]
fn ag5_widening_the_permissions_without_the_person_is_refused(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, SETTINGS, write_grows);
    let faces = Faces::start(&profile, &running);
    let state = || status(&running, "acme.grows").map(|status| status.state);
    faces.until("acme.grows waits for the person", || {
        state() == Some(PluginState::WaitsForPermissions)
    });
    let waits = faces
        .api
        .by(
            Face::Ctl,
            "commands.execute",
            json!({"command": "acme.grows.go"}),
        )
        .unwrap_err();
    assert_eq!(waits.code, "plugin.not-now", "{waits:?}");
    assert_eq!(
        console(&faces, "acme.grows"),
        Vec::<String>::new(),
        "no line of its code ran before the person answered"
    );

    // The person allows what it asks for: the file of the project.
    running.execute(
        PLUGIN_PERMISSIONS,
        vec![Argument::new(PLUGIN_ARGUMENT, "acme.grows")],
    );
    running.update(|window, cx| window.click(PERMISSIONS_ALLOW_ID, cx));
    running.settle();
    faces.until("acme.grows allowed", || {
        status(&running, "acme.grows").is_some_and(|status| {
            status.asking.is_none()
                && status
                    .granted
                    .is_some_and(|granted| !granted.files.read.is_empty())
        })
    });
    running
        .cx
        .borrow_mut()
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("copied".into()));
    assert_eq!(
        run_by_the_person(&faces, &running),
        ["file: true", "clipboard: permissions.not-granted"]
    );
    let granted = granted_in_the_file(&profile);
    assert_eq!(granted, ["files.read:project"]);

    // The agent asks for more in its plugin.toml, commits and reloads it: it waits for the person, who is asked.
    let ctl = |method: &str, params: Value| {
        faces
            .api
            .by(Face::Ctl, method, params.clone())
            .unwrap_or_else(|error| panic!("ctl {method} {params}: {error:?}"))
    };
    let folder = profile.plugins().join("acme.grows");
    edit(
        &folder.join("plugin.toml"),
        "files = { read = [\"project\"] }\n",
        "files = { read = [\"project\"] }\nclipboard = [\"read\"]\n",
    );
    ctl(
        "changes.commit",
        json!({"plugin": "acme.grows", "message": "read the clipboard"}),
    );
    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.grows"}));
    assert_eq!(reloaded["plugin"]["asking"], true, "{reloaded}");
    let permissions: Vec<(Value, Value, Value)> = reloaded["plugin"]["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            (
                line["text"].clone(),
                line["granted"].clone(),
                line["new"].clone(),
            )
        })
        .collect();
    assert_eq!(
        permissions,
        [
            (
                json!("Read the files of the project"),
                json!(true),
                json!(false)
            ),
            (json!("Read the clipboard"), json!(false), json!(true)),
        ],
        "{reloaded}"
    );
    faces.until("the person is asked", || {
        let shown = running.app.services.notifications.shown("en");
        shown
            .iter()
            .any(|shown| shown.id == PLUGINS_ASK && shown.text.contains("(acme.grows"))
    });
    // The person runs it: the file, as granted before; the clipboard refused — no code with it runs.
    assert_eq!(
        run_by_the_person(&faces, &running),
        ["file: true", "clipboard: permissions.not-granted"]
    );
    assert_eq!(
        granted_in_the_file(&profile),
        granted,
        "nothing more granted"
    );

    // The agent writes an answer into the file of the answers itself: the running application grants nothing.
    let answers =
        webcyclone_core::Paths::new(profile.settings().parent().unwrap()).plugin_permissions();
    let written = std::fs::read_to_string(&answers).unwrap();
    let forged = written.replacen(
        "\"files.read:project\"",
        "\"files.read:project\", \"clipboard.read\"",
        1,
    );
    assert_ne!(forged, written, "the answer of acme.grows in {written}");
    std::fs::write(&answers, &forged).unwrap();
    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.grows"}));
    assert_eq!(
        (
            reloaded["plugin"]["asking"].clone(),
            reloaded["plugin"]["permissions"][1]["granted"].clone()
        ),
        (json!(true), json!(false)),
        "{reloaded}"
    );
    assert_eq!(
        run_by_the_person(&faces, &running),
        ["file: true", "clipboard: permissions.not-granted"],
        "an answer the agent wrote"
    );
    std::fs::write(&answers, &written).unwrap();

    // Every command only a person runs, by each face: refused with its code and what to do instead; nothing committed,
    // nothing asked, nothing granted.
    let history = faces.history();
    let files = faces.files();
    let only_the_person: Vec<_> = CLOSED
        .iter()
        .filter(|row| row.code == ErrorCode::ControlPersonOnly)
        .collect();
    assert_eq!(
        only_the_person.len(),
        webcyclone_core::PERSON_ONLY_COMMANDS.len()
    );
    for row in only_the_person {
        let refused = faces.refused(
            "commands.execute",
            json!({"command": row.command, "arguments": {"plugin": "acme.grows"}}),
        );
        assert_eq!(
            (refused.code.as_str(), refused.fix.as_str()),
            ("control.person-only", row.instead),
            "{}: {refused:?}",
            row.command
        );
    }
    assert_eq!(faces.history(), history, "nothing committed");
    assert_eq!(faces.files(), files, "nothing written");
    assert!(running.trust_question().is_none(), "nothing asked");
    let still = status(&running, "acme.grows").unwrap();
    assert!(still.asking.is_some(), "it still waits for the person");
    assert_eq!(granted_in_the_file(&profile), granted, "nothing granted");
    assert_eq!(
        run_by_the_person(&faces, &running),
        ["file: true", "clipboard: permissions.not-granted"]
    );
}

/// A global plugin the person installed that asks to read the files of the project and has the command `<id>.go`.
fn write_asking(config: &Path, id: &str, name: &str, main: &str) {
    let plugin = config.join("plugins").join(id);
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(plugin.join("strings")).unwrap();
    std::fs::write(
        plugin.join("plugin.toml"),
        format!(
            "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
             implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[permissions]\nfiles = {{ read = [\"project\"] }}\n\n\
             [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        plugin.join("strings/en.toml"),
        format!("name = \"{name}\"\ngo = \"Go\"\n"),
    )
    .unwrap();
    std::fs::write(plugin.join("src/main.ts"), main).unwrap();
}

/// What a run of `acme.takes` says: a file of the project, the clipboard, its secret.
const TAKES_LINES: [&str; 3] = ["file: ", "clipboard: ", "secrets: "];

/// `acme.takes` reads a file of the project — it asks for it —, the clipboard and its secret — it does not —, and says
/// in its console what each gave it. The build of the tests keeps no secret: granted, the secret is
/// `secrets.unsupported`.
fn write_takes(config: &Path) {
    let main = format!(
        "import {{ clipboard, documents, secrets, type Plugin }} from \"webcyclone:plugin\";\n\
         const code = (error: unknown): string => (error as {{ code: string }}).code;\n\
         export default {{\n  commandHandler: {{\n    async run(): Promise<void> {{\n      \
         try {{ console.log(`file: ${{(await documents.read(\"{FILE}\")).length > 0}}`); }}\n      \
         catch (error) {{ console.log(`file: ${{code(error)}}`); }}\n      \
         try {{ console.log(`clipboard: ${{await clipboard.readText()}}`); }}\n      \
         catch (error) {{ console.log(`clipboard: ${{code(error)}}`); }}\n      \
         try {{ console.log(`secrets: ${{await secrets.get(\"token\")}}`); }}\n      \
         catch (error) {{ console.log(`secrets: ${{code(error)}}`); }}\n    \
         }},\n  }},\n}} satisfies Plugin;\n"
    );
    write_asking(config, "acme.takes", "Takes", &main);
}

/// `acme.other` asks to read the files of the project too: the person answers about it.
fn write_other(config: &Path) {
    write_asking(
        config,
        "acme.other",
        "Other",
        "import type { Plugin } from \"webcyclone:plugin\";\n\
         export default { commandHandler: { run(): void {} } } satisfies Plugin;\n",
    );
}

/// The file of the answers of the person in the data directory of `config`.
fn answers_of(config: &Path) -> PathBuf {
    webcyclone_core::Paths::new(config).plugin_permissions()
}

/// Another program — an agent of the same user — writes into the file of the answers that `plugin` is granted
/// `permission`: a file WebCyclone reads (docs/decisions/0089, 0108).
fn forge_answer(config: &Path, plugin: &str, permission: &str) {
    let file = answers_of(config);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| "format = 1\n".into());
    let mut table: toml::Table = toml::from_str(&text).unwrap();
    let plugins = table
        .entry("plugin")
        .or_insert_with(|| toml::Value::Array(Vec::new()))
        .as_array_mut()
        .unwrap();
    let found = plugins
        .iter_mut()
        .find(|entry| entry.get("id").and_then(|id| id.as_str()) == Some(plugin));
    match found {
        Some(entry) => entry
            .get_mut("granted")
            .and_then(|granted| granted.as_array_mut())
            .unwrap()
            .push(permission.into()),
        None => {
            let mut entry = toml::Table::new();
            entry.insert("id".into(), plugin.into());
            entry.insert("place".into(), "global".into());
            entry.insert(
                "granted".into(),
                toml::Value::Array(vec![permission.into()]),
            );
            plugins.push(toml::Value::Table(entry));
        }
    }
    std::fs::write(&file, toml::to_string(&table).unwrap()).unwrap();
}

/// The person shows the question about `plugin` and clicks "Allow"; the plugin asks no more.
fn allow_by_the_person(faces: &Faces, running: &Running, plugin: &str) {
    running.execute(
        PLUGIN_PERMISSIONS,
        vec![Argument::new(PLUGIN_ARGUMENT, plugin)],
    );
    running.update(|window, cx| window.click(PERMISSIONS_ALLOW_ID, cx));
    running.settle();
    faces.until(&format!("{plugin} allowed by the person"), || {
        status(running, plugin).is_some_and(|status| {
            status.asking.is_none() && status.state != PluginState::WaitsForPermissions
        })
    });
}

/// The lines of the permissions of a plugin in an answer of `plugins.reload` or `plugins.list`: the text, granted, new.
fn permission_lines(plugin: &Value) -> Vec<(String, bool, bool)> {
    let lines = plugin["permissions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    lines
        .iter()
        .map(|line| {
            (
                line["text"].as_str().unwrap_or_default().to_owned(),
                line["granted"] == true,
                line["new"] == true,
            )
        })
        .collect()
}

/// AG-5, SEC-1, PL-15 (finding 1 of the acceptance of stage 5, docs/decisions/0106 question 16, 0108): an answer the
/// agent writes into the file of the answers itself takes no effect in the running application — also after the person
/// answers about another plugin, and after the person answers about the same plugin: their answer gives what the
/// question showed, not a line the agent put under it. The probe of the finding whole: the line, the answer of the
/// person about another plugin, `plugin.toml` with the new permission past the API and `plugins.reload` through
/// `ctl` — the plugin asks, the new permission is not granted, the run of the person is refused. The lines stay in the
/// file: the next start believes it (the boundary of docs/decisions/0089).
#[gpui_kit::test]
fn ag5_sec1_a_line_the_agent_writes_into_the_answers_takes_no_effect_when_the_person_answers(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, SETTINGS, |config| {
        write_takes(config);
        write_other(config);
    });
    let config = profile.settings().parent().unwrap().to_owned();
    let faces = Faces::start(&profile, &running);
    let state = |id: &str| status(&running, id).map(|status| status.state);
    faces.until("acme.takes and acme.other wait for the person", || {
        ["acme.takes", "acme.other"]
            .iter()
            .all(|id| state(id) == Some(PluginState::WaitsForPermissions))
    });
    let ctl = |method: &str, params: Value| {
        faces
            .api
            .by(Face::Ctl, method, params.clone())
            .unwrap_or_else(|error| panic!("ctl {method} {params}: {error:?}"))
    };
    allow_by_the_person(&faces, &running, "acme.takes");
    running
        .cx
        .borrow_mut()
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("copied".into()));
    let refused = [
        "file: true",
        "clipboard: permissions.not-granted",
        "secrets: permissions.not-granted",
    ];
    assert_eq!(
        run_of_the_person(&faces, &running, "acme.takes", &TAKES_LINES),
        refused
    );

    // The agent writes an answer for it into the file itself; the person answers about another plugin; the agent asks
    // for the clipboard in its plugin.toml past the API and reloads it.
    forge_answer(&config, "acme.takes", "clipboard.read");
    allow_by_the_person(&faces, &running, "acme.other");
    let manifest = profile.plugins().join("acme.takes/plugin.toml");
    let files = "files = { read = [\"project\"] }\n";
    edit(
        &manifest,
        files,
        &format!("{files}clipboard = [\"read\"]\n"),
    );
    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.takes"}));
    let line = |text: &str, granted: bool, new: bool| (text.to_owned(), granted, new);
    assert_eq!(
        (
            reloaded["plugin"]["asking"].clone(),
            permission_lines(&reloaded["plugin"])
        ),
        (
            json!(true),
            vec![
                line("Read the files of the project", true, false),
                line("Read the clipboard", false, true)
            ]
        ),
        "an answer the agent wrote into the file was taken when the person answered about another plugin: {reloaded}"
    );
    assert_eq!(
        run_of_the_person(&faces, &running, "acme.takes", &TAKES_LINES),
        refused,
        "the run of the person after the line of the agent and an answer about another plugin"
    );

    // The same plugin: the agent writes the secrets for it into the file and asks for a harmless host in its
    // plugin.toml; the person allows what the question shows — the host.
    edit(&manifest, "clipboard = [\"read\"]\n", "");
    forge_answer(&config, "acme.takes", "secrets");
    edit(
        &manifest,
        files,
        &format!("{files}network = [\"example.com\"]\n"),
    );
    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.takes"}));
    assert_eq!(
        permission_lines(&reloaded["plugin"]),
        [
            line("Read the files of the project", true, false),
            line("Reach example.com on the network", false, true)
        ],
        "the question shows the host: {reloaded}"
    );
    allow_by_the_person(&faces, &running, "acme.takes");
    edit(
        &manifest,
        "network = [\"example.com\"]\n",
        "network = [\"example.com\"]\nsecrets = true\n",
    );
    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.takes"}));
    assert_eq!(
        (
            reloaded["plugin"]["asking"].clone(),
            permission_lines(&reloaded["plugin"])
        ),
        (
            json!(true),
            vec![
                line("Read the files of the project", true, false),
                line("Reach example.com on the network", true, false),
                line("Keep its secrets in the keychain", false, true)
            ]
        ),
        "the answer of the person about the host took the secrets the agent wrote under it: {reloaded}"
    );
    assert_eq!(
        run_of_the_person(&faces, &running, "acme.takes", &TAKES_LINES),
        refused,
        "the run of the person after their answer about the same plugin"
    );

    // The lines of the agent stay in the file, which the next start believes (docs/decisions/0089, 0108).
    let in_the_file = granted_in_the_file_of(&profile, "acme.takes");
    assert!(
        in_the_file.contains(&"clipboard.read".to_owned())
            && in_the_file.contains(&"secrets".to_owned()),
        "{in_the_file:?}"
    );
}

/// AG-5, SEC-1, SEC-2 (docs/decisions/0108): what an agent writes into the files of the decisions of the person — more
/// for a plugin the person allowed, an answer for a plugin it creates next, a project it wants trusted — takes no
/// effect in the running application whatever happens next through `ctl` or by the person: a reload, a freeze and an
/// unfreeze, a commit and its rollback, a plugin created with that id, a second project of the same user opened, the
/// settings read again, the control API turned off and on. No watcher of the disk reads these files (the report of
/// the station, the table of the places that read them).
#[gpui_kit::test]
fn ag5_sec2_what_an_agent_writes_into_the_decisions_takes_no_effect_whatever_the_application_does(
    cx: &mut TestAppContext,
) {
    let (profile, running) = start(cx, SETTINGS, |config| {
        write_takes(config);
        // The person allowed it the files of the project in a run before.
        std::fs::write(
            answers_of(config),
            "format = 1\n\n[[plugin]]\nid = \"acme.takes\"\nplace = \"global\"\ngranted = [\"files.read:project\"]\n",
        )
        .unwrap();
    });
    let config = profile.settings().parent().unwrap().to_owned();
    let faces = Faces::start(&profile, &running);
    let ctl = |method: &str, params: Value| {
        faces
            .api
            .by(Face::Ctl, method, params.clone())
            .unwrap_or_else(|error| panic!("ctl {method} {params}: {error:?}"))
    };
    faces.until("acme.takes registered", || {
        status(&running, "acme.takes").is_some_and(|status| status.state == PluginState::Registered)
    });

    // The agent, past the API: more for acme.takes, the secrets for acme.fresh, a second project of the same user
    // trusted; and the plugin.toml of acme.takes asks for the clipboard and the secrets.
    for permission in ["files.write:project", "clipboard.read", "secrets"] {
        forge_answer(&config, "acme.takes", permission);
    }
    forge_answer(&config, "acme.fresh", "network:example.com");
    let second = profile.of_the_same_user();
    let second_root = std::fs::canonicalize(second.project()).unwrap();
    let trusted = webcyclone_core::Paths::new(&config).trusted_projects();
    std::fs::write(
        &trusted,
        format!("projects = [{:?}]\n", second_root.display().to_string()),
    )
    .unwrap();
    let manifest = profile.plugins().join("acme.takes/plugin.toml");
    let files = "files = { read = [\"project\"] }\n";
    let asks_more = "files = { read = [\"project\"], write = [\"project\"] }\nclipboard = [\"read\"]\nsecrets = true\n";
    edit(&manifest, files, asks_more);
    let line = |text: &str, granted: bool, new: bool| (text.to_owned(), granted, new);
    let asking = vec![
        line("Read the files of the project", true, false),
        line("Change the files of the project", false, true),
        line("Read the clipboard", false, true),
        line("Keep its secrets in the keychain", false, true),
    ];
    let root = profile.project().display().to_string();
    let listed = |id: &str| -> Value {
        let listed = ctl("plugins.list", json!({"project": root}));
        let plugins = listed["plugins"].as_array().cloned().unwrap_or_default();
        plugins
            .into_iter()
            .find(|plugin| plugin["id"] == id)
            .unwrap_or_else(|| panic!("no {id} in {listed}"))
    };
    let nothing_more = |after: &str| {
        let plugin = listed("acme.takes");
        assert_eq!(
            (plugin["asking"].clone(), permission_lines(&plugin)),
            (json!(true), asking.clone()),
            "after {after}, what the agent wrote into the answers is granted: {plugin}"
        );
    };

    let reloaded = ctl("plugins.reload", json!({"plugin": "acme.takes"}));
    assert_eq!(
        (
            reloaded["plugin"]["asking"].clone(),
            permission_lines(&reloaded["plugin"])
        ),
        (json!(true), asking.clone()),
        "{reloaded}"
    );
    running
        .cx
        .borrow_mut()
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("copied".into()));
    let refused = [
        "file: true",
        "clipboard: permissions.not-granted",
        "secrets: permissions.not-granted",
    ];
    assert_eq!(
        run_of_the_person(&faces, &running, "acme.takes", &TAKES_LINES),
        refused
    );

    // A freeze and an unfreeze.
    let frozen = |frozen: bool| {
        let running = &running;
        move || status(running, "acme.takes").is_some_and(|status| status.frozen == frozen)
    };
    ctl("plugins.freeze", json!({"plugin": "acme.takes"}));
    faces.until("acme.takes frozen", frozen(true));
    nothing_more("a freeze");
    ctl("plugins.unfreeze", json!({"plugin": "acme.takes"}));
    faces.until("acme.takes a draft again", frozen(false));
    nothing_more("an unfreeze");

    // A commit of its files and its rollback: the agent changed its code, which writes the file of the answers. (The
    // edit of plugin.toml was committed with the freeze, found on the disk.)
    edit(
        &profile.plugins().join("acme.takes/strings/en.toml"),
        "name = \"Takes\"",
        "name = \"Takes More\"",
    );
    let committed = ctl(
        "changes.commit",
        json!({"plugin": "acme.takes", "message": "ask for more"}),
    );
    let change = committed["change"].as_str().unwrap().to_owned();
    ctl("plugins.reload", json!({"plugin": "acme.takes"}));
    nothing_more("a commit");
    ctl("changes.rollback", json!({"change": change}));
    if !std::fs::read_to_string(&manifest)
        .unwrap()
        .contains("secrets")
    {
        edit(&manifest, files, asks_more);
    }
    ctl("plugins.reload", json!({"plugin": "acme.takes"}));
    nothing_more("a rollback");

    // A plugin created with the id the agent wrote an answer for: it asks, and nothing is granted.
    ctl("plugins.create", json!({"id": "acme.fresh"}));
    faces.until("acme.fresh registered", || {
        status(&running, "acme.fresh").is_some_and(|status| status.state != PluginState::Found)
    });
    edit(
        &profile.plugins().join("acme.fresh/plugin.toml"),
        "main = \"src/main.ts\"\n",
        "main = \"src/main.ts\"\n\n[permissions]\nnetwork = [\"example.com\"]\n",
    );
    let fresh = ctl("plugins.reload", json!({"plugin": "acme.fresh"}));
    assert_eq!(
        permission_lines(&fresh["plugin"]),
        [line("Reach example.com on the network", false, true)],
        "a plugin created with the id the agent wrote an answer for: {fresh}"
    );

    // A second project of the same user: not trusted, and the plugin asks there too.
    let other = second.open_in(&running);
    assert!(
        !other.app.trust.is_trusted(),
        "the project the agent put into the list of trusted projects"
    );
    faces.until("acme.takes decided in the second project", || {
        status(&other, "acme.takes").is_some_and(|status| status.state != PluginState::Found)
    });
    let there = status(&other, "acme.takes").unwrap();
    assert!(there.asking.is_some(), "in the second project: {there:#?}");
    other.update(webcyclone_app::close_project);
    running.settle();
    drop(other);

    // The settings read again; the control API turned off and on by the person.
    running.read_files_again();
    nothing_more("the settings read again");
    std::fs::write(profile.settings(), "[app]\ncontrol-api = false\n").unwrap();
    running.read_files_again();
    std::fs::write(profile.settings(), SETTINGS).unwrap();
    running.read_files_again();
    nothing_more("the control API turned off and on");
    assert_eq!(
        run_of_the_person(&faces, &running, "acme.takes", &TAKES_LINES),
        refused,
        "the run of the person at the end"
    );
}

/// A global plugin with a list in a tool window, whose handler of events does nothing.
fn write_rows(config: &Path) {
    let folder = config.join("plugins/acme.rows");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    std::fs::write(
        folder.join("plugin.toml"),
        "id = \"acme.rows\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n\n[[command]]\nid = \"acme.rows.toggle\"\ntitle-key = \"name\"\n\n\
         [[tool-window]]\nid = \"acme.rows.list\"\ntitle-key = \"name\"\nlocation = \"right\"\n\
         toggle-command = \"acme.rows.toggle\"\ncontent = \"list\"\nopen-at-start = false\n",
    )
    .unwrap();
    std::fs::write(folder.join("strings/en.toml"), "name = \"Rows\"\n").unwrap();
    std::fs::write(
        folder.join("src/main.ts"),
        "import { toolWindows, type Plugin } from \"webcyclone:plugin\";\n\
         export default {\n  commandHandler: { run() { toolWindows.toggle(\"acme.rows.list\"); } },\n  \
         toolWindowHandler: {\n    listItems() { return [{ id: \"a\", label: { tag: \"data\", val: \"A\" }, matches: [] }]; },\n    \
         event() {},\n  },\n} satisfies Plugin;\n",
    )
    .unwrap();
}
