//! The person of a run of an agent (review B of stage 5): the example `control` answers for the person from the lines
//! of its standard input (`crates/app/examples/control/person.rs`) — the question about the permissions of a plugin
//! and the question of trust, with their buttons, as a person in the window. The same code here: what it does the
//! control API does not reach through any face.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_app::{PLUGIN_PERMISSIONS, TRUST_PROJECT};

use crate::{
    control_actions::{cache, settle_until, write},
    faces::Faces,
    support::{Profile, Running},
};

#[path = "../../examples/control/person.rs"]
mod person;

use person::{Answer, Person};

const ASKS: &str = "id = \"acme.asks\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
    implementation = \"ts\"\nmain = \"src/main.ts\"\n\n[permissions]\nprocesses = [\"git\"]\n\n\
    [[command]]\nid = \"acme.asks.go\"\ntitle-key = \"go\"\n";

fn asking(running: &Running) -> bool {
    let statuses = running.app.plugins.statuses();
    statuses
        .iter()
        .any(|status| status.id == "acme.asks" && status.asking.is_some())
}

/// Runs an answer of the person on the executor of the test and waits for it while the clock goes on.
fn answer<F>(running: &Running, what: &str, press: F) -> bool
where
    F: AsyncFnOnce(&mut gpui_kit::AsyncApp) -> bool + 'static,
{
    let done = Rc::new(RefCell::new(None));
    let put = done.clone();
    running.cx.borrow().update(|cx| {
        cx.spawn(async move |cx| *put.borrow_mut() = Some(press(cx).await))
            .detach();
    });
    settle_until(running, what, |_| done.borrow().is_some());
    done.borrow_mut().take().unwrap()
}

/// AG-5 (review B): the person of the example allows a plugin what a line names and nothing more, trusts the project
/// and allows the download of the compiler of Rust when asked, with the buttons of the questions; the commands that
/// show those questions are refused to an agent by the socket, `ctl` and the bridge of MCP alike, and nothing an agent
/// calls answers for the person.
#[gpui_kit::test]
fn ag5_the_person_of_the_example_answers_what_no_face_of_the_api_reaches(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let folder = profile.plugins().join("acme.asks");
    write(&folder.join("plugin.toml"), ASKS);
    write(
        &folder.join("strings/en.toml"),
        "name = \"Asks\"\ngo = \"Go\"\n",
    );
    write(
        &folder.join("src/main.ts"),
        "export default { commandHandler: { run() {} } };\n",
    );
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    let faces = Faces::start(&profile, &running);
    settle_until(&running, "acme.asks asks", asking);

    // What the person answers, no face of the API runs.
    for (command, arguments) in [
        (PLUGIN_PERMISSIONS, json!({"plugin": "acme.asks"})),
        (TRUST_PROJECT, json!({})),
    ] {
        let refused = faces.refused(
            "commands.execute",
            json!({"command": command, "arguments": arguments}),
        );
        assert_eq!(
            refused.code, "control.person-only",
            "{command}: {refused:?}"
        );
    }
    assert!(asking(&running), "nothing of the API allowed it");

    // A line that allows less than the plugin asks for leaves it waiting; a line of something else is refused.
    let mut person = Person::default();
    assert!(person.hear("grant acme.asks processes:git").is_err());
    person.hear("allow acme.asks files.read:project").unwrap();
    let statuses = running.app.plugins.statuses();
    assert_eq!(
        person.look(&statuses),
        vec![Answer::Wait {
            plugin: "acme.asks".into(),
            asked: vec!["processes:git".into()],
        }]
    );
    assert!(person.look(&statuses).is_empty(), "each question once");
    person.hear("trust").unwrap();
    assert!(
        person.trusts_now() && !person.trusts_now(),
        "a line `trust`, one question"
    );
    person.hear("allow * processes:git").unwrap();
    assert!(matches!(
        person.look(&statuses).as_slice(),
        [Answer::Allow { plugin, .. }] if plugin == "acme.asks"
    ));

    // The buttons of the window.
    let (runner, window) = (running.app.runner.clone(), running.app.window);
    let pressed = answer(&running, "Allow is pressed", async move |cx| {
        person::press_allow(&runner, window, "acme.asks", cx).await
    });
    assert!(pressed, "the question about the permissions showed");
    settle_until(&running, "acme.asks allowed", |running| !asking(running));
    let runner = running.app.runner.clone();
    let trusted_before = running.app.trust.is_trusted();
    let pressed = answer(&running, "Trust is pressed", async move |cx| {
        person::press_trust(&runner, window, cx).await
    });
    assert_eq!(
        pressed, !trusted_before,
        "the question of trust shows while it is not trusted"
    );
    settle_until(&running, "the project trusted", |running| {
        running.app.trust.is_trusted()
    });

    // The compiler of Rust (docs/decisions/0129): the person allows its download only when WebCyclone asks, once.
    person.hear("allow-rust-compiler").unwrap();
    let toolchain = running.app.rust_toolchain.clone();
    assert!(
        !person.allows_rust_compiler_now(toolchain.is_asking()),
        "nothing asks yet"
    );
    assert!(toolchain.require().is_err());
    assert!(toolchain.is_asking());
    assert!(person.allows_rust_compiler_now(toolchain.is_asking()));
    assert!(!person.allows_rust_compiler_now(true), "a line, one answer");
    let runner = running.app.runner.clone();
    let pressed = answer(&running, "Download is pressed", async move |cx| {
        person::press_download_rust_compiler(&runner, window, cx).await
    });
    assert!(pressed, "the question about the compiler showed");
    settle_until(&running, "the person answered", |_| !toolchain.is_asking());
}
