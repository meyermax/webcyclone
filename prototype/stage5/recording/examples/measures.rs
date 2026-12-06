//! The numbers of the report: `cargo run --release --example measures -- <cache directory>`.
//!
//! What a recording costs a call, a call of a service and the disk; how long a replay takes; how many of 100
//! replays of a recording of each example pass; how fast a fingerprint without a key is found by trying.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};
use webcyclone_core::{
    api::{text::Position, values::Value as ApiValue},
    testing::wait,
};
use webcyclone_stage5_recording_probe::{
    format,
    generated::{recording_host, replaying_host},
    places::Places,
    player::{Matching, Player},
    recorder::{Header, Options, Recorder},
    scenarios,
    session::{Engine, Session, Start, replay},
};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).unwrap().to_owned()
}

fn percentile(times: &mut [Duration], at: f64) -> Duration {
    times.sort();
    let index = ((times.len() as f64 - 1.0) * at).round() as usize;
    times[index]
}

fn line(what: &str, times: &mut [Duration]) {
    let total: Duration = times.iter().sum();
    println!(
        "{what}: n={} mean={:?} p50={:?} p99={:?} max={:?}",
        times.len(),
        total / times.len() as u32,
        percentile(times, 0.5),
        percentile(times, 0.99),
        percentile(times, 1.0)
    );
}

fn main() {
    let cache = PathBuf::from(std::env::args().nth(1).expect("the cache directory"));
    let engine = Engine::new(&cache);
    let hello = engine.draft(&repository().join("plugins/examples/acme.hello")).unwrap();
    let no_console = engine.draft(&repository().join("plugins/examples/acme.no-console")).unwrap();
    let todo = engine.draft(&repository().join("plugins/examples/acme.todo")).unwrap();

    // 1. A command through the core, with and without the recording, in turns.
    for round in 0..2 {
        for record in [false, true] {
            let session = Session::start(&engine, &hello, Start { record, ..Start::default() });
            let mut times = Vec::new();
            for _ in 0..500 {
                let started = Instant::now();
                let call = session.test.calls.run_command("acme.hello.greet", Vec::new()).unwrap();
                wait(call).unwrap();
                times.push(started.elapsed());
            }
            line(&format!("round {round}, acme.hello.greet through the core, recording {record}"), &mut times);
        }
    }

    // 2. Typing with acme.no-console: an edit every 10 ms, the time of each event as the core counts it.
    for round in 0..2 {
        for record in [false, true] {
            let session = Session::start(&engine, &no_console, Start { files: scenarios::NO_CONSOLE_FILES, record, ..Start::default() });
            session.test.documents.open("src/app.ts");
            std::thread::sleep(Duration::from_millis(300));
            let id = session.id.clone();
            let before = session.test.registry.stats(&id).unwrap();
            let mut at = Position::new(8, 0);
            let mut edits = Vec::new();
            for char in "export function helper(a: number): number {\n  console.log(a);\n  return a * 2;\n}\n".repeat(4).chars() {
                let started = Instant::now();
                session.test.documents.edit("src/app.ts", &[webcyclone_core::api::text::TextEdit::new(webcyclone_core::api::text::Range::at(at), char.to_string())]);
                edits.push(started.elapsed());
                if char == '\n' {
                    at = Position::new(at.line + 1, 0);
                } else {
                    at.character += 1;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(300));
            let after = session.test.registry.stats(&id).unwrap();
            let calls = after.calls - before.calls;
            let time = after.total_time - before.total_time;
            println!(
                "round {round}, typing 324 characters with acme.no-console, recording {record}: {calls} calls of the plugin, mean {:?}, worst {:?}",
                time / calls.max(1) as u32,
                after.worst_time
            );
            line(&format!("round {round}, the edit itself on the thread of the test, recording {record}"), &mut edits);
            if record {
                let mut events: Vec<Duration> = session.recorder.times().into_iter().filter(|(function, _)| *function == "document-handler.event").map(|(_, took)| took).collect();
                line(&format!("round {round}, document-handler.event as the recorder saw it"), &mut events);
            }
        }
    }

    // 3. One call of a service, recorded and not, on a thread of the host.
    std::thread::Builder::new()
        .name("plugins 0".into())
        .spawn(|| {
            let player = Arc::new(Player::new("x", Places::new(Path::new("/p"), None, None, None), Matching::Ordered, [0; 32]));
            let plain = replaying_host(player.clone());
            let header = Header { plugin: "acme.x".into(), version: "1".into(), name: "x".into(), granted: serde_json::json!([]), seed: None };
            let recorder = Arc::new(Recorder::new(header, Places::new(Path::new("/p"), None, None, None), Options::default()));
            let call = webcyclone_stage5_recording_probe::tap::Tap::call_begin(&*recorder, "command-handler.run", Vec::new());
            let recorded = recording_host(replaying_host(player), recorder.clone());
            let edits: Vec<webcyclone_core::api::decorations::Decoration> = Vec::new();
            for (what, host) in [("plain", &plain), ("recorded", &recorded)] {
                let started = Instant::now();
                for _ in 0..100_000 {
                    let _ = host.settings.get("acme.hello.name".into());
                }
                println!("settings.get {what}: {:?} a call", started.elapsed() / 100_000);
                let started = Instant::now();
                for index in 0..10_000 {
                    let _ = host.decorations.set("acme.x.marks".into(), "src/a.ts".into(), Some(index), edits.clone());
                }
                println!("decorations.set (empty) {what}: {:?} a call", started.elapsed() / 10_000);
            }
            webcyclone_stage5_recording_probe::tap::Tap::call_end(&*recorder, call, None);
        })
        .unwrap()
        .join()
        .unwrap();

    // 4. The end of a recording: the marks, the names of the places, the text, the file.
    for (id, plugin, files, scenario) in [
        ("acme.hello", &hello, &[][..], scenarios::hello as fn(&Session)),
        ("acme.todo", &todo, scenarios::TODO_FILES, scenarios::todo),
        ("acme.no-console", &no_console, scenarios::NO_CONSOLE_FILES, scenarios::no_console),
    ] {
        let session = Session::start(&engine, plugin, Start { files, ..Start::default() });
        let started = Instant::now();
        scenario(&session);
        let took = started.elapsed();
        session.settle();
        let started = Instant::now();
        let recording = session.recorder.finish();
        let finished = started.elapsed();
        let started = Instant::now();
        let text = format::write(&recording);
        let written = started.elapsed();
        let file = cache.join(format!("{id}.json"));
        let started = Instant::now();
        std::fs::write(&file, &text).unwrap();
        let disk = started.elapsed();
        println!("{id}: scenario {took:?}; finish {finished:?}, text {written:?}, disk {disk:?}; {} bytes", text.len());
        let mut times = Vec::new();
        let mut passed = 0;
        for _ in 0..100 {
            let report = replay(&engine, &recording, "recordings/minute.json", plugin, Matching::Ordered);
            passed += usize::from(report.divergences.is_empty());
            times.push(report.took);
        }
        println!("{id}: {passed} of 100 replays without a divergence");
        line(&format!("{id}: replay"), &mut times);
    }

    // 5. A fingerprint without a key of a secret of six digits, found by trying them all.
    let secret = "042917";
    let target = Sha256::digest(secret.as_bytes());
    let started = Instant::now();
    let found = (0..1_000_000u32).map(|number| format!("{number:06}")).find(|guess| Sha256::digest(guess.as_bytes()) == target);
    println!("SHA-256 of a secret of six digits found by trying: {found:?} in {:?}", started.elapsed());
    let _ = ApiValue::Boolean(true);
}
