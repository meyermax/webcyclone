//! `plugins.port-check` in the running application (step 4 of stage 6, AG-13, AG-6, AG-1, AG-5;
//! docs/decisions/0125, 0129), through the three faces of the API: the sources in `rust/src/` of a plugin compiled
//! under the sandbox of the system with the compiler WebCyclone installed and the closed set of the host; the messages
//! of the compiler with their places, the errors first; the refusals — a plugin that is not there or is built in, one
//! without a port, a computer without the compiler, which only the person allows. On a real toolchain of Rust, which
//! `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names: the data directory of the test gets a link to it where the application
//! installs its own; without the variable the builds are skipped (SKIPPED) and the refusals are checked.

use std::{path::PathBuf, time::Instant};

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_app::RUST_COMPILER_NEEDED;
use webcyclone_core::api::plugins::PortState;

use crate::{
    control_actions::{cache, settle_until, write},
    faces::Faces,
    support::{Profile, Running},
};

const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";

const MANIFEST: &str = "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
    implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n";

/// A global plugin of TypeScript; with `rust`, its port: `rust/src/lib.rs`.
fn plugin(profile: &Profile, id: &str, rust: Option<&str>) -> PathBuf {
    let folder = profile.plugins().join(id);
    write(&folder.join("plugin.toml"), &MANIFEST.replace("{id}", id));
    write(
        &folder.join("strings/en.toml"),
        "name = \"Port\"\ngo = \"Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        "export default { commandHandler: { run() {} } };\n",
    );
    if let Some(source) = rust {
        write(&folder.join("rust/src/lib.rs"), source);
    }
    folder
}

fn port_of(running: &Running, id: &str) -> Option<PortState> {
    let statuses = running.app.plugins.statuses();
    let status = statuses.into_iter().find(|status| status.id == id)?;
    Some(status.port)
}

const WRONG: &str =
    "pub fn count() -> u32 {\n    let text: u32 = String::from(\"x\");\n    text\n}\n";
const RIGHT: &str = "pub fn count() -> u32 {\n    42\n}\n";

/// AG-13, AG-6, AG-1, AG-5: `plugins.port-check` by each face — the refusals before anything is compiled, the person
/// asked for the compiler, then the messages of `rustc` with their places and a check that passes, nothing written.
#[gpui_kit::test]
fn ag13_ag6_a_port_is_checked_by_each_face_with_the_messages_of_the_compiler(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let folder = plugin(&profile, "acme.port", Some(WRONG));
    plugin(&profile, "acme.plain", None);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let data = startup.paths.as_ref().unwrap().data_dir().to_owned();
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    let faces = Faces::start(&profile, &running);
    settle_until(&running, "the port of acme.port is read", |running| {
        port_of(running, "acme.port") == Some(PortState::Project)
    });

    // Refused before anything is compiled, alike by each face.
    let refused = faces.refused("plugins.port-check", json!({"plugin": "acme.nobody"}));
    assert_eq!(refused.code, "plugin.not-found", "{refused:?}");
    let refused = faces.refused("plugins.port-check", json!({"plugin": "editor"}));
    assert_eq!(refused.code, "plugin.built-in", "{refused:?}");
    let refused = faces.refused("plugins.port-check", json!({"plugin": "acme.plain"}));
    assert_eq!(refused.code, "port.no-project", "{refused:?}");
    // No compiler: the agent is told to ask the person, the person is asked in the window; nothing is downloaded.
    let refused = faces.refused("plugins.port-check", json!({"plugin": "acme.port"}));
    assert_eq!(refused.code, "port.toolchain-missing", "{refused:?}");
    assert!(refused.fix.contains("ask the person"), "{refused:?}");
    faces.until("the person is asked about the compiler", || {
        running
            .app
            .services
            .notifications
            .shown("en")
            .iter()
            .any(|shown| shown.id == RUST_COMPILER_NEEDED)
    });
    assert!(
        !data.join("toolchains").exists(),
        "something was downloaded"
    );

    let Some(toolchain) = std::env::var_os(TOOLCHAIN).map(PathBuf::from) else {
        eprintln!(
            "SKIPPED the builds of plugins.port-check: {TOOLCHAIN} names no toolchain of Rust"
        );
        return;
    };
    // The compiler of WebCyclone, where the application installs it.
    let root = running.app.rust_toolchain.root().unwrap();
    std::fs::create_dir_all(root.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&toolchain, &root).unwrap();

    // Cold and again, by the socket: the numbers of the report.
    let started = Instant::now();
    let cold = faces
        .api
        .call("plugins.port-check", json!({"plugin": "acme.port"}));
    let cold_took = started.elapsed();
    let started = Instant::now();
    let again = faces
        .api
        .call("plugins.port-check", json!({"plugin": "acme.port"}));
    assert!(cold.is_ok() && again.is_ok(), "{cold:?} {again:?}");
    eprintln!(
        "plugins.port-check of a plugin of 4 lines: cold {:.2} s, again {:.2} s",
        cold_took.as_secs_f64(),
        started.elapsed().as_secs_f64()
    );

    faces.acts("plugins.port-check", json!({"plugin": "acme.port"}), |face, answer| {
        assert_eq!(answer["plugin"], "acme.port", "{face:?}: {answer}");
        assert_eq!(answer["build"]["passed"], false, "{face:?}: {answer}");
        let first = &answer["build"]["messages"][0];
        assert_eq!(first["level"], "error", "{face:?}: {answer}");
        assert_eq!(first["code"], "E0308", "{face:?}: {answer}");
        assert_eq!(
            first["place"],
            json!({"path": "rust/src/lib.rs", "line": 2, "column": 21, "end_line": 2, "end_column": 38}),
            "{face:?}: {answer}"
        );
        assert_eq!(first["label"], "expected `u32`, found `String`", "{face:?}");
    });
    write(&folder.join("rust/src/lib.rs"), RIGHT);
    faces.acts(
        "plugins.port-check",
        json!({"plugin": "acme.port"}),
        |face, answer| {
            assert_eq!(
                answer["build"],
                json!({"passed": true, "messages": []}),
                "{face:?}: {answer}"
            );
        },
    );
    assert!(
        !folder.join("rust/target").exists(),
        "nothing is written into the folder of the plugin"
    );
    assert_eq!(
        port_of(&running, "acme.port"),
        Some(PortState::Project),
        "the plugin runs on as it did"
    );
}
