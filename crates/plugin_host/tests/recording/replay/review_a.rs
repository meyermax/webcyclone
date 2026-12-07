//! Review A of stage 5 (step 10), AG-11: recordings written by hand to make a replay call a real service, read a file,
//! start a program, show a window, run past its limits, hang or answer too much. The replay answers every call from the
//! recording; a recording it cannot follow is a difference or a refusal with its place — never a crash, a hang or a
//! service of the project.

use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};

use super::shown;
use crate::{MAIN, World, read, write};

/// What the services of the project of the test have: nothing of it may change in a replay.
fn services_now(world: &World) -> String {
    format!(
        "{:?} {:?} {:?} {:?} {}",
        world.storage.0.lock().unwrap(),
        world.secrets.0.lock().unwrap(),
        world.clipboard.0.lock().unwrap(),
        world
            .test
            .services
            .notifications
            .shown("en")
            .into_iter()
            .map(|shown| shown.text)
            .collect::<Vec<_>>(),
        world.test.processes.started().len(),
    )
}

/// The recording with the answer of the first call of `function` replaced.
fn answer_of(recording: &Json, function: &str, answer: Json) -> Json {
    let mut changed = recording.clone();
    'calls: for call in changed["calls"].as_array_mut().unwrap() {
        for host in call["host"].as_array_mut().into_iter().flatten() {
            if host["fn"] == function {
                host["answer"] = answer;
                break 'calls;
            }
        }
    }
    changed
}

/// AG-11, REL-1 (review A): recordings written by hand — answers of another type or size, clocks at their ends,
/// permissions the plugin was not given, thousands of loads, gates that point nowhere, a service in place of a
/// handler or inserted among the calls, a path that climbs out of the project — are refused with their place or
/// replayed with their differences, each in its time; no service of the project runs and no file is written.
#[test]
fn ag11_rel1_review_a_recordings_written_by_hand_run_no_service() {
    let world = World::new(Box::new(|global, project| {
        crate::write_plugin(
            global,
            "secrets = true\nclipboard = [\"read\", \"write\"]\nprocesses = [\"lint\"]\nfiles = { read = [\"project\"] }",
            MAIN,
        );
        write(&project.join("src/a.ts"), "export const a = 1;\n");
    }));
    world.ready("acme.rec");
    world.secrets.put("token", "a-token-of-the-test");
    world.start("acme.rec", Some("base")).unwrap();
    for command in [
        "acme.rec.go",
        "acme.rec.read",
        "acme.rec.secret",
        "acme.rec.clipboard",
    ] {
        world.run(command).unwrap();
    }
    let kept = world.stop("acme.rec").unwrap();
    let (_, base) = read(&kept.file);
    let folder = world.folder("acme.rec").join("recordings");
    let before = services_now(&world);
    let big = "x".repeat(3 * 1024 * 1024);
    // Each recording, and whether the reader refuses it before anything runs.
    let mut variants: Vec<(&str, Json)> = vec![
        (
            "wrong-type",
            answer_of(&base, "documents.read", json!({"ok": 5})),
        ),
        (
            "wrong-variant",
            answer_of(&base, "settings.get", json!({"ok": {"tag": "nonsense"}})),
        ),
        (
            "big-answer",
            answer_of(&base, "documents.read", json!({"ok": big})),
        ),
        ("null-answer", answer_of(&base, "secrets.get", Json::Null)),
    ];
    let mut times = base.clone();
    for call in times["calls"].as_array_mut().unwrap() {
        call["time"] = json!([["wall", u64::MAX], ["monotonic", u64::MAX], ["wall", 0]]);
    }
    variants.push(("clock", times));
    let mut granted = base.clone();
    granted["granted"] = json!(["processes", "secrets", "clipboard", "network", "files"]);
    variants.push(("granted", granted));
    let mut seed = base.clone();
    seed["seed"] = json!("zz");
    variants.push(("seed", seed));
    let mut many = base.clone();
    let activate = base["calls"][0].clone();
    many["calls"] = Json::Array(vec![activate; 3000]);
    variants.push(("many-activates", many));
    let mut reloads = base.clone();
    let mut entries = Vec::new();
    for _ in 0..2000 {
        entries.push(json!({"call": "reload"}));
        entries.push(base["calls"][0].clone());
    }
    reloads["calls"] = Json::Array(entries);
    variants.push(("reloads", reloads));
    let mut during = base.clone();
    during["calls"][1]["during"] = json!([[1, 0], [99, 99]]);
    variants.push(("during", during));
    let mut unknown = base.clone();
    unknown["calls"][1]["call"] = json!("processes.start");
    variants.push(("handler-that-is-a-service", unknown));
    let mut inserted = base.clone();
    if let Some(host) = inserted["calls"][1]["host"].as_array_mut() {
        host.insert(0, json!({"fn": "processes.start", "args": {"command": {"program": "/usr/bin/touch", "arguments": ["/tmp/review-a-replay"]}}, "answer": {"ok": 1}}));
    }
    variants.push(("inserted-service", inserted));
    let mut places = base.clone();
    places["calls"][1]["args"]["args"] = json!([{"name": "path", "value": {"tag": "text", "val": "$PROJECT/../../../../etc/passwd"}}]);
    variants.push(("places", places));
    let refused = [
        "wrong-type",
        "wrong-variant",
        "null-answer",
        "seed",
        "reloads",
        "during",
        "handler-that-is-a-service",
        "inserted-service",
    ];
    for (name, recording) in variants {
        write(
            &folder.join(format!("{name}.json")),
            &serde_json::to_string_pretty(&recording).unwrap(),
        );
        let started = Instant::now();
        let tested = world.test("acme.rec", Some(&[name]), 1);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(120), "{name} took {took:?}");
        match tested {
            Err(error) => {
                assert!(refused.contains(&name), "{name} is refused: {error}");
                assert_eq!(error.code, "recording.invalid", "{name}: {error}");
                assert!(
                    error.message.contains("calls") || error.message.contains("seed"),
                    "{name}: {error}"
                );
            }
            Ok(tested) => {
                assert!(!refused.contains(&name), "{name} ran: {}", shown(&tested));
                let replayed = &tested.recordings[0];
                assert!(replayed.replayed <= replayed.calls, "{name}");
            }
        }
    }
    assert_eq!(services_now(&world), before, "a replay called a service");
    assert!(!std::path::Path::new("/tmp/review-a-replay").exists());
}

