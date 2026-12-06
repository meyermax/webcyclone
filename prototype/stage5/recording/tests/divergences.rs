//! AG-11, AG-6: a recording of an example replayed against a changed copy of it shows each divergence with its
//! place in the recording, what was expected, what came, and how to fix it.

mod common;

use std::{path::Path, time::Instant};

use common::*;
use serde_json::Value;
use webcyclone_stage5_recording_probe::{
    player::Matching,
    scenarios,
    session::{PluginFiles, Report, Session, Start, replay},
};

/// A copy of an example with `edits` (file, what, with what) made to it.
fn changed(id: &str, edits: &[(&str, &str, &str)]) -> (tempfile::TempDir, PluginFiles) {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join(id);
    copy(&example(id), &folder);
    for (file, what, with) in edits {
        let path = folder.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(what), "{file} has no {what:?}");
        std::fs::write(&path, text.replacen(what, with, 1)).unwrap();
    }
    let plugin = draft(&folder);
    (root, plugin)
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

fn hello_recording() -> Value {
    let plugin = draft(&example("acme.hello"));
    let session = Session::start(engine(), &plugin, Start::default());
    for _ in 0..3 {
        session.command("acme.hello.greet", Vec::new()).unwrap();
    }
    session.finish("greet")
}

fn codes(report: &Report) -> Vec<&'static str> {
    report.divergences.iter().map(|divergence| divergence.code).collect()
}

fn show(what: &str, report: &Report) {
    println!("--- {what}: {} divergences, replay {:?}\n{}", report.divergences.len(), report.took, report.text());
}

#[test]
fn ag11_ag6_a_changed_argument_of_a_notification_is_a_divergence_at_its_place() {
    let recording = hello_recording();
    let (_root, plugin) = changed("acme.hello", &[("src/main.ts", "{ name: \"name\", value: name() }", "{ name: \"name\", value: name().toUpperCase() }")]);
    let report = replay(engine(), &recording, "recordings/greet.json", &plugin, Matching::Strict);
    show("an argument of notifications.show changed", &report);
    assert_eq!(codes(&report), ["different-arguments"; 3]);
    let first = &report.divergences[0];
    assert_eq!(first.place, "recordings/greet.json: calls[1] command-handler.run, host[3] notifications.show");
    assert!(first.fix.contains("calls[1].host[3].args"), "{first}");
}

#[test]
fn ag11_the_text_of_a_notification_in_the_strings_is_not_in_the_recording() {
    let recording = hello_recording();
    let (_root, plugin) = changed("acme.hello", &[("strings/en.toml", "greeting = \"Hello, %{name}! Greeting number %{count}.\"", "greeting = \"Hi %{name}, number %{count}\"")]);
    let report = replay(engine(), &recording, "recordings/greet.json", &plugin, Matching::Strict);
    show("the text of the notification in strings/en.toml changed", &report);
    assert!(report.divergences.is_empty(), "{}", report.text());
}

#[test]
fn ag11_ag6_a_call_removed_is_missing() {
    let recording = hello_recording();
    let (_root, plugin) = changed("acme.hello", &[("src/main.ts", "storage.set(\"global\", COUNT, String(counted));", "// not kept")]);
    let report = replay(engine(), &recording, "recordings/greet.json", &plugin, Matching::Strict);
    show("storage.set removed", &report);
    assert!(codes(&report).contains(&"missing-call"), "{}", report.text());
    assert!(report.divergences.iter().any(|divergence| divergence.place.ends_with("host[2] storage.set")), "{}", report.text());
}

#[test]
fn ag11_ag6_an_exception_is_a_different_answer_with_the_calls_it_did_not_make() {
    let recording = hello_recording();
    let (_root, plugin) = changed("acme.hello", &[("src/main.ts", "notifications.show(GREETING, [", "JSON.parse(\"{ broken\");\n      notifications.show(GREETING, [")]);
    let report = replay(engine(), &recording, "recordings/greet.json", &plugin, Matching::Strict);
    show("the plugin throws before the notification", &report);
    // The arguments of the notification are read inside its call: the four calls of services are not made.
    assert_eq!(codes(&report), ["missing-call", "missing-call", "missing-call", "missing-call", "different-answer"].repeat(3));
    let answer = report.divergences[4].got.as_ref().unwrap();
    assert_eq!(answer["error"]["code"], "plugin.exception", "{answer}");
}

#[test]
fn ag11_ag6_a_file_read_more_is_an_extra_call() {
    let plugin = draft(&example("acme.todo"));
    let session = Session::start(engine(), &plugin, Start { files: scenarios::TODO_FILES, ..Start::default() });
    session.command("acme.todo.refresh", Vec::new()).unwrap();
    let recording = session.finish("refresh");
    let (_root, changed) = changed("acme.todo", &[("src/main.ts", "        case REFRESH:\n          await lookAtEverything();", "        case REFRESH:\n          await documents.read(\"package.json\");\n          await lookAtEverything();")]);
    let report = replay(engine(), &recording, "recordings/refresh.json", &changed, Matching::Strict);
    show("acme.todo reads package.json more", &report);
    assert!(codes(&report).contains(&"extra-call"), "{}", report.text());
    let got = report.divergences.iter().find(|divergence| divergence.code == "extra-call").and_then(|divergence| divergence.got.clone()).unwrap();
    assert_eq!(got["args"]["path"], "package.json");
}

