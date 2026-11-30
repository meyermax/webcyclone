//! The queue of the runs of the system `git` (GIT-2, GIT-4, GIT-5, GIT-7): a write and its effect, one write
//! at a time with the reads beside it, the cancel that ends the group, the progress, the refusals as types,
//! no `git` or an old one told once.

use std::{
    future::Future,
    pin::pin,
    sync::Arc,
    task::{Context, Waker},
    time::{Duration, Instant},
};

use webcyclone_builtin_git::{
    failure::Reason,
    progress::Progress,
    run::{Access, GitRun},
};
use webcyclone_core::testing::{eventually, wait};

use super::support::{Fixture, Start, executable, start, write};

/// GIT-2: `git add` and a commit with a message from the standard input, through the queue: the commit is
/// there with its Cyrillic message, and the plugin hears it.
#[test]
fn git2_a_write_through_the_queue_adds_and_commits() {
    let fixture = Fixture::new();
    let root = fixture.repository("write");
    let running = start(&root, Start::default());
    running.settled();
    write(&root.join("a.txt"), "changed\n");
    write(&root.join("b.txt"), "new\n");
    running.statuses_become(&["a.txt modified", "b.txt untracked"]);
    running
        .run(&fixture, GitRun::new(Access::Write, ["add", "b.txt"]))
        .unwrap();
    running.statuses_become(&["a.txt modified", "b.txt added"]);
    let message = "Сообщение с кириллицей\n\n#123 — строка с решёткой\n";
    let commit = GitRun::new(Access::Write, ["commit", "-q", "-F", "-"]).with_input(message);
    running.run(&fixture, commit).unwrap();
    let log = fixture.git(&root, &["log", "-1", "--format=%B"]);
    assert_eq!(log, message.trim_end());
    running.statuses_become(&["a.txt modified"]);
    let head = fixture.git(&root, &["rev-parse", "HEAD"]);
    eventually(|| running.git.snapshot().unwrap().head.commit() == Some(head.as_str()));
}

/// GIT-2, GIT-5: one write at a time for a repository, in order; a read goes beside a write.
#[test]
fn git2_one_write_at_a_time_and_the_reads_beside() {
    let fixture = Fixture::new();
    let root = fixture.repository("turns");
    let marks = fixture.path("marks");
    std::fs::create_dir_all(&marks).unwrap();
    // The first commit waits in its hook until the test lets it go.
    let gate = fixture.path("gate");
    fixture.hook(
        &root,
        "pre-commit",
        &format!(
            "echo begun > {marks}/first-begun\nwhile [ ! -e {gate} ]; do sleep 0.02; done\necho ended > {marks}/first-ended",
            marks = marks.display(),
            gate = gate.display()
        ),
    );
    let running = Arc::new(start(&root, Start::default()));
    running.settled();
    write(&root.join("a.txt"), "first\n");
    let first = {
        let (running, environment) = (running.clone(), fixture.environment());
        std::thread::spawn(move || {
            let target = running.git.target().unwrap();
            let run = GitRun {
                environment,
                ..GitRun::new(Access::Write, ["commit", "-q", "-am", "first"])
            };
            wait(running.git.queue().run(&target, run))
        })
    };
    eventually(|| marks.join("first-begun").exists());
    let second = {
        let (running, environment) = (running.clone(), fixture.environment());
        std::thread::spawn(move || {
            let target = running.git.target().unwrap();
            let run = GitRun {
                environment,
                ..GitRun::new(Access::Write, ["tag", "second"])
            };
            let result = wait(running.git.queue().run(&target, run));
            (result, Instant::now())
        })
    };
    // A read while the write waits in its hook.
    let read = running.run(&fixture, GitRun::new(Access::Read, ["rev-parse", "HEAD"]));
    assert!(read.is_ok(), "{read:?}");
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !fixture
            .git_output(&root, &["rev-parse", "-q", "--verify", "refs/tags/second"])
            .status
            .success(),
        "the second write waits for the first"
    );
    std::fs::write(&gate, "go").unwrap();
    first.join().unwrap().unwrap();
    let ended = std::fs::metadata(marks.join("first-ended"))
        .unwrap()
        .modified()
        .unwrap();
    let (tagged, _) = second.join().unwrap();
    tagged.unwrap();
    let tagged_at = std::fs::metadata(root.join(".git/refs/tags/second"))
        .unwrap()
        .modified()
        .unwrap();
    assert!(tagged_at >= ended, "the tag after the end of the commit");
    assert_eq!(
        fixture.git(&root, &["rev-parse", "second"]),
        fixture.git(&root, &["rev-parse", "HEAD"])
    );
}

