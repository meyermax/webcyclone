//! The writes the system refused, done again (docs/decisions/0114). Each test runs in a process of its own
//! (docs/decisions/0027): the writes of a process are one.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use super::*;
use crate::{
    paths::write_whole,
    testing::{ManualRuntime, wait},
    writes::{self, EPERM, Refusal, refuse, refuse_times},
};

/// The clock of the test moves only when it says so.
fn manual() -> Arc<ManualRuntime> {
    let runtime = ManualRuntime::new();
    begin(runtime.clone());
    runtime
}

/// A file of the data written whole, as the core writes one: a partial file, written through, renamed.
fn whole(file: &Path, text: &'static str) -> impl FnMut() -> io::Result<()> + Send + 'static {
    let file = file.to_owned();
    move || write_whole(&file, &file.with_extension("partial"), text.as_bytes())
}

fn files(dir: &Path) -> (PathBuf, PathBuf) {
    fs::create_dir_all(dir.join("data")).unwrap();
    (dir.join("data"), dir.join("data/a.toml"))
}

/// REL-1: a write the system refused this process although the permissions let write is done again after a pause, the
/// same way — the partial file again, then the rename —, and nobody hears of the refusal when it passes.
#[test]
fn rel1_a_refused_write_is_done_again_the_same_way_and_passes() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse_times(&data, EPERM, 1);
    let mut written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a = 1\n"),
    );
    assert!(written.now().is_none(), "it waits");
    assert_eq!(
        waiting(),
        [Waiting {
            file: file.clone(),
            place: Place::Data,
            tries: 1
        }]
    );
    assert!(!writes::is_refused(), "not the refusal of the process yet");
    runtime.advance(FIRST_PAUSE - Duration::from_millis(1));
    assert!(written.now().is_none(), "the pause is not over");
    runtime.advance(Duration::from_millis(1));
    written.now().expect("ended").expect("written");
    assert_eq!(fs::read_to_string(&file).unwrap(), "a = 1\n");
    assert_eq!(waiting(), []);
    assert!(!writes::is_refused());
    let partial = file.with_extension("partial");
    let calls: Vec<_> = Refusal::calls()
        .into_iter()
        .filter(|call| call.starts_with(&data))
        .collect();
    assert_eq!(
        calls,
        [partial.clone(), partial, file],
        "the same calls again"
    );
    assert_eq!(runtime.timers(), 0, "AR-4: nothing waits, no timer");
}

/// REL-1: the tries end after `MOST_TRIES` or `LIMIT`; only then is the process refused (docs/decisions/0047), and the
/// end is the refusal of the last try.
#[test]
fn rel1_the_tries_end_at_the_limits_and_only_then_the_process_is_refused() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse(&data, EPERM);
    let mut updates = subscribe_waiting();
    let mut written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a"),
    );
    let mut tries = vec![1];
    let mut seconds = vec![0];
    let start = runtime.now();
    while written
        .now()
        .map(|ended| ended.map_err(|error| error.to_string()))
        .is_none()
    {
        assert!(!writes::is_refused(), "refused before the tries ended");
        runtime.advance(Duration::from_secs(1));
        if let Some(entry) = waiting().first()
            && Some(&entry.tries) != tries.last()
        {
            tries.push(entry.tries);
            seconds.push((runtime.now() - start).as_secs());
        }
        assert!(runtime.now() - start < LIMIT, "the tries never end");
    }
    // The last try ended them: it is not waiting any more.
    assert_eq!(tries, [1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(
        seconds,
        [0, 5, 15, 35, 65, 95, 125],
        "the pauses grow to {LONGEST_PAUSE:?}"
    );
    assert_eq!(
        (runtime.now() - start).as_secs(),
        155,
        "the eighth try at 155 s ends them"
    );
    assert!(writes::is_refused(), "a refusal that does not pass");
    assert_eq!(waiting(), []);
    assert!(!updates.try_next().is_empty(), "told");
    assert_eq!(runtime.timers(), 0);
    assert!(!file.exists());
}

/// REL-1: the error of a write whose tries ended is the one of the system, with why in it.
#[test]
fn rel1_a_write_whose_tries_ended_says_what_the_system_said() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse(&data, EPERM);
    let written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a"),
    );
    runtime.advance(LIMIT);
    let error = wait(written).unwrap_err();
    assert_eq!(Failure::found_in(&error), Some(Failure::RefusedToProcess));
    assert_eq!(error.to_string(), "Operation not permitted (os error 1)");
}

