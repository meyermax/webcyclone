//! The acceptance of stage 6 (step 10, docs/plans/stage-6.md, "Как проверяются критерии приёмки"), the third criterion
//! word for word, in the running application on a real toolchain of Rust, which `WEBCYCLONE_TEST_RUST_TOOLCHAIN` names
//! (without it, skipped): `acme.todo` of the examples of the SDK with its port by hand and the recording of its
//! TypeScript that calls every handler (`port_gate`).
//!
//! - "A broken version in Rust is not turned on": a mistake of behaviour in the ported code — the gate refuses, the
//!   TypeScript answers.
//! - "One that fails in its work goes back to the TypeScript without a restart": a version in Rust that panics at its
//!   second call — the person is told, the next call is answered by the TypeScript, the process is the same.
//!
//! The other criteria: AG-12…AG-17 by the tests that carry their ids, the port by an agent and the chain of unfreeze,
//! edit, freeze and port by the runs of the harness of the acceptance (docs/plans/stage-6/report-accept.md).

use std::path::PathBuf;

use gpui_kit::TestAppContext;
use serde_json::{Value, json};
use webcyclone_app::port::PORT_FELL_BACK;
use webcyclone_core::api::plugins::PortState;

use crate::{
    control_actions::{settle_until, write},
    faces::Faces,
    port_gate::{GRANTED, frozen, is_module, port_of, start, todo_with_its_port},
    support::{Profile, Running},
};

const TOOLCHAIN: &str = "WEBCYCLONE_TEST_RUST_TOOLCHAIN";
const ID: &str = "acme.todo";

