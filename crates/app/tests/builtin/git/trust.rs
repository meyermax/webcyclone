//! SEC-2 (question 3 of docs/decisions/0050, as recommended): the repository of a project that is not trusted is
//! read without a single program of its configuration, and is not written. Question 4: reading writes nothing
//! into the directory of git.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use webcyclone_builtin_git::{
    failure::Reason,
    run::{Access, GitRun},
};
use webcyclone_core::{
    Calls, ProjectPaths, Registry, TrustLevel, VcsWatcher,
    api::{Plugin, vcs::VcsProvider},
    testing::{Pool, eventually, handlers, plugin, vcs_provider},
};

use super::support::{Fixture, Start, executable, start, write};

/// The traces the programs leave when they run.
fn traces(directory: &Path) -> Vec<String> {
    let mut traces: Vec<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    traces.sort();
    traces
}

/// A repository whose configuration names programs that leave a trace when they run: a filter (clean and
/// smudge) for `*.txt`, a driver of differences, `core.fsmonitor`, and a hook.
fn with_programs(fixture: &Fixture) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = fixture.repository("untrusted");
    let trace = fixture.path("traces");
    std::fs::create_dir_all(&trace).unwrap();
    let program = |name: &str| {
        let path = fixture.path(&format!("programs/{name}"));
        executable(
            &path,
            &format!("#!/bin/sh\ntouch '{}/{name}'\ncat\n", trace.display()),
        );
        path.to_str().unwrap().to_owned()
    };
    let (clean, smudge, textconv) = (program("clean"), program("smudge"), program("textconv"));
    let monitor = fixture.path("programs/fsmonitor");
    executable(
        &monitor,
        &format!("#!/bin/sh\ntouch '{}/fsmonitor'\nexit 1\n", trace.display()),
    );
    write(
        &root.join(".gitattributes"),
        "*.txt filter=probe diff=probe\n",
    );
    fixture.git(&root, &["config", "filter.probe.clean", &clean]);
    fixture.git(&root, &["config", "filter.probe.smudge", &smudge]);
    fixture.git(&root, &["config", "diff.probe.textconv", &textconv]);
    fixture.git(&root, &["add", ".gitattributes"]);
    fixture.git(&root, &["commit", "-q", "-m", "attributes"]);
    fixture.git(
        &root,
        &["config", "core.fsmonitor", monitor.to_str().unwrap()],
    );
    fixture.hook(
        &root,
        "pre-commit",
        &format!("touch '{}/hook'", trace.display()),
    );
    // The file of the filter changed, so that a status has to read it.
    write(&root.join("a.txt"), "one\nTWO\nthree\n");
    for entry in std::fs::read_dir(&trace).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    (root, trace)
}

/// SEC-2: the statuses, the state, the base and a read of the system `git` of an untrusted project run none
/// of the programs of its configuration; a write is refused before it starts. Once the project is trusted the
/// same reads run them, which shows that the test sees a program that runs.
#[test]
fn sec2_an_untrusted_project_runs_no_program_of_its_repository() {
    let fixture = Fixture::new();
    let (root, trace) = with_programs(&fixture);
    let running = start(
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    running.settled();
    running.statuses_become(&["a.txt modified"]);
    assert!(running.git.snapshot().is_some());
    let base = running.base("a.txt").unwrap().unwrap();
    assert_eq!(base.content, b"one\ntwo\nthree\n");
    for read in [
        GitRun::new(Access::Read, ["status", "--porcelain"]),
        GitRun::new(Access::Read, ["diff", "--", "a.txt"]),
        GitRun::new(Access::Read, ["cat-file", "--filters", "HEAD:a.txt"]),
    ] {
        let read = running.run(&fixture, read);
        assert!(read.is_ok(), "{read:?}");
    }
    let refused = running
        .run(
            &fixture,
            GitRun::new(Access::Write, ["commit", "-q", "-am", "untrusted"]),
        )
        .unwrap_err();
    assert_eq!(refused.reason, Reason::Untrusted);
    let network = running
        .run(&fixture, GitRun::new(Access::Network, ["fetch", "origin"]))
        .unwrap_err();
    assert_eq!(network.reason, Reason::Untrusted);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        traces(&trace),
        Vec::<String>::new(),
        "no program of the repository ran"
    );

    // Trusted: the same reads run the programs of the repository.
    running.trust.set(true);
    running.settled();
    eventually(|| traces(&trace).contains(&"clean".to_owned()));
    let read = running.run(
        &fixture,
        GitRun::new(Access::Read, ["status", "--porcelain"]),
    );
    assert!(read.is_ok(), "{read:?}");
    let read = running.run(&fixture, GitRun::new(Access::Read, ["diff", "--", "a.txt"]));
    assert!(read.is_ok(), "{read:?}");
    running
        .run(
            &fixture,
            GitRun::new(Access::Write, ["commit", "-q", "-am", "trusted"]),
        )
        .unwrap();
    let ran = traces(&trace);
    for program in ["clean", "fsmonitor", "hook", "textconv"] {
        assert!(ran.contains(&program.to_owned()), "{program} in {ran:?}");
    }
}