/// REL-1: a write that is tried once — somebody decides right after it — ends at its first refusal, and the process
/// is refused then.
#[test]
fn rel1_a_write_tried_once_ends_at_its_refusal() {
    let _runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse(&data, EPERM);
    let mut written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Once,
        None,
        whole(&file, "a"),
    );
    let error = written.now().expect("ended").unwrap_err();
    assert_eq!(Failure::found_in(&error), Some(Failure::RefusedToProcess));
    assert!(writes::is_refused());
    assert_eq!(waiting(), []);
}

/// REL-1: a failure that is not a refusal of the process ends the write at once, as before.
#[test]
fn rel1_other_failures_are_not_done_again() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _full = refuse(&data, 28);
    let mut written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a"),
    );
    let error = written.now().expect("ended").unwrap_err();
    assert_eq!(Failure::found_in(&error), Some(Failure::NoRoom));
    assert_eq!(waiting(), []);
    assert_eq!(runtime.timers(), 0);
}

/// REL-1: a newer write of the whole file takes the place of the one that waits: the older text never lands over
/// the newer one, and the newer one is tried at once.
#[test]
fn rel1_a_newer_whole_write_takes_the_place_of_the_one_that_waits() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let refusal = refuse_times(&data, EPERM, 1);
    let mut old = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "old"),
    );
    assert!(old.now().is_none());
    let mut new = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "new"),
    );
    assert!(is_replaced(&old.now().expect("ended").unwrap_err()));
    new.now().expect("tried at once").expect("written");
    drop(refusal);
    runtime.advance(LIMIT);
    assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    assert_eq!(waiting(), []);
}

/// REL-1, SEC-2: the changes of a file read under its lock come in their order: a later one waits behind the earlier
/// one, and the file gets both, in that order, also after a refusal.
#[test]
fn rel1_changes_of_a_file_keep_their_order() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse_times(&data, EPERM, 1);
    let order = Arc::new(Mutex::new(Vec::new()));
    let change = |name: &'static str| {
        let (file, order) = (file.clone(), order.clone());
        move || {
            let lock = crate::paths::lock_for_writing(&file.with_extension("lock"))?;
            let mut text = fs::read_to_string(&file).unwrap_or_default();
            text.push_str(name);
            write_whole(&file, &file.with_extension("partial"), text.as_bytes())?;
            drop(lock);
            order.lock().unwrap().push(name);
            Ok(())
        }
    };
    let mut first = write(
        &file,
        Place::Data,
        Kind::Change,
        Patience::Again,
        None,
        change("a"),
    );
    let mut second = write(
        &file,
        Place::Data,
        Kind::Change,
        Patience::Again,
        None,
        change("b"),
    );
    assert!(
        first.now().is_none() && second.now().is_none(),
        "the second waits behind"
    );
    assert_eq!(waiting().len(), 2);
    runtime.advance(FIRST_PAUSE);
    first.now().unwrap().unwrap();
    second.now().unwrap().unwrap();
    assert_eq!(*order.lock().unwrap(), ["a", "b"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), "ab");
}

