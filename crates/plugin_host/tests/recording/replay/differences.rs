//! AG-11, AG-6: a plugin changed after its recording differs from it, and each difference says where — the file and
//! its line, the call into the plugin with its command, the call of a service —, what the recording has, what the
//! plugin did and what to do; one difference does not hide the next; a replay that cannot go on says where it
//! stopped and why. One test for each kind of difference.

use std::time::Duration;

use webcyclone_plugin_host::{
    Limits,
    recording::replay::{Difference, DifferenceKind},
};

use super::{kinds, shown};
use crate::{MAIN, World, write, write_plugin};

/// `acme.rec` recorded doing `commands`, then its code changed by `edits` (what is replaced, by what).
fn recorded_then_changed(
    commands: &[&str],
    edits: &[(&str, &str)],
    limits: Limits,
) -> (World, String) {
    let world = World::with_limits(
        Box::new(|global, project| {
            write_plugin(global, "files = { read = [\"project\"] }", MAIN);
            write(&project.join("src/a.ts"), "export const a = 1;\n");
        }),
        limits,
    );
    world.ready("acme.rec");
    world.start("acme.rec", Some("scenario")).unwrap();
    for command in commands {
        let _ = world.run(command);
    }
    let kept = world.stop("acme.rec").unwrap();
    let text = std::fs::read_to_string(&kept.file).unwrap();
    let mut main = MAIN.to_owned();
    for (from, to) in edits {
        assert!(main.contains(from), "{from}");
        main = main.replacen(from, to, 1);
    }
    write(&world.folder("acme.rec").join("src/main.ts"), &main);
    (world, text)
}

fn test(world: &World) -> Vec<Difference> {
    let tested = world
        .test("acme.rec", Some(&["scenario"]), 1)
        .unwrap_or_else(|error| panic!("{error}"));
    tested.recordings[0].differences.clone()
}

/// The line of the file a difference names, which an agent opens.
fn line_of(text: &str, difference: &Difference) -> String {
    let line = difference.line.expect("a line") as usize;
    text.lines().nth(line - 1).unwrap_or_default().to_owned()
}

/// AG-11: the same code replays its recording without a difference.
#[test]
fn ag11_the_same_code_replays_its_recording() {
    let (world, text) = recorded_then_changed(
        &[
            "acme.rec.go",
            "acme.rec.count",
            "acme.rec.read",
            "acme.rec.peek",
            "acme.rec.go",
        ],
        &[],
        Limits::default(),
    );
    let tested = world.test("acme.rec", None, 3).unwrap();
    assert!(tested.passed(), "{}\n{text}", shown(&tested));
    assert_eq!(shown(&tested), "");
    assert_eq!(tested.recordings.len(), 3);
    assert!(!tested.frozen);
}

/// AG-11, AG-6: a call of a service with other arguments is `other-arguments` at its line, with both arguments.
#[test]
fn ag11_other_arguments_at_the_line_of_the_call() {
    let (world, text) = recorded_then_changed(
        &["acme.rec.count", "acme.rec.count"],
        &[(
            "say(\"count\", String(count));",
            "say(\"count\", String(count * 10));",
        )],
        Limits::default(),
    );
    let differences = test(&world);
    assert_eq!(
        differences
            .iter()
            .map(|difference| difference.kind)
            .collect::<Vec<_>>(),
        [
            DifferenceKind::OtherArguments,
            DifferenceKind::OtherArguments
        ],
        "{differences:#?}"
    );
    let first = &differences[0];
    assert_eq!((first.call, first.host), (1, Some(0)));
    assert!(
        first.place.starts_with(&format!(
            "recordings/scenario.json:{}: calls[1] command-handler.run acme.rec.count, host[0] notifications.show",
            first.line.unwrap()
        )),
        "{}",
        first.place
    );
    assert!(
        line_of(&text, first).contains("\"fn\":\"notifications.show\""),
        "{}",
        line_of(&text, first)
    );
    assert!(
        line_of(&text, first).contains("\"value\":\"1\""),
        "{}",
        line_of(&text, first)
    );
    assert_eq!(
        first.expected.as_ref().unwrap()["arguments"][1]["value"],
        "1"
    );
    assert_eq!(first.found.as_ref().unwrap()["arguments"][1]["value"], "10");
    assert!(first.fix.contains("calls[1].host[0].args"), "{}", first.fix);
    // One difference does not hide the next.
    assert_eq!(differences[1].call, 2);
    assert_eq!(
        differences[1].found.as_ref().unwrap()["arguments"][1]["value"],
        "20"
    );
}

