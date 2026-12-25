//! The findings of the independent review A of stage 3 (`docs/plans/stage-3/review-a-findings.md`, decisions in
//! `docs/decisions/0062-review-a-fixes.md`) on real repositories in temporary directories, with the `git` of
//! the test: each test is the probe of the review that found the defect, with what must hold instead.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use webcyclone_builtin_git::{
    PROVIDER,
    commit::{Said, group_keys},
    diff::{self, DiffKey, Difference},
    failure::Reason,
};
use webcyclone_core::{
    api::{commands::Argument, vcs_handler::VcsHandler},
    testing::wait,
};

use super::{
    branching::start_in,
    support::{Fixture, Running, Start, executable, write},
};

fn start_on(fixture: &Fixture, root: &Path) -> Running {
    start_in(
        fixture,
        root,
        Start {
            disk_documents: true,
            ..Start::default()
        },
    )
}

fn changes(running: &Running) -> Vec<String> {
    let state = running.git.commit().lock();
    let Some(tree) = &state.tree else {
        return Vec::new();
    };
    tree.changes()
        .iter()
        .map(|change| format!("{} {:?}", change.in_project, change.kind))
        .collect()
}

fn changes_become(running: &Running, expected: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while changes(running) != expected {
        assert!(
            Instant::now() < deadline,
            "the changes are {:?}, expected {expected:?}",
            changes(running)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn leave_out(running: &Running, path: &str, group: usize) {
    let sides = wait(diff::source(&running.git).read(&DiffKey::for_commit(path))).unwrap();
    let keys = group_keys(&Difference::new(sides.old, sides.new));
    running
        .git
        .commit()
        .set_group(path, &keys, keys[group], false);
}

/// What `git` writes, both outputs, whether it succeeds or not.
fn git_says(fixture: &Fixture, root: &Path, arguments: &[&str]) -> String {
    let output = fixture.git_output(root, arguments);
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn commit(running: &Running, message: &str) -> Option<Said> {
    running.git.commit().set_message(message.into());
    running.command("git.commit", Vec::new()).unwrap();
    running.git.commit().lock().said.clone()
}

/// A bare repository with the history of `seed`.
fn bare(fixture: &Fixture, seed: &Path, name: &str) -> PathBuf {
    let bare = fixture.path(name);
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            "--bare",
            seed.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    bare
}

fn clone_of(fixture: &Fixture, origin: &Path, name: &str, remote: &str) -> PathBuf {
    let work = fixture.path(name);
    fixture.git(
        &fixture.top,
        &[
            "clone",
            "-q",
            "-o",
            remote,
            origin.to_str().unwrap(),
            work.to_str().unwrap(),
        ],
    );
    work
}

fn reference(fixture: &Fixture, repository: &Path, name: &str) -> Option<String> {
    let output = fixture.git_output(repository, &["rev-parse", "--verify", "-q", name]);
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// GIT-4, GIT-5 (finding 1): a branch made with New Branch from `origin/main` gets no upstream of another name,
/// and its Push makes a branch of its own name on the server; `main` of the server stays as it was. A branch
/// whose upstream has another name (`git push` refuses then) goes to the branch of its own name too, which
/// becomes its upstream.
#[test]
fn git5_a_branch_made_from_a_remote_branch_is_pushed_to_its_own_name() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let origin = bare(&fixture, &seed, "origin.git");
    let work = clone_of(&fixture, &origin, "work", "origin");
    let main_before = reference(&fixture, &origin, "refs/heads/main");
    let running = start_in(&fixture, &work, Start::default());
    running
        .command(
            "git.create-branch",
            vec![
                Argument::new("text", "feature"),
                Argument::new("from", "refs/remotes/origin/main"),
            ],
        )
        .unwrap();
    assert_eq!(fixture.head(&work), "feature");
    assert_eq!(
        reference(&fixture, &work, "feature@{upstream}"),
        None,
        "origin/main is not the upstream of feature"
    );
    fixture.commit(
        &work,
        "feature.txt",
        "work in progress\n",
        "WIP on my feature",
    );
    running.settled();
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed-new: Pushed feature to the new branch origin/feature, which is its upstream from now on"
    );
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/main"),
        main_before,
        "main of the server is as it was"
    );
    assert_eq!(
        reference(&fixture, &origin, "refs/heads/feature"),
        reference(&fixture, &work, "HEAD")
    );

    // An upstream of another name, set in a terminal: `git push` refuses, the application pushes to the branch
    // of the same name and makes it the upstream.
    fixture.git(
        &work,
        &["switch", "-q", "-c", "other", "--track", "origin/main"],
    );
    fixture.commit(&work, "other.txt", "other\n", "other work");
    running.settled();
    assert!(
        git_says(&fixture, &work, &["push", "--dry-run"]).contains("does not match"),
        "git push refuses"
    );
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed-new: Pushed other to the new branch origin/other, which is its upstream from now on"
    );
    assert_eq!(reference(&fixture, &origin, "refs/heads/main"), main_before);
    assert_eq!(
        fixture.git(&work, &["rev-parse", "--abbrev-ref", "other@{upstream}"]),
        "origin/other"
    );
}

/// GIT-5 (finding 1): a fork — fetched from `upstream`, pushed to `origin` by `remote.pushDefault` — is pushed
/// where `git push` goes, without making the fork the upstream; `push.default=upstream` pushes to the upstream
/// as the user configured.
#[test]
fn git5_a_push_goes_where_git_push_goes() {
    let fixture = Fixture::new();
    let seed = fixture.repository("seed");
    let upstream = bare(&fixture, &seed, "upstream.git");
    let fork = bare(&fixture, &seed, "fork.git");
    let work = clone_of(&fixture, &upstream, "work", "upstream");
    fixture.git(&work, &["remote", "add", "origin", fork.to_str().unwrap()]);
    fixture.git(&work, &["config", "remote.pushDefault", "origin"]);
    fixture.commit(&work, "mine.txt", "mine\n", "my change for a pull request");
    let upstream_before = reference(&fixture, &upstream, "refs/heads/main");
    let running = start_in(&fixture, &work, Start::default());
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed: Pushed main to origin/main. Commits pushed: 1"
    );
    assert_eq!(
        reference(&fixture, &upstream, "refs/heads/main"),
        upstream_before,
        "not into the project the fork is of"
    );
    assert_eq!(
        reference(&fixture, &fork, "refs/heads/main"),
        reference(&fixture, &work, "HEAD")
    );
    assert_eq!(
        fixture.git(&work, &["rev-parse", "--abbrev-ref", "main@{upstream}"]),
        "upstream/main",
        "the upstream stays"
    );

    // `push.default=upstream`: to the upstream, whatever its name, as the user said.
    fixture.git(&work, &["config", "--unset", "remote.pushDefault"]);
    fixture.git(&work, &["config", "push.default", "upstream"]);
    fixture.git(
        &work,
        &["switch", "-q", "-c", "topic", "--track", "upstream/main"],
    );
    fixture.commit(&work, "topic.txt", "topic\n", "topic");
    running.settled();
    running.command("git.push-now", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.pushed: Pushed topic to upstream/main. Commits pushed: 1"
    );
}

