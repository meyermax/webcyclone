//! The base of the tests of a method of the control API against the running application, for the tests of this
//! binary: [`api`] starts the channel of a [`Running`] (step 4 of stage 5, docs/decisions/0096; the base is
//! `tests/control_calls/mod.rs`).

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_app::control::ControlStartup;

use crate::support::{Profile, Running};

#[path = "../control_calls/mod.rs"]
mod base;

pub use base::{Answered, Api, Face, schema_problems};

/// The channel of the control API of the application of `running`, with the files of the user of `profile`.
pub fn api<'a>(profile: &Profile, running: &'a Running) -> Api<'a> {
    api_with(profile, running, |_| {})
}

/// The same, with the start changed: `--safe-mode`, other limits.
pub fn api_with<'a>(
    profile: &Profile,
    running: &'a Running,
    change: impl FnOnce(&mut ControlStartup),
) -> Api<'a> {
    let config = profile.settings().parent().unwrap().to_owned();
    let cx = running.cx.borrow().clone();
    Api::start(&cx, &config, || running.settle(), change)
}

/// AG-1, AR-4: a method of the running application answers through the socket, `ctl` and the bridge of MCP alike: one
/// that the thread of the server answers (`app.info`), one that starts on the main thread — here the test — and
/// ends on a thread of its own (`recording.list`), and its refusal.
#[gpui_kit::test]
fn ag1_a_method_of_the_running_application_answers_through_the_three_faces(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let api = api(&profile, &running);
    let info = api.faces("app.info", json!({})).expect("app.info answers");
    assert_eq!(info["pid"], json!(std::process::id()), "{info}");
    // A folder of a global plugin made after the start: the application does not load it (it does not watch the
    // disk in a test), the method lists its recordings.
    let folder = profile.plugins().join("acme.quiet");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.toml"), "id = \"acme.quiet\"\n").unwrap();
    let listed: Answered = api.faces("recording.list", json!({"plugin": "acme.quiet"}));
    assert_eq!(
        listed,
        Ok(json!({"plugin": "acme.quiet", "recordings": []}))
    );
    let refused = api
        .faces("recording.list", json!({"plugin": "acme.nope"}))
        .expect_err("an unknown plugin is refused");
    assert_eq!(refused.code, "plugin.not-found", "{refused:?}");
    // One face at a time; the socket by itself.
    for face in Face::ALL {
        let refused = api.by(face, "recording.list", json!({"plugin": "acme.nope"}));
        assert_eq!(refused.unwrap_err().code, "plugin.not-found", "{face:?}");
    }
    assert_eq!(api.call("app.info", json!({})).unwrap(), info);
    assert!(api.socket().exists());
}

/// AG-1, AG-4: a method whose work a thread of the system finishes for a task of GPUI — here the queue of the
/// repository of the configuration, as every method of step 5 that writes it — answers through the base with the
/// executor that waits for those threads (`Api::with_threads`): a commit of the agent, then nothing more to commit,
/// by each face.
#[gpui_kit::test]
fn ag1_ag4_a_method_a_thread_of_the_system_finishes_answers_with_threads(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let running = profile.start(cx);
    let config = webcyclone_core::Paths::new(profile.settings().parent().unwrap());
    running
        .cx
        .borrow()
        .update(|cx| webcyclone_app::agent_changes::start(&config, true, cx));
    let api = api(&profile, &running).with_threads();
    // The repository is made in the background first: the list waits for it in the queue.
    let history = api.call("changes.list", json!({})).expect("the history");
    assert_eq!(history["changes"][0]["kind"], "initial", "{history}");
    std::fs::write(profile.settings(), "[editor]\nautosave = true\n").unwrap();
    let params = json!({"paths": ["settings.toml"], "message": "autosave"});
    let committed = api
        .call("changes.commit", params.clone())
        .expect("a commit");
    assert!(
        committed["change"]
            .as_str()
            .is_some_and(|change| !change.is_empty()),
        "{committed}"
    );
    for face in Face::ALL {
        let refused = api.by(face, "changes.commit", params.clone()).unwrap_err();
        assert_eq!(refused.code, "changes.nothing", "{face:?}: {refused:?}");
    }
}
