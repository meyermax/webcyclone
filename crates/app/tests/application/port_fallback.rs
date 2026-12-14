//! The fall-back of a version in Rust in its work and its turning on again in the running application (step 7 of stage
//! 6, AG-16, AG-15, AG-1, AG-5; docs/decisions/0133), on a real toolchain of Rust, which
//! `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names (without it, skipped). `acme.todo` of the examples with its port by hand,
//! which panics on a path no recording reads — the gate lets it through, as it lets through what the recordings do not
//! reach —: the call fails with the panic and its place in `rust/src/`, the next is the TypeScript's, the person is
//! told once and Show in Plugins shows the plugin, an agent reads `fell-back` and why; the sources fixed, the person
//! turns it on again with Turn On the Rust Version. And the chain of AG-15 — unfreeze, edit, freeze, port, check, turn
//! on — by each face of the API.

use std::{path::PathBuf, time::Instant};

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_app::port::{PORT_FELL_BACK, PORT_TURNED_ON, PORT_TURNED_ON_FAILED_BEFORE};
use webcyclone_core::api::plugins::PortState;
use webcyclone_plugin_host::lifecycle::port::FellBack;

use crate::{
    control_actions::{settle_until, write},
    control_calls::Face,
    faces::Faces,
    port_gate::{GRANTED, frozen, is_module, port_of, row_says, start, todo_with_its_port},
    support::Running,
};

const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";
const ID: &str = "acme.todo";

/// The line of the port that panics on a path the recordings never read.
const BOOM: &str = "        READ if format!(\"{args:?}\").contains(\"boom.ts\") => {\n            \
                    panic!(\"acme.todo: a path no recording reads, boom.ts\")\n        }\n";

/// How many times the notification `id` was shown.
fn shown(running: &Running, id: &str) -> usize {
    let history = running.app.services.notifications.history("en");
    history.iter().filter(|shown| shown.id == id).count()
}

/// The application with `acme.todo` and its port, frozen, the compiler of WebCyclone linked where the application
/// installs it; `None` without a toolchain.
fn todo_frozen(
    cx: &mut TestAppContext,
) -> Option<(
    std::rc::Rc<crate::support::Profile>,
    Running,
    PathBuf,
    PathBuf,
)> {
    let Some(toolchain) = std::env::var_os(TOOLCHAIN).map(PathBuf::from) else {
        eprintln!("SKIPPED the fall-back of acme.todo: {TOOLCHAIN} names no toolchain of Rust");
        return None;
    };
    let mut folder = PathBuf::new();
    let mut data = PathBuf::new();
    let (profile, running) = start(cx, |profile, at| {
        folder = todo_with_its_port(&profile.plugins());
        write(&at.join(webcyclone_core::GRANTS_FILE), GRANTED);
        data = at.to_owned();
    });
    settle_until(&running, "acme.todo is read with its port", |running| {
        port_of(running, ID) == Some(PortState::Project)
    });
    let root = running.app.rust_toolchain.root().unwrap();
    std::fs::create_dir_all(root.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&toolchain, &root).unwrap();
    Some((profile, running, folder, data))
}