/// SEC-2 (finding 2): a project that is not trusted, whose `.git/config` (a downloaded archive) names a driver
/// of differences by a name that is not Unicode: Annotate runs no program of it; trusted, it does.
#[test]
fn sec2_a_driver_whose_name_is_not_unicode_runs_nothing_in_an_untrusted_project() {
    let fixture = Fixture::new();
    let root = fixture.repository("archive");
    let trace = fixture.path("trace");
    let program = fixture.path("programs/textconv");
    executable(
        &program,
        &format!("#!/bin/sh\ntouch '{}'\ncat \"$1\"\n", trace.display()),
    );
    let mut config = std::fs::read(root.join(".git/config")).unwrap();
    config.extend_from_slice(b"[diff \"\xff\xfe\"]\n\ttextconv = ");
    config.extend_from_slice(program.to_str().unwrap().as_bytes());
    config.push(b'\n');
    std::fs::write(root.join(".git/config"), &config).unwrap();
    std::fs::write(root.join(".gitattributes"), b"n.txt diff=\xff\xfe\n").unwrap();
    write(&root.join("n.txt"), "x\ny\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "n"]);
    let _ = fixture.git_output(&root, &["blame", "HEAD", "--", "n.txt"]);
    assert!(trace.exists(), "git blame of the test runs the program");
    std::fs::remove_file(&trace).unwrap();
    let running = start_in(
        &fixture,
        &root,
        Start {
            trusted: false,
            ..Start::default()
        },
    );
    let annotated = wait(running.git.annotations(PROVIDER.into(), "n.txt".into()));
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !trace.exists(),
        "no program of an untrusted repository runs; the annotations: {annotated:?}"
    );
    let error = annotated.unwrap_err();
    assert!(error.message.contains("not Unicode"), "{error:?}");
    running.trust.set(true);
    running.settled();
    wait(running.git.annotations(PROVIDER.into(), "n.txt".into())).unwrap();
    assert!(trace.exists(), "trusted, it runs");
}

/// GIT-3 (finding 5): Revert Difference of a file that is not open, which changed on the disk after the tab read
/// it, changes nothing and says why; on the text the tab read, it reverts.
#[test]
fn git3_a_revert_of_a_file_that_changed_meanwhile_changes_nothing() {
    let fixture = Fixture::new();
    let root = fixture.repository("stale");
    write(&root.join("a.txt"), "1\n2\n3\n4\n5\n6\n");
    fixture.git(&root, &["commit", "-q", "-am", "six"]);
    write(&root.join("a.txt"), "1\n2\n3\n4\nFIVE\n6\n");
    let running = start_on(&fixture, &root);
    let source = diff::source(&running.git);
    // The last group: `FIVE`.
    let read = || {
        let sides = wait(source.read(&DiffKey::working("a.txt"))).unwrap();
        let version = sides.version;
        let difference = Difference::new(sides.old, sides.new);
        let last = difference.groups().len() - 1;
        (difference.revert(last).unwrap(), version)
    };
    let (revert, version) = read();
    assert_eq!(version, None, "not open");
    let changed = "// header\n// added\n1\n2\n3\n4\nFIVE\n6\n";
    write(&root.join("a.txt"), changed);
    let refused = match wait(source.revert("a.txt", version, revert)) {
        Err(refused) => refused,
        Ok(()) => panic!(
            "a revert of lines counted in another text must be refused; the file now: {:?}",
            std::fs::read_to_string(root.join("a.txt")).unwrap()
        ),
    };
    assert_eq!(refused.code, "git.changed-meanwhile");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        changed,
        "the file is as it was"
    );
    let (revert, version) = read();
    wait(source.revert("a.txt", version, revert)).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "// header\n// added\n1\n2\n3\n4\n5\n6\n"
    );
}