/// The application with `acme.todo` and its port by hand, frozen, the compiler of WebCyclone linked where the
/// application installs it: the profile, the application, the folder of the plugin, the data of the application.
fn todo_frozen(
    cx: &mut TestAppContext,
    what: &str,
) -> Option<(std::rc::Rc<Profile>, Running, PathBuf, PathBuf)> {
    let Some(toolchain) = std::env::var_os(TOOLCHAIN).map(PathBuf::from) else {
        eprintln!("SKIPPED {what}: {TOOLCHAIN} names no toolchain of Rust");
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

/// How many times the notification `id` was shown.
fn shown(running: &Running, id: &str) -> usize {
    let history = running.app.services.notifications.history("en");
    history.iter().filter(|shown| shown.id == id).count()
}

/// What the status bar of acme.todo says, and how many rows its window lists: the TypeScript says as many marks as it
/// lists.
fn count_and_rows(faces: &Faces) -> (String, usize) {
    let items = faces.api.call("status-bar.items", json!({})).unwrap();
    let text = items["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["plugin"] == ID)
        .map(|item| item["text"].as_str().unwrap_or_default().to_owned())
        .unwrap_or_default();
    let content = faces
        .api
        .call("tool-windows.content", json!({"window": "acme.todo.list"}))
        .unwrap();
    (text, content["elements"].as_array().unwrap().len())
}

/// Criterion 3, AG-14: a mistake of behaviour in the ported code — it counts one mark more than its TypeScript — builds,
/// and the gate refuses it with the difference and its place in the recording; nothing is written, the port stays a
/// project, and the TypeScript answers: its command runs in the TypeScript, the status bar says as many marks as the
/// window lists.
#[gpui_kit::test]
fn ag14_acceptance_a_port_with_a_mistake_of_behaviour_is_refused_and_the_typescript_answers(
    cx: &mut TestAppContext,
) {
    let Some((profile, running, folder, data)) = todo_frozen(cx, "the refused mistake") else {
        return;
    };
    let faces = Faces::start(&profile, &running);
    let froze = faces.api.call("plugins.freeze", json!({"plugin": ID}));
    assert!(froze.is_ok(), "{froze:?}");
    settle_until(&running, "frozen", |running| frozen(running, ID));
    let lib = folder.join("rust/src/lib.rs");
    let right = std::fs::read_to_string(&lib).unwrap();
    let wrong = right.replace(
        "    let count = all().len();\n",
        "    let count = all().len() + 1;\n",
    );
    assert_ne!(wrong, right, "the line that counts");
    write(&lib, &wrong);

    let answer = faces
        .api
        .call("plugins.port-activate", json!({"plugin": ID}))
        .unwrap();
    assert_eq!(answer["active"], false, "{answer}");
    assert_eq!(answer["build"]["passed"], true, "it builds: {answer}");
    assert_eq!(answer["refused"]["code"], "port.replay-differs", "{answer}");
    let difference = &answer["recordings"][0]["differences"][0];
    let place = difference["place"].as_str().unwrap_or_default();
    assert!(
        place.starts_with("recordings/every-handler.json:"),
        "the place in the recording: {difference}"
    );
    assert_ne!(difference["expected"], difference["found"], "{difference}");
    assert!(answer.get("change").is_none(), "{answer}");
    assert!(
        !folder.join("rust/plugin.wasm").exists()
            && !data.join("port-gates/acme.todo.toml").exists(),
        "nothing written"
    );
    assert_eq!(port_of(&running, ID), Some(PortState::Project));

    // The TypeScript answers.
    faces
        .api
        .call("commands.execute", json!({"command": "acme.todo.toggle"}))
        .expect("the window is shown");
    faces
        .api
        .call("commands.execute", json!({"command": "acme.todo.refresh"}))
        .expect("the TypeScript answers");
    assert_eq!(is_module(&running, ID), Some(false), "the TypeScript runs");
    let (text, rows) = count_and_rows(&faces);
    assert_eq!(
        text,
        format!("TODO: {rows}"),
        "as many marks as the window lists"
    );
    assert_eq!(port_of(&running, ID), Some(PortState::Project));
}

/// The arm of `acme.todo.read` of the port by hand that panics at the second call with `src/boom.ts`, a path no
/// recording reads: the gate lets it through, as it lets through what the recordings do not reach. The first call reads
/// as the TypeScript does.
const SECOND: &str = "        READ if format!(\"{args:?}\").contains(\"boom.ts\") && BOOMS.with(|calls| {\n            \
                      calls.set(calls.get() + 1);\n            calls.get() == 2\n        }) => {\n            \
                      panic!(\"acme.todo: the second call with boom.ts\")\n        }\n";

/// The counter of the calls with `src/boom.ts` in the module.
const BOOMS: &str = "\nthread_local! {\n    static BOOMS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };\n}\n";

/// Criterion 3, AG-16: in the running application, a version in Rust that panics at its second call — the first call is
/// the module's, the second fails with the panic and its place in `rust/src/`, the person is told, the next call is
/// answered by the TypeScript, and the process is the same: `app.info` names the same process before and after.
#[gpui_kit::test]
fn ag16_acceptance_a_version_in_rust_that_panics_at_its_second_call_falls_back_in_the_same_process(
    cx: &mut TestAppContext,
) {
    let Some((profile, running, folder, _)) = todo_frozen(cx, "the panic at the second call")
    else {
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
    write(
        &lib,
        &format!(
            "{}{BOOMS}",
            right.replacen(read, &format!("{SECOND}{read}"), 1)
        ),
    );
    let on = faces
        .api
        .call("plugins.port-activate", json!({"plugin": ID}))
        .unwrap();
    assert_eq!(
        on["active"], true,
        "the recordings never read boom.ts: {on}"
    );
    let pid =
        |faces: &Faces| -> Value { faces.api.call("app.info", json!({})).unwrap()["pid"].clone() };
    let before = pid(&faces);
    assert_eq!(before, json!(std::process::id()), "the process of the test");
    let read_boom = || {
        faces.api.call(
            "commands.execute",
            json!({"command": "acme.todo.read", "arguments": {"paths": ["src/boom.ts"]}}),
        )
    };

    read_boom().expect("the first call is the module's");
    assert_eq!(is_module(&running, ID), Some(true), "the module answered");
    assert_eq!(shown(&running, PORT_FELL_BACK), 0);
    let failed = read_boom().expect_err("the second call panics");
    assert!(
        failed.message.contains("the second call with boom.ts"),
        "{failed:?}"
    );
    settle_until(&running, "the person is told", |running| {
        shown(running, PORT_FELL_BACK) == 1
    });
    read_boom().expect("the next call is answered by the TypeScript");
    assert_eq!(is_module(&running, ID), Some(false), "the TypeScript runs");
    let listed = faces.api.call("plugins.list", json!({})).unwrap();
    let port = listed["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plugin| plugin["id"] == ID)
        .unwrap()["port"]
        .clone();
    assert_eq!(port["state"], "fell-back", "{port}");
    assert_eq!(port["reason"]["code"], "plugin.trap", "{port}");
    assert_eq!(
        port["reason"]["source"]["path"], "rust/src/lib.rs",
        "{port}"
    );
    assert_eq!(pid(&faces), before, "the same process");
    running.settle();
    assert_eq!(shown(&running, PORT_FELL_BACK), 1, "told once");
}
