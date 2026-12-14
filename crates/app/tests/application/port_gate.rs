//! `plugins.port-activate` and `plugins.port-info` in the running application (step 6 of stage 6, AG-14, AG-6, AG-1,
//! AG-4, SEC-1; docs/decisions/0125, 0131), through the three faces of the API: the gate refuses what it cannot check
//! before anything is built — a plugin that is not there or is built in, a draft, one without a port, one without
//! recordings — and names the handlers no recording calls; on a real toolchain of Rust, which
//! `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names, `acme.todo` of the examples of the SDK with its port by hand in `rust/src/`
//! (the sources of `crates/plugin_host/tests/rust_guest/modules/acme-todo`) and the recording of its TypeScript that
//! calls every handler (`port_gate/every-handler.json`, made by the test of the host `recording
//! rust_guest::ag14_the_recording_of_the_typescript_replays_against_the_module`, which writes it into
//! `target/tmp/acme.todo.every-handler.json`) is turned on: its command answers from the module, the window Plugins
//! and `plugins.list` say so, and the rollback of the change turns it off.

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_core::api::plugins::PortState;
use webcyclone_plugin_host::lifecycle::port::Checked;

use crate::{
    control_actions::{cache, settle_until, write},
    faces::{Back, Faces},
    support::{Profile, Running},
};

const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";

const MANIFEST: &str = "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
    implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n";

/// The permissions the person gave `acme.todo` before (docs/decisions/0078).
pub(crate) const GRANTED: &str = "format = 1\n\n[[plugin]]\nid = \"acme.todo\"\nplace = \"global\"\n\
                       granted = [\"files.read:project\"]\n";

/// A global plugin of TypeScript with one command; with `rust`, its port: `rust/src/lib.rs`.
fn plugin(profile: &Profile, id: &str, rust: bool) -> PathBuf {
    let folder = profile.plugins().join(id);
    write(&folder.join("plugin.toml"), &MANIFEST.replace("{id}", id));
    write(
        &folder.join("strings/en.toml"),
        "name = \"Gate\"\ngo = \"Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        "export default { commandHandler: { run() {} } };\n",
    );
    if rust {
        write(
            &folder.join("rust/src/lib.rs"),
            "pub fn answer() -> u32 {\n    42\n}\n",
        );
    }
    folder
}

pub(crate) fn status_of(
    running: &Running,
    id: &str,
) -> Option<webcyclone_plugin_host::lifecycle::PluginStatus> {
    let statuses = running.app.plugins.statuses();
    statuses.into_iter().find(|status| status.id == id)
}

pub(crate) fn port_of(running: &Running, id: &str) -> Option<PortState> {
    status_of(running, id).map(|status| status.port)
}

pub(crate) fn frozen(running: &Running, id: &str) -> bool {
    status_of(running, id).is_some_and(|status| status.frozen)
}

/// Whether the code that answers for `id` now is a module in Rust; `None` while none is loaded.
pub(crate) fn is_module(running: &Running, id: &str) -> Option<bool> {
    running
        .app
        .plugins
        .running(id)
        .map(|running| running.is_module())
}

/// Whether the row of the plugin in the window Plugins says `what`; without the built-in plugin of the window there is
/// no row to read (AR-1), and nothing to compare.
#[cfg(feature = "builtin-plugins")]
pub(crate) fn row_says(running: &Running, id: &str, what: &str) -> bool {
    running.plugin_row(id).is_some_and(|row| row.contains(what))
}

#[cfg(not(feature = "builtin-plugins"))]
pub(crate) fn row_says(_: &Running, _: &str, _: &str) -> bool {
    true
}

/// The application with the plugins `make` writes into the folder of the global plugins, the window Plugins open and
/// the faces of the API started.
pub(crate) fn start(
    cx: &mut TestAppContext,
    make: impl FnOnce(&Profile, &Path),
) -> (std::rc::Rc<Profile>, Running) {
    let profile = Profile::new();
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let data = startup.paths.as_ref().unwrap().data_dir().to_owned();
    make(&profile, &data);
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    #[cfg(feature = "builtin-plugins")]
    running.execute(webcyclone_builtin_plugins::TOGGLE, Vec::new());
    running.settle();
    (profile, running)
}