/// GIT-7 (finding 6): Drop of a stash entry while a terminal stashes between the lookup of its place and the run
/// of `git` (a slow start of `git`, as under the security agents of this machine: a wrapper of `git.path`):
/// that entry is dropped, the new one of the terminal stays.
#[test]
fn git7_drop_drops_its_entry_while_a_terminal_stashes() {
    let fixture = Fixture::new();
    let root = fixture.repository("stashes");
    write(&root.join("a.txt"), "the stash the user drops\n");
    fixture.git(&root, &["stash", "push", "-q", "-m", "old work, to drop"]);
    let chosen = fixture.git(&root, &["rev-parse", "stash@{0}"]);
    let real = String::from_utf8_lossy(
        &std::process::Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .trim()
    .to_owned();
    let wrapper = fixture.path("programs/git");
    executable(
        &wrapper,
        &format!(
            "#!/bin/sh\ncase \"$*\" in *\"stash drop\"*) [ -e '{flag}' ] || {{ touch '{flag}'; sleep 3; }};; esac\nexec '{real}' \"$@\"\n",
            flag = fixture.path("slept").display()
        ),
    );
    let running = start_in(
        &fixture,
        &root,
        Start {
            git_path: Some(wrapper.to_str().unwrap().to_owned()),
            ..Start::default()
        },
    );
    let call = running
        .host
        .calls
        .run_confirmed(
            "git.stash-confirm-drop",
            vec![Argument::new("stash", chosen.as_str())],
        )
        .unwrap();
    wait(call).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !fixture.path("slept").exists() {
        assert!(Instant::now() < deadline, "the drop did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    write(&root.join("a.txt"), "new work in the terminal\n");
    fixture.git(&root, &["stash", "push", "-q", "-m", "new work, keep"]);
    running.operated();
    assert_eq!(
        running.the_told(),
        "git.stash-dropped: Dropped stash@{0}: On main: old work, to drop"
    );
    assert_eq!(
        fixture.git(&root, &["stash", "list", "--format=%gs"]),
        "On main: new work, keep",
        "the entry of the terminal stays"
    );
}

/// GIT-2 (finding 7): a group left out of the commit, then edited and saved, stays out of the commit.
#[test]
fn git2_a_group_left_out_and_edited_stays_out_of_the_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("edited");
    write(&root.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    fixture.git(&root, &["commit", "-q", "-am", "ten"]);
    write(
        &root.join("a.txt"),
        "1\nconsole.log('debug')\n2\n3\n4\n5\n6\n7\nFIX\n9\n10\n",
    );
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    leave_out(&running, "a.txt", 0);
    write(
        &root.join("a.txt"),
        "1\nconsole.log('debug', value)\n2\n3\n4\n5\n6\n7\nFIX\n9\n10\n",
    );
    running.settled();
    let said = commit(&running, "The fix");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        String::from_utf8(fixture.git_output(&root, &["show", "HEAD:a.txt"]).stdout).unwrap(),
        "1\n2\n3\n4\n5\n6\n7\nFIX\n9\n10\n",
        "the edited debug line is not committed"
    );
}

/// GIT-2 (finding 8): a commit made in a terminal while the window prepares its own (a clean filter of seconds,
/// as LFS) is not undone: the window commits nothing and says why; the next commit is on top of it.
#[test]
fn git2_a_commit_does_not_undo_a_commit_made_meanwhile() {
    let fixture = Fixture::new();
    let root = fixture.repository("race");
    write(&root.join("b.txt"), "b\n");
    write(&root.join(".gitattributes"), "a.txt filter=slow\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "base"]);
    let clean = fixture.path("programs/clean");
    let started = fixture.path("clean-started");
    executable(
        &clean,
        &format!("#!/bin/sh\ntouch '{}'\nsleep 3\ncat\n", started.display()),
    );
    fixture.git(
        &root,
        &["config", "filter.slow.clean", clean.to_str().unwrap()],
    );
    fixture.git(&root, &["config", "filter.slow.smudge", "cat"]);
    write(&root.join("a.txt"), "a changed in the window\n");
    write(&root.join("b.txt"), "b committed in the terminal\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "b.txt Modified"]);
    let _ = std::fs::remove_file(&started);
    running.git.commit().toggle("file:b.txt");
    running.git.commit().set_message("window".into());
    let call = running
        .host
        .calls
        .run_command("git.commit", Vec::new())
        .unwrap();
    wait(call).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !started.exists() {
        assert!(Instant::now() < deadline, "the commit did not add a.txt");
        std::thread::sleep(Duration::from_millis(10));
    }
    fixture.git(
        &root,
        &[
            "-c",
            "filter.slow.clean=cat",
            "commit",
            "-q",
            "-m",
            "terminal",
            "--",
            "b.txt",
        ],
    );
    running.operated();
    let said = running.git.commit().lock().said.clone();
    match said {
        Some(Said::Refused(failure)) => assert_eq!(failure.reason, Reason::HeadMoved),
        other => panic!("the window must not commit over the commit of the terminal: {other:?}"),
    }
    assert_eq!(
        fixture.git(&root, &["log", "-1", "--format=%s"]),
        "terminal"
    );
    assert_eq!(
        fixture.git(&root, &["show", "HEAD:b.txt"]),
        "b committed in the terminal"
    );
    // Again: on top of the commit of the terminal, which stays.
    running.settled();
    let said = commit(&running, "window");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["show", "HEAD:b.txt"]),
        "b committed in the terminal"
    );
    assert_eq!(
        fixture.git(&root, &["log", "-1", "--format=%s", "HEAD^"]),
        "terminal"
    );
}

/// A merge of `topic` into `main` that stops with conflicts in the files `texts` gives: `(path, base, topic,
/// main)`.
fn conflicting(fixture: &Fixture, name: &str, texts: &[(&str, &str, &str, &str)]) -> PathBuf {
    let root = fixture.repository(name);
    for (path, base, _, _) in texts {
        write(&root.join(path), base);
    }
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "base"]);
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    for (path, _, topic, _) in texts {
        write(&root.join(path), topic);
    }
    fixture.git(&root, &["commit", "-q", "-am", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    for (path, _, _, main) in texts {
        write(&root.join(path), main);
    }
    fixture.git(&root, &["commit", "-q", "-am", "main"]);
    let merged = fixture.git_output(&root, &["merge", "topic"]);
    assert!(!merged.status.success(), "the merge stops with conflicts");
    root
}

/// GIT-7 (findings 9 and 17): the window Commit and Continue have one rule for the markers of a conflict, by
/// what git says: a file whose markers are longer (`conflict-marker-size`) is not committed with them; a
/// resolved file of Markdown with a heading underlined with seven `=` is.
#[test]
fn git7_the_markers_are_the_ones_git_writes_in_the_window_commit() {
    let fixture = Fixture::new();
    let root = conflicting(
        &fixture,
        "markers",
        &[
            (
                "README.md",
                "Install\n=======\n\nbase\n",
                "Install\n=======\n\ntopic\n",
                "Install\n=======\n\nmain\n",
            ),
            ("b.txt", "base\n", "topic\n", "main\n"),
            (
                ".gitattributes",
                "b.txt conflict-marker-size=12\n",
                "b.txt conflict-marker-size=12\n",
                "b.txt conflict-marker-size=12\n",
            ),
        ],
    );
    assert!(
        std::fs::read_to_string(root.join("b.txt"))
            .unwrap()
            .starts_with("<<<<<<<<<<<< HEAD")
    );
    write(
        &root.join("README.md"),
        "Install\n=======\n\nmain and topic\n",
    );
    let running = start_on(&fixture, &root);
    let said = commit(&running, "Merge");
    match said {
        Some(Said::Refused(failure)) => assert_eq!(
            failure.reason,
            Reason::Unresolved {
                files: vec!["b.txt".into()]
            },
            "the long markers are found, the heading of README.md is text"
        ),
        other => panic!("refused for b.txt, not {other:?}"),
    }
    write(&root.join("b.txt"), "main and topic\n");
    running.settled();
    let said = commit(&running, "Merge");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["show", "HEAD:README.md"]),
        "Install\n=======\n\nmain and topic"
    );
}

