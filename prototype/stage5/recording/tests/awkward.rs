//! AG-9, AG-10, AG-11: what does not repeat from one run to the next, and what a recording must not keep, on the
//! plugin of the probe `plugins/acme.awkward`.

mod common;

use std::time::{Duration, Instant};

use common::*;
use serde_json::Value;
use webcyclone_core::api::{
    commands::Argument,
    manifest::{FilePermissions, FileScope, Permissions},
    values::Value as ApiValue,
};
use webcyclone_stage5_recording_probe::{
    player::Matching,
    recorder::Options,
    session::{PluginFiles, Report, Session, Start, replay},
};

fn awkward() -> PluginFiles {
    draft(&probe_plugin("acme.awkward"))
}

const FILES: &[(&str, &str)] = &[
    ("src/a.ts", "export const a = 1;\n"),
    ("src/b.ts", "export const b = 22;\n"),
    ("src/c.ts", "export const c = 333;\n"),
];

fn record(files: &[(&str, &str)], options: Options, granted: Option<Permissions>, run: impl Fn(&Session)) -> (Value, Session) {
    let session = Session::start(engine(), &awkward(), Start { files, options, granted, record: true });
    run(&session);
    let recording = session.finish("awkward");
    (recording, session)
}

fn passes(recording: &Value, matching: Matching, times: usize) -> (usize, Vec<Report>) {
    let plugin = awkward();
    let reports: Vec<Report> = (0..times).map(|_| replay(engine(), recording, "recordings/awkward.json", &plugin, matching)).collect();
    let passed = reports.iter().filter(|report| report.divergences.is_empty()).count();
    (passed, reports)
}

fn command(session: &Session, command: &str) {
    session.command(command, Vec::new()).unwrap_or_else(|error| panic!("{command}: {error:?}"));
}

/// The calls of services in the recording, by function, in order.
fn hosts(recording: &Value) -> Vec<(String, Value, Value)> {
    let calls = recording["calls"].as_array().cloned().unwrap_or_default();
    calls
        .iter()
        .flat_map(|call| call["host"].as_array().cloned().unwrap_or_default())
        .map(|host| (host["fn"].as_str().unwrap_or_default().to_owned(), host["args"].clone(), host["answer"].clone()))
        .collect()
}

/// Without `patched/host.diff`: the instances read the clocks and the random bytes of the system.
#[cfg(not(feature = "patched"))]
#[test]
fn ag11_the_time_and_random_numbers_differ_at_every_replay() {
    let (recording, _session) = record(FILES, Options::default(), None, |session| {
        command(session, "acme.awkward.time");
        command(session, "acme.awkward.random");
    });
    let (passed, reports) = passes(&recording, Matching::Strict, 100);
    println!("time and random: {passed} of 100 replays without a divergence");
    println!("{}", reports[0].text());
    assert_eq!(passed, 0, "the clock of WASI and the random numbers of QuickJS are not recorded");
    let mut by_place = std::collections::BTreeMap::<String, usize>::new();
    for report in &reports {
        for divergence in &report.divergences {
            let what = divergence.expected.as_ref().map(|args| args["arguments"][0]["value"].to_string()).unwrap_or_default();
            *by_place.entry(format!("{} {what}", divergence.place)).or_default() += 1;
        }
    }
    println!("divergences in 100 replays by place: {by_place:#?}");
    for what in ["\"now\"", "\"random\""] {
        let count: usize = by_place.iter().filter(|(place, _)| place.ends_with(what)).map(|(_, count)| count).sum();
        assert_eq!(count, 100, "{what}: {by_place:?}");
    }
}

/// With `patched/host.diff`: every reading of a clock of WASI is recorded with its call, and the bytes of
/// `wasi:random` are the seed of the recording.
#[cfg(feature = "patched")]
#[test]
fn ag11_recorded_time_and_seed_make_the_time_and_random_numbers_repeat() {
    let (recording, _session) = record(FILES, Options::default(), None, |session| {
        command(session, "acme.awkward.time");
        command(session, "acme.awkward.random");
        command(session, "acme.awkward.race");
    });
    println!("{}", pretty(&recording));
    let readings: usize = recording["calls"].as_array().unwrap().iter().map(|call| call["time"].as_array().map_or(0, Vec::len)).sum();
    println!("readings of the clocks in the recording: {readings}");
    let (strict, reports) = passes(&recording, Matching::Strict, 100);
    println!("time and random with the recorded clocks and seed, strict: {strict} of 100\n{}", reports[0].text());
    let (by_call, reports) = passes(&recording, Matching::ByCall, 100);
    println!("by call: {by_call} of 100\n{}", reports[0].text());
    assert_eq!(by_call, 100);
}

