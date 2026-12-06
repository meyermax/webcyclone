//! AG-9, AG-11, QA-2: the three examples of the SDK, a minute of usual work each, recorded and replayed.

mod common;

use common::*;
use webcyclone_stage5_recording_probe::{
    player::Matching,
    scenarios,
    session::{Session, Start, replay},
};

fn record(id: &str, files: &[(&str, &str)], scenario: fn(&Session)) -> (serde_json::Value, String) {
    let plugin = draft(&example(id));
    let session = Session::start(engine(), &plugin, Start { files, ..Start::default() });
    scenario(&session);
    let recording = session.finish("minute");
    let text = pretty(&recording);
    let calls = recording["calls"].as_array().map_or(0, Vec::len);
    let hosts: usize = recording["calls"].as_array().into_iter().flatten().map(|call| call["host"].as_array().map_or(0, Vec::len)).sum();
    let doubts = session.recorder.doubts();
    println!("{id}: {} bytes, {calls} calls into the plugin, {hosts} calls of services, host's own {}, {doubts:?}", text.len(), session.recorder.host_own.load(std::sync::atomic::Ordering::Relaxed));
    let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{id}.minute.json"));
    std::fs::write(&out, &text).unwrap();
    for matching in [Matching::Strict, Matching::Ordered, Matching::ByCall] {
        let report = replay(engine(), &recording, "recordings/minute.json", &plugin, matching);
        println!("{id}: replay {matching:?} {:?}, {} divergences, {} out of order", report.took, report.divergences.len(), report.out_of_order);
        assert!(report.divergences.is_empty(), "{id} {matching:?}:\n{}\n{:?}", report.text(), report.log);
    }
    (recording, text)
}

#[test]
fn ag9_ag11_qa2_hello_a_minute_is_recorded_and_replays() {
    record("acme.hello", &[], scenarios::hello);
}

#[test]
fn ag9_ag11_qa2_todo_a_minute_is_recorded_and_replays() {
    record("acme.todo", scenarios::TODO_FILES, scenarios::todo);
}

#[test]
fn ag9_ag11_qa2_no_console_a_minute_is_recorded_and_replays() {
    record("acme.no-console", scenarios::NO_CONSOLE_FILES, scenarios::no_console);
}
