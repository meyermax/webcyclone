//! The recording in the bridge of the host, on the engine (AG-9, AG-10, docs/decisions/0095): every function of the
//! contract is recorded where the bridge passes it, and what is recorded reads back into the types of the contract.
//! The life of a recording in a project — start, reload, the end and the file — is tested in `tests/recording`.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
    time::Duration,
};

use serde_json::Value as Json;
use webcyclone_core::testing::{TestHost, ThreadRuntime};

use super::{Header, Recorder, Where, functions::FUNCTIONS, generated};
use crate::{
    Code, Limits, PluginHost, RunningPlugin, Settings, SourceFile, instance::Extras,
    permissions::Caller, recording::Clock,
};

fn block_on<F: Future>(future: F) -> F::Output {
    futures_lite::future::block_on(future)
}

/// The engine compiled once for the tests of a run, as the tests of `tests/host` keep it.
fn host() -> PluginHost {
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/plugin-engine-cache");
    PluginHost::new(Settings {
        cache: Some(cache),
        threads: 2,
        limits: Limits::default(),
    })
}

fn javascript(text: &str) -> Code {
    Code::Source {
        files: vec![SourceFile {
            path: "main.js".to_owned(),
            text: text.to_owned(),
        }],
        main: "main.js".to_owned(),
        links: Vec::new(),
    }
}

fn recorder(project: &Path, folder: &Path) -> Arc<Recorder> {
    let header = Header {
        plugin: "acme.every".to_owned(),
        version: "1.0.0".to_owned(),
        name: "every".to_owned(),
        project: "project".to_owned(),
        granted: Vec::new(),
    };
    let at = Where {
        project: project.to_owned(),
        plugin_folder: folder.to_owned(),
        data: None,
        in_project: None,
    };
    Recorder::new(header, &at, [7; 32], BTreeMap::new(), Box::new(|| {}))
}

/// A plugin of `code` recorded by `recorder`, which may do nothing: every check refuses.
fn recorded(
    host: &PluginHost,
    test: &TestHost,
    code: Code,
    recorder: &Arc<Recorder>,
) -> RunningPlugin {
    let extras = Extras {
        recording: Some(recorder.clone()),
        ..Extras::default()
    };
    host.plugin_with(
        "acme.every",
        code,
        test.host(),
        Caller::nobody("acme.every"),
        extras,
    )
}

/// The recording as its file has it.
fn file_of(recorder: &Recorder) -> Json {
    let text = recorder.finish().expect("it runs").text();
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error}:\n{text}"))
}

fn calls(recording: &Json) -> Vec<Json> {
    recording["calls"].as_array().cloned().unwrap_or_default()
}