#[test]
fn ag11_calls_at_the_same_time_match_by_call_not_by_order() {
    let mut orders = std::collections::BTreeMap::<String, usize>::new();
    let mut last = Value::Null;
    for _ in 0..20 {
        let (recording, _session) = record(FILES, Options::default(), None, |session| command(session, "acme.awkward.parallel"));
        let order: Vec<String> = hosts(&recording).iter().filter(|(function, ..)| function == "documents.read").map(|(_, args, _)| args["path"].as_str().unwrap_or_default().to_owned()).collect();
        *orders.entry(order.join(" ")).or_default() += 1;
        last = recording;
    }
    println!("the order of three reads at once in 20 recordings: {orders:?}");
    let (strict, _) = passes(&last, Matching::Strict, 100);
    let (by_call, reports) = passes(&last, Matching::ByCall, 100);
    let out_of_order: usize = reports.iter().map(|report| report.out_of_order).sum();
    println!("Promise.all: strict {strict} of 100, by call {by_call} of 100 ({out_of_order} matches out of the recorded order)");
    assert_eq!(by_call, 100);
}

#[test]
fn ag11_what_a_plugin_does_after_two_waits_follows_the_time_they_took() {
    let (recording, _session) = record(FILES, Options::default(), None, |session| command(session, "acme.awkward.race"));
    let said: Vec<String> = hosts(&recording).iter().filter(|(function, ..)| function == "notifications.show").map(|(_, args, _)| args["arguments"][1]["value"].as_str().unwrap_or_default().to_owned()).collect();
    println!("recorded: {said:?}");
    assert_eq!(said, ["5 ms", "30 ms"]);
    let (strict, reports) = passes(&recording, Matching::Strict, 100);
    println!("strict: {strict} of 100\n{}", reports[0].text());
    let (by_call, reports) = passes(&recording, Matching::ByCall, 100);
    let out_of_order: usize = reports.iter().map(|report| report.out_of_order).sum();
    println!("by call: {by_call} of 100, {out_of_order} out of order");
    let (ordered, reports) = passes(&recording, Matching::Ordered, 100);
    println!("ordered with the concurrent ones in any order: {ordered} of 100\n{}", reports[0].text());
    assert_eq!(strict, 0);
    assert_eq!(by_call, 100, "{}", reports[0].text());
    assert_eq!(ordered, 100, "{}", reports[0].text());
}

#[test]
fn ag11_absolute_paths_are_names_of_places() {
    let (recording, session) = record(FILES, Options::default(), None, |session| command(session, "acme.awkward.paths"));
    let text = pretty(&recording);
    let root = session.root().to_string_lossy().into_owned();
    assert!(!text.contains(&root), "{text}");
    assert!(text.contains("\"answer\":\"$PROJECT\""), "{text}");
    assert!(text.contains("\"path\":\"$PROJECT/src/a.ts\""), "{text}");
    // Another temporary directory for every replay.
    let (passed, reports) = passes(&recording, Matching::Strict, 20);
    assert_eq!(passed, 20, "{}", reports[0].text());
}

#[test]
fn ag11_versions_of_documents_and_the_order_of_keys_come_from_the_recording() {
    let (recording, session) = record(FILES, Options::default(), None, |session| {
        session.test.documents.open("src/a.ts");
        session.settle();
        command(session, "acme.awkward.versions");
        command(session, "acme.awkward.order");
    });
    println!("{}", pretty(&recording));
    assert!(session.test.documents.file("src/a.ts").is_some());
    let (passed, reports) = passes(&recording, Matching::Strict, 100);
    assert_eq!(passed, 100, "{}", reports[0].text());
}

#[test]
fn ag11_a_service_that_waits_is_answered_at_once() {
    let (recording, session) = record(FILES, Options::default(), None, |session| command(session, "acme.awkward.sleep"));
    let took = session.recorder.times().iter().find(|(function, _)| *function == "command-handler.run").map(|(_, took)| *took).unwrap();
    let (passed, reports) = passes(&recording, Matching::Strict, 1);
    println!("background.sleep(200): recorded call {took:?}, replay {:?}", reports[0].took);
    assert_eq!(passed, 1, "{}", reports[0].text());
    assert!(took >= Duration::from_millis(200));
    assert!(reports[0].took < Duration::from_millis(200));
}

#[test]
fn ag9_the_top_level_of_the_module_is_the_entry_activate() {
    let (recording, session) = record(FILES, Options::default(), None, |session| {
        session.test.settings.set("acme.awkward.word", ApiValue::Text("other".into()));
        session.settle();
    });
    let calls = recording["calls"].as_array().unwrap();
    assert_eq!(calls[0]["call"], "activate");
    assert_eq!(calls[0]["host"][0]["fn"], "settings.get", "{}", pretty(&recording));
    assert_eq!(calls[1]["call"], "settings-handler.changed", "{}", pretty(&recording));
    drop(session);
    let (passed, reports) = passes(&recording, Matching::Strict, 10);
    assert_eq!(passed, 10, "{}", reports[0].text());
}

