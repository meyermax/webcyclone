//! AR-4: the calls of the plugin do not hold a thread of the executor while git reads, and the numbers of the
//! status and of the base on the repository of 50 thousand commits (criterion 3 of stage 3, measured again by
//! step 11).

use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use webcyclone_builtin_git::PROVIDER;
use webcyclone_core::{
    Limits,
    api::{
        project::{ChangeKind, FileChange, ProjectEvent},
        vcs::{DirectoryChange, VcsEvent},
    },
    testing::eventually,
};

use super::support::{Fixture, Start, executable, start, write};

/// AR-4, GIT-1: while the status waits for a slow filter of the repository (a trusted project), the plugin, which
/// may take one thread of the executor only, answers: the events of the project and of `.git` are handled,
/// none ends with `call.busy`, and the base of a file comes from the other thread of the plugin at once. The
/// same with the work in the handler would hold the thread (`background::tests::blocking` of the core).
#[test]
fn ar4_the_calls_of_the_plugin_do_not_hold_a_thread_while_git_reads() {
    let fixture = Fixture::new();
    let root = fixture.repository("slow");
    let begun = fixture.path("filter-begun");
    let filter = fixture.path("programs/slow");
    executable(
        &filter,
        &format!("#!/bin/sh\ntouch '{}'\nsleep 2\ncat\n", begun.display()),
    );
    write(&root.join(".gitattributes"), "*.txt filter=slow\n");
    fixture.git(
        &root,
        &["config", "filter.slow.clean", filter.to_str().unwrap()],
    );
    write(&root.join("b.ts"), "export const b = 1;\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "slow"]);
    std::fs::remove_file(&begun).ok();
    // As long as before: only the content tells, so the status reads it through the filter.
    write(&root.join("a.txt"), "one\ntwo\nTHREE\n");
    let running = start(
        &root,
        Start {
            limits: Limits {
                threads: 1,
                start: Duration::from_millis(500),
                ..Limits::default()
            },
            watch_the_disk: false,
            ..Start::default()
        },
    );
    eventually(|| begun.exists());
    let began = Instant::now();
    // The base first, while the status still waits for the filter: it comes from the other thread.
    let base = running.base("b.ts").unwrap().unwrap();
    assert_eq!(base.content, b"export const b = 1;\n");
    let answered = began.elapsed();
    assert!(
        answered < Duration::from_millis(1500),
        "the base came in {answered:?}, while the status waits for its filter of 2 s"
    );
    let calls_before = running.host.registry.stats("git").unwrap().calls;
    for _ in 0..5 {
        let change = FileChange {
            path: "b.ts".into(),
            kind: ChangeKind::Changed,
        };
        running
            .host
            .calls
            .project_event(ProjectEvent::FilesChanged(vec![change]));
        let git_dir = running.git.location().unwrap().git_dir;
        let index = DirectoryChange {
            directory: git_dir.to_str().unwrap().to_owned(),
            paths: vec!["index".into()],
        };
        running
            .host
            .calls
            .vcs_event(PROVIDER, VcsEvent::Changed(vec![index]));
    }
    // The events were handled meanwhile, not refused; the ones that waited were joined.
    eventually(|| running.host.registry.stats("git").unwrap().calls >= calls_before + 2);
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "before the filter ended"
    );
    running.settled();
    let stats = running.host.registry.stats("git").unwrap();
    assert_eq!(stats.errors, 0, "{:?}", stats.last_error);
    running.statuses_become(&["a.txt modified"]);
}

/// QA-1 of stage 3: the numbers of the status and of the base on the repository of 50 thousand commits that
/// `python3 scripts/make-big-repository.py <dir>` builds; for the report, not a test of a threshold:
///
/// `WEBCYCLONE_BIG_REPOSITORY=<dir> cargo nextest run -p webcyclone-app --test builtin --run-ignored only
/// qa1_ --no-capture`
#[test]
#[ignore = "needs the big repository of scripts/make-big-repository.py"]
fn qa1_the_status_and_the_base_on_the_repository_of_50_thousand_commits() {
    let Ok(root) = std::env::var("WEBCYCLONE_BIG_REPOSITORY") else {
        panic!("set WEBCYCLONE_BIG_REPOSITORY to the directory of scripts/make-big-repository.py");
    };
    let root = std::path::PathBuf::from(root).canonicalize().unwrap();
    let began = Instant::now();
    let running = start(
        &root,
        Start {
            watch_the_disk: false,
            ..Start::default()
        },
    );
    eventually(|| !running.vcs.statuses.lock().unwrap().is_empty());
    let first = began.elapsed();
    let files = running.vcs.statuses.lock().unwrap()[0].len();
    running.settled();
    let mut statuses = Vec::new();
    for _ in 0..5 {
        let told = running.vcs.statuses.lock().unwrap().len();
        let began = Instant::now();
        let change = FileChange {
            path: "README.md".into(),
            kind: ChangeKind::Changed,
        };
        running
            .host
            .calls
            .project_event(ProjectEvent::FilesChanged(vec![change]));
        eventually(|| running.vcs.statuses.lock().unwrap().len() > told);
        statuses.push((began.elapsed(), running.git.last_status_took().unwrap()));
        running.settled();
    }
    let mut bases = Vec::new();
    for _ in 0..5 {
        let began = Instant::now();
        let base = running.base("src/core/long-history.ts").unwrap().unwrap();
        bases.push((began.elapsed(), base.content.len()));
    }
    println!("load average: {}", load());
    println!(
        "found, state and the first status (the task from its start): {first:?}, {files} statuses"
    );
    println!(
        "status after a change of a file (event to set-statuses, the status on its thread): {statuses:?}"
    );
    println!("base of src/core/long-history.ts (the call): {bases:?}");
    println!(
        "bases changed: {}, statuses stopped: {}",
        running.vcs.bases_changed.load(Ordering::SeqCst),
        running.git.statuses_stopped()
    );
}

fn load() -> String {
    let output = std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output();
    output.map_or_else(
        |_| "?".into(),
        |output| String::from_utf8_lossy(&output.stdout).trim().to_owned(),
    )
}
