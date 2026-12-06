//! The queue of the repository (AR-4, REL-1): one thread, the order of the calls, nothing started for a caller that
//! is gone, a panic answered.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use futures_lite::future::block_on;
use webcyclone_core::ErrorCode;

use super::support::{World, agent, git};
use crate::{Changes, Kind, Repository, Written, write_file};

fn queue(world: &World) -> Changes {
    Changes::start(Repository::new(git(), world.repo.layout().clone()))
}

/// A change of `settings.toml` that appends a line and says where it ran.
fn append(
    changes: &Changes,
    line: String,
    order: Arc<Mutex<Vec<String>>>,
) -> crate::queue::Answer<crate::Applied> {
    let subject = format!("settings.set: {line}");
    changes.change(
        agent(),
        "settings.set",
        &subject,
        vec!["settings.toml".to_owned()],
        move |root| {
            order.lock().unwrap().push(line.clone());
            let old = std::fs::read_to_string(root.join("settings.toml")).unwrap_or_default();
            Ok(vec![write_file(
                root,
                "settings.toml",
                format!("{old}{line} = 1\n").as_bytes(),
            )?])
        },
    )
}

/// AR-4, AG-4: the operations asked one after another run on the thread of the queue in that order, each a commit,
/// and the caller only awaits a channel.
#[test]
fn ar4_ag4_the_operations_run_in_the_order_they_were_asked() {
    let world = World::new();
    let changes = queue(&world);
    let order = Arc::new(Mutex::new(Vec::new()));
    let asked: Vec<String> = (0..12).map(|number| format!("k{number}")).collect();
    let pending: Vec<_> = asked
        .iter()
        .map(|line| append(&changes, line.clone(), order.clone()))
        .collect();
    for future in pending {
        block_on(future).expect("a commit");
    }
    assert_eq!(*order.lock().unwrap(), asked);
    let agents: Vec<String> = world
        .changes()
        .into_iter()
        .filter(|change| {
            change
                .marks
                .as_ref()
                .is_some_and(|marks| marks.kind == Kind::Agent)
        })
        .map(|change| change.subject)
        .rev()
        .collect();
    let subjects: Vec<String> = asked
        .iter()
        .map(|line| format!("settings.set: {line}"))
        .collect();
    assert_eq!(agents, subjects);
    assert_eq!(world.dirty(), "");
}

/// AR-4: a caller that is gone before its turn — a call cancelled or past its deadline — starts nothing: what timed
/// out is not done, and the queue goes on with the next one.
#[test]
fn ar4_an_operation_whose_caller_is_gone_does_not_start() {
    let world = World::new();
    let changes = queue(&world);
    let (release, wait) = mpsc::channel::<()>();
    let first = changes.change(
        agent(),
        "settings.set",
        "first",
        vec!["settings.toml".to_owned()],
        move |root| {
            // The queue is busy until the test says so.
            let _ = wait.recv_timeout(Duration::from_secs(30));
            Ok(vec![write_file(root, "settings.toml", b"first = 1\n")?])
        },
    );
    let ran = Arc::new(AtomicBool::new(false));
    let running = ran.clone();
    let gone = changes.change(
        agent(),
        "settings.set",
        "gone",
        vec!["settings.toml".to_owned()],
        move |root| {
            running.store(true, Ordering::SeqCst);
            Ok(vec![write_file(root, "settings.toml", b"gone = 1\n")?])
        },
    );
    drop(gone);
    release.send(()).unwrap();
    block_on(first).expect("the first one");
    let order = Arc::new(Mutex::new(Vec::new()));
    block_on(append(&changes, "third".into(), order)).expect("the third one");
    assert!(
        !ran.load(Ordering::SeqCst),
        "the write of a caller that left ran"
    );
    assert_eq!(world.read("settings.toml"), "first = 1\nthird = 1\n");
}

/// REL-1: a write that panics is an error of its caller; the queue answers the next one.
#[test]
fn rel1_an_operation_that_panics_answers_and_the_queue_goes_on() {
    let world = World::new();
    let changes = queue(&world);
    let failed = block_on(changes.change(
        agent(),
        "settings.set",
        "panics",
        vec!["settings.toml".to_owned()],
        |_| -> Result<Vec<Written>, _> { panic!("a mistake of a method") },
    ))
    .unwrap_err();
    assert_eq!(failed.code, ErrorCode::ControlInternal.as_str(), "{failed}");
    let order = Arc::new(Mutex::new(Vec::new()));
    block_on(append(&changes, "after".into(), order)).expect("the queue answers again");
    assert_eq!(world.read("settings.toml"), "after = 1\n");
}

/// AR-4: the queue reads the list on its thread too, also for many callers at once.
#[test]
fn ar4_callers_on_many_threads_share_one_queue() {
    let world = World::new();
    let changes = queue(&world);
    let threads: Vec<_> = (0..4)
        .map(|number| {
            let changes = changes.clone();
            std::thread::spawn(move || {
                let order = Arc::new(Mutex::new(Vec::new()));
                for step in 0..3 {
                    block_on(append(&changes, format!("t{number}s{step}"), order.clone())).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let list = block_on(changes.list(100)).unwrap();
    let agents = list
        .iter()
        .filter(|change| {
            change
                .marks
                .as_ref()
                .is_some_and(|marks| marks.kind == Kind::Agent)
        })
        .count();
    assert_eq!(agents, 12);
    assert_eq!(world.read("settings.toml").lines().count(), 12);
}