/// AG-11: a call the recording does not have is `extra-call`; the plugin gets an empty value — or, from a function
/// with an error, `replay.not-recorded` — and goes on.
#[test]
fn ag11_an_extra_call() {
    let (world, _) = recorded_then_changed(
        &["acme.rec.count", "acme.rec.go"],
        &[
            (
                "count += 1;",
                "count += 1;\n          documents.openDocuments();",
            ),
            (
                "case \"acme.rec.go\":",
                "case \"acme.rec.go\":\n          storage.get(\"global\", \"another\");",
            ),
        ],
        Limits::default(),
    );
    let differences = test(&world);
    assert_eq!(
        kinds_of(&differences),
        [
            DifferenceKind::ExtraCall,
            DifferenceKind::ExtraCall,
            DifferenceKind::OtherAnswer,
            DifferenceKind::MissingCall,
            DifferenceKind::MissingCall,
            DifferenceKind::MissingCall
        ],
        "{differences:#?}"
    );
    let empty = &differences[0];
    assert_eq!((empty.call, empty.host), (1, None));
    assert_eq!(
        empty.found.as_ref().unwrap()["fn"],
        "documents.open-documents"
    );
    assert!(
        empty
            .place
            .contains("calls[1] command-handler.run acme.rec.count"),
        "{}",
        empty.place
    );
    let refused = &differences[1];
    assert_eq!(refused.call, 2);
    assert_eq!(refused.found.as_ref().unwrap()["fn"], "storage.get");
    assert_eq!(refused.found.as_ref().unwrap()["args"]["key"], "another");
    assert_eq!(
        differences[2].found.as_ref().unwrap()["error"]["code"],
        "replay.not-recorded",
        "the plugin got the error and did not catch it"
    );
}

/// AG-11: a recorded call the plugin no longer makes is `missing-call` at its line.
#[test]
fn ag11_a_missing_call() {
    let (world, text) = recorded_then_changed(
        &["acme.rec.go"],
        &[(
            "storage.set(\"global\", \"greetings\"",
            "void (\"global\", \"greetings\"",
        )],
        Limits::default(),
    );
    let differences = test(&world);
    assert_eq!(
        kinds_of(&differences),
        [DifferenceKind::MissingCall],
        "{differences:#?}"
    );
    let missing = &differences[0];
    assert_eq!(missing.expected.as_ref().unwrap()["fn"], "storage.set");
    assert!(
        line_of(&text, missing).contains("\"fn\":\"storage.set\""),
        "{}",
        line_of(&text, missing)
    );
    assert!(missing.found.is_none());
}

/// AG-11: a call made later than calls the recording has after it is `out-of-order`; the calls in their order are
/// not differences.
#[test]
fn ag11_a_call_out_of_order() {
    let (world, _) = recorded_then_changed(
        &["acme.rec.go"],
        &[(
            "          say(\"word\", word.tag === \"text\" ? word.val : \"\");\n          storage.set(\"global\", \"greetings\", String((Number(storage.get(\"global\", \"greetings\") ?? \"0\")) + 1));",
            "          storage.set(\"global\", \"greetings\", String((Number(storage.get(\"global\", \"greetings\") ?? \"0\")) + 1));\n          say(\"word\", word.tag === \"text\" ? word.val : \"\");",
        )],
        Limits::default(),
    );
    let differences = test(&world);
    assert_eq!(
        kinds_of(&differences),
        [DifferenceKind::OutOfOrder],
        "{differences:#?}"
    );
    assert_eq!(differences[0].host, Some(0));
    assert_eq!(
        differences[0].found.as_ref().unwrap()["fn"],
        "notifications.show"
    );
}