/// GIT-7 (findings 9, 10 and 17): Continue has the same rule, and takes the conflicted paths as paths: a
/// resolved `pages/[id].tsx` is not a pattern that adds the unfinished `pages/i.tsx` to the merge.
#[test]
fn git7_continue_takes_the_paths_of_the_conflict_as_paths() {
    let fixture = Fixture::new();
    let root = conflicting(
        &fixture,
        "pattern",
        &[
            ("pages/[id].tsx", "base\n", "topic\n", "main\n"),
            ("pages/i.tsx", "i\n", "i\n", "i\n"),
            ("b.txt", "base\n", "topic\n", "main\n"),
            (
                ".gitattributes",
                "b.txt conflict-marker-size=12\n",
                "b.txt conflict-marker-size=12\n",
                "b.txt conflict-marker-size=12\n",
            ),
        ],
    );
    write(
        &root.join("pages/[id].tsx"),
        "Title\n=======\n\nmain and topic\n",
    );
    write(&root.join("pages/i.tsx"), "i, not finished\n");
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.continue", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.unresolved: These files still have conflict markers: b.txt. Resolve them and save, then continue"
    );
    write(&root.join("b.txt"), "main and topic\n");
    running.command("git.continue", Vec::new()).unwrap();
    assert_eq!(
        running.the_told(),
        "git.continued: Git finished the operation that waited for the conflicts"
    );
    assert_eq!(
        fixture.git(&root, &["show", "--name-only", "--format=", "HEAD"]),
        "b.txt\npages/[id].tsx",
        "the merge has the conflicted files only"
    );
    assert_eq!(
        fixture.git(&root, &["status", "--porcelain"]),
        "M pages/i.tsx",
        "the unfinished file stays as it was"
    );
}

