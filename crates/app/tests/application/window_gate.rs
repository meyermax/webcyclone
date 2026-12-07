//! The gate of the first frame (PL-3) as an agent meets it (review B of stage 5, finding A1, docs/decisions/0104): no
//! code of a third-party plugin runs before the first frame of the window of its project. `plugins.list` says that a
//! plugin waits for the window, a call that needs its code is refused with what it waits for after a few seconds —
//! not with the limit of a handler —, and once the window draws, the same calls run.

use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use gpui_kit::{TestAppContext, WindowVisibility};
use serde_json::{Value, json};
use webcyclone_control_api::Run;
use webcyclone_core::api::errors::ApiError;

use crate::{
    control_actions::{agent_call_until, call, settle_until, start, write},
    support::Running,
};

/// A method of the agent that waits for the clock of the test: the gate of the first frame has a limit of its own.
fn call_while_time_goes(running: &Running, method: &str, params: Value) -> Result<Value, ApiError> {
    let handlers = webcyclone_app::control::handlers();
    let handler = handlers.get(method).unwrap();
    let input = (handler.read)(params)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let (agent_call, _cancel) = agent_call_until(running, deadline);
    let Run::Long(run) = &handler.run else {
        panic!("{method} waits")
    };
    let pending = running.cx.borrow().update(|cx| run(cx, agent_call, input));
    let answer = Rc::new(RefCell::new(None));
    let put = answer.clone();
    running.cx.borrow().update(|cx| {
        cx.spawn(async move |_| *put.borrow_mut() = Some(pending.await))
            .detach();
    });
    settle_until(running, method, |_| answer.borrow().is_some());
    let answered = answer.borrow_mut().take().unwrap();
    answered?.into_value()
}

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

/// AG-2, AG-6, PL-3: before the first frame of the window a registered plugin `waits-for-window` in `plugins.list`;
/// its command, its freeze — every method that runs its code — are refused with `plugin.not-now` that names the
/// window, not with `call.timeout` of a handler; after the first frame the plugin sleeps and its command runs.
#[gpui_kit::test]
fn ag2_ag6_pl3_a_plugin_waits_for_the_window_until_its_first_frame_and_says_so(
    cx: &mut TestAppContext,
) {
    let (_profile, running) = start(cx, |config| plugin(config, "acme.gate"));
    settle_until(&running, "acme.gate registered", |running| {
        running.app.registry.plugin("acme.gate").is_some()
    });
    assert_eq!(state_of(&running, "acme.gate"), json!("waits-for-window"));
    for (method, params) in [
        ("commands.execute", json!({"command": "acme.gate.go"})),
        ("plugins.freeze", json!({"plugin": "acme.gate"})),
    ] {
        let refused = call_while_time_goes(&running, method, params)
            .expect_err("no code runs before the frame");
        let words = format!("{} {} {}", refused.message, refused.expected, refused.fix);
        assert!(
            refused.code == "plugin.not-now" && words.contains("first frame of the window"),
            "{method}: {refused}"
        );
    }
    let log = call(&running, "plugins.log", json!({"plugin": "acme.gate"})).unwrap();
    assert_eq!(log["lines"], json!([]), "nothing of it ran: {log}");

    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    assert_eq!(state_of(&running, "acme.gate"), json!("sleeping"));
    call(
        &running,
        "commands.execute",
        json!({"command": "acme.gate.go"}),
    )
    .expect("after the first frame its code runs");
    assert_eq!(state_of(&running, "acme.gate"), json!("running"));
}

/// PL-3, AG-6 (review B of stage 5, A1(б), docs/decisions/0104): a window the screen shows keeps the plugins of its
/// project waiting for its first frame, however long; one the screen does not show — covered, on another Space, the
/// display asleep — gets no frame at all, and its plugins run a second after it is hidden: the command of a plugin
/// that the agent runs runs though no frame was drawn.
#[gpui_kit::test]
fn pl3_ag6_a_window_the_screen_does_not_show_lets_its_plugins_run_a_second_after(
    cx: &mut TestAppContext,
) {
    let (_profile, running) = start(cx, |config| plugin(config, "acme.unseen"));
    settle_until(&running, "acme.unseen registered", |running| {
        running.app.registry.plugin("acme.unseen").is_some()
    });
    let clock = |milliseconds| {
        let executor = running.cx.borrow().executor();
        executor.advance_clock(Duration::from_millis(milliseconds));
        running.settle();
    };
    clock(5_000);
    assert_eq!(
        state_of(&running, "acme.unseen"),
        json!("waits-for-window"),
        "a window in sight waits for its frame"
    );
    running
        .cx
        .borrow()
        .simulate_window_visibility_change(running.app.window, WindowVisibility::Hidden);
    running.settle();
    clock(999);
    assert_eq!(state_of(&running, "acme.unseen"), json!("waits-for-window"));
    clock(2);
    assert_eq!(
        state_of(&running, "acme.unseen"),
        json!("sleeping"),
        "hidden without a frame: its plugins may run"
    );
    call(
        &running,
        "commands.execute",
        json!({"command": "acme.unseen.go"}),
    )
    .expect("its code runs without a frame");
    let log = call(&running, "plugins.log", json!({"plugin": "acme.unseen"})).unwrap();
    assert_eq!(log["lines"][0]["text"], json!("went"), "{log}");
}