#[test]
fn ag9_an_exception_is_compared_by_its_code_not_by_its_place() {
    let (recording, _session) = record(FILES, Options::default(), None, |session| {
        let error = session.command("acme.awkward.throw", Vec::new()).unwrap_err();
        assert_eq!(error.code, "plugin.exception");
    });
    let answer = &recording["calls"][1]["answer"]["error"];
    println!("the recorded exception: {answer}");
    // What is of QuickJS: the place in the JavaScript and its stack.
    assert!(answer["place"].as_str().unwrap().contains("src/main.ts"), "{answer}");
    let (passed, reports) = passes(&recording, Matching::Strict, 10);
    assert_eq!(passed, 10, "{}", reports[0].text());
}

#[test]
fn ag9_big_texts_are_whole_or_marks_above_a_limit() {
    let line = "0123456789 the line of a big file of the project that a plugin reads whole\n";
    let big: String = line.repeat(5 * 1024 * 1024 / line.len());
    let files = [("big.txt", big.as_str())];
    let (whole, _session) = record(&files, Options::default(), None, |session| command(session, "acme.awkward.big"));
    let limited = Options { longest_text: Some(64 * 1024), ..Options::default() };
    let (cut, _session) = record(&files, limited, None, |session| command(session, "acme.awkward.big"));
    let (whole_text, cut_text) = (pretty(&whole), pretty(&cut));
    println!("a file of {} bytes read and 100 000 characters of it shown: the recording is {} bytes whole, {} bytes with texts of at most 64 KiB", big.len(), whole_text.len(), cut_text.len());
    let started = Instant::now();
    let (passed, _) = passes(&whole, Matching::Strict, 1);
    println!("replay of the whole recording: {:?}", started.elapsed());
    assert_eq!(passed, 1);
    let (passed, reports) = passes(&cut, Matching::Strict, 1);
    assert_eq!(passed, 0);
    println!("{}", reports[0].text());
    assert!(reports[0].text().contains("got marks instead of values"), "{}", reports[0].text());
}

#[test]
fn ag10_a_secret_is_withheld_wherever_it_goes() {
    const TOKEN: &str = "s3cr3t-token-of-the-probe-0123456789";
    let (recording, session) = record(FILES, Options::default(), None, |session| {
        session.secrets.0.lock().unwrap().insert("token".into(), TOKEN.into());
        command(session, "acme.awkward.secret");
    });
    let text = pretty(&recording);
    println!("{text}");
    assert!(!text.contains(TOKEN), "the secret is in the recording:\n{text}");
    assert!(text.contains("\"answer\":{\"ok\":\"\u{27e8}secret 1\u{27e9}\"}"), "{text}");
    assert!(text.contains("Bearer \u{27e8}secret 1\u{27e9}"), "{text}");
    // What the probe does not catch: a part of the value shorter than it.
    assert!(text.contains("\"value\":\"s3cr\""), "{text}");
    assert_eq!(session.storage.get_value("copy of the token").as_deref(), Some(TOKEN));
    let (passed, reports) = passes(&recording, Matching::Strict, 10);
    println!("{}", reports[0].text());
    // The plugin gets the placeholder: what it does with the whole of it matches; a part of it does not.
    assert_eq!(passed, 0);
    assert_eq!(reports[0].divergences.len(), 1, "{}", reports[0].text());
    assert!(reports[0].divergences[0].place.contains("notifications.show"), "{}", reports[0].text());
}

#[test]
fn ag10_a_secret_the_plugin_sets_is_withheld_and_not_compared() {
    let (recording, _session) = record(FILES, Options::default(), None, |session| command(session, "acme.awkward.secret"));
    let text = pretty(&recording);
    assert!(!text.contains("a-new-token-made-by-the-plugin"), "{text}");
    assert!(text.contains("\"fn\":\"secrets.set\",\"args\":{\"name\":\"token\",\"value\":\"\u{27e8}secret 1\u{27e9}\"}"), "{text}");
    let (passed, reports) = passes(&recording, Matching::Strict, 10);
    assert_eq!(passed, 10, "{}", reports[0].text());
}

#[test]
fn ag10_the_clipboard_is_withheld_wherever_it_goes() {
    const COPIED: &str = "a text a person copied, with a password in it: hunter2hunter2";
    let (recording, _session) = record(FILES, Options::default(), None, |session| {
        *session.clipboard.0.lock().unwrap() = Some(COPIED.into());
        command(session, "acme.awkward.clipboard");
    });
    let text = pretty(&recording);
    assert!(!text.contains(COPIED), "{text}");
    assert!(!text.contains(&COPIED.to_uppercase()), "{text}");
    assert!(!text.contains("hunter2"), "{text}");
    let (passed, reports) = passes(&recording, Matching::Strict, 10);
    println!("{}", reports[0].text());
    assert_eq!(passed, 0, "the plugin says the length of the clipboard, the placeholder is shorter");
}