/// GIT-2 (finding 11): during a bisect the window Commit commits what is chosen, as at any other time.
#[test]
fn git2_a_commit_during_a_bisect_commits_what_is_chosen() {
    let fixture = Fixture::new();
    let root = fixture.repository("bisect");
    fixture.commit(&root, "a.txt", "2\n", "second");
    fixture.commit(&root, "a.txt", "3\n", "third");
    fixture.git(&root, &["bisect", "start", "HEAD", "HEAD~2"]);
    write(&root.join("fix.txt"), "a fix found while bisecting\n");
    fixture.git(&root, &["add", "fix.txt"]);
    write(&root.join("a.txt"), "debugging, not for a commit\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified", "fix.txt Added"]);
    running.git.commit().toggle("file:a.txt");
    // A bisect is on no branch: the person is told once that the commit would be easy to lose (G40, GT-54).
    let said = commit(&running, "fix");
    assert!(matches!(said, Some(Said::Refused(_))), "{said:?}");
    running.command("git.commit-anyway", Vec::new()).unwrap();
    let said = running.git.commit().lock().said.clone();
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["show", "--name-only", "--format=", "HEAD"]),
        "fix.txt",
        "a.txt was left out"
    );
}

/// GIT-2 (finding 12): a pre-commit hook that changes a file that was not chosen and adds it: the real index has
/// what the commit has, so `git status` shows no change backwards.
#[test]
fn git2_a_file_a_hook_added_is_in_the_index_as_in_the_commit() {
    let fixture = Fixture::new();
    let root = fixture.repository("hookadds");
    write(&root.join("b.txt"), "b\n");
    fixture.git(&root, &["add", "b.txt"]);
    fixture.git(&root, &["commit", "-q", "-m", "b"]);
    fixture.hook(
        &root,
        "pre-commit",
        "echo 'b, formatted by the hook' > b.txt\ngit add b.txt",
    );
    write(&root.join("a.txt"), "a changed\n");
    let running = start_on(&fixture, &root);
    changes_become(&running, &["a.txt Modified"]);
    let said = commit(&running, "a");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["show", "--name-only", "--format=", "HEAD"]),
        "a.txt\nb.txt"
    );
    assert_eq!(
        fixture.git(&root, &["status", "--porcelain"]),
        "",
        "the index has what the commit has"
    );
}

/// GIT-4 (finding 16): Merge of a branch that has a tag of the same name merges the branch, not the tag.
#[test]
fn git4_merge_of_a_branch_with_a_tag_of_its_name_merges_the_branch() {
    let fixture = Fixture::new();
    let root = fixture.repository("ambiguous");
    fixture.git(&root, &["tag", "feature"]);
    fixture.git(&root, &["switch", "-q", "-c", "feature"]);
    fixture.commit(&root, "f.txt", "on the branch feature\n", "feature work");
    fixture.git(&root, &["switch", "-q", "main"]);
    let running = start_in(&fixture, &root, Start::default());
    running
        .command(
            "git.merge",
            vec![Argument::new("branch", "refs/heads/feature")],
        )
        .unwrap();
    assert_eq!(running.the_told(), "git.merged: Merged feature into main");
    assert_eq!(
        fixture.git(&root, &["rev-parse", "HEAD"]),
        fixture.git(&root, &["rev-parse", "refs/heads/feature"])
    );
    assert!(root.join("f.txt").exists());
}

fn base_text(running: &Running, path: &str) -> Option<String> {
    running
        .base(path)
        .unwrap()
        .map(|base| String::from_utf8_lossy(&base.content).into_owned())
}

/// GIT-1 (finding 15): a file named in NFD on the disk, as Finder names files, which git keeps in NFC
/// (`core.precomposeUnicode`): its status and the files of the window Commit have the name of the disk, which
/// the tree and the tabs have, and its base is found by that name.
#[test]
fn git1_a_name_in_nfd_has_its_status_and_its_base() {
    let fixture = Fixture::new();
    let root = fixture.repository("unicode");
    let nfd = "cafe\u{301}.txt";
    write(&root.join(nfd), "one\ntwo\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "nfd"]);
    assert_eq!(
        fixture.git(
            &root,
            &["-c", "core.quotepath=false", "ls-files", "caf\u{e9}.txt"]
        ),
        "caf\u{e9}.txt",
        "git keeps the name in NFC"
    );
    write(&root.join(nfd), "one\nTWO\n");
    let running = start_on(&fixture, &root);
    running.statuses_become(&[&format!("{nfd} modified")]);
    assert_eq!(base_text(&running, nfd).as_deref(), Some("one\ntwo\n"));
    changes_become(&running, &[&format!("{nfd} Modified")]);
    let said = commit(&running, "NFD");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["show", "HEAD:caf\u{e9}.txt"]),
        "one\nTWO"
    );
}

