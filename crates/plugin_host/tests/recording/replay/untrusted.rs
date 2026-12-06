//! AG-11, SEC-1: a recording is an untrusted file — an agent may have written it. One that is not a recording of this
//! format and contract, damaged, too large, a link out of the folder of the plugin, of another plugin, is refused with
//! its code, its place and what to do, before anything of it runs. One written by hand to make the replay do more than
//! the recording says gets nothing: the services answer from the recording, the limits stop the plugin, and the replay
//! stops at its deadline whatever the recording says of the calls that run at once.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use serde_json::{Value as Json, json};
use webcyclone_core::{api::errors::ApiError, testing::wait};
use webcyclone_plugin_host::recording::{
    self,
    replay::{Bounds, DifferenceKind, LONGEST_FILE},
};

use super::shown;
use crate::{MAIN, World, write, write_plugin};

fn world() -> World {
    let world = World::new(Box::new(|global, project| {
        write_plugin(global, "files = { read = [\"project\"] }", MAIN);
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world
}

/// A recording made by the host: `activate` and two commands.
fn recorded(world: &World) -> Json {
    static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let name = format!(
        "made-{}",
        MADE.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    );
    world.start("acme.rec", Some(&name)).unwrap();
    world.run("acme.rec.count").unwrap();
    world.run("acme.rec.go").unwrap();
    let kept = world.stop("acme.rec").unwrap();
    serde_json::from_str(&std::fs::read_to_string(kept.file).unwrap()).unwrap()
}

fn put(world: &World, name: &str, text: &str) {
    write(
        &recording::recording_file(&world.folder("acme.rec"), name),
        text,
    );
}

fn refused(world: &World, name: &str) -> ApiError {
    let calls = world.status("acme.rec").unwrap().account.calls;
    let error = world
        .test("acme.rec", Some(&[name]), 1)
        .expect_err("refused");
    assert_eq!(
        world.status("acme.rec").unwrap().account.calls,
        calls,
        "the plugin that runs is not called"
    );
    error
}

/// AG-11, AG-6: another format or another contract is `recording.other-version`, which says to record again.
#[test]
fn ag11_ag6_a_recording_of_another_version_is_refused() {
    let world = world();
    let mut recording = recorded(&world);
    recording["format"] = json!("webcyclone-recording/2");
    put(&world, "newer-format", &recording.to_string());
    let error = refused(&world, "newer-format");
    assert_eq!(error.code, "recording.other-version", "{error}");
    assert!(error.message.contains("webcyclone-recording/2"), "{error}");
    assert!(error.fix.contains("record the scenario again"), "{error}");
    let mut recording = recorded(&world);
    recording["api"] = json!("0.3.0");
    put(&world, "older-contract", &recording.to_string());
    let error = refused(&world, "older-contract");
    assert_eq!(error.code, "recording.other-version", "{error}");
    assert!(error.message.contains("0.3.0"), "{error}");
}

/// AG-11, AG-6: a damaged recording is `recording.invalid` with the place — the line of the file and the value that
/// is not of its type —, and nothing of it ran.
#[test]
fn ag11_ag6_a_damaged_recording_is_refused_with_its_place() {
    let world = world();
    let recording = recorded(&world);
    let text = recording.to_string();
    // Not JSON: cut in the middle.
    put(&world, "cut", &text[..text.len() / 2]);
    let error = refused(&world, "cut");
    assert_eq!(error.code, "recording.invalid", "{error}");
    assert!(error.place.starts_with("recordings/cut.json:"), "{error}");
    assert!(error.message.contains("not JSON"), "{error}");
    // A value of another type, at its place.
    let mut wrong = recording.clone();
    wrong["calls"][1]["host"][0]["args"] = json!({ "notification": 7, "arguments": [] });
    put(&world, "wrong-type", &file_text(&wrong));
    let error = refused(&world, "wrong-type");
    assert_eq!(error.code, "recording.invalid", "{error}");
    assert!(
        error
            .message
            .contains("calls[1].host[0].args.notification: expected text"),
        "{error}"
    );
    let line = error
        .place
        .rsplit(':')
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let wrong_text = file_text(&wrong);
    assert!(
        wrong_text
            .lines()
            .nth(line - 1)
            .unwrap()
            .contains("\"notification\":7"),
        "the line of the call of the service: {error}"
    );
    // Functions that are not of the contract, a service called as a handler, a handler as a service.
    for (case, change) in [
        (
            "unknown",
            json!({ "call": "command-handler.explode", "args": {}, "host": [], "answer": { "ok": null } }),
        ),
        (
            "service-as-handler",
            json!({ "call": "storage.set", "args": {}, "host": [], "answer": { "ok": null } }),
        ),
        (
            "handler-as-service",
            json!({ "call": "command-handler.run", "args": { "command": "acme.rec.count", "args": [] },
                    "host": [{ "fn": "command-handler.run", "args": {}, "answer": { "ok": null } }],
                    "answer": { "ok": null } }),
        ),
        (
            "during-later",
            json!({ "call": "command-handler.run", "during": [[9, 0]], "args": { "command": "acme.rec.count", "args": [] },
                    "host": [], "answer": { "ok": null } }),
        ),
    ] {
        let mut changed = recording.clone();
        changed["calls"][1] = change;
        put(&world, case, &file_text(&changed));
        let error = refused(&world, case);
        assert_eq!(error.code, "recording.invalid", "{case}: {error}");
        assert!(error.message.contains("calls[1]"), "{case}: {error}");
    }
    // The first call is `activate`.
    let mut headless = recording.clone();
    headless["calls"].as_array_mut().unwrap().remove(0);
    put(&world, "headless", &file_text(&headless));
    let error = refused(&world, "headless");
    assert!(error.message.contains("begins with `activate`"), "{error}");
    // Of another plugin.
    let mut other = recording;
    other["plugin"] = json!("acme.other");
    put(&world, "of-another", &file_text(&other));
    let error = refused(&world, "of-another");
    assert!(error.message.contains("acme.other"), "{error}");
}

/// AG-11, REL-1: a file larger than a recording can be — 8 MiB, twice the limit of a recording — is refused before it
/// is read.
#[test]
fn ag11_a_huge_recording_is_refused_before_it_is_read() {
    let world = world();
    let path = recording::recording_file(&world.folder("acme.rec"), "huge");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(&path).unwrap();
    let size: u64 = (8 << 20) + 1;
    assert_eq!(LONGEST_FILE + 1, size);
    file.set_len(size).unwrap();
    let error = refused(&world, "huge");
    assert_eq!(error.code, "recording.too-large", "{error}");
    assert!(error.message.contains(&size.to_string()), "{error}");
}

/// AG-11, SEC-1: a recording is read only from a file of the folder of the plugin: a link — to a file of the user, or
/// a folder `recordings` that leads elsewhere — and a name that is a path are refused, and what they lead to is not
/// read into an error.
#[test]
fn ag11_sec1_a_link_out_of_the_folder_of_the_plugin_is_refused() {
    let world = world();
    let outside = world.config.path().join("private.txt");
    write(&outside, "{\"format\": \"a private file of the user\"}");
    let recordings = recording::recordings_folder(&world.folder("acme.rec"));
    std::fs::create_dir_all(&recordings).unwrap();
    std::os::unix::fs::symlink(&outside, recordings.join("linked.json")).unwrap();
    let error = refused(&world, "linked");
    assert_eq!(error.code, "recording.outside", "{error}");
    assert!(!error.to_string().contains("private file"), "{error}");
    for name in ["../plugin", "../../private", "a/b"] {
        let error = refused(&world, name);
        assert_eq!(error.code, "recording.invalid-name", "{name}: {error}");
    }
    // The folder of the recordings itself a link out of the folder of the plugin.
    let elsewhere = world.config.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(&recordings, elsewhere.join("recordings")).unwrap();
    std::os::unix::fs::symlink(elsewhere.join("recordings"), &recordings).unwrap();
    write(&elsewhere.join("recordings/other.json"), "{}");
    let error = refused(&world, "other");
    assert_eq!(error.code, "recording.outside", "{error}");
}

/// AG-11: a plugin without recordings is `recording.none` with what to do; an unknown name `recording.not-found`; more
/// recordings than one test replays `recording.too-many`.
#[test]
fn ag11_no_recording_an_unknown_one_and_too_many() {
    let world = world();
    let error = world.test("acme.rec", None, 1).expect_err("none");
    assert_eq!(error.code, "recording.none", "{error}");
    assert!(error.fix.contains("Record Plugin Calls"), "{error}");
    recorded(&world);
    let error = world
        .test("acme.rec", Some(&["missing"]), 1)
        .expect_err("unknown");
    assert_eq!(error.code, "recording.not-found", "{error}");
    let names: Vec<String> = (0..=webcyclone_plugin_host::lifecycle::MOST_RECORDINGS)
        .map(|number| format!("r{number}"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let error = world
        .test("acme.rec", Some(&names), 1)
        .expect_err("too many");
    assert_eq!(error.code, "recording.too-many", "{error}");
    let error = world.test("acme.unknown", None, 1).expect_err("no plugin");
    assert_eq!(error.code, "plugin.not-found", "{error}");
}

/// AG-11, SEC-1: a recording written by hand to make the plugin read a file of the user gets the plugin only what the
/// recording says the service answered: the plugin says the length of the recorded text, not of the file.
#[test]
fn ag11_sec1_a_recording_by_hand_cannot_make_the_replay_read_a_file() {
    let world = world();
    let mut recording = recorded(&world);
    let secret = world.config.path().join("secret.txt");
    write(&secret, "a text of 31 characters, secret");
    let path = secret.display().to_string();
    recording["calls"][2] = json!({
        "call": "command-handler.run",
        "args": { "command": "acme.rec.with-path", "args": [{ "name": "path", "value": { "tag": "text", "val": path } }] },
        "host": [
            { "fn": "documents.read", "args": { "path": path }, "answer": { "ok": "four" } },
            { "fn": "notifications.show", "args": { "notification": "acme.rec.said",
              "arguments": [{ "name": "what", "value": "outside" }, { "name": "value", "value": "31 characters" }] },
              "answer": { "ok": null } },
            { "fn": "notifications.show", "args": { "notification": "acme.rec.said",
              "arguments": [{ "name": "what", "value": "its first line" }, { "name": "value", "value": "a text of 31 characters, secret" }] },
              "answer": { "ok": null } }
        ],
        "answer": { "ok": null }
    });
    put(&world, "by-hand", &file_text(&recording));
    let tested = world.test("acme.rec", Some(&["by-hand"]), 1).unwrap();
    let differences = &tested.recordings[0].differences;
    assert_eq!(
        differences
            .iter()
            .map(|difference| difference.kind)
            .collect::<Vec<_>>(),
        [
            DifferenceKind::OtherArguments,
            DifferenceKind::OtherArguments
        ],
        "{}",
        shown(&tested)
    );
    assert_eq!(
        differences[0].found.as_ref().unwrap()["arguments"][1]["value"],
        "4 characters"
    );
    assert_eq!(
        differences[1].found.as_ref().unwrap()["arguments"][1]["value"],
        "four"
    );
}

/// Replays `name` with a deadline `seconds` away, on a thread: a replay that does not end is a failure with words.
fn test_within(
    world: &World,
    name: &str,
    seconds: u64,
) -> webcyclone_plugin_host::lifecycle::Tested {
    let (_waiting, stop) = async_channel::bounded::<()>(1);
    let bounds = Bounds {
        deadline: Instant::now() + Duration::from_secs(seconds),
        stop,
        differences: 1000,
    };
    let tested = world
        .plugins
        .test("acme.rec", Some(vec![name.to_owned()]), bounds, 1);
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(wait(tested));
    });
    let tested = receiver
        .recv_timeout(Duration::from_secs(seconds + 30))
        .unwrap_or_else(|_| panic!("the replay did not end {} s after its deadline", 30));
    tested.unwrap_or_else(|error| panic!("{error}"))
}

/// A count of the recording `made`, saying `value`.
fn count_saying(recording: &Json, value: &str) -> Json {
    let mut count = recording["calls"][1].clone();
    count["host"][0]["args"]["arguments"][1]["value"] = json!(value);
    count
}

/// AG-11, REL-1: a recording by hand whose `during` does not agree with itself — a call says it began while another
/// one waited, and a call before it says that other one had ended — does not hang the replay: the answer held for the
/// later call goes, and every call is replayed.
#[test]
fn ag11_rel1_a_recording_that_does_not_agree_with_itself_does_not_hang() {
    let world = world();
    let mut recording = recorded(&world);
    let sleep = json!({ "call": "command-handler.run", "args": { "command": "acme.rec.sleep", "args": [] },
        "host": [
            { "fn": "background.sleep", "args": { "milliseconds": 20 }, "answer": null },
            { "fn": "notifications.show", "args": { "notification": "acme.rec.said",
              "arguments": [{ "name": "what", "value": "slept" }, { "name": "value", "value": "20 ms" }] },
              "answer": { "ok": null } }
        ],
        "answer": { "ok": null } });
    let second = count_saying(&recording, "2");
    let mut third = count_saying(&recording, "3");
    third["during"] = json!([[3, 0]]);
    let calls = recording["calls"].as_array_mut().unwrap();
    calls.push(sleep);
    calls.push(second);
    calls.push(third);
    put(&world, "disagrees", &file_text(&recording));
    let tested = test_within(&world, "disagrees", 10);
    assert_eq!(shown(&tested), "", "{recording}");
    assert_eq!(tested.recordings[0].replayed, 6);
}

/// AG-11, REL-1: a replay stops at its deadline, says so with the calls not replayed, and the method answers: a
/// call by hand that waits for a call of a service the recording has without an answer waits until then.
#[test]
fn ag11_rel1_the_replay_stops_at_its_deadline() {
    let world = world();
    let mut recording = recorded(&world);
    let waits = json!({ "call": "command-handler.run", "args": { "command": "acme.rec.sleep", "args": [] },
        "host": [{ "fn": "background.sleep", "args": { "milliseconds": 20 }, "answer": { "unanswered": true } }],
        "answer": { "ok": null } });
    let calls = recording["calls"].as_array_mut().unwrap();
    calls.push(waits);
    put(&world, "waits", &file_text(&recording));
    let started = Instant::now();
    let tested = test_within(&world, "waits", 2);
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    let stopped = tested.recordings[0].differences.last().expect("stopped");
    assert_eq!(stopped.kind, DifferenceKind::Stopped, "{}", shown(&tested));
    assert!(
        stopped.message.contains("the time of the replay ran out"),
        "{}",
        stopped.message
    );
    assert_eq!(stopped.call, 3);
}

/// The text of a recording as the host writes it, near enough: a call of a service on a line of its own.
fn file_text(recording: &Json) -> String {
    let mut text = String::from("{\n");
    let map = recording.as_object().unwrap();
    for (index, (key, value)) in map.iter().enumerate() {
        let comma = if index + 1 < map.len() { "," } else { "" };
        if key != "calls" {
            text.push_str(&format!(
                "  {}: {value}{comma}\n",
                Json::String(key.clone())
            ));
            continue;
        }
        text.push_str("  \"calls\": [\n");
        let calls = value.as_array().unwrap();
        for (number, call) in calls.iter().enumerate() {
            text.push_str("    {\n");
            let fields = call.as_object().unwrap();
            for (at, (field, inner)) in fields.iter().enumerate() {
                let comma = if at + 1 < fields.len() { "," } else { "" };
                match (field.as_str(), inner) {
                    ("host", Json::Array(hosts)) if !hosts.is_empty() => {
                        text.push_str("      \"host\": [\n");
                        for (place, host) in hosts.iter().enumerate() {
                            let more = if place + 1 < hosts.len() { "," } else { "" };
                            text.push_str(&format!("        {host}{more}\n"));
                        }
                        text.push_str(&format!("      ]{comma}\n"));
                    }
                    _ => text.push_str(&format!(
                        "      {}: {inner}{comma}\n",
                        Json::String(field.clone())
                    )),
                }
            }
            let more = if number + 1 < calls.len() { "," } else { "" };
            text.push_str(&format!("    }}{more}\n"));
        }
        text.push_str(&format!("  ]{comma}\n"));
    }
    text.push_str("}\n");
    text
}

#[allow(dead_code, reason = "a recording of the folder of a plugin")]
fn exists(folder: &Path, name: &str) -> bool {
    recording::recording_file(folder, name).exists()
}