/// AG-9, AR-2: the plugin calls every service of the world, the core calls every handler of the plugin: each one
/// is in the recording — a new function of the contract is recorded by the code the generator writes for it, with
/// no line by hand. The checks refuse every call of the plugin: the refusals are in the recording too, before the
/// services, which never ran.
#[test]
fn ag9_every_function_of_the_contract_is_recorded() {
    let (project, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let recorder = recorder(project.path(), folder.path());
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let host = host();
    let running = recorded(
        &host,
        &test,
        javascript(generated::EVERY_SERVICE),
        &recorder,
    );
    block_on(running.activate()).expect("the plugin loads");
    let handlers = crate::generated::handlers(&running.bridge);
    block_on(generated::every_handler(&handlers));
    let recording = file_of(&recorder);
    let calls = calls(&recording);
    let handlers: BTreeSet<String> = calls
        .iter()
        .filter_map(|call| call["call"].as_str().map(str::to_owned))
        .collect();
    let services: BTreeSet<String> = calls
        .iter()
        .flat_map(|call| call["host"].as_array().cloned().unwrap_or_default())
        .filter_map(|host| host["fn"].as_str().map(str::to_owned))
        .collect();
    let missing: Vec<&str> = FUNCTIONS
        .iter()
        .filter(|function| match function.handler {
            true => !handlers.contains(function.name),
            false => !services.contains(function.name),
        })
        .map(|function| function.name)
        .collect();
    assert!(missing.is_empty(), "AG-9: not recorded: {missing:?}");
    assert_eq!(calls[0]["call"], "activate", "{}", calls[0]);
    let refused = calls
        .iter()
        .flat_map(|call| call["host"].as_array().cloned().unwrap_or_default())
        .filter(|host| host["answer"]["error"]["code"] == "permissions.not-granted")
        .count();
    println!("{refused} calls of services refused by their checks are in the recording");
    assert!(
        refused >= 30,
        "the refusals of the checks are recorded: {refused}"
    );
    let unanswered = calls
        .iter()
        .flat_map(|call| call["host"].as_array().cloned().unwrap_or_default())
        .filter(|host| host["answer"].get("unanswered").is_some())
        .count();
    assert_eq!(unanswered, 0, "every call of a service has its answer");
}

/// AG-9, AG-11: what a recording keeps reads back into the types of the contract and writes the same JSON again —
/// every argument and every answer of every function: a replay gives a plugin and the core the same values.
#[test]
fn ag9_ag11_a_recording_reads_back_into_the_types_of_the_contract() {
    let (project, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let recorder = recorder(project.path(), folder.path());
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let host = host();
    let running = recorded(
        &host,
        &test,
        javascript(generated::EVERY_SERVICE),
        &recorder,
    );
    block_on(running.activate()).expect("the plugin loads");
    block_on(generated::every_handler(&crate::generated::handlers(
        &running.bridge,
    )));
    let recording = file_of(&recorder);
    let mut read = 0;
    let mut problems = Vec::new();
    let mut check = |function: &str, args: &Json, answer: &Json| {
        if answer.get("cancelled").is_some() || answer.get("unanswered").is_some() {
            return;
        }
        match generated::read_back(function, args, answer) {
            Ok((args_again, answer_again)) => {
                if (&args_again, &answer_again) != (args, answer) {
                    problems.push(format!(
                        "{function}: {args} {answer} became {args_again} {answer_again}"
                    ));
                }
                read += 1;
            }
            Err(problem) => problems.push(format!("{function}: {problem}")),
        }
    };
    for call in calls(&recording) {
        let function = call["call"].as_str().unwrap_or_default();
        if !matches!(function, "activate" | "reload") {
            check(function, &call["args"], &call["answer"]);
        }
        for host in call["host"].as_array().into_iter().flatten() {
            check(
                host["fn"].as_str().unwrap_or_default(),
                &host["args"],
                &host["answer"],
            );
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
    assert!(read >= FUNCTIONS.len(), "{read} read back");
}

/// AG-9: a value of another type in a recording, edited by hand, is an error with its place, not another value.
#[test]
fn ag9_a_value_of_another_type_says_where_it_is() {
    let args = serde_json::json!({ "key": "acme.x.name" });
    let wrong = serde_json::json!({ "ok": { "tag": "colour", "val": 1 } });
    let problem = generated::read_back("settings.get", &args, &wrong).expect_err("no case colour");
    assert_eq!(problem, "answer.ok.tag: value has no case `colour`");
    let problem = generated::read_back("settings.peek", &args, &wrong).expect_err("no function");
    assert!(
        problem.contains("not a function of the contract"),
        "{problem}"
    );
}

/// A clock that always says the same, with its seed.
struct Fixed {
    wall: Duration,
    seed: Vec<u8>,
}

impl Clock for Fixed {
    fn wall(&self) -> Duration {
        self.wall
    }

    fn monotonic(&self) -> u64 {
        5_000_000_000
    }

    fn seed(&self) -> Vec<u8> {
        self.seed.clone()
    }
}

const TIME_AND_RANDOM: &str = "export default {\n  toolWindowHandler: {\n    text() {\n      \
    return `${Date.now()} ${Math.round(performance.now())} ${Math.random()}`;\n    },\n  },\n};\n";

fn said(running: &RunningPlugin) -> String {
    let handlers = crate::generated::handlers(&running.bridge);
    let handler = handlers.tool_window_handler.expect("every handler");
    block_on(handler.text("window".to_owned())).expect("it answers")
}

/// AG-11, question 7 of docs/decisions/0091: the time and the random numbers of an instance come from a clock the
/// host is given — the one a replay gives — instead of the system: `Date.now()`, `performance.now()` and
/// `Math.random()` are the same in two instances with the same clock, and another seed is another number.
#[test]
fn ag11_an_instance_reads_the_time_and_its_random_bytes_from_its_clock() {
    let host = host();
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let plugin = |seed: u8| {
        let clock = Arc::new(Fixed {
            wall: Duration::from_millis(1_796_552_400_123),
            seed: (0..32).map(|byte| byte ^ seed).collect(),
        });
        host.plugin_with_clock(
            "acme.time",
            javascript(TIME_AND_RANDOM),
            test.host(),
            Caller::nobody("acme.time"),
            clock,
        )
    };
    let first = said(&plugin(1));
    let again = said(&plugin(1));
    let other = said(&plugin(2));
    // `performance.now()` is the time since the context began: the clock does not move.
    assert!(
        first.starts_with("1796552400123 0 0."),
        "the time of the clock, not of the system: {first}"
    );
    assert_eq!(first, again, "the same clock, the same numbers");
    assert_ne!(first, other, "another seed, another random number");
    let system = said(&host.plugin(
        "acme.time",
        javascript(TIME_AND_RANDOM),
        test.host(),
        Caller::nobody("acme.time"),
    ));
    assert!(
        !system.starts_with("1796552400123"),
        "without a clock, the time of the system: {system}"
    );
}

/// AG-9, AG-11: while a plugin is recorded, each reading of a clock of WASI is kept with the call that read it, to
/// the microsecond the plugin got, and `wasi:random` repeats the seed of the recording to every instance of it.
#[test]
fn ag9_the_readings_of_the_clocks_and_the_seed_are_in_the_recording() {
    let (project, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let recorder = recorder(project.path(), folder.path());
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let host = host();
    let first = recorded(&host, &test, javascript(TIME_AND_RANDOM), &recorder);
    let said_first = said(&first);
    let second = recorded(&host, &test, javascript(TIME_AND_RANDOM), &recorder);
    let said_second = said(&second);
    let random = |said: &str| said.split(' ').nth(2).unwrap_or_default().to_owned();
    assert_eq!(
        random(&said_first),
        random(&said_second),
        "the seed of the recording, repeated"
    );
    let recording = file_of(&recorder);
    let seed: String = recorder
        .seed()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(recording["seed"], Json::String(seed));
    let text = calls(&recording)
        .into_iter()
        .find(|call| call["call"] == "tool-window-handler.text")
        .expect("the call is recorded");
    let time = text["time"].as_array().expect("readings of the clocks");
    let wall = time
        .iter()
        .find(|reading| reading[0] == "wall")
        .expect("the wall clock");
    let millis = wall[1].as_u64().expect("microseconds") / 1000;
    let answer = text["answer"]["ok"].as_str().unwrap_or_default().to_owned();
    assert!(
        answer.starts_with(&format!("{millis} ")),
        "{answer} is what the plugin read: {time:?}"
    );
    assert!(
        time.iter().any(|reading| reading[0] == "monotonic"),
        "{time:?}"
    );
}

/// AG-10, question 5 of docs/decisions/0091: the limit of a recording is the size of its file, also of one made of
/// many small calls, whose keys and names are most of it.
#[test]
fn ag10_a_recording_of_many_small_calls_is_full_at_the_size_of_its_file() {
    let (project, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let full = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let told = full.clone();
    let header = Header {
        plugin: "acme.every".to_owned(),
        version: "1.0.0".to_owned(),
        name: "small".to_owned(),
        project: "project".to_owned(),
        granted: Vec::new(),
    };
    let at = Where {
        project: project.path().to_owned(),
        plugin_folder: folder.path().to_owned(),
        data: None,
        in_project: None,
    };
    let on_full = Box::new(move || told.store(true, std::sync::atomic::Ordering::SeqCst));
    let recorder = Recorder::new(header, &at, [7; 32], BTreeMap::new(), on_full);
    let test = TestHost::new(Arc::new(ThreadRuntime));
    let running = recorded(&host(), &test, javascript(BENCH), &recorder);
    let mut commands = 0;
    while !full.load(std::sync::atomic::Ordering::SeqCst) {
        assert!(
            commands < 200,
            "the recording of {commands} commands of 1000 calls is not full"
        );
        timed(&running, "services");
        commands += 1;
    }
    let text = recorder.finish().expect("it runs").text();
    let size = text.len();
    println!("full after {commands} commands of 1000 calls: {size} bytes");
    assert!(
        size > super::LONGEST_RECORDING * 9 / 10 && size < super::LONGEST_RECORDING * 11 / 10,
        "the file is {size} bytes"
    );
}

const BENCH: &str = "import { documents } from \"webcyclone:plugin\";\nexport default {\n  commandHandler: {\n    \
    run(command) {\n      if (command === \"services\") {\n        for (let index = 0; index < 1000; index++) \
    documents.openDocuments();\n      }\n    },\n  },\n};\n";

fn timed(running: &RunningPlugin, command: &str) -> Duration {
    let handlers = crate::generated::handlers(&running.bridge);
    let handler = handlers.command_handler.expect("every handler");
    let began = std::time::Instant::now();
    block_on(handler.run(command.to_owned(), Vec::new())).expect("the command");
    began.elapsed()
}

fn percentile(samples: &mut [Duration], part: f64) -> Duration {
    samples.sort();
    samples[((samples.len() as f64 - 1.0) * part).round() as usize]
}

/// What a recording costs while it runs: a command there and back, and a call of a service from the code of the
/// plugin (1000 calls of `documents.openDocuments()` in one command, minus an empty command), without and with a
/// recording. A measure, not a test: `cargo test --release -p webcyclone-plugin-host --lib
/// recording::tests::measure -- --ignored --nocapture`. The same without a recording against `main`:
/// docs/plans/stage-5/report-step-7.md.
#[test]
#[ignore = "a measure: run it alone in a release build"]
fn measure_the_cost_of_a_recording() {
    let host = host();
    let test = TestHost::new(Arc::new(ThreadRuntime));
    for recorded in [false, true, false, true] {
        let (mut empty, mut services) = (Vec::new(), Vec::new());
        let mut bytes = 0;
        for _ in 0..30 {
            // A recording of its own for every batch: a recording is at most 4 MiB.
            let (project, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let recorder = recorder(project.path(), folder.path());
            let extras = Extras {
                recording: recorded.then(|| recorder.clone()),
                ..Extras::default()
            };
            let running = host.plugin_with(
                "acme.every",
                javascript(BENCH),
                test.host(),
                Caller::nobody("acme.every"),
                extras,
            );
            timed(&running, "empty");
            timed(&running, "services");
            empty.extend((0..100).map(|_| timed(&running, "empty")));
            services.extend((0..3).map(|_| timed(&running, "services")));
            bytes += recorder.progress().1;
        }
        let (p50, p99) = (percentile(&mut empty, 0.5), percentile(&mut empty, 0.99));
        let services50 = percentile(&mut services, 0.5);
        let per_call = (services50.as_nanos() as f64 - p50.as_nanos() as f64) / 1000.0;
        println!(
            "recorded {recorded}: command p50 {:.1} µs, p99 {:.1} µs; a call of a service {per_call:.0} ns; {} KiB recorded",
            p50.as_secs_f64() * 1e6,
            p99.as_secs_f64() * 1e6,
            bytes / 1024
        );
    }
}