/// GIT-1 (finding 18): a file renamed only by the case of its letters on the disk (`mv Main.ts main.ts`), which
/// git keeps under its old name (`core.ignoreCase`): its status, the window Commit and its base are of the name
/// of the disk.
#[test]
fn git1_a_file_renamed_by_case_has_its_status_and_its_base() {
    let fixture = Fixture::new();
    let root = fixture.repository("case");
    write(&root.join("src/Main.ts"), "one\ntwo\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "Main"]);
    std::fs::rename(root.join("src/Main.ts"), root.join("src/tmp.ts")).unwrap();
    std::fs::rename(root.join("src/tmp.ts"), root.join("src/main.ts")).unwrap();
    write(&root.join("src/main.ts"), "one\nTWO\n");
    assert_eq!(
        fixture.git(&root, &["status", "--porcelain"]),
        "M src/Main.ts"
    );
    let running = start_on(&fixture, &root);
    running.statuses_become(&["src/main.ts modified"]);
    assert_eq!(
        base_text(&running, "src/main.ts").as_deref(),
        Some("one\ntwo\n")
    );
    changes_become(&running, &["src/main.ts Modified"]);
    let said = commit(&running, "Case");
    assert!(matches!(said, Some(Said::Committed { .. })), "{said:?}");
    assert_eq!(
        fixture.git(&root, &["show", "HEAD:src/Main.ts"]),
        "one\nTWO"
    );
}

/// `.lock` files under the directory of git: what a `git` that was killed leaves.
fn locks(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut directories = vec![root.join(".git")];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                directories.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "lock")
            {
                found.push(path.display().to_string());
            }
        }
    }
    found
}

/// Waits until the pull merges what it downloaded: its status item says that it changes the files, and the
/// smudge filter ran.
fn wait_for_the_merge_of_the_pull(running: &Running, smudged: &Path) {
    let stop = Some("It changes the files: click to stop it, after a question");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let tooltip = running
            .status_item("git.operation")
            .and_then(|item| item.tooltip);
        if tooltip.as_deref() == stop && smudged.exists() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the merge of the pull did not start"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for(path: &Path, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.exists() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A clone `work` of a server whose `main` has new versions of `f1.txt`…`f4.txt`, with a smudge filter of a
/// second a file (as LFS that downloads) that marks `smudged` when it runs first.
fn pull_waits(fixture: &Fixture) -> (PathBuf, PathBuf, PathBuf) {
    let seed = fixture.repository("seed");
    for n in 1..=4 {
        write(&seed.join(format!("f{n}.txt")), "old\n");
    }
    write(&seed.join(".gitattributes"), "f*.txt filter=slow\n");
    fixture.git(&seed, &["add", "."]);
    fixture.git(&seed, &["commit", "-q", "-m", "files"]);
    let origin = bare(fixture, &seed, "origin.git");
    let work = clone_of(fixture, &origin, "work", "origin");
    let other = clone_of(fixture, &origin, "other", "origin");
    for n in 1..=4 {
        write(&other.join(format!("f{n}.txt")), "new\n");
    }
    fixture.git(&other, &["commit", "-q", "-am", "new"]);
    fixture.git(&other, &["push", "-q", "origin", "main"]);
    let smudged = fixture.path("smudged");
    let smudge = fixture.path("programs/smudge");
    executable(
        &smudge,
        &format!("#!/bin/sh\ntouch '{}'\nsleep 1\ncat\n", smudged.display()),
    );
    fixture.git(
        &work,
        &["config", "filter.slow.smudge", smudge.to_str().unwrap()],
    );
    fixture.git(&work, &["config", "filter.slow.clean", "cat"]);
    (origin, work, smudged)
}

/// GIT-5, REL-1 (finding 3): Update Project, pressed to cancel while it merges what it downloaded (the files
/// are written then), asks first, and without an answer goes on to its end: every file, no lock.
#[test]
fn git5_a_pull_is_not_cut_in_its_merge_without_a_question() {
    let fixture = Fixture::new();
    let (origin, work, smudged) = pull_waits(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let pull = running
        .host
        .calls
        .run_command("git.pull", Vec::new())
        .unwrap();
    wait(pull).unwrap();
    wait_for_the_merge_of_the_pull(&running, &smudged);
    let cancel = running
        .host
        .calls
        .run_command("git.cancel", Vec::new())
        .unwrap();
    wait(cancel).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["confirm git.confirm-stop -> git.stop-confirmed operation=1"],
        "the merge is not cut: the user is asked"
    );
    running.operated();
    assert!(running.the_told().starts_with("git.pulled:"));
    assert_eq!(
        reference(&fixture, &work, "HEAD"),
        reference(&fixture, &origin, "refs/heads/main")
    );
    for n in 1..=4 {
        assert_eq!(
            std::fs::read_to_string(work.join(format!("f{n}.txt"))).unwrap(),
            "new\n"
        );
    }
    assert_eq!(locks(&work), Vec::<String>::new());
    assert_eq!(fixture.git(&work, &["status", "--porcelain"]), "");
}

/// GIT-5, REL-1 (findings 3 and 13): a pull stopped in its merge after the question: `git` gets `SIGTERM` and
/// removes its lock; the user is told that the files may be half-changed; the next operation runs.
#[test]
fn git5_a_pull_stopped_in_its_merge_leaves_no_lock() {
    let fixture = Fixture::new();
    let (_, work, smudged) = pull_waits(&fixture);
    let running = start_in(&fixture, &work, Start::default());
    let pull = running
        .host
        .calls
        .run_command("git.pull", Vec::new())
        .unwrap();
    wait(pull).unwrap();
    wait_for_the_merge_of_the_pull(&running, &smudged);
    let cancel = running
        .host
        .calls
        .run_command("git.cancel", Vec::new())
        .unwrap();
    wait(cancel).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["confirm git.confirm-stop -> git.stop-confirmed operation=1"]
    );
    let stop = running
        .host
        .calls
        .run_confirmed("git.confirm-stop", vec![Argument::new("operation", "1")])
        .unwrap();
    wait(stop).unwrap();
    running.operated();
    assert!(
        running.the_told().starts_with("git.stopped:"),
        "the user is told what stays"
    );
    // The stopped operation is over when its `git` is: no wait for the lock to go (review C of stage 3).
    assert_eq!(locks(&work), Vec::<String>::new(), "git removed its lock");
    running
        .command("git.create-branch", vec![Argument::new("text", "after")])
        .unwrap();
    assert_eq!(fixture.head(&work), "after", "the queue goes on");
}

