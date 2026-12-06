//! AG-11, QA-2: the recordings of the three examples of the SDK — a minute of usual work each, made by the host as
//! the application makes them — replay against the same code without a difference, as drafts and frozen, many times:
//! what does not repeat by itself (the time, the random numbers, the order of the calls that run at once) comes from
//! the recording.
//!
//! The limits of the calls are wide here, for the recording and the replay alike: a limit of 50 ms of an event is a
//! limit of the time of the wall, and a machine under the load of the neighbouring builds runs past it (each replay
//! then stops at a `call.timeout` the recording does not have, which is what it should do; other tests show it).

use std::time::Duration;

use webcyclone_core::testing::wait;
use webcyclone_plugin_host::Limits;

use super::shown;
use crate::{
    World,
    examples::{NO_CONSOLE_FILES, TODO_FILES, hello, no_console, todo},
};

/// How many times each recording is replayed: as in the probe of step 1.
const TIMES: u32 = 100;
/// How many of them one call replays.
const ROUND: u32 = 10;

fn replays_without_a_difference(
    id: &'static str,
    files: &'static [(&'static str, &'static str)],
    scenario: fn(&World),
) {
    let limits = Limits {
        event: Duration::from_secs(2),
        command: Duration::from_secs(10),
        suggestion: Duration::from_secs(2),
        answer: Duration::from_secs(5),
        ..Limits::default()
    };
    let world = World::example_with(id, files, limits);
    world.start(id, Some("minute")).unwrap();
    scenario(&world);
    world.settle(id);
    let kept = world.stop(id).unwrap();
    let times = std::env::var("WEBCYCLONE_REPLAYS")
        .ok()
        .and_then(|times| times.parse().ok())
        .unwrap_or(TIMES);
    for frozen in [false, true] {
        if frozen {
            wait(world.plugins.freeze(id)).unwrap_or_else(|error| panic!("{error}"));
            world.wait_until(id, "frozen", |status| status.frozen);
        }
        let started = std::time::Instant::now();
        // In rounds: the wait of a test gives one call 20 s, and a hundred replays of a minute of typing take longer
        // on a loaded machine (seen in ci.sh next to a working station); a round is a tenth of them.
        let first = times.min(ROUND);
        let mut tested = world
            .test(id, Some(&["minute"]), first)
            .unwrap_or_else(|error| panic!("{error}"));
        let mut left = times - first;
        while left > 0 {
            let round = left.min(ROUND);
            let more = world
                .test(id, Some(&["minute"]), round)
                .unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(more.frozen, tested.frozen);
            tested.recordings.extend(more.recordings);
            left -= round;
        }
        let took = started.elapsed();
        assert_eq!(tested.frozen, frozen);
        assert_eq!(tested.recordings.len(), times as usize);
        let mut each: Vec<_> = tested
            .recordings
            .iter()
            .map(|replayed| replayed.took)
            .collect();
        each.sort();
        println!(
            "{id} ({} calls, {} bytes), {}: {times} replays in {took:?}; each p50 {:?}, p99 {:?}",
            kept.calls,
            kept.bytes,
            if frozen { "frozen" } else { "draft" },
            each[each.len() / 2],
            each[(each.len() * 99 / 100).min(each.len() - 1)],
        );
        for replayed in &tested.recordings {
            assert_eq!(replayed.replayed, replayed.calls, "{}", shown(&tested));
        }
        assert!(tested.passed(), "{}", shown(&tested));
        assert_eq!(
            shown(&tested),
            "",
            "not even a difference that is not comparable"
        );
    }
}

#[test]
fn ag11_qa2_hello_replays_without_a_difference() {
    replays_without_a_difference("acme.hello", &[], hello);
}

#[test]
fn ag11_qa2_todo_replays_without_a_difference() {
    replays_without_a_difference("acme.todo", TODO_FILES, todo);
}

#[test]
fn ag11_qa2_no_console_replays_without_a_difference() {
    replays_without_a_difference("acme.no-console", NO_CONSOLE_FILES, no_console);
}

/// QA-1, AR-4: how late a thread that wakes every millisecond — as the main thread wakes for frames — is while the
/// recording of a minute of typing of `acme.no-console` is replayed, against the same thread without a replay. The
/// replay runs on threads of its own; the main thread of the application only starts it. Numbers for the report:
/// `cargo test --release -p webcyclone-plugin-host --test recording measure -- --ignored --nocapture`.
#[test]
#[ignore = "a measure"]
fn measure_the_lateness_of_a_thread_of_frames_during_a_replay() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Instant,
    };

    fn lateness(running: Arc<AtomicBool>) -> std::thread::JoinHandle<Vec<Duration>> {
        std::thread::spawn(move || {
            let mut late = Vec::new();
            while running.load(Ordering::SeqCst) {
                let asked = Instant::now();
                std::thread::sleep(Duration::from_millis(1));
                late.push(asked.elapsed().saturating_sub(Duration::from_millis(1)));
            }
            late
        })
    }
    fn summary(mut late: Vec<Duration>) -> String {
        late.sort();
        let at = |part: usize| late[(late.len() * part / 100).min(late.len() - 1)];
        format!(
            "{} wakes, p50 {:?}, p99 {:?}, the latest {:?}",
            late.len(),
            at(50),
            at(99),
            late.last().copied().unwrap_or_default()
        )
    }
    let limits = Limits {
        event: Duration::from_secs(2),
        command: Duration::from_secs(10),
        suggestion: Duration::from_secs(2),
        answer: Duration::from_secs(5),
        ..Limits::default()
    };
    let world = World::example_with("acme.no-console", NO_CONSOLE_FILES, limits);
    world.start("acme.no-console", Some("minute")).unwrap();
    no_console(&world);
    world.settle("acme.no-console");
    let kept = world.stop("acme.no-console").unwrap();
    let tested = world.test("acme.no-console", Some(&["minute"]), 2).unwrap();
    assert!(tested.passed(), "{}", shown(&tested));
    for round in 0..3 {
        let running = Arc::new(AtomicBool::new(true));
        let quiet = lateness(running.clone());
        std::thread::sleep(Duration::from_secs(2));
        running.store(false, Ordering::SeqCst);
        let quiet = quiet.join().unwrap();
        let running = Arc::new(AtomicBool::new(true));
        let busy = lateness(running.clone());
        let started = Instant::now();
        let tested = world
            .test("acme.no-console", Some(&["minute"]), 20)
            .unwrap();
        let took = started.elapsed();
        running.store(false, Ordering::SeqCst);
        let busy = busy.join().unwrap();
        assert!(tested.passed());
        println!(
            "round {round}: {} bytes, 20 replays in {took:?}; without a replay: {}; during: {}",
            kept.bytes,
            summary(quiet),
            summary(busy)
        );
    }
}