/// AG-11, AG-6: another answer is `other-answer`, an error compared by its code and texts — not by its place in the
/// code, which `found` still has for the agent.
#[test]
fn ag11_another_answer() {
    let (world, _) = recorded_then_changed(
        &["acme.rec.count"],
        &[(
            "          count += 1;",
            "          count += 1;\n          throw new Error(\"broken\");",
        )],
        Limits::default(),
    );
    let differences = test(&world);
    assert_eq!(
        kinds_of(&differences),
        [DifferenceKind::OtherAnswer, DifferenceKind::MissingCall],
        "{differences:#?}"
    );
    let other = &differences[0];
    assert_eq!(
        other.expected.as_ref().unwrap(),
        &serde_json::json!({ "ok": null })
    );
    assert_eq!(
        other.found.as_ref().unwrap()["error"]["code"],
        "plugin.exception"
    );
    assert!(
        other.found.as_ref().unwrap()["error"]["source"]["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("main.ts")),
        "the place in the code of the plugin: {other:#?}"
    );
}

/// AG-11, PL-16: a call that now runs into its limit stops the replay there — each next call would wait for the
/// limit again, and the memory of the plugin is gone —, says where and why, and the differences before it stay.
#[test]
fn ag11_pl16_a_new_timeout_stops_the_replay_where_it_happens() {
    let limits = Limits {
        command: Duration::from_millis(300),
        ..Limits::default()
    };
    let (world, _) = recorded_then_changed(
        &[
            "acme.rec.go",
            "acme.rec.count",
            "acme.rec.count",
            "acme.rec.count",
        ],
        &[
            ("say(\"word\", word.tag", "say(\"a word\", word.tag"),
            (
                "          count += 1;",
                "          count += 1;\n          if (count === 1) { while (true) {} }",
            ),
        ],
        limits,
    );
    let differences = test(&world);
    assert_eq!(
        kinds_of(&differences),
        [
            DifferenceKind::OtherArguments,
            DifferenceKind::OtherAnswer,
            DifferenceKind::MissingCall,
            DifferenceKind::Stopped
        ],
        "{differences:#?}"
    );
    assert_eq!(
        differences[1].found.as_ref().unwrap()["error"]["code"],
        "call.timeout"
    );
    let stopped = &differences[3];
    assert_eq!(stopped.call, 2);
    assert!(
        stopped.message.contains("the call ended with call.timeout")
            && stopped
                .message
                .contains("the 2 calls after it cannot be replayed"),
        "{}",
        stopped.message
    );
    let tested = world.test("acme.rec", Some(&["scenario"]), 1).unwrap();
    assert_eq!(
        (tested.recordings[0].replayed, tested.recordings[0].calls),
        (3, 5)
    );
    assert!(!tested.passed());
}

/// AG-11, PL-16: a plugin that takes more memory than an instance has, which it did not when it was recorded, stops
/// the replay with what the engine said; the method that replays lives on.
#[test]
fn ag11_pl16_memory_that_runs_out_stops_the_replay() {
    let (world, _) = recorded_then_changed(
        &["acme.rec.count", "acme.rec.count"],
        &[(
            "          count += 1;",
            "          count += 1;\n          const all: string[] = [];\n          while (true) { all.push(\"x\".repeat(1 << 20)); }",
        )],
        Limits::default(),
    );
    let differences = test(&world);
    let stopped = differences.last().expect("a difference");
    assert_eq!(stopped.kind, DifferenceKind::Stopped, "{differences:#?}");
    assert_eq!(stopped.call, 1);
    let ended = differences
        .iter()
        .find(|difference| difference.kind == DifferenceKind::OtherAnswer)
        .expect("the answer");
    let code = ended.found.as_ref().unwrap()["error"]["code"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        ["plugin.out-of-memory", "plugin.trap", "plugin.exception"].contains(&code.as_str()),
        "{code}"
    );
    // The host and its replays live on: the same recording replays again.
    assert!(!test(&world).is_empty());
}

fn kinds_of(differences: &[Difference]) -> Vec<DifferenceKind> {
    differences
        .iter()
        .map(|difference| difference.kind)
        .collect()
}

#[allow(dead_code, reason = "the kinds of every replay of a test")]
fn all_kinds(tested: &webcyclone_plugin_host::lifecycle::Tested) -> Vec<DifferenceKind> {
    kinds(tested)
}