/// GIT-5, REL-1: a run that is dropped is cancelled: the core ends `git` with its group, the hook and what the
/// hook started too, and the next write does not wait for it.
#[test]
fn git5_a_cancelled_run_ends_its_group() {
    let fixture = Fixture::new();
    let root = fixture.repository("cancel");
    let pid_file = fixture.path("sleeper.pid");
    fixture.hook(
        &root,
        "pre-commit",
        &format!("sleep 30 &\necho $! > {}\nwait", pid_file.display()),
    );
    let running = start(&root, Start::default());
    running.settled();
    write(&root.join("a.txt"), "changed\n");
    let target = running.git.target().unwrap();
    let run = GitRun {
        environment: fixture.environment(),
        ..GitRun::new(Access::Write, ["commit", "-q", "-am", "never"])
    };
    {
        let mut commit = pin!(running.git.queue().run(&target, run));
        let mut context = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(20);
        while !pid_file.exists() {
            assert!(
                commit.as_mut().poll(&mut context).is_pending(),
                "the commit waits in its hook"
            );
            assert!(Instant::now() < deadline, "the hook did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(commit.as_mut().poll(&mut context).is_pending());
    }
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .output()
            .unwrap()
            .status
            .success()
    };
    eventually(|| !alive());
    let tag = running.run(&fixture, GitRun::new(Access::Write, ["tag", "after"]));
    assert!(tag.is_ok(), "{tag:?}");
    assert_eq!(
        fixture.git(&root, &["log", "-1", "--format=%s"]),
        "first",
        "no commit"
    );
}

/// GIT-2, GIT-4, GIT-5, GIT-7: the refusals of the real `git`, as types, with its words.
#[test]
fn git5_the_refusals_of_git_are_types() {
    let fixture = Fixture::new();
    let root = fixture.repository("refusals");
    let running = start(&root, Start::default());
    running.settled();
    let failed = |run: GitRun| running.run(&fixture, run).unwrap_err();

    let nothing = failed(GitRun::new(
        Access::Write,
        ["commit", "-q", "-m", "nothing"],
    ));
    assert_eq!(nothing.reason, Reason::NothingToCommit, "{nothing:?}");

    std::fs::write(root.join(".git/index.lock"), "").unwrap();
    write(&root.join("a.txt"), "changed\n");
    let locked = failed(GitRun::new(
        Access::Write,
        ["commit", "-q", "-am", "locked"],
    ));
    let Reason::Locked { lock } = &locked.reason else {
        panic!("{locked:?}");
    };
    assert!(lock.ends_with(".git/index.lock"), "{lock}");
    assert_eq!(locked.code, Some(128));
    std::fs::remove_file(root.join(".git/index.lock")).unwrap();

    fixture.hook(
        &root,
        "pre-commit",
        "echo 'lint: 2 errors in a.txt' >&2\nexit 1",
    );
    let hook = failed(GitRun::new(
        Access::Write,
        ["commit", "-q", "-am", "hooked"],
    ));
    assert_eq!(
        (hook.reason.clone(), hook.text.as_str()),
        (Reason::HookRejected, "lint: 2 errors in a.txt")
    );
    std::fs::remove_file(root.join(".git/hooks/pre-commit")).unwrap();
    fixture.git(&root, &["commit", "-q", "-am", "ours"]);

    fixture.git(&root, &["switch", "-q", "-c", "other", "HEAD~1"]);
    write(&root.join("a.txt"), "theirs\n");
    fixture.git(&root, &["commit", "-q", "-am", "theirs"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    let conflict = failed(GitRun::new(Access::Write, ["merge", "--no-edit", "other"]));
    assert_eq!(
        conflict.reason,
        Reason::Conflict {
            files: vec!["a.txt".into()]
        }
    );
    let unmerged = failed(GitRun::new(Access::Write, ["commit", "--no-edit"]));
    assert_eq!(unmerged.reason, Reason::Unmerged, "{unmerged:?}");
    running
        .run(&fixture, GitRun::new(Access::Write, ["merge", "--abort"]))
        .unwrap();

    let branch = failed(GitRun::new(Access::Write, ["branch", "-d", "other"]));
    assert_eq!(
        branch.reason,
        Reason::NotFullyMerged {
            branch: "other".into()
        }
    );
    write(&root.join("a.txt"), "local\n");
    let switch = failed(GitRun::new(Access::Write, ["switch", "other"]));
    assert_eq!(
        switch.reason,
        Reason::LocalChanges {
            files: vec!["a.txt".into()]
        }
    );
    let unknown = failed(GitRun::new(Access::Read, ["log", "no-such-revision", "--"]));
    assert_eq!(unknown.reason, Reason::UnknownPath, "{unknown:?}");
}

/// GIT-5: push to a local bare repository with progress; refused when the server has commits the branch does
/// not have, and when the branch is behind.
#[test]
fn git5_push_has_progress_and_typed_refusals() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    for number in 0..200 {
        write(
            &seed.join(format!("files/f{number}.txt")),
            &format!("{number}\n").repeat(50),
        );
    }
    fixture.git(&seed, &["add", "."]);
    fixture.git(&seed, &["commit", "-q", "-m", "many"]);
    let origin = fixture.path("origin.git");
    fixture.git(
        &fixture.top,
        &["init", "-q", "--bare", origin.to_str().unwrap()],
    );
    fixture.git(
        &seed,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    let running = start(&seed, Start::default());
    running.settled();
    let target = running.git.target().unwrap();
    let mut records: Vec<Progress> = Vec::new();
    let push = GitRun {
        environment: fixture.environment(),
        ..GitRun::new(
            Access::Network,
            ["push", "--porcelain", "--progress", "-u", "origin", "main"],
        )
    };
    let pushed = wait(
        running
            .git
            .queue()
            .run_with_progress(&target, push, &mut |record| records.push(record)),
    );
    let pushed = pushed.unwrap();
    assert!(
        String::from_utf8_lossy(&pushed.stdout).contains("*\tHEAD:refs/heads/main\t[new branch]")
            || String::from_utf8_lossy(&pushed.stdout)
                .contains("*\trefs/heads/main:refs/heads/main\t[new branch]"),
        "{}",
        String::from_utf8_lossy(&pushed.stdout)
    );
    assert!(
        records
            .iter()
            .any(|record| record.phase == "Writing objects" && record.done),
        "{records:?}"
    );

    // Another clone pushes first.
    let other = fixture.path("other");
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    write(&other.join("theirs.txt"), "theirs\n");
    fixture.git(&other, &["add", "."]);
    fixture.git(&other, &["commit", "-q", "-m", "theirs"]);
    fixture.git(&other, &["push", "-q"]);
    write(&seed.join("ours.txt"), "ours\n");
    fixture.git(&seed, &["add", "."]);
    fixture.git(&seed, &["commit", "-q", "-m", "ours"]);
    let push = || GitRun::new(Access::Network, ["push", "--porcelain", "origin", "main"]);
    let first = running.run(&fixture, push()).unwrap_err();
    assert_eq!(first.reason, Reason::FetchFirst, "{first:?}");
    running
        .run(
            &fixture,
            GitRun::new(Access::Network, ["fetch", "--porcelain", "origin"]),
        )
        .unwrap();
    let second = running.run(&fixture, push()).unwrap_err();
    assert_eq!(second.reason, Reason::NonFastForward, "{second:?}");
    let missing = running
        .run(
            &fixture,
            GitRun::new(Access::Network, ["fetch", "/nonexistent/repo.git"]),
        )
        .unwrap_err();
    assert_eq!(missing.reason, Reason::RepositoryNotFound, "{missing:?}");
}

/// GIT-5, docs/decisions/0049: every run gets the environment that asks nothing, and a read takes no lock.
#[test]
fn git5_a_run_has_the_environment_that_asks_nothing() {
    let fixture = Fixture::new();
    let root = fixture.repository("environment");
    let running = start(&root, Start::default());
    running.settled();
    let alias = GitRun::new(
        Access::Read,
        ["-c", "alias.environment=!env", "environment"],
    );
    let output = running.run(&fixture, alias).unwrap();
    let environment = String::from_utf8_lossy(&output.stdout).into_owned();
    for variable in [
        "GIT_TERMINAL_PROMPT=0",
        "GIT_ASKPASS=/usr/bin/false",
        "SSH_ASKPASS=/usr/bin/false",
        "SSH_ASKPASS_REQUIRE=force",
        "GCM_INTERACTIVE=never",
        "GIT_EDITOR=true",
        "GIT_PAGER=cat",
        "LC_ALL=C",
        "GIT_OPTIONAL_LOCKS=0",
    ] {
        assert!(
            environment.lines().any(|line| line == variable),
            "{variable} in {environment}"
        );
    }
    assert!(
        !environment
            .lines()
            .any(|line| line.starts_with("GIT_INDEX_FILE="))
    );
}

/// GIT-5: without `git` the user is told once, and reading goes on through `gix`; a `git` that is too old
/// cannot write, and the user is told which version is needed.
#[test]
fn git5_no_git_or_an_old_one_is_told_once() {
    let fixture = Fixture::new();
    let root = fixture.repository("no-git");
    write(&root.join("a.txt"), "changed\n");
    let running = start(
        &root,
        Start {
            git_path: Some(fixture.path("nowhere/git").to_str().unwrap().to_owned()),
            ..Start::default()
        },
    );
    running.settled();
    running.statuses_become(&["a.txt modified"]);
    let failure = running
        .run(&fixture, GitRun::new(Access::Write, ["add", "a.txt"]))
        .unwrap_err();
    assert_eq!(failure.reason, Reason::NoGit);
    // Found again: the same.
    running
        .host
        .calls
        .project_event(webcyclone_core::api::project::ProjectEvent::Rescan(
            Vec::new(),
        ));
    running.settled();
    assert_eq!(running.shown().get("git.missing"), Some(&1), "told once");
    let shown = running.store.shown("en");
    assert!(shown[0].text.starts_with("Git is not found"), "{shown:?}");

    // An old one.
    let old = fixture.path("old/git");
    executable(
        &old,
        "#!/bin/sh\necho 'git version 2.39.5 (Apple Git-154)'\n",
    );
    running.host.settings.set("git.path", old.to_str().unwrap());
    running.settled();
    eventually(|| running.shown().get("git.too-old") == Some(&1));
    let failure = running
        .run(&fixture, GitRun::new(Access::Write, ["add", "a.txt"]))
        .unwrap_err();
    assert_eq!(
        failure.reason,
        Reason::TooOld {
            version: "2.39.5".into()
        }
    );
    let texts: Vec<String> = running
        .store
        .shown("en")
        .into_iter()
        .map(|shown| shown.text)
        .collect();
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Git 2.39.5 is too old")
                && text.contains("2.41.0 or newer")),
        "{texts:?}"
    );
    let read = running.run(&fixture, GitRun::new(Access::Read, ["--version"]));
    assert!(read.is_ok(), "an old git still reads: {read:?}");
}