/// AG-16, AG-15, AG-1, AG-5: a version in Rust that panics in its work falls back without a restart; the call that
/// failed has the panic and its place, the next one is answered by the TypeScript; the person is told once, Show in
/// Plugins selects the plugin; `plugins.list`, `plugins.port-info` and the window say `fell-back` and why; the memory
/// is in the data of the application. The same module turned on again without a fix — by an agent, then by the person
/// — is turned on, and the answer and the notification say that it failed before and why (review A of stage 6,
/// question 4); it fails again the same way. The sources fixed, Turn On the Rust Version of the person turns it on
/// again, and the memory is gone.
#[gpui_kit::test]
fn ag16_ag15_acme_todo_falls_back_in_its_work_and_a_person_turns_it_on_again(
    cx: &mut TestAppContext,
) {
    let Some((profile, running, folder, data)) = todo_frozen(cx) else {
        return;
    };
    let faces = Faces::start(&profile, &running);
    let froze = faces.api.call("plugins.freeze", json!({"plugin": ID}));
    assert!(froze.is_ok(), "{froze:?}");
    settle_until(&running, "frozen", |running| frozen(running, ID));
    let lib = folder.join("rust/src/lib.rs");
    let right = std::fs::read_to_string(&lib).unwrap();
    let read = "        READ => {\n";
    assert!(right.contains(read), "the arm of acme.todo.read");
    write(&lib, &right.replacen(read, &format!("{BOOM}{read}"), 1));
    let on = faces
        .api
        .call("plugins.port-activate", json!({"plugin": ID}))
        .unwrap();
    assert_eq!(
        on["active"], true,
        "the recordings never read boom.ts: {on}"
    );
    let execute = |command: &str, arguments: serde_json::Value| {
        faces.api.call(
            "commands.execute",
            json!({"command": command, "arguments": arguments}),
        )
    };
    execute("acme.todo.refresh", json!({})).expect("the module answers");
    assert_eq!(is_module(&running, ID), Some(true));

    let started = Instant::now();
    let failed =
        execute("acme.todo.read", json!({"paths": ["src/boom.ts"]})).expect_err("it panics");
    execute("acme.todo.refresh", json!({})).expect("the TypeScript answers");
    eprintln!(
        "acme.todo in the application: from the call that failed to the answer of the TypeScript {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    assert!(
        failed.message.contains("a path no recording reads"),
        "{failed:?}"
    );
    assert_eq!(is_module(&running, ID), Some(false), "the TypeScript runs");
    let listed = faces.api.call("plugins.list", json!({})).unwrap();
    let todo = listed["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plugin| plugin["id"] == ID)
        .unwrap()
        .clone();
    let reason = &todo["port"]["reason"];
    assert_eq!(todo["port"]["state"], "fell-back", "{todo}");
    assert_eq!(reason["code"], "plugin.trap", "{reason}");
    // The place of the panic, from a module of the builder of the application.
    assert_eq!(reason["source"]["path"], "rust/src/lib.rs", "{reason}");
    let info = faces
        .faces("plugins.port-info", json!({"plugin": ID}))
        .unwrap();
    assert_eq!(info["port"], todo["port"], "{info}");
    let memory = FellBack::read(&data, ID).expect("the memory of the fall-back");
    assert_eq!(memory.reason.code, "plugin.trap");
    settle_until(&running, "the person is told", |running| {
        shown(running, PORT_FELL_BACK) == 1
    });
    execute("acme.todo.refresh", json!({})).expect("the TypeScript again");
    running.settle();
    assert_eq!(shown(&running, PORT_FELL_BACK), 1, "told once");
    settle_until(&running, "the window says it fell back", |running| {
        row_says(
            running,
            ID,
            "its version in Rust failed and its TypeScript runs again",
        )
    });
    #[cfg(feature = "builtin-plugins")]
    {
        running.execute(webcyclone_app::port::SHOW_FELL_BACK, Vec::new());
        settle_until(&running, "Show in Plugins selects it", |running| {
            running.plugin_row(ID).is_some_and(|row| row.ends_with('*'))
        });
    }

    // The same module again, without a fix: an agent turns it on, and the answer says it failed before; it fails again.
    // The notification of the same fall-back is not shown twice: the same text again changes nothing on the screen.
    let fails_again = || {
        execute("acme.todo.read", json!({"paths": ["src/boom.ts"]})).expect_err("it panics again");
        settle_until(&running, "it fell back again", |running| {
            matches!(port_of(running, ID), Some(PortState::FellBack(_)))
                && FellBack::read(&data, ID).is_some()
        });
        assert_ne!(is_module(&running, ID), Some(true), "the TypeScript runs");
    };
    let again = faces
        .api
        .call("plugins.port-activate", json!({"plugin": ID}))
        .unwrap();
    assert_eq!(again["active"], true, "{again}");
    assert_eq!(again["failed_before"]["code"], "plugin.trap", "{again}");
    assert!(
        again["failed_before"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("a path no recording reads")),
        "{again}"
    );
    assert!(FellBack::read(&data, ID).is_none(), "turned on anew");
    fails_again();
    // The person turns the same module on: the notification says it failed before.
    running.execute(
        "plugins.turn-on-rust",
        vec![webcyclone_core::api::commands::Argument::new("plugin", ID)],
    );
    settle_until(
        &running,
        "turned on again by the person, told why",
        |running| {
            port_of(running, ID) == Some(PortState::Active)
                && shown(running, PORT_TURNED_ON_FAILED_BEFORE) == 1
        },
    );
    assert_eq!(shown(&running, PORT_TURNED_ON), 0);
    fails_again();

    // The sources fixed: the person turns it on again, without an agent.
    write(&lib, &right);
    running.execute(
        "plugins.turn-on-rust",
        vec![webcyclone_core::api::commands::Argument::new("plugin", ID)],
    );
    settle_until(&running, "turned on again by the person", |running| {
        port_of(running, ID) == Some(PortState::Active) && shown(running, PORT_TURNED_ON) == 1
    });
    assert!(FellBack::read(&data, ID).is_none(), "the memory is gone");
    assert_eq!(
        shown(&running, PORT_TURNED_ON_FAILED_BEFORE),
        1,
        "another module: nothing failed before"
    );
    execute("acme.todo.read", json!({"paths": ["src/boom.ts"]})).expect("fixed");
    assert_eq!(is_module(&running, ID), Some(true));
}

/// AG-15, AG-1: the frozen TypeScript stays the specification — unfreeze turns the version in Rust off, the
/// TypeScript is edited, frozen, ported again with its sources in Rust as the start, checked and turned on again: one
/// chain of methods, as often as needed, by each face.
#[gpui_kit::test]
fn ag15_ag1_unfreeze_edit_freeze_port_check_and_turn_on_again_by_each_face(
    cx: &mut TestAppContext,
) {
    let Some((profile, running, folder, _)) = todo_frozen(cx) else {
        return;
    };
    let faces = Faces::start(&profile, &running);
    let froze = faces.api.call("plugins.freeze", json!({"plugin": ID}));
    assert!(froze.is_ok(), "{froze:?}");
    settle_until(&running, "frozen", |running| frozen(running, ID));
    let on = faces
        .api
        .call("plugins.port-activate", json!({"plugin": ID}))
        .unwrap();
    assert_eq!(on["active"], true, "{on}");
    let lib = folder.join("rust/src/lib.rs");
    let main = folder.join("src/main.ts");
    for (round, face) in Face::ALL.into_iter().enumerate() {
        let by = |method: &str| {
            faces
                .api
                .by(face, method, json!({"plugin": ID}))
                .unwrap_or_else(|error| panic!("{method} by {face:?}: {error:?}"))
        };
        let sources = std::fs::read_to_string(&lib).unwrap();
        let unfrozen = by("plugins.unfreeze");
        assert_eq!(
            unfrozen["plugin"]["port"]["state"], "stale",
            "{face:?}: {unfrozen}"
        );
        settle_until(&running, "a draft", |running| !frozen(running, ID));
        let text = std::fs::read_to_string(&main).unwrap();
        write(&main, &format!("{text}\n// edited in round {round}\n"));
        by("plugins.freeze");
        settle_until(&running, "frozen again", |running| frozen(running, ID));
        assert!(
            matches!(port_of(&running, ID), Some(PortState::Stale(_))),
            "{face:?}: another snapshot"
        );
        let ported = by("plugins.port");
        assert_eq!(
            ported["task"]["written"],
            json!([]),
            "{face:?}: the sources stay"
        );
        assert_eq!(std::fs::read_to_string(&lib).unwrap(), sources, "{face:?}");
        let checked = by("plugins.port-check");
        assert_eq!(checked["build"]["passed"], true, "{face:?}: {checked}");
        let activated = by("plugins.port-activate");
        assert_eq!(activated["active"], true, "{face:?}: {activated}");
        assert_eq!(port_of(&running, ID), Some(PortState::Active), "{face:?}");
    }
}