/// REL-1: a write that is stopped — a newer one of the same file comes — is not tried again.
#[test]
fn rel1_a_stopped_write_is_not_tried_again() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse_times(&data, EPERM, 1);
    let stop = Stop::new();
    let mut written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        Some(&stop),
        whole(&file, "a"),
    );
    stop.stop();
    assert!(is_replaced(&written.now().expect("ended").unwrap_err()));
    runtime.advance(LIMIT);
    assert!(!file.exists());
    assert_eq!(waiting(), []);
    assert!(!writes::is_refused(), "nothing was refused for good");
}

/// AR-4, REL-1: when the application quits, what waits is tried once more at once and then ends; a write that comes
/// after is tried once. Nothing waits for a pause.
#[test]
fn ar4_rel1_quitting_tries_once_more_and_waits_for_no_pause() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let refusal = refuse(&data, EPERM);
    let mut refused = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a"),
    );
    let other = dir.path().join("data/b.toml");
    let mut passes = write(
        &other,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&other, "b"),
    );
    let calls = Refusal::calls().len();
    drop(refusal);
    let _again = refuse(&file.with_extension("partial"), EPERM);
    finish();
    // No time passes.
    runtime.run();
    assert!(Refusal::calls().len() > calls, "tried once more");
    assert!(Failure::found_in(&refused.now().expect("ended").unwrap_err()).is_some());
    passes
        .now()
        .expect("ended")
        .expect("written at the last try");
    assert_eq!(waiting(), []);
    let mut late = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "c"),
    );
    assert!(late.now().expect("tried once").is_err());
    assert_eq!(runtime.timers(), 0);
}

/// AR-4: with the real clock the pause is waited for by a thread of the core, which ends when nothing waits.
#[test]
fn ar4_with_the_real_clock_a_thread_waits_only_while_something_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse_times(&data, EPERM, 1);
    let started = std::time::Instant::now();
    let written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a"),
    );
    wait(written).unwrap();
    assert!(started.elapsed() >= FIRST_PAUSE);
    crate::testing::eventually(|| matches!(super::retrier().driver, super::Driver::None));
    assert_eq!(fs::read_to_string(&file).unwrap(), "a");
}

/// REL-1 (docs/decisions/0047): a file written again and again — the set of open projects each minute — goes on with
/// the tries of the file when a newer write takes the place of a waiting one: the tries end within the limit from the
/// first refusal, and the refusal of the process is not hidden.
#[test]
fn rel1_a_newer_write_goes_on_with_the_tries_of_the_file() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let _refusal = refuse(&data, EPERM);
    let start = runtime.now();
    let mut last = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "0"),
    );
    let mut minute = 0;
    while last.now().is_none() {
        runtime.advance(Duration::from_secs(1));
        if (runtime.now() - start).as_secs() >= 60 * (minute + 1) {
            minute += 1;
            last = write(
                &file,
                Place::Data,
                Kind::Whole,
                Patience::Again,
                None,
                whole(&file, "n"),
            );
        }
        assert!(runtime.now() - start <= LIMIT, "the tries never end");
    }
    assert!(writes::is_refused(), "said within the limit");
    assert_eq!(waiting(), []);
}

/// REL-1: the seam of the tests refuses for a time by the clock of the test (docs/decisions/0114): a refusal that ends
/// meanwhile lets the next try write.
#[test]
fn rel1_a_refusal_for_a_time_ends_by_the_clock_of_the_test() {
    let runtime = manual();
    let dir = tempfile::tempdir().unwrap();
    let (data, file) = files(dir.path());
    let clock = runtime.clone();
    let _refusal = writes::refuse_for(&data, EPERM, Duration::from_secs(10), move || clock.now());
    let mut written = write(
        &file,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        whole(&file, "a"),
    );
    runtime.advance(FIRST_PAUSE);
    assert!(written.now().is_none(), "refused at 5 s");
    assert_eq!(waiting()[0].tries, 2);
    runtime.advance(FIRST_PAUSE * 2);
    written.now().expect("ended").expect("written at 15 s");
    assert_eq!(fs::read_to_string(&file).unwrap(), "a");
}
