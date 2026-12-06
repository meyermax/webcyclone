//! AG-11, AG-10: what a replay does with the answers a recording keeps out or does not have — a mark instead of a
//! secret, a call in flight when the recording ended, a call of a service the plugin stopped waiting for, a call of a
//! service made after the answer of its call.

use serde_json::{Value as Json, json};
use webcyclone_core::testing::wait;
use webcyclone_plugin_host::{Limits, recording::replay::DifferenceKind};

use super::shown;
use crate::{MAIN, World, write, write_plugin};

fn world(permissions: &'static str) -> World {
    let world = World::new(Box::new(move |global, project| {
        write_plugin(global, permissions, MAIN);
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world
}

fn record(world: &World, name: &str, commands: &[&str]) -> String {
    world.start("acme.rec", Some(name)).unwrap();
    for command in commands {
        world
            .run(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let kept = world.stop("acme.rec").unwrap();
    std::fs::read_to_string(kept.file).unwrap()
}

fn put(world: &World, name: &str, text: &str) {
    write(
        &webcyclone_plugin_host::recording::recording_file(&world.folder("acme.rec"), name),
        text,
    );
}

/// AG-11, AG-10: the plugin gets the mark of a withheld secret; what it makes of it — its first four characters — is
/// `not-comparable`, which does not fail the test and says why and what to do. With a value for the test in place of
/// the mark, wherever the plugin sent it on, the same call is compared and passes.
#[test]
fn ag11_ag10_what_the_plugin_makes_of_a_mark_is_not_comparable_until_a_value_is_put_in_its_place() {
    let world = world("secrets = true");
    world.secrets.put("token", "s3cr3t-token-value");
    let text = record(&world, "secret", &["acme.rec.secret"]);
    assert!(!text.contains("s3cr3t-token-value"), "{text}");
    let tested = world.test("acme.rec", Some(&["secret"]), 1).unwrap();
    let differences = &tested.recordings[0].differences;
    assert_eq!(
        differences
            .iter()
            .map(|difference| difference.kind)
            .collect::<Vec<_>>(),
        [DifferenceKind::NotComparable],
        "{}",
        shown(&tested)
    );
    assert!(
        tested.passed(),
        "a difference that is not comparable does not fail"
    );
    let note = &differences[0];
    assert!(note.message.contains("other-arguments"), "{}", note.message);
    assert!(note.message.contains("⟨secret 1⟩"), "{}", note.message);
    assert!(
        note.fix
            .contains("put a value for the test in place of each mark"),
        "{}",
        note.fix
    );
    // The agent puts a value for the test in place of the mark: now the call is compared, and the plugin is right.
    let with_value = text.replace("⟨secret 1⟩", "s3cr3t-token-value");
    put(&world, "secret-with-a-value", &with_value);
    let tested = world
        .test("acme.rec", Some(&["secret-with-a-value"]), 1)
        .unwrap();
    assert_eq!(shown(&tested), "");
    // A change of the plugin in such a call is found then.
    let changed = with_value.replace("\"value\":\"s3cr\"", "\"value\":\"s3cR\"");
    put(&world, "secret-changed", &changed);
    let tested = world
        .test("acme.rec", Some(&["secret-changed"]), 1)
        .unwrap();
    assert_eq!(
        tested.recordings[0]
            .differences
            .iter()
            .map(|difference| difference.kind)
            .collect::<Vec<_>>(),
        [DifferenceKind::OtherArguments],
        "{}",
        shown(&tested)
    );
}

/// AG-11: a call in flight when the recording ended (`unanswered`) is replayed, and its answer is not compared; a call
/// whose recorded call of a service the plugin stopped waiting for (`cancelled`) ends there, as it did.
#[test]
fn ag11_unanswered_and_cancelled_are_replayed_as_they_ended() {
    let world = world("");
    let text = record(&world, "ends", &["acme.rec.count", "acme.rec.sleep"]);
    let mut recording: Json = serde_json::from_str(&text).unwrap();
    // The count: in flight when the recording ended. The sleep: the plugin stopped waiting for it.
    recording["calls"][1]["answer"] = json!({ "unanswered": true });
    recording["calls"][2]["host"][0]["answer"] = json!({ "cancelled": true });
    recording["calls"][2]["host"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    recording["calls"][2]["answer"] = json!({ "cancelled": true });
    // A call after it: had the cancelled call waited for its limit instead of ending there, the replay would stop at
    // a `call.timeout` the recording does not have.
    let mut after = recording["calls"][1].clone();
    after["answer"] = json!({ "ok": null });
    after["host"][0]["args"]["arguments"][1]["value"] = json!("2");
    recording["calls"].as_array_mut().unwrap().push(after);
    put(&world, "ended", &recording.to_string());
    let tested = world.test("acme.rec", Some(&["ended"]), 1).unwrap();
    assert_eq!(shown(&tested), "", "{recording}");
    assert_eq!(tested.recordings[0].replayed, 4);
    // An answer that is not of the type of the handler is refused before anything runs.
    recording["calls"][1]["answer"] = json!({ "ok": "something else" });
    put(&world, "answered", &recording.to_string());
    let error = world
        .test("acme.rec", Some(&["answered"]), 1)
        .expect_err("not of its type");
    assert_eq!(error.code, "recording.invalid", "{error}");
}

/// AG-11: a call of a service the code of a call makes after the answer of the call (`late`) belongs to that call; one
/// the plugin does not make is missing, found when the replay ends, not when the call answers. (The engine of QuickJS
/// leaves what a call did not wait for until the next call runs, so the host records few such calls: the recording here
/// says the plugin made one.) A call of a service in flight when the recording ended never answers; the call into the
/// plugin that did not wait for it answers as it did.
#[test]
fn ag11_a_call_after_the_answer_is_of_its_call() {
    let world = world("");
    let text = record(&world, "later", &["acme.rec.later", "acme.rec.count"]);
    let tested = world.test("acme.rec", Some(&["later"]), 3).unwrap();
    assert_eq!(shown(&tested), "", "{text}");
    let mut recording: Json = serde_json::from_str(&text).unwrap();
    let late = json!({ "fn": "notifications.show", "args": { "notification": "acme.rec.said",
        "arguments": [{ "name": "what", "value": "later" }, { "name": "value", "value": "after the answer" }] },
        "answer": { "ok": null }, "late": true });
    recording["calls"][1]["host"]
        .as_array_mut()
        .unwrap()
        .push(late);
    put(&world, "with-late", &recording.to_string());
    let tested = world.test("acme.rec", Some(&["with-late"]), 1).unwrap();
    let differences = &tested.recordings[0].differences;
    assert_eq!(
        differences
            .iter()
            .map(|difference| difference.kind)
            .collect::<Vec<_>>(),
        [DifferenceKind::MissingCall],
        "{}",
        shown(&tested)
    );
    assert_eq!((differences[0].call, differences[0].host), (1, Some(1)));
    let _ = Limits::default();
}

/// AG-11: a call that began while another one waited for a service (`during`) begins there at the replay too: the
/// command that says the count after a wait says what it said, because the count ran while it waited — at the replay
/// the service answers at once, and without `during` the count would run after it.
#[test]
fn ag11_calls_that_ran_at_once_replay_as_they_ran() {
    let world = world("");
    world.start("acme.rec", Some("at-once")).unwrap();
    let waiting = world
        .test
        .calls
        .run_command("acme.rec.count-later", Vec::new())
        .unwrap();
    // It began in the instance — it is in the recording after `activate` — and waits for 300 ms.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while world
        .plugins
        .recording_now("acme.rec")
        .map_or(0, |now| now.calls)
        < 2
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the command did not begin"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    world.run("acme.rec.count").unwrap();
    wait(waiting).unwrap();
    let kept = world.stop("acme.rec").unwrap();
    let text = std::fs::read_to_string(kept.file).unwrap();
    let recording: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(recording["calls"][2]["during"], json!([[1, 0]]), "{text}");
    assert!(
        text.contains("\"value\":\"count after a wait\"},{\"name\":\"value\",\"value\":\"1\""),
        "{text}"
    );
    let tested = world.test("acme.rec", Some(&["at-once"]), 20).unwrap();
    assert_eq!(shown(&tested), "", "{text}");
}

/// AG-11: a recording of a plugin that never woke while it was recorded has no calls — WebCyclone writes it so —, and
/// its replay passes with nothing replayed.
#[test]
fn ag11_a_recording_without_calls_passes() {
    let world = world("");
    let text = record(&world, "quiet", &[]);
    let recording: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(recording["calls"], json!([]), "{text}");
    let tested = world.test("acme.rec", Some(&["quiet"]), 1).unwrap();
    assert!(tested.passed(), "{}", shown(&tested));
    assert_eq!(
        (tested.recordings[0].calls, tested.recordings[0].replayed),
        (0, 0)
    );
}