fn reads_outside(outside: &std::path::Path) -> Permissions {
    Permissions {
        files: FilePermissions {
            read: vec![FileScope::Project, FileScope::Path(outside.to_string_lossy().into_owned())],
            write: vec![FileScope::Project],
        },
        network: Vec::new(),
        processes: Vec::new(),
        clipboard: Vec::new(),
        secrets: false,
        commands: Vec::new(),
    }
}

#[test]
fn ag10_a_file_outside_the_project_is_a_mark() {
    let outside = tempfile::tempdir().unwrap();
    let note = outside.path().join("note.txt");
    let content = "the first line of a private note\nthe second line, also private\n";
    std::fs::write(&note, content).unwrap();
    let note_path = note.to_string_lossy().into_owned();
    let granted = reads_outside(outside.path());
    let (recording, session) = record(FILES, Options::default(), Some(granted), |session| {
        session.test.documents.add_file(&note_path, content);
        let args = vec![Argument { name: "path".into(), value: ApiValue::Text(note_path.clone()) }];
        session.command("acme.awkward.outside", args).unwrap();
    });
    drop(session);
    let text = pretty(&recording);
    println!("{text}");
    assert!(!text.contains("private note"), "{text}");
    assert!(!text.contains("the second line"), "{text}");
    assert!(text.contains("\u{27e8}outside 1: 63 characters, hmac "), "{text}");
    assert!(text.contains("\u{27e8}outside 1, line 1\u{27e9}"), "{text}");
    let (passed, reports) = passes(&recording, Matching::Strict, 1);
    assert_eq!(passed, 0);
    let report = reports[0].text();
    println!("{report}");
    assert!(report.contains("got marks instead of values"), "{report}");
    // An agent that writes a text for the test in place of the mark makes the recording a test again.
    let fixture = pretty(&recording).replace(
        &recording["calls"][1]["host"][0]["answer"]["ok"].as_str().unwrap().replace('"', "\\\""),
        "the first line of a note for the test\\nthe second line, also for the test\\n",
    );
    let fixture = webcyclone_stage5_recording_probe::format::read(&fixture).unwrap();
    let (passed, reports) = passes(&fixture, Matching::Strict, 1);
    println!("with a text for the test: {}", reports[0].text());
    assert!(reports[0].divergences.iter().all(|divergence| divergence.code == "different-arguments"));
    let _ = passed;
}

#[test]
fn ag10_what_the_permissions_take_from_an_answer_is_in_a_recording_below_the_check() {
    let granted = Permissions {
        files: FilePermissions { read: Vec::new(), write: Vec::new() },
        network: Vec::new(),
        processes: Vec::new(),
        clipboard: Vec::new(),
        secrets: false,
        commands: Vec::new(),
    };
    let (recording, _session) = record(FILES, Options::default(), Some(granted), |session| {
        session.test.documents.open("src/a.ts");
        session.settle();
        command(session, "acme.awkward.peek");
    });
    let text = pretty(&recording);
    println!("{text}");
    // The plugin got nothing: the check of `documents.text` took the text away.
    assert!(text.contains("\"value\":\"nothing\""), "{text}");
    // The wrapper of the probe is below the check: the text the plugin never saw is in the recording.
    assert!(text.contains("export const a = 1;"), "{text}");
    let (passed, reports) = passes(&recording, Matching::Strict, 10);
    assert_eq!(passed, 10, "{}", reports[0].text());
}

/// What the permissions refuse never reaches the services: a recording below the check does not have the call the
/// plugin made, nor the error it got (`permissions.not-granted`), which is a part of what it does.
#[test]
fn ag9_a_refused_call_is_not_in_a_recording_below_the_check() {
    let nothing = Permissions {
        files: FilePermissions { read: Vec::new(), write: Vec::new() },
        network: Vec::new(),
        processes: Vec::new(),
        clipboard: Vec::new(),
        secrets: false,
        commands: Vec::new(),
    };
    let (recording, session) = record(FILES, Options::default(), Some(nothing), |session| {
        let error = session.command("acme.awkward.parallel", Vec::new()).unwrap_err();
        assert_eq!(error.code, "permissions.not-granted", "{error:?}");
    });
    drop(session);
    let text = pretty(&recording);
    println!("{text}");
    assert!(!hosts(&recording).iter().any(|(function, ..)| function == "documents.read"), "{text}");
    assert!(text.contains("permissions.not-granted"), "the answer of the call has it: {text}");
}