/// AG-14, AG-6, AG-1: what the gate cannot check is refused alike by each face before anything is built — the person
/// is not asked for the compiler —, and a plugin whose recordings call no command is not turned on: its answer names
/// the handler, its TypeScript runs on. `plugins.port-info` says the same of it by each face, and the window Plugins
/// that its TypeScript runs.
#[gpui_kit::test]
fn ag14_ag6_ag1_the_gate_refuses_what_it_cannot_check_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx, |profile, _| {
        plugin(profile, "acme.plain", false);
        plugin(profile, "acme.draft", true);
        plugin(profile, "acme.unrecorded", true);
        plugin(profile, "acme.half", true);
    });
    let faces = Faces::start(&profile, &running);
    for id in ["acme.draft", "acme.unrecorded", "acme.half"] {
        settle_until(&running, "the port is read", |running| {
            port_of(running, id) == Some(PortState::Project)
        });
    }
    // A recording that only activates the plugin: no command is called.
    let started = faces.api.call(
        "recording.start",
        json!({"plugin": "acme.half", "name": "quiet"}),
    );
    assert!(started.is_ok(), "{started:?}");
    let stopped = faces
        .api
        .call("recording.stop", json!({"plugin": "acme.half"}));
    assert!(stopped.is_ok(), "{stopped:?}");
    for id in ["acme.plain", "acme.unrecorded", "acme.half"] {
        let frozen_now = faces.api.call("plugins.freeze", json!({"plugin": id}));
        assert!(frozen_now.is_ok(), "{id}: {frozen_now:?}");
        settle_until(&running, "frozen", |running| frozen(running, id));
    }

    let refused = |id: &str| faces.refused("plugins.port-activate", json!({"plugin": id}));
    assert_eq!(refused("acme.nobody").code, "plugin.not-found");
    assert_eq!(refused("editor").code, "plugin.built-in");
    let draft = refused("acme.draft");
    assert_eq!(draft.code, "plugin.not-frozen", "{draft:?}");
    assert!(draft.fix.contains("freeze"), "{draft:?}");
    assert_eq!(refused("acme.plain").code, "port.no-project");
    let none = refused("acme.unrecorded");
    assert_eq!(none.code, "recording.none", "{none:?}");
    assert!(
        !running
            .app
            .services
            .notifications
            .shown("en")
            .iter()
            .any(|shown| shown.id == webcyclone_app::RUST_COMPILER_NEEDED),
        "nothing was asked of the person"
    );

    faces.acts(
        "plugins.port-activate",
        json!({"plugin": "acme.half"}),
        |face, answer| {
            assert_eq!(answer["active"], false, "{face:?}: {answer}");
            assert_eq!(
                answer["refused"]["code"], "port.uncovered-handlers",
                "{face:?}: {answer}"
            );
            assert!(
                answer["refused"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("command-handler.run"),
                "{face:?}: {answer}"
            );
            assert_eq!(
                answer["uncovered"],
                json!(["command-handler.run"]),
                "{face:?}"
            );
            assert_eq!(answer["recordings"], json!([]), "{face:?}");
            assert_eq!(answer["plugin"]["port"]["state"], "project", "{face:?}");
        },
    );
    let info = faces
        .faces("plugins.port-info", json!({"plugin": "acme.half"}))
        .unwrap();
    let sources = profile.plugins().join("acme.half/rust/src");
    assert_eq!(info["port"], json!({"state": "project"}), "{info}");
    assert_eq!(info["sources"], sources.display().to_string(), "{info}");
    assert!(info.get("checked").is_none(), "nothing checked yet: {info}");
    assert_eq!(info["uncovered"], json!(["command-handler.run"]), "{info}");
    assert_eq!(info["machine"]["compiler"], "missing", "{info}");
    assert_eq!(info["machine"]["sandbox"], true, "{info}");
    let plain = faces
        .faces("plugins.port-info", json!({"plugin": "acme.plain"}))
        .unwrap();
    assert_eq!(plain["port"], json!({"state": "none"}), "{plain}");
    assert!(plain.get("sources").is_none(), "{plain}");
    assert_eq!(plain["uncovered"], json!([]), "no port, nothing to cover");
    assert_eq!(
        faces
            .refused("plugins.port-info", json!({"plugin": "editor"}))
            .code,
        "plugin.built-in"
    );
    settle_until(&running, "the window says the TypeScript runs", |running| {
        row_says(
            running,
            "acme.half",
            "its port to Rust is begun, its TypeScript runs",
        )
    });

    // SEC-1: a module and a mark the agent wrote into the folder and committed turn nothing on — only the record of the
    // gate in the data of the application does, which is outside of the configuration an agent changes.
    let half = profile.plugins().join("acme.half");
    let forged = b"\0asm forged".to_vec();
    let sha = webcyclone_plugin_host::Module::of(forged.clone())
        .sha256()
        .to_owned();
    std::fs::write(half.join("rust/plugin.wasm"), &forged).unwrap();
    write(
        &half.join("rust/rust.toml"),
        &format!("plugin = \"acme.half\"\nmodule = \"{sha}\"\nrecordings = [\"quiet\"]\n"),
    );
    let committed = faces.api.call(
        "changes.commit",
        json!({"plugin": "acme.half", "message": "my own module"}),
    );
    assert!(committed.is_ok(), "{committed:?}");
    let reloaded = faces
        .api
        .call("plugins.reload", json!({"plugin": "acme.half"}));
    assert!(reloaded.is_ok(), "{reloaded:?}");
    assert_eq!(port_of(&running, "acme.half"), Some(PortState::Project));
    // The record is outside of what an agent commits or rolls back, also where the data of the application and the
    // configuration are one directory (WEBCYCLONE_CONFIG_DIR, this test).
    assert!(!webcyclone_config_repository::rules::is_configuration(
        "port-gates/acme.half.toml"
    ));
}