#[test]
fn ag11_ag6_a_plugin_that_loops_ends_with_the_limit_and_the_replay_stops_there() {
    let recording = hello_recording();
    let (_root, plugin) = changed("acme.hello", &[("src/main.ts", "      notifications.show(GREETING, [", "      for (;;) {}\n      notifications.show(GREETING, [")]);
    let started = Instant::now();
    let report = replay(engine(), &recording, "recordings/greet.json", &plugin, Matching::Strict);
    show("the plugin loops", &report);
    println!("three looping calls replayed in {:?}", started.elapsed());
    let answers: Vec<&Value> = report.divergences.iter().filter_map(|divergence| divergence.got.as_ref()).collect();
    assert!(answers.iter().all(|answer| answer["error"]["code"] == "call.timeout"), "{}", report.text());
    assert_eq!(answers.len(), 1, "{}", report.text());
    assert_eq!(codes(&report).last(), Some(&"stopped"), "{}", report.text());
}

#[test]
fn ag11_pl21_a_recording_of_a_draft_replays_against_the_frozen_plugin() {
    for (id, files, scenario) in [
        ("acme.hello", &[][..], scenarios::hello as fn(&Session)),
        ("acme.todo", scenarios::TODO_FILES, scenarios::todo),
        ("acme.no-console", scenarios::NO_CONSOLE_FILES, scenarios::no_console),
    ] {
        let draft = draft(&example(id));
        let session = Session::start(engine(), &draft, Start { files, ..Start::default() });
        scenario(&session);
        let recording = session.finish("minute");
        let frozen = engine().frozen(&draft);
        let report = replay(engine(), &recording, "recordings/minute.json", &frozen, Matching::Strict);
        println!("{id}: the recording of the draft against the frozen plugin: {} divergences, {:?}", report.divergences.len(), report.took);
        assert!(report.divergences.is_empty(), "{id}: {}", report.text());
    }
}

/// The same changes under the three rules of matching: how many divergences each shows.
#[test]
fn ag11_the_rules_of_matching_on_the_same_changes() {
    let recording = hello_recording();
    let changes: [(&str, &[(&str, &str, &str)]); 4] = [
        ("nothing", &[]),
        ("storage.set removed", &[("src/main.ts", "storage.set(\"global\", COUNT, String(counted));", "// not kept")]),
        (
            "the count read before the name",
            &[("src/main.ts", "{ name: \"name\", value: name() },\n        { name: \"count\", value: String(next()) },", "{ name: \"count\", value: String(next()) },\n        { name: \"name\", value: name() },")],
        ),
        ("an argument changed", &[("src/main.ts", "{ name: \"name\", value: name() }", "{ name: \"name\", value: name().toUpperCase() }")]),
    ];
    let mut table = String::new();
    for (what, edits) in changes {
        let (_root, plugin) = changed("acme.hello", edits);
        let mut row = format!("{what:32}");
        for matching in [Matching::Strict, Matching::Ordered, Matching::ByCall] {
            let report = replay(engine(), &recording, "recordings/greet.json", &plugin, matching);
            let mut codes = codes(&report);
            codes.dedup();
            row.push_str(&format!(" | {matching:?}: {} {codes:?}", report.divergences.len()));
            if what == "nothing" {
                assert!(report.divergences.is_empty(), "{}", report.text());
            }
            if what == "storage.set removed" && matching == Matching::Ordered {
                assert_eq!(report.divergences.len(), 3, "{}", report.text());
            }
            if what == "the count read before the name" && matching == Matching::Ordered {
                assert!(codes.contains(&"out-of-order"), "{}", report.text());
            }
        }
        table.push_str(&row);
        table.push('\n');
    }
    println!("{table}");
}

/// The plugin reloaded in the middle of a recording: its memory is empty again. With the entry `reload` the replay
/// makes a new instance there too; without it the replay goes on with the memory of the first one.
#[test]
fn ag11_a_reload_in_the_middle_of_a_recording_is_an_entry_of_it() {
    let plugin = draft(&example("acme.todo"));
    let mut recordings = Vec::new();
    for marked in [true, false] {
        let mut session = Session::start(engine(), &plugin, Start { files: scenarios::TODO_FILES, ..Start::default() });
        let items = session.test.calls.list_items("acme.todo.list").unwrap();
        webcyclone_core::testing::wait(items).unwrap();
        session.settle();
        session.reload(marked);
        let items = session.test.calls.list_items("acme.todo.list").unwrap();
        webcyclone_core::testing::wait(items).unwrap();
        recordings.push(session.finish("reload"));
    }
    let marked = replay(engine(), &recordings[0], "recordings/reload.json", &plugin, Matching::Ordered);
    show("a reload with its entry", &marked);
    assert!(marked.divergences.is_empty(), "{}", marked.text());
    let unmarked = replay(engine(), &recordings[1], "recordings/reload.json", &plugin, Matching::Ordered);
    show("a reload without an entry", &unmarked);
    assert!(!unmarked.divergences.is_empty());
}