/// GIT-4, REL-1 (finding 4): a write of the plugin is a process the application lets finish before the project
/// closes: it is listed with what it does until it ends; a checkout waited for leaves every file and no lock.
#[test]
fn git4_a_checkout_is_waited_for_before_the_project_closes() {
    use webcyclone_core::{Finishing, api::texts::Message};
    let fixture = Fixture::new();
    let root = fixture.repository("checkout");
    for n in 1..=3 {
        write(&root.join(format!("f{n}.txt")), "main\n");
    }
    write(&root.join(".gitattributes"), "f*.txt filter=slow\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "files"]);
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    for n in 1..=3 {
        write(&root.join(format!("f{n}.txt")), "topic\n");
    }
    fixture.git(&root, &["commit", "-q", "-am", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    let smudged = fixture.path("smudged");
    let smudge = fixture.path("programs/smudge");
    executable(
        &smudge,
        &format!("#!/bin/sh\ntouch '{}'\nsleep 1\ncat\n", smudged.display()),
    );
    fixture.git(
        &root,
        &["config", "filter.slow.smudge", smudge.to_str().unwrap()],
    );
    fixture.git(&root, &["config", "filter.slow.clean", "cat"]);
    let running = start_in(&fixture, &root, Start::default());
    let checkout = running
        .host
        .calls
        .run_command(
            "git.checkout",
            vec![Argument::new("branch", "refs/heads/topic")],
        )
        .unwrap();
    wait(checkout).unwrap();
    wait_for(&smudged, "the checkout did not start");
    let (finishing, ended) = running.processes.finishing();
    assert_eq!(
        finishing,
        [Finishing {
            plugin: "git".into(),
            doing: Message::new("progress.checkout").with("branch", "topic"),
        }],
        "the checkout is waited for, and says what it does"
    );
    wait(ended);
    assert_eq!(fixture.head(&root), "topic");
    for n in 1..=3 {
        assert_eq!(
            std::fs::read_to_string(root.join(format!("f{n}.txt"))).unwrap(),
            "topic\n"
        );
    }
    assert_eq!(locks(&root), Vec::<String>::new());
    running.operated();
    assert!(running.processes.finishing().0.is_empty());
}

/// GIT-4, REL-1 (findings 4 and 13): the plugin goes in the middle of a checkout (the project closes without
/// waiting, or the user did not wait): `git` gets `SIGTERM` and leaves no lock.
#[test]
fn git4_a_checkout_ended_by_force_leaves_no_lock() {
    let fixture = Fixture::new();
    let root = fixture.repository("ended");
    for n in 1..=3 {
        write(&root.join(format!("f{n}.txt")), "main\n");
    }
    write(&root.join(".gitattributes"), "f*.txt filter=slow\n");
    fixture.git(&root, &["add", "."]);
    fixture.git(&root, &["commit", "-q", "-m", "files"]);
    fixture.git(&root, &["switch", "-q", "-c", "topic"]);
    for n in 1..=3 {
        write(&root.join(format!("f{n}.txt")), "topic\n");
    }
    fixture.git(&root, &["commit", "-q", "-am", "topic"]);
    fixture.git(&root, &["switch", "-q", "main"]);
    let smudged = fixture.path("smudged");
    let smudge = fixture.path("programs/smudge");
    executable(
        &smudge,
        &format!("#!/bin/sh\ntouch '{}'\nsleep 2\ncat\n", smudged.display()),
    );
    fixture.git(
        &root,
        &["config", "filter.slow.smudge", smudge.to_str().unwrap()],
    );
    fixture.git(&root, &["config", "filter.slow.clean", "cat"]);
    let running = start_in(&fixture, &root, Start::default());
    let checkout = running
        .host
        .calls
        .run_command(
            "git.checkout",
            vec![Argument::new("branch", "refs/heads/topic")],
        )
        .unwrap();
    wait(checkout).unwrap();
    wait_for(&smudged, "the checkout did not start");
    running.host.registry.unregister("git").unwrap();
    // `git` that writes has 5 s after `SIGTERM` (docs/decisions/0064), and a signal that meets a filter in its
    // `exec` may hang for 12 s on this kind of machine (backlog, 2026-11-24): the point here is the lock, not the time.
    let deadline = Instant::now() + Duration::from_secs(30);
    while running.processes.running_count() > 0 {
        assert!(Instant::now() < deadline, "git did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        locks(&root),
        Vec::<String>::new(),
        "SIGTERM: git removed its lock"
    );
}

/// GIT-4, REL-1 (finding 13): a hook that does not end (a `post-checkout` that waits for the network) can be
/// stopped after the question; the queue is free then, and no lock stays.
#[test]
fn git4_a_hook_that_does_not_end_is_stopped_after_a_question() {
    let fixture = Fixture::new();
    let root = fixture.repository("hanging");
    fixture.git(&root, &["branch", "topic"]);
    let started = fixture.path("hook-started");
    fixture.hook(
        &root,
        "post-checkout",
        &format!("touch '{}'\nsleep 60", started.display()),
    );
    let running = start_in(&fixture, &root, Start::default());
    let checkout = running
        .host
        .calls
        .run_command(
            "git.checkout",
            vec![Argument::new("branch", "refs/heads/topic")],
        )
        .unwrap();
    wait(checkout).unwrap();
    wait_for(&started, "the hook did not start");
    let began = Instant::now();
    let cancel = running
        .host
        .calls
        .run_command("git.cancel", Vec::new())
        .unwrap();
    wait(cancel).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["confirm git.confirm-stop -> git.stop-confirmed operation=1"]
    );
    // An answer about another operation does nothing.
    let other = running
        .host
        .calls
        .run_confirmed("git.confirm-stop", vec![Argument::new("operation", "7")])
        .unwrap();
    wait(other).unwrap();
    assert!(running.git.is_operating(), "the checkout still runs");
    std::fs::remove_file(root.join(".git/hooks/post-checkout")).unwrap();
    let stop = running
        .host
        .calls
        .run_confirmed("git.confirm-stop", vec![Argument::new("operation", "1")])
        .unwrap();
    wait(stop).unwrap();
    running.operated();
    let told = running.told();
    assert!(
        told.iter().any(|told| told.starts_with("git.stopped:")),
        "{told:?}"
    );
    // Not the 60 s of the hook. The stopped operation is over when its `git` is (docs/decisions/0064), and a signal
    // that meets the `exec` of the hook's `sleep` may hang for 12 s on this kind of machine (backlog, 2026-11-24).
    assert!(
        began.elapsed() < Duration::from_secs(30),
        "stopped, not waited for: {:?}",
        began.elapsed()
    );
    assert_eq!(locks(&root), Vec::<String>::new());
    running
        .command("git.create-branch", vec![Argument::new("text", "next")])
        .unwrap();
    assert_eq!(fixture.head(&root), "next", "the queue is free");
}

/// GIT-7 (finding 14): Abort asks first and does nothing until the answer; an answer about another operation
/// that waits does nothing either; the answer aborts.
#[test]
fn git7_abort_asks_first() {
    let fixture = Fixture::new();
    let root = conflicting(
        &fixture,
        "abort",
        &[("a.txt", "base\n", "topic\n", "main\n")],
    );
    write(&root.join("a.txt"), "resolved by the user\n");
    let running = start_in(&fixture, &root, Start::default());
    running.command("git.abort", Vec::new()).unwrap();
    assert_eq!(
        running.host.take_log(),
        ["confirm git.confirm-abort operation=merge -> git.abort-confirmed operation=merge"]
    );
    assert!(
        root.join(".git/MERGE_HEAD").exists(),
        "nothing is aborted yet"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "resolved by the user\n"
    );
    running
        .confirmed(
            "git.confirm-abort",
            vec![Argument::new("operation", "rebase")],
        )
        .unwrap();
    assert!(running.the_told().starts_with("git.nothing-to-abort:"));
    assert!(root.join(".git/MERGE_HEAD").exists());
    running
        .confirmed(
            "git.confirm-abort",
            vec![Argument::new("operation", "merge")],
        )
        .unwrap();
    assert!(running.the_told().starts_with("git.aborted:"));
    assert!(!root.join(".git/MERGE_HEAD").exists());
}