/// A plugin whose calls of services depend on the order its events and its command ran in: a change that follows the
/// last version it saw reads a setting, any other reads the text anew; its command waits for a file, then counts.
const ORDER_MAIN: &str = r#"import { documents, settings, type Plugin } from "webcyclone:plugin";
let last = -1;
export default {
  documentHandler: {
    event(event) {
      if (event.tag === "lost") { last = -1; return; }
      if (event.tag !== "changed") { return; }
      if (event.val.previousVersion === last) {
        settings.get("acme.rec.word");
        last = event.val.version;
      } else {
        last = documents.text(event.val.path)?.version ?? -1;
      }
    },
  },
  commandHandler: {
    async run(): Promise<void> {
      await documents.read("src/a.ts");
      let count = 0;
      for (let i = 0; i < 4000000; i++) { count += i % 7; }
      if (count < 0) { throw new Error("never"); }
    },
  },
} satisfies Plugin;
"#;

/// AG-9, AG-11, QA-2 (review A; the unstable `ag11_qa2_no_console_replays_without_a_difference`): a recording is the
/// order in which the code of the plugin ran. Events that come while the code of a command runs past their limit of
/// 50 ms are ended by the core before their code starts — `unanswered`, `cancelled`, then `lost` —, and the entry of
/// such a call is put into the recording when the host takes it, not when its code starts: the replay runs the calls
/// in an order the plugin never ran them in, and finds differences in a plugin that did nothing wrong.
#[test]
fn ag9_ag11_review_a_a_recording_made_while_events_are_ended_replays_without_a_difference() {
    let order = |limits| {
        World::with_limits(
            Box::new(|global, project| {
                crate::write_plugin(
                    global,
                    "files = { read = [\"project\"] }\n\n[[document-listener]]\nlanguages = [\"typescript\"]",
                    ORDER_MAIN,
                );
                write(&project.join("src/a.ts"), "export const a = 1;\n");
            }),
            limits,
        )
    };
    // Recorded with the limits by default: the core ends events after 50 ms while the command counts.
    let world = order(webcyclone_plugin_host::Limits::default());
    world.ready("acme.rec");
    let path = "src/a.ts";
    world.test.documents.open(path);
    world.start("acme.rec", Some("ended")).unwrap();
    let mut at = webcyclone_core::api::text::Position::new(1, 0);
    for round in 0..4 {
        let command = world
            .test
            .calls
            .run_command("acme.rec.go", Vec::new())
            .expect("the command starts");
        let typed = format!("// round {round} of typing while the command counts\n");
        for char in typed.chars() {
            world.test.documents.edit(
                path,
                &[webcyclone_core::api::text::TextEdit::new(
                    webcyclone_core::api::text::Range::at(at),
                    char.to_string(),
                )],
            );
            if char == '\n' {
                at = webcyclone_core::api::text::Position::new(at.line + 1, 0);
            } else {
                at.character += 1;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = webcyclone_core::testing::wait(command);
    }
    world.settle("acme.rec");
    let kept = world.stop("acme.rec").unwrap();
    let (_, recording) = read(&kept.file);
    let calls = recording["calls"].as_array().cloned().unwrap_or_default();
    let ended = calls
        .iter()
        .filter(|call| {
            call["answer"].get("unanswered").is_some() || call["answer"].get("cancelled").is_some()
        })
        .count();
    // Replayed with wide limits, in a process of its own with the same plugin: a limit of an event is one of the
    // time of the wall, and a replay on a busy machine ran past it — a `call.timeout` the recording does not have
    // (step 10 of stage 5, `docs/backlog.md` of 2026-12-07). The order of the calls is what this test is about.
    let replaying = order(webcyclone_plugin_host::Limits {
        event: Duration::from_secs(2),
        command: Duration::from_secs(10),
        ..webcyclone_plugin_host::Limits::default()
    });
    replaying.ready("acme.rec");
    write(
        &replaying.folder("acme.rec").join("recordings/ended.json"),
        &std::fs::read_to_string(&kept.file).unwrap(),
    );
    let tested = replaying.test("acme.rec", Some(&["ended"]), 1).unwrap();
    assert!(
        tested.passed(),
        "{} calls, {ended} of them ended by the core before an answer:\n{}",
        calls.len(),
        shown(&tested)
    );
}