/// The folder of `acme.todo` of the examples in the folder of global plugins `plugins`, with its port in Rust by hand
/// and the recording of its TypeScript that calls every handler.
pub(crate) fn todo_with_its_port(plugins: &Path) -> PathBuf {
    let folder = plugins.join("acme.todo");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples/acme.todo");
    copy(&examples, &folder);
    let sources = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../plugin_host/tests/rust_guest/modules/acme-todo/src");
    copy(&sources, &folder.join("rust/src"));
    write(
        &folder.join("recordings/every-handler.json"),
        include_str!("port_gate/every-handler.json"),
    );
    folder
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let path = entry.path();
        match path.is_dir() {
            true => copy(&path, &to.join(entry.file_name())),
            false => {
                std::fs::copy(&path, to.join(entry.file_name())).unwrap();
            }
        }
    }
}

/// The SHA-256 of a file, in hex.
pub(crate) fn sha256_of(path: &Path) -> String {
    webcyclone_plugin_host::Module::of(std::fs::read(path).unwrap())
        .sha256()
        .to_owned()
}

/// AG-14, AG-1, AG-4, SEC-1: on a real toolchain, `acme.todo` with its port by hand is turned on by each face: built,
/// its recording replayed against the module without a difference, the record in the data of the application, the
/// module and the mark in its folder as the change of the agent; its command answers from the module without a
/// restart, `plugins.list`, `plugins.port-info` and the window Plugins say so. The rollback of the change by the next
/// face turns it off: its TypeScript answers again. The cold and warm times of the gate are the numbers of the report.
#[gpui_kit::test]
fn ag14_ag1_ag4_sec1_acme_todo_is_turned_on_by_each_face_and_rolled_back(cx: &mut TestAppContext) {
    let Some(toolchain) = std::env::var_os(TOOLCHAIN).map(PathBuf::from) else {
        eprintln!("SKIPPED the gate of acme.todo: {TOOLCHAIN} names no toolchain of Rust");
        return;
    };
    let mut folder = PathBuf::new();
    let mut data = PathBuf::new();
    let (profile, running) = start(cx, |profile, at| {
        folder = todo_with_its_port(&profile.plugins());
        write(&at.join(webcyclone_core::GRANTS_FILE), GRANTED);
        data = at.to_owned();
    });
    let faces = Faces::start(&profile, &running);
    settle_until(&running, "acme.todo is read with its port", |running| {
        port_of(running, "acme.todo") == Some(PortState::Project)
    });
    let froze = faces
        .api
        .call("plugins.freeze", json!({"plugin": "acme.todo"}));
    assert!(froze.is_ok(), "{froze:?}");
    settle_until(&running, "frozen", |running| frozen(running, "acme.todo"));
    // The compiler of WebCyclone, where the application installs it.
    let root = running.app.rust_toolchain.root().unwrap();
    std::fs::create_dir_all(root.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&toolchain, &root).unwrap();
    let info = faces
        .faces("plugins.port-info", json!({"plugin": "acme.todo"}))
        .unwrap();
    assert_eq!(info["uncovered"], json!([]), "{info}");
    assert_eq!(info["machine"]["compiler"], "installed", "{info}");

    let module = folder.join("rust/plugin.wasm");
    let record = data.join("port-gates/acme.todo.toml");

    // Sources that do not build, then a version that counts one more than its TypeScript: not turned on, its TypeScript
    // runs on, nothing written; the answer has the messages of the compiler, then each difference with its place in
    // the recording.
    let lib = folder.join("rust/src/lib.rs");
    let right = std::fs::read_to_string(&lib).unwrap();
    let refused_by_socket = |what: &str| {
        let answer = faces
            .api
            .call("plugins.port-activate", json!({"plugin": "acme.todo"}))
            .unwrap_or_else(|error| panic!("{what}: {error:?}"));
        assert_eq!(answer["active"], false, "{what}: {answer}");
        assert!(answer.get("change").is_none(), "{what}: {answer}");
        assert!(
            !module.exists() && !record.exists(),
            "{what}: nothing written"
        );
        assert_eq!(
            port_of(&running, "acme.todo"),
            Some(PortState::Project),
            "{what}"
        );
        answer
    };
    write(&lib, &format!("{right}\nfn broken() -> u32 {{ \"no\" }}\n"));
    let failed = refused_by_socket("does not build");
    assert_eq!(failed["refused"]["code"], "port.build-failed", "{failed}");
    assert_eq!(failed["build"]["passed"], false, "{failed}");
    assert_eq!(failed["build"]["messages"][0]["level"], "error", "{failed}");
    assert_eq!(
        failed["build"]["messages"][0]["place"]["path"], "rust/src/lib.rs",
        "{failed}"
    );
    assert_eq!(failed["recordings"], json!([]), "{failed}");
    let wrong = right.replace(
        "    let count = all().len();\n",
        "    let count = all().len() + 1;\n",
    );
    assert_ne!(wrong, right, "the line that counts");
    write(&lib, &wrong);
    let differs = refused_by_socket("counts one more");
    assert_eq!(
        differs["refused"]["code"], "port.replay-differs",
        "{differs}"
    );
    assert_eq!(differs["build"]["passed"], true, "{differs}");
    let replayed = &differs["recordings"][0];
    assert_eq!(replayed["passed"], false, "{differs}");
    let place = replayed["differences"][0]["place"].as_str().unwrap();
    assert!(
        place.starts_with("recordings/every-handler.json:"),
        "{place}"
    );
    write(&lib, &right);
    // A recording its frozen TypeScript does not pass — made on other code, here a file changed by hand —: refused by
    // its name before the version in Rust is replayed (review A of stage 6, finding 2).
    let other_code = folder.join("recordings/other-code.json");
    let recorded = include_str!("port_gate/every-handler.json");
    let changed = recorded
        .replacen("\"name\": \"every-handler\"", "\"name\": \"other-code\"", 1)
        .replacen(
            "TODO: write the readme",
            "TODO: write the readme, by other code",
            1,
        );
    assert_ne!(changed, recorded);
    write(&other_code, &changed);
    let other = refused_by_socket("a recording of other code");
    assert_eq!(
        other["refused"]["code"], "port.recording-of-other-code",
        "{other}"
    );
    let names: Vec<&str> = other["recordings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|replayed| replayed["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["other-code"], "{other}");
    assert_eq!(other["recordings"][0]["passed"], false, "{other}");
    std::fs::remove_file(&other_code).unwrap();

    let took = std::cell::Cell::new(Instant::now());
    faces.writes(
        "plugins.port-activate",
        Back::BeforeTheCall,
        |_| {
            took.set(Instant::now());
            json!({"plugin": "acme.todo"})
        },
        |face, answer| {
            eprintln!(
                "plugins.port-activate of acme.todo by {face:?}: {:.2} s",
                took.get().elapsed().as_secs_f64()
            );
            assert_eq!(answer["active"], true, "{face:?}: {answer}");
            assert!(answer.get("refused").is_none(), "{face:?}: {answer}");
            assert_eq!(answer["build"]["passed"], true, "{face:?}");
            assert_eq!(answer["uncovered"], json!([]), "{face:?}");
            let replayed = &answer["recordings"][0];
            assert_eq!(replayed["name"], "every-handler", "{face:?}");
            assert_eq!(replayed["passed"], true, "{face:?}: {replayed}");
            assert_eq!(replayed["calls"], replayed["replayed"], "{face:?}");
            assert_eq!(
                answer["plugin"]["port"],
                json!({"state": "active"}),
                "{face:?}"
            );
            // The record of this computer and the module of the folder are the same module.
            let checked = Checked::read(&data, "acme.todo").expect("the record of the gate");
            assert_eq!(checked.module, sha256_of(&module), "{face:?}");
            assert_eq!(checked.recordings, ["every-handler"], "{face:?}");
            assert!(
                folder.join("rust/rust.toml").is_file(),
                "{face:?}: the mark"
            );
            // Its command answers from the module, without a restart.
            let ran = faces
                .api
                .call("commands.execute", json!({"command": "acme.todo.refresh"}));
            assert!(ran.is_ok(), "{face:?}: {ran:?}");
            assert_eq!(is_module(&running, "acme.todo"), Some(true), "{face:?}");
            let listed = faces.api.call("plugins.list", json!({})).unwrap();
            let todo = listed["plugins"]
                .as_array()
                .unwrap()
                .iter()
                .find(|plugin| plugin["id"] == "acme.todo")
                .unwrap()
                .clone();
            assert_eq!(todo["port"], json!({"state": "active"}), "{face:?}");
            let info = faces
                .api
                .call("plugins.port-info", json!({"plugin": "acme.todo"}))
                .unwrap();
            assert_eq!(info["port"], json!({"state": "active"}), "{face:?}: {info}");
            assert_eq!(info["checked"]["module"], sha256_of(&module), "{face:?}");
            assert_eq!(
                info["checked"]["contract"],
                webcyclone_core::api::VERSION,
                "{face:?}"
            );
            settle_until(
                &running,
                "the window says the version in Rust runs",
                |running| row_says(running, "acme.todo", "its version in Rust runs"),
            );
        },
        |face| {
            settle_until(&running, "turned off by the rollback", |running| {
                port_of(running, "acme.todo") == Some(PortState::Project)
            });
            assert!(
                !module.exists(),
                "{face:?}: the module went with the change"
            );
            let ran = faces
                .api
                .call("commands.execute", json!({"command": "acme.todo.refresh"}));
            assert!(ran.is_ok(), "{face:?}: {ran:?}");
            assert_eq!(
                is_module(&running, "acme.todo"),
                Some(false),
                "{face:?}: its TypeScript answers again"
            );
            settle_until(&running, "the window says the TypeScript runs", |running| {
                row_says(running, "acme.todo", "its TypeScript runs")
            });
        },
    );
}