/// Question 4 of docs/decisions/0050, as recommended: the status after changed files, the state, the base and
/// a log read by the system `git` write nothing into the directory of git — not the index, not a lock, not the
/// commit-graph. The directory is watched by a watcher of the core of its own.
#[test]
fn git1_reading_writes_nothing_into_the_directory_of_git() {
    let fixture = Fixture::new();
    let root = fixture.repository("quiet");
    for number in 0..50 {
        write(&root.join(format!("src/f{number}.ts")), "let a;\n");
    }
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "files"]);
    // Touched: a status that writes would refresh the index now.
    for number in 0..50 {
        write(&root.join(format!("src/f{number}.ts")), "let a;\n");
    }
    write(&root.join("a.txt"), "changed\n");
    let heard = Arc::new(Mutex::new(Vec::<String>::new()));
    let _listener = listen(&root, heard.clone());
    let running = start(
        &root,
        Start {
            watch_the_disk: false,
            ..Start::default()
        },
    );
    running.settled();
    running.statuses_become(&["a.txt modified"]);
    running.base("a.txt").unwrap().unwrap();
    running.base("src/f1.ts").unwrap().unwrap();
    let log = running.run(
        &fixture,
        GitRun::new(Access::Read, ["log", "--oneline", "-5"]),
    );
    assert!(log.is_ok(), "{log:?}");
    let status = running.run(
        &fixture,
        GitRun::new(Access::Read, ["status", "--porcelain"]),
    );
    assert!(status.is_ok(), "{status:?}");
    // The watcher of the core tells after 50 ms; FSEvents itself is slower under load.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        *heard.lock().unwrap(),
        Vec::<String>::new(),
        "nothing changed in .git"
    );

    // The listener hears a write: `git update-index --refresh` writes the index.
    fixture.git(&root, &["update-index", "-q", "--refresh"]);
    eventually(|| !heard.lock().unwrap().is_empty());
}

/// A provider of version control of its own, in a registry of its own, that writes down every event of `.git`,
/// with nothing left out.
fn listen(root: &Path, heard: Arc<Mutex<Vec<String>>>) -> VcsWatcher {
    let runtime = Pool::new(2);
    let registry = Registry::new();
    let calls = Calls::new(registry.clone(), runtime.clone());
    let plugin = Plugin {
        handlers: handlers(move |event| {
            heard.lock().unwrap().push(event);
            std::future::ready(Ok(()))
        }),
        ..plugin(
            "listener",
            vec![
                VcsProvider {
                    ignored: Vec::new(),
                    ..vcs_provider("listener.git")
                }
                .into(),
            ],
        )
    };
    registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    let paths = std::sync::Arc::new(ProjectPaths::new(root).unwrap());
    let watcher = VcsWatcher::start(paths, calls, runtime);
    watcher.watch("listener.git", vec![".git".into()]).unwrap();
    let git = root.join(".git");
    eventually(|| {
        watcher
            .watched()
            .iter()
            .any(|(path, recursive)| *recursive && *path == git)
    });
    // FSEvents may tell of what was written just before the watching began: wait for it and forget it.
    std::thread::sleep(Duration::from_millis(500));
    watcher
}
